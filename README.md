# UltraSafe — Local Hacking Mini‑Game

[![CI](https://github.com/SteveFreeBSD/ultra-safe/actions/workflows/ci.yml/badge.svg)](https://github.com/SteveFreeBSD/ultra-safe/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

## Table of contents

- [Why it’s fun](#why-its-fun)
- [Feature highlights](#feature-highlights)
- [Quick start](#quick-start)
- [Try the challenge](#try-the-challenge)
- [Tooling & docs](#tooling--docs)
- [Documentation & Workflow](#documentation--workflow)



UltraSafe is a fast-paced safe‑cracking puzzle you can run locally. Each round hides a secret PIN; you race scripts (or friends) to guess it while the server streams live feedback, rate limits noisy attackers, and records bragging rights. Everything in this repo focuses on the Rust server plus the docs, tools, and packaging you need to host the challenge offline.

## Why it’s fun

- **Puzzle loop**: tune higher/lower or bulls/cows hints, then compete to crack the round before the cooldown hits.
- **Live feed**: Server-Sent Events announce guesses, lockdowns, and wins so spectators can follow along in real time.
- **Operational toys**: flip feature flags, enforce traps, or enable metrics/leaderboards to keep players honest.
- **Self-contained**: build once, run anywhere—binary, Docker image, or offline tarball.

## Feature highlights

- Rust server with HTTP + SSE + WebSocket APIs documented in `docs/api/`.
- Optional extras behind cargo features: GraphQL (`--features graphql`), HTTP/3 over QUIC (`--features h3`), SQLite persistence (`--features persistence_sqlite`).
- Built-in rate limiting, trap combinations, and per-IP throttles.
- Metrics endpoint (`/metrics`), OpenAPI spec (`/openapi.json`), and admin tooling (`/stats`, `/reset`).
- Synthetic clients and load-test scripts for demos or CI smoke tests.

## Quick start

1. Install the Rust toolchain (stable) and `cargo`.
2. Clone this repo and change into it.
3. Build and run the server:

   ```bash
   cd rust
   cargo run
   ```

   Defaults: `127.0.0.1:8088`, WebSocket at `/ws`, SSE at `/sse`.

## Try the challenge

- **Send a guess**

  ```bash
  curl -s -X POST http://127.0.0.1:8088/event \
    -H 'Content-Type: application/json' \
    -d '{"msg":"123456"}' | jq
  ```

- **Watch the action**

  ```bash
  ./scripts/synthetic-client.py --origin http://127.0.0.1:8088 --rate 5
  ```

  Streams SSE updates while it hammers random guesses—perfect for demos or validating rate limits.

## Tooling & docs

- `rust/README.md`: runtime flags, environment variables, HTTP/3/GraphQL notes.
- `docs/`: gameplay handbook, configuration matrix, runbooks, roadmap, and milestone log.
- `docs/ARCHITECTURE.md`: high-level overview of the Rust services, state engine, and optional features.
- `scripts/`: `check.sh` (fmt + clippy + tests), `synthetic-client.py`, profiling helpers, Docker/dist builders.
- `config/`: sample `.env` files for dev/prod profiles.
- `Dockerfile` + `scripts/docker-build.sh`: build a slim container image.
- `scripts/dist.sh`: create an offline tarball with binaries, configs, and docs.

If you’re digging into server internals, start with `rust/README.md` and the gameplay handbook at `docs/gameplay/handbook.md`.

## Documentation & Workflow

- Workflow guidelines, milestone status, and branch note templates now live under [`docs/`](docs/).
- Before starting work, read [`docs/README.md`](docs/README.md) for the daily checklist and documentation cadence.
- For configuration details, see `docs/configuration.md`.
- For gameplay rules, payload schemas, and client references, see `docs/gameplay/handbook.md`.
- For production operations, follow the runbook at `docs/runbooks/production-launch.md`.
- Upcoming work is planned in `docs/roadmap.md`; update the milestone log as each stage begins.
- Keep [`docs/milestone-log.md`](docs/milestone-log.md) current so interrupted work can resume cleanly.
- Pull requests must use the template at [`.github/pull_request_template.md`](.github/pull_request_template.md).
- Run `scripts/check.sh` to execute the standard `fmt` + `clippy` + `test` cycle before opening a PR.
