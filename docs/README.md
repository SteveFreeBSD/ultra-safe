## Workflow Documentation Playbook

This repository now has a lightweight documentation cadence so work can pause at any point without losing context. Every coding session should end with these three actions:

1. **Update the milestone log** (`docs/milestone-log.md`).
   - Set the current milestone status (`Not started`, `In progress`, `Blocked`, `On hold`, `Done`).
   - Note what changed, what was tested, and the very next actionable step.
2. **Capture scratch notes** as needed.
   - Add or update a branch-specific note under `docs/work-notes/` using the provided template.
   - Keep notes short and delete/archive them once the branch merges.
3. **Commit and push** both code and documentation updates.
   - Reference the active milestone or issue in the commit message.
   - Make sure the latest test commands are listed in the milestone log entry.

### Files & Folders

| Path                               | Purpose                                                                        |
| ---------------------------------- | ------------------------------------------------------------------------------ |
| `docs/milestone-log.md`            | Single source of truth for milestone status, testing evidence, and next steps. |
| `docs/work-notes/`                 | Optional branch-specific scratch pads (one file per feature branch).           |
| `docs/templates/`                  | Reusable Markdown templates (work note, session checklist, etc.).              |
| `docs/tooling/offline.md`          | Notes for running `cargo` tools in restricted or offline environments.         |
| `docs/tooling/sqlite-schema.sql`   | Baseline schema for the optional SQLite persistence backend.                   |
| `docs/tooling/prometheus-scrape.yml` | Example Prometheus scrape job targeting the UltraSafe metrics endpoint.       |
| `docs/deployment/README.md`        | Docker and systemd packaging instructions.                                    |
| `docs/tooling/offline.md`          | Guidance for vendoring dependencies and offline tarballs.                     |
| `docs/gameplay/handbook.md`        | Player handbook, payload schemas, and rate-limit guidance.                    |
| `docs/load-testing/README.md`      | Hammer script usage and load-test reporting checklist.                        |
| `docs/runbooks/production-launch.md` | Production launch and rollback checklist.                                   |
| `docs/roadmap.md`                  | Planned milestones for the next development iterations.                        |
| `docs/observability/dashboards/`   | Grafana dashboards for metrics and request logs.                              |
| `docs/performance/README.md`       | Benchmarking and profiling guidance.                                          |
| `docs/configuration.md`            | Environment variable reference and profile examples.                           |
| `.github/pull_request_template.md` | Required PR summary, testing evidence, and rollback notes.                     |

### Daily Checklist (quick reference)

```
- [ ] Update milestone log entry with status, summary, tests, next step
- [ ] Update or remove branch work-note under docs/work-notes/
- [ ] Run required tests and record commands
- [ ] Commit code + documentation, push branch, open/update PR
```

### Resuming Work

1. Read the latest entry in `docs/milestone-log.md` to see the current milestone status and the next actionable task.
2. Open the matching file in `docs/work-notes/` (if present) for fine-grained todos or context.
3. Follow the testing commands captured in the milestone log before resuming coding.

Keep these files authoritative—if information diverges, fix the docs before proceeding.
