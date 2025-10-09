# Future Milestone Roadmap

The first ten milestones established a production-ready baseline. The next wave focuses on governance, automation depth, release discipline, and player-facing delight. Each milestone below follows the same cadence: branch off `main`, update docs/work-notes, run `./scripts/check.sh`, and commit changes before moving on.

## Milestone 21 – Branch Governance & Compliance
- **Goal**: lock down `main` with enforceable rules and document the on-call path for urgent fixes.
- **Key Tasks**:
  - Enable GitHub branch protection requiring status checks (`CI`, `Coverage`, `Security`) and linear history.
  - Document the emergency patch process (who can force-push, what approvals are needed) in `docs/runbooks/`.
  - Add PR label automation (`automerge`, `needs-review`) and update CONTRIBUTING with review SLAs.
- **Deliverables**: Branch protection checklist, runbook update, CONTRIBUTING addendum.

## Milestone 22 – Coverage & Quality Signals
- **Goal**: make test coverage and quality gates visible to maintainers and reviewers.
- **Key Tasks**:
  - Publish tarpaulin output to Codecov (or Pages) and surface a coverage badge in `README.md`.
  - Extend the `CI` workflow to upload test artifacts (logs, junit) for failed runs.
  - Add a nightly job that runs `cargo clippy` + `cargo fmt` + `cargo udeps` to catch drift.
- **Deliverables**: Coverage hosting configuration, README badge, updated workflow files.

## Milestone 23 – Integration & Smoke Testing
- **Goal**: exercise the full server in CI to catch regressions that unit tests miss.
- **Key Tasks**:
  - Add a job that builds the binary, launches it under `cargo run -- --test-mode`, and executes `scripts/test-server.sh` and `scripts/synthetic-client.py`.
  - Seed temporary SQLite persistence to ensure feature-gated paths are covered during smoke tests.
  - Capture sample logs/metrics and attach them as artifacts for debugging.
- **Deliverables**: Integration workflow, smoke test script updates, docs outlining required ports/env.

## Milestone 24 – Release Automation & Container Hardening
- **Goal**: produce signed, scanned release artifacts without manual steps.
- **Key Tasks**:
  - Extend the release workflow to build and push a Docker image (with tags `latest`, `$GITHUB_SHA`, and the tag version).
  - Integrate vulnerability scanning (Trivy or Grype) and fail releases on high-severity issues.
  - Automate SBOM publication (upload as GitHub release asset) and update release notes template.
- **Deliverables**: Updated release workflow, scan reports, documentation updates in `docs/release/`.

## Milestone 25 – Changelog & Executive Reporting
- **Goal**: maintain a high-level change history and executive summary for stakeholders.
- **Key Tasks**:
  - Introduce `CHANGELOG.md` using keep-a-changelog format and backfill notable releases.
  - Add `docs/executive-summary.md` capturing business value, current KPIs, and upcoming milestones.
  - Automate changelog release notes generation (e.g., using `Release Drafter` or changelog parser) in GitHub Actions.
- **Deliverables**: Changelog, executive summary doc, release automation configuration.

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
