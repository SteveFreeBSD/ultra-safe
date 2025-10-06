# Work Notes – feature-milestone-7

## Context
- Milestone 7: Game-Play Rules & Client Reference – document gameplay mechanics and polish the guesser CLI + reference scripts

## Todo (next actions)
- [x] Document rules, payload shapes, rate limits, and traps in docs
- [x] Improve guesser CLI UX (help text, exit codes)
- [x] Add example scripts (brute force + SSE watcher)

## Findings / Decisions
- Guesser now returns a non-zero exit when it fails to crack a PIN outside of `--test-run` mode.
- Example scripts rely only on POSIX shell + `jq` (brute force) and Python stdlib (SSE watch) for portability.

## Test History
- `./scripts/check.sh` – pass

## Hand-off Notes
- Ensure new docs are linked from README and guesser help references the documentation.
