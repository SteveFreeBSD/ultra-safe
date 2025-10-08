# Work Notes – feature-milestone-8

## Context
- Milestone 8: Security/Load Tests – validate lockouts/traps under stress and document recommended thresholds

## Todo (next actions)
- [x] Add load-test script (e.g., `loadtest/hammer.py`) to drive high-rate guesses
- [x] Document load-test procedure and captured metrics/results
- [ ] Optional: integrate script with `cargo bench` or standalone harness instructions

## Findings / Decisions
- Hammer script depends on `aiohttp`; documented virtualenv setup for repeatable execution.
- Default lock threshold (~16 req/s sustained) highlighted for quick regression detection.

## Test History
- `./scripts/check.sh` – pass

## Hand-off Notes
- Capture observed thresholds and mention any adjustments needed for production configs.
