#!/usr/bin/env python3
import json
import threading
import time
from http import HTTPStatus
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlparse
from collections import deque, Counter
import queue


HOST = "192.168.122.1"
PORT = 8088


class GameState:
    """In-memory game state with rolling counters and capped log."""

    def __init__(self, max_events=1000):
        self._events = deque(maxlen=max_events)
        self._lock = threading.Lock()
        self.attempts_total = 0
        self.success_total = 0
        self.by_ip = Counter()
        self.ip_set = set()

    def record(self, evt: dict):
        with self._lock:
            self.attempts_total += 1
            if evt.get("ok"):
                self.success_total += 1
            ip = evt.get("ip", "unknown")
            self.by_ip[ip] += 1
            self.ip_set.add(ip)
            self._events.appendleft(evt)

    def last_events(self, limit=50):
        with self._lock:
            return list(list(self._events)[:limit])

    def top_ips(self, n=10):
        with self._lock:
            return self.by_ip.most_common(n)

    def per_minute(self):
        cutoff = int(time.time()) - 60
        with self._lock:
            return sum(1 for e in self._events if e.get("ts", 0) >= cutoff)

    def to_stats(self):
        # Required fields
        data = {
            "attempts_total": self.attempts_total,
            "success_total": self.success_total,
            "unique_ips": len(self.ip_set),
            "top_ips": self.top_ips(10),
        }
        # Extras to keep existing UI happy (non-breaking)
        data.update({
            "total": self.attempts_total,
            "per_minute": self.per_minute(),
            "recent": self.last_events(50),
        })
        return data

    def reset(self):
        with self._lock:
            self._events.clear()
            self.attempts_total = 0
            self.success_total = 0
            self.by_ip.clear()
            self.ip_set.clear()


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
            STATE.reset()
            # Do not close SSE clients; just return ok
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
        parsed = urlparse(self.path)
        if parsed.path in ("/event", "/attack"):
            body = read_json_or_400(self)
            if body is None:
                return
            # Validate fields strictly
            if "ok" not in body or not isinstance(body["ok"], bool):
                self.send_response(HTTPStatus.BAD_REQUEST)
                cors(self)
                self.send_header("Content-Type", "application/json")
                self.end_headers()
                self.wfile.write(b"{\"error\":\"missing or invalid ok\"}")
                return
            if "msg" not in body or not isinstance(body["msg"], str):
                self.send_response(HTTPStatus.BAD_REQUEST)
                cors(self)
                self.send_header("Content-Type", "application/json")
                self.end_headers()
                self.wfile.write(b"{\"error\":\"missing or invalid msg\"}")
                return

            ip = body.get("ip") or self.client_address[0]
            evt = {
                "ts": int(time.time()),
                "ip": str(ip),
                "ok": bool(body["ok"]),
                "msg": body["msg"][:200],
            }

            STATE.record(evt)
            publish_event(evt)

            # 204 No Content on success
            self.send_response(HTTPStatus.NO_CONTENT)
            cors(self)
            self.end_headers()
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
    # Start broadcaster thread
    t = threading.Thread(target=broadcaster_loop, name="broadcaster", daemon=True)
    t.start()

    httpd = ThreadingHTTPServer((HOST, PORT), Handler)
    print(f"UltraSafe server listening on http://{HOST}:{PORT}")
    print("Endpoints: /sse /event /attack /stats /reset /health /simulate")
    try:
        httpd.serve_forever(poll_interval=0.5)
    except KeyboardInterrupt:
        print("\nShutting down...")
    finally:
        httpd.server_close()


if __name__ == "__main__":
    main()
