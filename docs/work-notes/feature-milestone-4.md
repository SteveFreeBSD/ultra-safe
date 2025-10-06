# Work Notes – feature/milestone-4

## Context
- Milestone 4: Persistence & Round Management – optional SQLite durability and controlled round resets
- Build should use `--features persistence_sqlite` when persistence is required

## Todo (next actions)
- [x] Gate SQLite persistence behind `ULTRASAFE_DB_ENABLE`/`ULTRASAFE_DB_PATH`
- [x] Add admin round rotation endpoint and update configuration docs/migrations
- [x] Add feature-gated persistence test and run suites (`cargo test --features persistence_sqlite`)
- [x] Update milestone log and docs once tests pass

## Findings / Decisions
- Persistence is opt-in; missing DB path now fails fast when enabled
- Admin endpoints share middleware, so `/round/rotate` piggybacks on the existing bearer token flow

## Test History
- `./scripts/check.sh` – pass
- `cargo test --features persistence_sqlite` – pass

## Hand-off Notes
- After tests succeed, commit milestone work, then plan Milestone 5 scope.
