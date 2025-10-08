# UltraSafe — Local Hacking Mini‑Game

This repository contains the UltraSafe server, supporting scripts, and documentation. The current implementation is Rust.

### What's Here

- **Rust Server**: Modern, high‑performance implementation in `rust/` (current focus).
- **Docs**: References, configuration, and runbooks under `docs/`.
- **Scripts**: Developer utilities and a synthetic client under `scripts/`.
- **Packaging**: `Dockerfile`, distribution scripts, and sample envs under `config/`.

For instructions on running the Rust server and its features, see `rust/README.md`.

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
