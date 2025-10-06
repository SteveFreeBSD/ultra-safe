# Work Notes – feature/milestone-12

## Context
- Milestone 12: Performance Profiling & Tuning – benchmark hot paths, add profiling tooling, and capture optimization guidance.

## Todo (next actions)
- [x] Add Criterion benchmark suite covering common helpers (normalize_msg, bulls/cows, etc.).
- [x] Provide profiling script/instructions (bench + optional flamegraph).
- [x] Apply at least one measurable optimization based on bench results.
- [x] Document findings and update milestone log.

## Findings / Decisions
- `normalize_msg` now reuses a single allocation with manual padding, cutting benchmark time ~25%.
- `choose_secret` uses a single RNG instance, reducing allocation and RNG overhead per digit.
- Criterion benches live in `rust/benches/core_benches.rs`; `scripts/profile.sh` wraps bench + optional flamegraph workflow.

## Test History
- `./scripts/check.sh` – pass (includes benches)

## Hand-off Notes
- Keep benchmarking behind dev tooling; no impact on production binaries. Ensure feature-flags remain default-off.
