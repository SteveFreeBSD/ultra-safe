# UltraSafe Gameplay Handbook

## Overview

- Each round selects a secret PIN with a configurable length (`ULTRASAFE_PIN_MIN`–`ULTRASAFE_PIN_MAX`).
- Players submit guesses via `POST /event` (alias `/attack`); the server responds with JSON feedback.
- Server-Sent Events (`GET /sse`) broadcast round updates, attack summaries, lockouts, and win events.
- Admin endpoints (`/stats`, `/metrics`, `/reset`, `/round/rotate`) require the admin bearer token when configured.

## Guess Payload

```json
POST /event
{
  "msg": "123456",
  "ip": "optional override"  // defaults to connection IP
}
```

### Response Shape (HTTP 200)

```json
{
  "ok": false,
  "msg": "123456",
  "round": 42,
  "cracked": false,
  "locked": false,
  "too_low": null,
  "too_high": null,
  "bulls": null,
  "cows": null
}
```

- `ok`: guess accepted (true even if incorrect) — use `cracked` to detect a win.
- `locked`: true when the rate limiter triggered; wait `ULTRASAFE_LOCK_DURATION` seconds before retrying.
- `too_low` / `too_high`: enabled by `ULTRASAFE_FEEDBACK_HIGHER_LOWER`.
- `bulls` / `cows`: enabled by `ULTRASAFE_FEEDBACK_BULLS_COWS`.

## Rate Limiting & Traps

- Lock window: `ULTRASAFE_LOCK_WINDOW` seconds.
- Threshold: `ULTRASAFE_LOCK_THRESHOLD` attempts per window.
- Duration: `ULTRASAFE_LOCK_DURATION` seconds locked once exceeded.
- Trap guesses (`ULTRASAFE_TRAPS`) immediately trigger lockdown feedback; include them in clients' avoidance lists.

## SSE Events

`GET /sse` returns:

- `event: round` – `{ "round": <number>, "pin_len": <digits> }`
- `event: message` – attack payload (mirrors `/event` response)
- `event: lockdown` – `{ "until": <unix_ts> }`
- `event: win` – indicates the round is complete

Use the provided `scripts/synthetic-client.py` for combined SSE/guess testing, or see `scripts/examples/sse-watch.py` for a minimal watcher.

## Guesser CLI Cheat Sheet

- Binary: `cargo run --bin guesser -- --url http://127.0.0.1:8088/event`
- Exit codes:
  - `0`: PIN cracked (or CLI/test utility completed)
  - `1`: usage error or runtime failure
  - `2`: not used (non-zero exit triggered via `Err` path)
- `--cli-mode` launches an interactive loop for manual feedback entry.
- `--test-run` sends 20 guesses and exits without treating failure as an error (helpful for smoke tests).

## Reference Scripts

| Script | Purpose |
| ------ | ------- |
| `scripts/synthetic-client.py` | Streams SSE while sending random guesses at a configurable rate. |
| `scripts/examples/bruteforce.sh` | Naïve brute-force loop using `curl`; helpful for demonstrating rate limits. |
| `scripts/examples/sse-watch.py` | Lightweight SSE watcher that prints event summaries. |
| `loadtest/hammer.py` | High-rate stress harness for validating lockdown behaviour. |

### Extended Analytics (Feature Flag)

- Enable `ULTRASAFE_FEATURE_EXTENDED_STATS=1` to add `trap_hits` (`[trap, count]`) and `lock_events` summaries to `/stats`.
- Enable `ULTRASAFE_FEATURE_LEADERBOARD=1` to serve `GET /leaderboard` with the sorted win table.
- These toggles let you A/B new analytics without impacting the baseline experience.

## Stats Endpoint Snapshot

`GET /stats` returns round metadata, leaderboard, and rate data. Capture it to understand current server state before resuming gameplay.

```bash
curl -s http://127.0.0.1:8088/stats | jq '.round, .pin_len, .per_minute'
```

Refer back to this handbook when writing clients or explaining the challenge to new players.
