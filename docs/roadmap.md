# Future Milestone Roadmap

The first ten milestones established a production-ready baseline. The next wave focuses on automation, player engagement, security, analytics, and offline readiness. Each milestone below follows the same cadence: branch off `main`, update docs/work-notes, run `./scripts/check.sh`, and commit changes before moving on.

## Milestone 11 – Observability Automation
- **Goal**: wire hammer/synthetic tooling into CI and provide dashboards as code.
- **Key Tasks**:
  - Add an optional CI job that spins up the server in Docker and executes `loadtest/hammer.py` for smoke validation.
  - Publish Grafana dashboards (JSON) for logs, rate limits, and latency.
  - Document how to enable/disable the load job per environment.
- **Deliverables**: CI configuration, dashboard export files, updated runbook section.

## Milestone 12 – Player Engagement Enhancements
- **Goal**: improve the gameplay loop and surface progress metrics.
- **Key Tasks**:
  - Introduce achievement hooks (e.g., fastest crack, streaks) stored in memory and optionally persisted.
  - Extend `/leaderboard` to include achievement metadata when the feature flag is enabled.
  - Update the handbook with scoring explanations and sample UI snippets.
- **Deliverables**: Feature-gated API fields, updated docs, example data payloads.

## Milestone 13 – Security Hardening II
- **Goal**: layer additional protections around the attack surface.
- **Key Tasks**:
  - Implement IP allow/block lists with runtime reload support.
  - Add HMAC validation option for guess payloads to deter tampering.
  - Document operational guidance for rotating HMAC secrets and managing IP lists.
- **Deliverables**: Configuration toggles, middleware tests, security appendix in docs.

## Milestone 14 – Analytics & Reporting
- **Goal**: produce operator-facing analytics beyond raw stats.
- **Key Tasks**:
  - Export daily summary reports (trap hits, lockouts, win counts) via CLI or scheduled job.
  - Provide a lightweight HTML or JSON report endpoint for integrations.
  - Capture report usage instructions in runbooks and link to dashboards.
- **Deliverables**: Reporting module, sample outputs, automation instructions.

## Milestone 15 – Offline & Edge Deployments
- **Goal**: support air-gapped or resource-constrained environments.
- **Key Tasks**:
  - Add a `make dist` (or script) that produces a self-contained binary tarball with config samples.
  - Document running without Docker, including systemd/socket activation examples.
  - Provide guidance for syncing dependencies and crates in offline mirrors.
- **Deliverables**: Distribution script, offline deployment guide, updated configuration references.

> Revisit and refine this roadmap as player feedback and operational insights arrive. Each milestone should continue to log progress in `docs/milestone-log.md` and update branch work-notes for reproducible hand-offs.
