# Work Notes – feature/milestone-3

## Context
- Milestone 3: Security Surface – add TLS, admin token hooks, and tighten CORS in the Rust server
- Source directives captured in docs/milestone-log.md and milestone roadmap

## Todo (next actions)
- [x] Design TLS configuration flow (env vars, cert/key paths, dev self-signed fallback)
- [x] Add admin token middleware protecting /stats, /metrics, /reset
- [x] Expand configuration docs with TLS/auth usage examples and curl snippets
- [ ] Verify behaviour with and without tokens, including TLS startup smoke tests

## Findings / Decisions
- TLS enablement accepts self-signed mode via `ULTRASAFE_TLS_SELF_SIGNED`; filesystem certs require both `ULTRASAFE_TLS_CERT_PATH` and `ULTRASAFE_TLS_KEY_PATH`.
- Admin routes (`/stats`, `/metrics`, `/reset`) now expect `Authorization: Bearer <token>` when `ULTRASAFE_ADMIN_TOKEN` is configured; middleware skips validation when the token is unset.

## Test History
- `./scripts/check.sh` – pass (integration, lint, unit tests)

## Hand-off Notes
- Start with TLS wiring; confirm how existing env structure should carry certificate paths before touching auth middleware.
