# UltraSafe Architecture Overview

This document summarizes how the UltraSafe server is structured so reviewers can quickly understand the moving parts. For gameplay rules and payload shapes, see `docs/gameplay/handbook.md`.

## Components

- **HTTP/SSE/WebSocket server** (`rust/src/http.rs`, `rust/src/ws.rs`): powered by Axum + Hyper. Exposes JSON APIs (`/event`, `/stats`, `/reset`, `/metrics`, `/openapi.json`) and a WebSocket endpoint for real-time play.
- **State engine** (`rust/src/state.rs`): holds the round configuration, generates secret PINs, enforces rate limits, traps, and calculates feedback (higher/lower, bulls/cows).
- **Guesser tooling** (`rust/src/bin/guesser.rs`): optional CLI that exercises the API using scripted strategies.
- **Optional persistence layer** (`rust/src/storage.rs`): SQLite-backed store gated by the `persistence_sqlite` feature for recording attempts and leaderboards.
- **H3/QUIC support** (`rust/src/h3.rs`): behind the `h3` feature flag to serve HTTP/3 traffic with self-signed certificates in dev.
- **GraphQL compatibility** (`--features graphql`): keeps parity with the legacy schema when enabled without impacting default builds.

## Request flow

1. Client submits a guess (`POST /event` or `/attack`).
2. HTTP layer authenticates admin tokens (when configured), normalizes the IP, and forwards the request to the state engine.
3. `state::App` validates rate limits, trap combinations, and the secret PIN before returning feedback.
4. SSE broker (`/sse`) publishes event snapshots (round, guess, trap, win, lockdown) to connected listeners every two seconds.
5. Metrics exporter surfaces Prometheus counters (`/metrics`) for requests, lockouts, traps, and round completions.

## Configuration

Environment variables are described in `rust/README.md` and `docs/configuration.md`. Key toggles:

- `ULTRASAFE_FEEDBACK_HIGHER_LOWER` / `ULTRASAFE_FEEDBACK_BULLS_COWS` – enable richer hints.
- `ULTRASAFE_TRAPS` – comma-separated list of instant-lock combinations.
- `ULTRASAFE_ENABLE_H3` and `ULTRASAFE_ENABLE_METRICS` – control optional HTTP/3 or Prometheus output.
- `ULTRASAFE_DB_ENABLE` + `--features persistence_sqlite` – activates SQLite persistence for audit trails.

## Observability & tooling

- `scripts/check.sh` – runs `cargo fmt`, `cargo clippy`, `cargo test`, and optional supply-chain checks.
- `scripts/synthetic-client.py` – generates sustained SSE traffic and guess load; ideal for demos or dashboards.
- `scripts/dist.sh` – produces offline tarballs containing the binary, docs, and sample configs; used by release automation.
- GitHub Actions workflows:
  - `CI` – lint/tests on each push/PR.
  - `Coverage` – tarpaulin-based coverage reports.
  - `Security` – `cargo audit` + `cargo deny` checks.
  - `Release` – builds and publishes tagged releases through `scripts/dist.sh`.

## Future enhancements

- Add integration tests that spin up the server with persistence enabled to cover the SQLite path.
- Extend coverage reports to publish HTML summaries (e.g., using Pages or Codecov) and surface a README badge.
- Automate container image builds with vulnerability scans (Trivy/Grype) in CI.
