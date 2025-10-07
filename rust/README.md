UltraSafe (Rust)
================

A Rust implementation of the UltraSafe server that mirrors the existing Python server’s routes, SSE, WebSocket, and in‑memory game logic so the React client works unchanged. Legacy GraphQL support is available behind an optional cargo feature.

Build
-----
```
cd rust
cargo build --release
```

Run (HTTP/1.1 + SSE + WS)
------------------------
```
# Defaults: host 127.0.0.1, port 8088, ws path /ws
ULTRASAFE_HOST=127.0.0.1 ULTRASAFE_PORT=8088 cargo run
```

- Health: `curl -s http://127.0.0.1:8088/health`
- SSE: `curl -N http://127.0.0.1:8088/sse` (hello + stats + periodic keepalives)
- Stats: `curl -s http://127.0.0.1:8088/stats | jq`
- HTTP attempt: `curl -i -X POST http://127.0.0.1:8088/attack -H 'Content-Type: application/json' -d '{"msg":"0000"}'`
- WS attempt: `wscat -c ws://127.0.0.1:8088/ws` then send `{"msg":"001337"}`
- OpenAPI: `curl -s http://127.0.0.1:8088/openapi.json | jq '.info'`

> Need GraphQL? Rebuild with `cargo run --features graphql -- ULTRASAFE_GRAPHQL_ENABLE=1 ...` and hit `/graphql` as before.

Optional HTTP/3 (QUIC)
----------------------
Enable QUIC/H3 to serve the same paths over TLS (self‑signed dev certs):

```
# feature gated; build with --features h3
cd rust
cargo run --features h3 -- \
  ULTRASAFE_ENABLE_H3=true ULTRASAFE_H3_HOST=127.0.0.1 ULTRASAFE_H3_PORT=8443
```

Then point the web dev server at `https://127.0.0.1:8443` (the browser may prompt to allow the self‑signed cert).

Notes:
- This demo H3 server includes minimal handlers. SSE over H3 is non‑trivial; HTTP/1.x remains the primary dev path.

Environment
-----------
- ULTRASAFE_HOST (default 127.0.0.1)
- ULTRASAFE_PORT (default 8088)
- ULTRASAFE_WS_PATH (default /ws)
- ULTRASAFE_ENABLE_H3 (default false)
- ULTRASAFE_H3_HOST (default 127.0.0.1)
- ULTRASAFE_H3_PORT (default 8443)
- ULTRASAFE_PIN (exact pin for the round; optional)
- ULTRASAFE_PIN_MIN (default 4)
- ULTRASAFE_PIN_MAX (default 6)
- ULTRASAFE_LOCK_WINDOW (seconds, default 5)
- ULTRASAFE_LOCK_THRESHOLD (attempts in window, default 80)
- ULTRASAFE_LOCK_DURATION (seconds, default 10)
- ULTRASAFE_TRAPS (default "0000,1234,1111")
- ULTRASAFE_ROUND_COOLDOWN (seconds, default 5)

Behavior
--------
- Routes: /health, /sse, /event, /attack, /stats, /reset, /openapi.json, /metrics, /ws (add `/graphql` when built with `--features graphql`)
- SSE frames match the Python shapes: `hello`, `stats`, `message` (type:attack), `lockdown`, `trap`, `win`, `round`.
- Ingest: normalizes digits to `PIN NNNN`, enforces traps and lock‑down, updates counters, log, top lists and leaderboard.
- Leaderboard: per‑IP wins, best attempts to crack, last win ts; /stats exposes top 10.
- Reset: `GET /reset` starts a fresh round; `GET /reset?full=1` fully wipes state and starts a new round.

Compatibility
-------------
The React client should work unchanged against this server. Keep the Python server as a reference; this Rust server keeps the same SSE cadence and JSON shapes.
