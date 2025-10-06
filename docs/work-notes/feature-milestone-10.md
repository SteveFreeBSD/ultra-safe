# Work Notes – feature-milestone-10

## Context
- Milestone 10: Post-Launch Iterations – expose enhanced analytics, feature toggles, and gameplay improvements

## Todo (next actions)
- [x] Gate extended stats and leaderboard API behind feature flags
- [x] Surface trap hit analytics and lock event counters in /stats
- [x] Update handbook/docs with scoring rules and new endpoints

## Findings / Decisions
- Feature toggles (`ULTRASAFE_FEATURE_EXTENDED_STATS`, `ULTRASAFE_FEATURE_LEADERBOARD`) give operators clean A/B switches.
- Trap analytics returned as `[trap, count]` tuples, keeping payloads compact for dashboards.

## Test History
- `./scripts/check.sh` – pass

## Hand-off Notes
- Ensure extended stats remain opt-in to support staged experiments.
