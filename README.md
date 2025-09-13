UltraSafe — Local Hacking Mini‑Game
===================================

Overview
--------
- Server: Python stdlib SSE server in `server/`, binds `192.168.122.1:8088` only.
- Client: React app in `web/` (Vite). Subscribes to SSE, shows safe UI, keypad, live counters, top IPs, scrolling event log.
- No external Python packages, no DB. In‑memory only. React has optional Tailwind‑style classes but works fine with bundled CSS.

Run The Server
--------------
- Requires Python 3.9+.
- Binds to `192.168.122.1:8088` as requested.

Commands:

```bash
cd server
python3 server.py
```

Endpoints (no new deps, memory only):
- `GET /sse` — Server‑Sent Events stream.
- `POST /event` (alias: `POST /attack`) — Ingest event JSON: `{ ip?: string, ok: boolean, msg: string }`.
- `GET /stats` — JSON summary with: `attempts_total`, `success_total`, `unique_ips`, `top_ips` (top 10). Also includes `recent` for the UI.
- `GET /reset` — Clear in‑memory state.
- `GET /health` — Basic health probe.
- `POST /simulate` — Optional. Generate synthetic events: `{count: 50}`.

Quick test from Kali or host:

```bash
curl -N http://192.168.122.1:8088/sse

curl -i -X POST http://192.168.122.1:8088/attack \
  -H 'Content-Type: application/json' \
  -d '{"ok":false,"msg":"PIN 0000"}'
# Response: 204 No Content on success

curl -X POST http://192.168.122.1:8088/simulate -H 'Content-Type: application/json' -d '{"count": 25}'
```

Run The Web App
---------------
- Requires Node 18+ and a local npm registry/mirror (no cloud calls at runtime).
- The app defaults to `VITE_SERVER_ORIGIN=http://192.168.122.1:8088`.

Commands:

```bash
cd web
npm install
npm run dev
# open the printed local URL (e.g. http://localhost:5173)
```

Environmental override (if needed):

```bash
VITE_SERVER_ORIGIN=http://192.168.122.1:8088 npm run dev
```

Gameplay & UI
-------------
- Safe UI with animated door/dial. LCD shows status, total attempts, and per‑minute rate.
- Keypad accepts unlimited attempts. Use `0420` or `1337` to unlock (client‑side puzzle).
- Top IPs update live.
- Event log auto‑scrolls.
- The app remains functional without Tailwind; it ships its own CSS (`web/src/styles.css`).

Notes
-----
- CORS is open on the server (`*`) to allow the web dev server to connect.
- SSE: `Content-Type: text/event-stream`, `Cache-Control: no-cache`, `Connection: keep-alive`, `Access-Control-Allow-Origin: *`.
- SSE sends a `hello` and initial `stats` snapshot on connect, then `message` events for each attempt. Keepalive comment every 15s `: keepalive`.
- Ingest normalizes and stores events as `{ ts, ip, ok, msg }` (ts = unix seconds). Success uses `ok: true`.
- Everything is memory-only. Event log capped at 1000 entries. `GET /reset` wipes state without dropping SSE clients.
