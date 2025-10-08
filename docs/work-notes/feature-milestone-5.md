# Work Notes – feature/milestone-5

## Context
- Milestone 5: Observability – structured logs, metrics guidance, synthetic load helpers
- Goal: improve monitoring hooks and documentation for operators

## Todo (next actions)
- [x] Add `ULTRASAFE_LOG_FORMAT` env toggle for text vs JSON logs
- [x] Document `/metrics` output and add sample Prometheus scrape config
- [x] Provide synthetic SSE/log exercise script under `scripts/`

## Findings / Decisions
- Logging defaults to text; JSON strips span metadata to keep log payloads lightweight.
- Synthetic client relies only on Python stdlib for portability; suitable for quick load/observability checks.

## Test History
- `./scripts/check.sh` – pass

## Hand-off Notes
- Ensure new script is referenced in docs and consider execution dependencies.
