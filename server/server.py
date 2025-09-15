#!/usr/bin/env python3
import json
import threading
import time
import os
import random
from http import HTTPStatus
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlparse, parse_qs
from collections import deque, Counter
import queue
import re
import asyncio


# Bind host/port configurable via environment (no file writes, no deps)
HOST = os.environ.get("ULTRASAFE_HOST", "0.0.0.0")
PORT = int(os.environ.get("ULTRASAFE_PORT", "8088"))

# Game/config environment (safe defaults)
PIN_ENV = os.environ.get("ULTRASAFE_PIN")
PIN_MIN = max(1, int(os.environ.get("ULTRASAFE_PIN_MIN", "4")))
PIN_MAX = max(PIN_MIN, int(os.environ.get("ULTRASAFE_PIN_MAX", "6")))
LOCK_WINDOW = max(1, int(os.environ.get("ULTRASAFE_LOCK_WINDOW", "5")))
LOCK_THRESHOLD = max(1, int(os.environ.get("ULTRASAFE_LOCK_THRESHOLD", "80")))
LOCK_DURATION = max(1, int(os.environ.get("ULTRASAFE_LOCK_DURATION", "10")))
ROUND_COOLDOWN = max(1, int(os.environ.get("ULTRASAFE_ROUND_COOLDOWN", "5")))
TRAPS_RAW = os.environ.get("ULTRASAFE_TRAPS", "0000,1234,1111")

# Global game flags used by stats and handlers
cracked = False
winner = None  # {ip, ts, attempts} or None
event_seq = 0

# Optional WebSocket server config
WS_HOST = os.environ.get("ULTRASAFE_WS_HOST", HOST)
WS_PORT = int(os.environ.get("ULTRASAFE_WS_PORT", "8090"))
try:
    import websockets  # type: ignore
    WEBSOCKETS_AVAILABLE = True
except Exception:
    WEBSOCKETS_AVAILABLE = False


class GameState:
    """In-memory game state with rolling counters and capped log."""

    def __init__(self, max_events=1000):
        self._events = deque(maxlen=max_events)
        # RLock to allow nested mutations within handlers safely
        self._lock = threading.RLock()
        self.attempts_total = 0
        self.success_total = 0
        self.by_ip = Counter()
        self.by_msg = Counter()
        self.by_method = Counter()
        self.ip_set = set()
        # Round/lock/leaderboard
        self.round = 0
        self.secret_pin = ""
        self.lock_until = 0  # unix ts or 0
        self.leaderboard = {}  # ip -> {wins:int, best_attempts:int|None, last_win_ts:int}
        self._rate_window = deque()
        # Traps
        self._traps_base = []  # digit strings
        self._traps = set()    # normalized "PIN NNNN" strings

    def record(self, evt: dict):
        with self._lock:
            self.attempts_total += 1
            if evt.get("ok"):
                self.success_total += 1
            ip = evt.get("ip", "unknown")
            self.by_ip[ip] += 1
            self.ip_set.add(ip)
            msg = evt.get("msg", "")
            self.by_msg[msg] += 1
            m = evt.get("method")
            if m:
                self.by_method[m] += 1
            self._events.appendleft(evt)

    def last_events(self, limit=50):
        with self._lock:
            return list(list(self._events)[:limit])

    def top_ips(self, n=10):
        with self._lock:
            return self.by_ip.most_common(n)

    def top_vectors(self, n=10):
        with self._lock:
            return self.by_msg.most_common(n)

    def per_minute(self):
        cutoff = int(time.time()) - 60
        with self._lock:
            return sum(1 for e in self._events if e.get("ts", 0) >= cutoff)

    def to_stats(self):
        # Required + extended fields (additive)
        with self._lock:
            top_ips_list = self.by_ip.most_common(10)
            top_vecs_list = self.by_msg.most_common(10)
            top_methods_list = self.by_method.most_common(10)
            attempts = int(self.attempts_total)
            successes = int(self.success_total)
            unique = len(self.ip_set)
            recent = self.last_events(50)
            per_min = self.per_minute()
            # Leaderboard
            lb_items = []
            for ip, rec in self.leaderboard.items():
                lb_items.append((ip, int(rec.get("wins", 0)), rec.get("best_attempts")))
            def sort_key(item):
                ip, wins, best = item
                best_val = best if isinstance(best, int) else 10**9
                return (-wins, best_val, ip)
            lb_top = sorted(lb_items, key=sort_key)[:10]
            round_no = int(self.round)
            pin_len = len(self.secret_pin)
            lock_until = int(self.lock_until or 0)
        data = {
            "attempts_total": attempts,
            "success_total": successes,
            "unique_ips": unique,
            "top_ips": [[k, int(v)] for (k, v) in top_ips_list],
            "top_vectors": [[k, int(v)] for (k, v) in top_vecs_list],
            "top_methods": [[k, int(v)] for (k, v) in top_methods_list],
            # Extras for UI
            "total": attempts,
            "per_minute": per_min,
            "recent": recent,
            # Round/lock/game overlay
            "round": round_no,
            "pin_len": pin_len,
            "cracked": cracked,
            "winner_ip": (winner.get("ip") if winner else None),
            "winner_ts": (winner.get("ts") if winner else None),
            "attempts_to_solve": (winner.get("attempts") if winner else None),
            "lock_until": lock_until,
            "leaderboard": [[ip, wins, (best if isinstance(best, int) else None)] for (ip, wins, best) in lb_top],
        }
        return data

    def reset(self):
        with self._lock:
            self._events.clear()
            self.attempts_total = 0
            self.success_total = 0
            self.by_ip.clear()
            self.by_msg.clear()
            self.ip_set.clear()
            self._rate_window.clear()

    # --- Round helpers ---
    def _choose_secret(self):
        if PIN_ENV:
            digits = ''.join(ch for ch in str(PIN_ENV) if ch.isdigit())
            if not digits:
                digits = "1337"
            dlen = min(8, max(4, len(digits)))
            return digits[:dlen].zfill(dlen)
        n = random.randint(PIN_MIN, PIN_MAX)
        value = ''.join(str(random.randint(0, 9)) for _ in range(n))
        return value.zfill(n)

    def _rebuild_traps(self):
        pin_len = max(1, len(self.secret_pin))
        base_digits = []
        for item in TRAPS_RAW.split(','):
            item = item.strip()
            if not item:
                continue
            d = ''.join(ch for ch in item if ch.isdigit())
            if not d:
                continue
            base_digits.append(d)
        self._traps_base = base_digits
        self._traps = set(f"PIN {d.zfill(pin_len)}" for d in base_digits)

    def _start_round(self):
        with self._lock:
            self.round += 1
            self.secret_pin = self._choose_secret()
            # Reset per-round flags
            global cracked, winner
            cracked = False
            winner = None
            self.lock_until = 0
            self._rate_window.clear()
            self._rebuild_traps()
            pin_len = len(self.secret_pin)
        print(f"Round {self.round} armed (pin length {pin_len})")
        broadcast_named("round", {"round": self.round, "pin_len": pin_len})

    def _end_round(self, winner_ip: str, attempts: int, ts_val: int):
        with self._lock:
            rec = self.leaderboard.get(winner_ip) or {"wins": 0, "best_attempts": None, "last_win_ts": 0}
            rec["wins"] = int(rec.get("wins", 0)) + 1
            best = rec.get("best_attempts")
            if not isinstance(best, int) or attempts < best:
                rec["best_attempts"] = int(attempts)
            rec["last_win_ts"] = int(ts_val)
            self.leaderboard[winner_ip] = rec
        # Broadcast win
        broadcast_win(winner_ip, ts_val, attempts)
        # Schedule next round
        def _timer():
            self._start_round()
        t = threading.Timer(ROUND_COOLDOWN, _timer)
        t.daemon = True
        t.start()

    def _increment_rate_and_maybe_lock(self, now_ts: int):
        with self._lock:
            dq = self._rate_window
            dq.append(now_ts)
            cutoff = now_ts - LOCK_WINDOW
            while dq and dq[0] < cutoff:
                dq.popleft()
            if len(dq) >= LOCK_THRESHOLD and (self.lock_until <= now_ts):
                self.lock_until = now_ts + LOCK_DURATION
                until = int(self.lock_until)
            else:
                until = 0
        if until:
            broadcast_named("lockdown", {"until": until})
        return until


def normalize_msg(raw: str, pin_len: int) -> str:
    s = (raw or "").strip()
    if s.isdigit():
        return f"PIN {s.zfill(max(1, pin_len))}"
    return s[:200]


def process_attempt(ip: str, raw_msg: str, method: str, ua: str | None, proto: str, local_port: int):
    """Common ingest path for HTTP, WS, and GraphQL.
    Returns dict with keys: ok(bool), locked(bool), msg(str), evt(dict).
    """
    global event_seq, cracked, winner
    now_ts = int(time.time())
    with STATE._lock:
        pin_len = max(1, len(STATE.secret_pin) or 4)
        locked = bool(STATE.lock_until and now_ts < STATE.lock_until)
    msg = normalize_msg(raw_msg, pin_len)

    if locked:
        with STATE._lock:
            event_seq += 1
            evt = {
                "id": event_seq,
                "ts": now_ts,
                "ip": str(ip),
                "ok": False,
                "msg": msg,
                "method": method,
                "ua": (ua if isinstance(ua, str) else None),
                "proto": proto,
                "port": int(local_port),
                "blocked": True,
            }
            STATE.record(evt)
        publish_event(evt)
        return {"ok": False, "locked": True, "msg": msg, "evt": evt}

    # Evaluate guess
    with STATE._lock:
        ok_val = (msg == f"PIN {STATE.secret_pin}")
        event_seq += 1
        evt = {
            "id": event_seq,
            "ts": now_ts,
            "ip": str(ip),
            "ok": ok_val,
            "msg": msg,
            "method": method,
            "ua": (ua if isinstance(ua, str) else None),
            "proto": proto,
            "port": int(local_port),
        }
        STATE.record(evt)
        first_win = False
        if ok_val and not cracked:
            first_win = True
            cracked = True
            winner = {"ip": str(ip), "ts": now_ts, "attempts": STATE.attempts_total}

    # Trap detection
    with STATE._lock:
        is_trap = (msg in STATE._traps)
    if is_trap:
        broadcast_named("trap", {"ip": str(ip), "msg": msg})

    # Publish default message event
    publish_event(evt)

    # Rate/lock analysis (after publishing)
    STATE._increment_rate_and_maybe_lock(now_ts)

    # Handle win side-effects
    if first_win:
        STATE._end_round(str(ip), winner.get("attempts", STATE.attempts_total), now_ts)

    return {"ok": ok_val, "locked": False, "msg": msg, "evt": evt}


# ---- WebSocket server (optional) ----
async def ws_handler(websocket, path=None):
    try:
        # Version-safe path resolution
        req_path = path if path is not None else getattr(websocket, "path", "/")
        # Accept /ws, /ws?..., or / (older websockets that strip path); reject others
        if not (req_path == "/ws" or (isinstance(req_path, str) and req_path.startswith("/ws?")) or req_path == "/"):
            try:
                await websocket.close(code=1008, reason="bad path")
            finally:
                return
        # Peer/local addressing hints
        peer_ip = None
        try:
            peer = websocket.remote_address
            if isinstance(peer, tuple) and len(peer) >= 1:
                peer_ip = str(peer[0])
        except Exception:
            peer_ip = None
        local_port = WS_PORT
        try:
            la = websocket.local_address
            if isinstance(la, tuple) and len(la) >= 2:
                local_port = int(la[1])
        except Exception:
            pass

        async for message in websocket:
            try:
                # Accept text frames only; decode bytes if needed
                if isinstance(message, (bytes, bytearray)):
                    try:
                        msg_str = message.decode("utf-8", errors="ignore")
                    except Exception:
                        await websocket.send('{"error":"bad_request"}')
                        continue
                else:
                    msg_str = str(message)

                guess = None
                ip_override = None
                s = msg_str.strip()
                if s.startswith("{"):
                    try:
                        obj = json.loads(s)
                        v = obj.get("msg")
                        if isinstance(v, (int, float)):
                            v = str(int(v))
                        if isinstance(v, str):
                            guess = v
                        ipv = obj.get("ip")
                        if isinstance(ipv, str) and ipv:
                            ip_override = ipv
                    except Exception:
                        await websocket.send('{"error":"bad_request"}')
                        continue
                elif s.isdigit():
                    guess = s
                else:
                    await websocket.send('{"error":"bad_request"}')
                    continue

                peer = ip_override or peer_ip or "unknown"
                res = process_attempt(peer, str(guess), "WS", None, "WS", local_port)
                reply = {
                    "ok": bool(res.get("ok")),
                    "msg": str(res.get("msg", "")),
                    "round": int(STATE.round),
                    "cracked": bool(cracked),
                    "locked": bool(res.get("locked", False)),
                }
                await websocket.send(json.dumps(reply, separators=(",", ":")))
            except Exception:
                # Quiet failure per requirements; keep socket open
                try:
                    await websocket.send('{"error":"bad_request"}')
                except Exception:
                    break
    except Exception:
        # Quiet top-level failures
        return


async def run_ws():
    try:
        server = await websockets.serve(
            ws_handler,
            WS_HOST,
            WS_PORT,
            ping_interval=20,
            ping_timeout=20,
            max_size=None,
            compression=None,
        )
        print(f"UltraSafe WS listening on {WS_HOST}:{WS_PORT} (try ws://{WS_HOST}:{WS_PORT}/ws)")
        await server.wait_closed()
    except Exception as e:
        print(f"UltraSafe WS failed to start: {e}")


def start_ws_thread():
    t = threading.Thread(target=lambda: asyncio.run(run_ws()), name="ws", daemon=True)
    t.start()


STATE = GameState()


class Client:
    def __init__(self, wfile):
        self.wfile = wfile
        self.lock = threading.Lock()
        self.closed = False

    def send_lines(self, lines):
        if self.closed:
            raise BrokenPipeError("closed")
        data = b"".join(line if isinstance(line, (bytes, bytearray)) else line.encode("utf-8") for line in lines)
        with self.lock:
            self.wfile.write(data)
            self.wfile.flush()


CLIENTS = set()
CLIENTS_LOCK = threading.Lock()
EVENT_QUEUE = queue.Queue()


def cors(handler: BaseHTTPRequestHandler):
    handler.send_header("Access-Control-Allow-Origin", "*")
    handler.send_header("Access-Control-Allow-Methods", "GET,POST,OPTIONS")
    handler.send_header("Access-Control-Allow-Headers", "Content-Type")
    # Disable compression hints
    handler.send_header("Cache-Control", "no-cache")


def read_json_or_400(handler: BaseHTTPRequestHandler):
    try:
        length = int(handler.headers.get("Content-Length", 0))
    except ValueError:
        length = 0
    if length <= 0:
        handler.send_response(HTTPStatus.BAD_REQUEST)
        cors(handler)
        handler.send_header("Content-Type", "application/json")
        handler.end_headers()
        handler.wfile.write(b"{\"error\":\"empty body\"}")
        return None
    data = handler.rfile.read(length)
    try:
        return json.loads(data.decode("utf-8"))
    except Exception:
        handler.send_response(HTTPStatus.BAD_REQUEST)
        cors(handler)
        handler.send_header("Content-Type", "application/json")
        handler.end_headers()
        handler.wfile.write(b"{\"error\":\"invalid json\"}")
        return None


def publish_event(evt: dict):
    # Wrap to preserve existing client expectations
    payload = {
        "type": "attack",
        "data": evt,
        "ts": evt.get("ts", int(time.time())),
    }
    EVENT_QUEUE.put(json.dumps(payload, separators=(",", ":")))


def broadcast_named(event_name: str, data_obj: dict):
    frame = {"type": event_name, "ts": int(time.time()), "data": data_obj}
    payload = json.dumps(frame, separators=(",", ":"))
    with CLIENTS_LOCK:
        targets = list(CLIENTS)
    dead = []
    for client in targets:
        try:
            client.send_lines([
                f"event: {event_name}\n",
                "data: ", payload, "\n\n",
            ])
        except Exception:
            client.closed = True
            dead.append(client)
    if dead:
        with CLIENTS_LOCK:
            for c in dead:
                CLIENTS.discard(c)


def broadcast_win(ip: str, ts_val: int, attempts: int):
    # Include round number for client banners
    try:
        rnd = int(STATE.round)
    except Exception:
        rnd = None
    data = {"ip": ip, "attempts": int(attempts)}
    if rnd:
        data["round"] = rnd
    frame = {"type": "win", "ts": int(ts_val), "data": data}
    payload = json.dumps(frame, separators=(",", ":"))
    with CLIENTS_LOCK:
        targets = list(CLIENTS)
    dead = []
    for client in targets:
        try:
            client.send_lines([
                "event: win\n",
                "data: ", payload, "\n\n",
            ])
        except Exception:
            client.closed = True
            dead.append(client)
    if dead:
        with CLIENTS_LOCK:
            for c in dead:
                CLIENTS.discard(c)


def broadcaster_loop():
    while True:
        msg = EVENT_QUEUE.get()
        if msg is None:
            continue
        # Broadcast to all clients; drop on error
        with CLIENTS_LOCK:
            targets = list(CLIENTS)
        dead = []
        for client in targets:
            try:
                client.send_lines([
                    "event: message\n",
                    "data: ", msg, "\n\n",
                ])
            except Exception:
                client.closed = True
                dead.append(client)
        if dead:
            with CLIENTS_LOCK:
                for c in dead:
                    CLIENTS.discard(c)


def stats_broadcaster_loop(interval=2.0):
    while True:
        payload = json.dumps({
            "type": "stats",
            "ts": int(time.time()),
            "data": STATE.to_stats(),
        }, separators=(",", ":"))
        with CLIENTS_LOCK:
            targets = list(CLIENTS)
        dead = []
        for client in targets:
            try:
                client.send_lines([
                    "event: stats\n",
                    "data: ", payload, "\n\n",
                ])
            except Exception:
                client.closed = True
                dead.append(client)
        if dead:
            with CLIENTS_LOCK:
                for c in dead:
                    CLIENTS.discard(c)
        time.sleep(interval)


class Handler(BaseHTTPRequestHandler):
    server_version = "UltraSafe/0.2"

    def log_message(self, fmt, *args):
        # Quiet logs after startup; no per-request logs.
        return

    def do_OPTIONS(self):
        self.send_response(HTTPStatus.NO_CONTENT)
        cors(self)
        self.end_headers()

    def do_GET(self):
        parsed = urlparse(self.path)
        if parsed.path == "/" or parsed.path == "/health":
            self.send_response(HTTPStatus.OK)
            cors(self)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(json.dumps({
                "status": "ok",
                "service": "UltraSafe server",
                "time": int(time.time()),
            }, separators=(",", ":")).encode("utf-8"))
            return

        if parsed.path == "/stats":
            self.send_response(HTTPStatus.OK)
            cors(self)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(json.dumps(STATE.to_stats(), separators=(",", ":")).encode("utf-8"))
            return

        if parsed.path == "/sse":
            self.handle_sse()
            return

        if parsed.path == "/reset":
            qs = parse_qs(parsed.query)
            full = qs.get("full", ["0"])[:1][0] in ("1", "true", "True", "yes", "on")
            if full:
                STATE.reset()
                with STATE._lock:
                    STATE.leaderboard.clear()
                    STATE._events.clear()
            STATE._start_round()
            self.send_response(HTTPStatus.OK)
            cors(self)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(b"{\"ok\":true}")
            return

        self.send_response(HTTPStatus.NOT_FOUND)
        cors(self)
        self.end_headers()

    def do_POST(self):
        global event_seq, winner, cracked
        parsed = urlparse(self.path)
        if parsed.path in ("/event", "/attack"):
            body = read_json_or_400(self)
            if body is None:
                return
            # Accept msg (digits or "PIN NNNN"); ignore client 'ok'
            raw = body.get("msg") or body.get("message") or body.get("code") or body.get("pin")
            if not isinstance(raw, str):
                self.send_response(HTTPStatus.BAD_REQUEST)
                cors(self)
                self.send_header("Content-Type", "application/json")
                self.end_headers()
                self.wfile.write(b"{\"error\":\"missing or invalid msg\"}")
                return
            ip = body.get("ip") or self.client_address[0]
            ua = self.headers.get("User-Agent")
            proto = getattr(self, "protocol_version", "HTTP/1.1")
            local_port = getattr(self.server, "server_port", PORT)
            _res = process_attempt(str(ip), str(raw), "HTTP1", ua, proto, int(local_port))
            # 204
            self.send_response(HTTPStatus.NO_CONTENT)
            cors(self)
            self.end_headers()
            return

        if parsed.path == "/graphql":
            # Minimal GraphQL mutation parser for: mutation { crack(pin:"1234") { ... } }
            body = read_json_or_400(self)
            if body is None:
                return
            q = body.get("query")
            if not isinstance(q, str):
                self.send_response(HTTPStatus.BAD_REQUEST)
                cors(self)
                self.send_header("Content-Type", "application/json")
                self.end_headers()
                self.wfile.write(b"{\"errors\":[{\"message\":\"bad_request\"}]}" )
                return
            m = re.search(r"crack\s*\(\s*pin\s*:\s*\"([0-9]{1,8})\"\s*\)", q)
            if not m:
                self.send_response(HTTPStatus.BAD_REQUEST)
                cors(self)
                self.send_header("Content-Type", "application/json")
                self.end_headers()
                self.wfile.write(b"{\"errors\":[{\"message\":\"bad_request\"}]}" )
                return
            pin_digits = m.group(1)
            ip = self.client_address[0]
            ua = self.headers.get("User-Agent")
            local_port = getattr(self.server, "server_port", PORT)
            res = process_attempt(str(ip), str(pin_digits), "GraphQL", ua, "GraphQL", int(local_port))
            payload = {
                "data": {
                    "crack": {
                        "ok": bool(res.get("ok")),
                        "round": int(STATE.round),
                        "cracked": bool(cracked),
                        "locked": bool(res.get("locked", False)),
                    }
                }
            }
            body_bytes = json.dumps(payload, separators=(",", ":")).encode("utf-8")
            self.send_response(HTTPStatus.OK)
            cors(self)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body_bytes)))
            self.end_headers()
            self.wfile.write(body_bytes)
            return

        if parsed.path == "/simulate":
            # Generate synthetic events for testing (used by README)
            body = read_json_or_400(self)
            if body is None:
                return
            try:
                count = int(body.get("count", 25))
            except Exception:
                count = 25
            count = max(1, min(count, 500))
            now = int(time.time())
            for i in range(count):
                e = {
                    "ts": now,
                    "ip": f"192.168.122.{(i % 200) + 2}",
                    "ok": (i % 5 == 0),
                    "msg": f"simulated {i}",
                }
                STATE.record(e)
                publish_event(e)
            self.send_response(HTTPStatus.OK)
            cors(self)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(b"{\"ok\":true}")
            return

        self.send_response(HTTPStatus.NOT_FOUND)
        cors(self)
        self.end_headers()

    def handle_sse(self):
        self.send_response(HTTPStatus.OK)
        cors(self)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Cache-Control", "no-cache")
        self.send_header("Connection", "keep-alive")
        self.end_headers()

        client = Client(self.wfile)
        with CLIENTS_LOCK:
            CLIENTS.add(client)

        # Send hello and initial stats for existing UI compatibility
        try:
            hello = json.dumps({"type": "hello", "ts": int(time.time()), "data": {"message": "welcome"}}, separators=(",", ":"))
            client.send_lines(["event: hello\n", "data: ", hello, "\n\n"])
            init = json.dumps({"type": "stats", "ts": int(time.time()), "data": STATE.to_stats()}, separators=(",", ":"))
            client.send_lines(["event: stats\n", "data: ", init, "\n\n"])
        except Exception:
            with CLIENTS_LOCK:
                CLIENTS.discard(client)
            return

        # Keep-alive loop; broadcasting is done by background thread
        try:
            last = time.time()
            while True:
                now = time.time()
                if now - last >= 15:
                    try:
                        client.send_lines([": keepalive\n\n"])
                    except Exception:
                        break
                    last = now
                time.sleep(1)
        finally:
            client.closed = True
            with CLIENTS_LOCK:
                CLIENTS.discard(client)


def main():
    # Start broadcaster threads
    t = threading.Thread(target=broadcaster_loop, name="broadcaster", daemon=True)
    t.start()
    ts = threading.Thread(target=stats_broadcaster_loop, name="stats", daemon=True)
    ts.start()

    # Optional WebSocket server
    if WEBSOCKETS_AVAILABLE:
        start_ws_thread()
    else:
        print("UltraSafe WS disabled (websockets not installed)")

    # Arm initial round
    STATE._start_round()

    httpd = ThreadingHTTPServer((HOST, PORT), Handler)
    print(f"UltraSafe listening on {HOST}:{PORT} (try http://{HOST}:{PORT}/health)")
    try:
        httpd.serve_forever(poll_interval=0.5)
    except KeyboardInterrupt:
        print("\nShutting down...")
    finally:
        httpd.server_close()


if __name__ == "__main__":
    main()
