# Work Notes – feature/milestone-15

## Context
- Milestone 15: Offline & Edge Deployments – produce self-contained distribution artifacts and document offline dependency workflows.

## Todo (next actions)
- [ ] Add distribution script (tarball) with binaries + config samples.
- [ ] Document offline dependency mirroring and systemd examples.
- [ ] Update deployment docs/runbooks with offline steps.

## Findings / Decisions
- `scripts/dist.sh` produces a tarball with binaries/config/docs for offline deployment.
- Offline guidance consolidated in `docs/tooling/offline.md`; deployment README documents extraction workflow.

## Test History
- `./scripts/check.sh` – pass

## Hand-off Notes
- Ensure scripts remain no-op for users who prefer Docker; keep docs clear about offline prerequisites.
