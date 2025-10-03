UltraSafe — Local Hacking Mini‑Game
===================================

Overview
--------
- Server: Python stdlib SSE server in `server/`, default bind `0.0.0.0:8088` (configurable via `ULTRASAFE_HOST`/`ULTRASAFE_PORT`).
- Client: React app in `web/` (Vite). Subscribes to SSE, shows safe UI, keypad, live counters, top IPs, vectors, methods, and scrolling event log.
- No DB. Optional WebSocket requires the `websockets` package; everything else is stdlib.

Run The Server
--------------
- Requires Python 3.9+.
- Bind config: `ULTRASAFE_HOST` (default `0.0.0.0`), `ULTRASAFE_PORT` (default `8088`).

Commands:

```bash
cd server
python3 server.py
# or
ULTRASAFE_HOST=127.0.0.1 ULTRASAFE_PORT=8088 python3 server.py
```

Endpoints (memory only):
- `GET /sse` — Server‑Sent Events stream.
- `POST /event` (alias: `POST /attack`) — Ingest attempt JSON: `{ ip?: string, msg: string }`.
- `POST /graphql` — Minimal GraphQL mutation: `mutation { crack(pin:"1234") { ok round cracked locked } }`.
- `GET /stats` — Summary with totals, uniques, `top_ips`, `top_vectors`, `top_methods`, `recent`.
- `GET /reset` — Clear in‑memory state (add `?full=1` for full wipe).
- `GET /health` — Basic health probe.
- `POST /simulate` — Optional. Generate synthetic events: `{count: 50}`.

Quick test from Kali or host:

```bash
curl -N http://127.0.0.1:8088/sse

curl -i -X POST http://127.0.0.1:8088/attack \
  -H 'Content-Type: application/json' \
  -d '{"msg":"0000"}'
# Response: 204 No Content on success

curl -X POST http://127.0.0.1:8088/simulate -H 'Content-Type: application/json' -d '{"count": 25}'
```

Modern channels
---------------
- WebSocket (optional):
  - Install: `pip install websockets`
  - Env (optional): `ULTRASAFE_WS_HOST` (default `ULTRASAFE_HOST`), `ULTRASAFE_WS_PORT` (default `8090`)
  - Try:
    ```bash
    websocat ws://127.0.0.1:8090/ws
    {"msg":"1337"}
    ```
- GraphQL:
  ```bash
  curl -s -X POST http://127.0.0.1:8088/graphql \
    -H 'Content-Type: application/json' \
    -d '{"query":"mutation { crack(pin:\"1337\") { ok round cracked locked } }"}'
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

Documentation & Workflow
-------------------------
- Workflow guidelines, milestone status, and branch note templates now live under [`docs/`](docs/).
- Before starting work, read [`docs/README.md`](docs/README.md) for the daily checklist and documentation cadence.
- Keep [`docs/milestone-log.md`](docs/milestone-log.md) current so interrupted work can resume cleanly.
- Pull requests must use the template at [`.github/pull_request_template.md`](.github/pull_request_template.md).
- Run `scripts/check.sh` to execute the standard `fmt` + `clippy` + `test` cycle before opening a PR.
