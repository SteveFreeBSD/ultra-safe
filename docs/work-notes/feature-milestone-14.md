# Work Notes – feature/milestone-14

## Context
- Milestone 14: Performance Targets – profile current behavior, optimize hot paths, and document tunable recommendations.

## Todo (next actions)
- [ ] Record baseline results from Criterion benches and a short hammer run.
- [ ] Optimize a hot path based on findings (initial focus: bulls/cows helper).
- [ ] Re-run benches/hammer to confirm improvement and capture deltas.
- [ ] Update documentation/milestone log with results and next steps.

## Findings / Decisions
- Baseline (before optimization): `normalize_msg` ~35.6 ns (6-digit), `calc_bulls_cows_bytes` ~31.9 ns.
- After optimizing bulls/cows and reuse normalization buffer: `normalize_msg` ~33.7 ns (−6%), `calc_bulls_cows_bytes` ~19.5 ns (−40%).
- Hammer run pending CI wiring; local script available via `scripts/ci-smoke.sh` if aiohttp is installed.

## Test History
- `./scripts/check.sh` – pass
- `cargo bench --bench core_benches` – pass (see above numbers)

## Hand-off Notes
- Keep changes localized and measurable; avoid altering feature flags or security controls.
