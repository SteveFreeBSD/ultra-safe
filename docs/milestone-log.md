# UltraSafe Milestone Log

Use this log to track milestone progress. Update the relevant section at the end of every work session.

## Legend

- **Status**: `Not started` | `In progress` | `Blocked` | `On hold` | `Done`
- **Tests**: exact commands executed (`cargo test`, custom scripts, etc.)
- **Next Step**: the very next action required to move the milestone forward

## Milestone Template

```
### Milestone N – <short title> _(Status)_
- **Summary**: one-sentence goal for the milestone
- **Work since last update**: bullet list of what changed this session
- **Tests**: commands + brief result (pass/fail)
- **Next step**: actionable item to resume with
- **Open issues / decisions**: blockers, questions, or follow-ups (optional)
```

## Active Milestones

### Milestone 1 – Reliable Baseline _(Done)_
- **Summary**: ensure repo is clean, documented, and CI-ready before enhancements
- **Work since last update**:
  - Ran `cargo fmt --all`
  - Updated optional HTTP/3 dependency stack (`quinn` 0.11, `h3-quinn` 0.0.10, `rustls` 0.23) and adjusted `h3` integration
  - Resolved Clippy build issues and executed `cargo clippy --all-targets --all-features` (passes with warnings to track separately)
  - Ran full unit test suite (`cargo test`)
  - Added documentation for offline toolchains (`docs/tooling/offline.md`)
- **Tests**:
  - `cargo fmt --all`
  - `cargo clippy --all-targets --all-features` → ✅ (warnings noted; follow-up tracked)
  - `cargo test` → ✅
- **Next step**: Tackle outstanding Clippy warnings as part of future hygiene task; proceed to Milestone 2 (config hardening)
- **Open issues / decisions**: Consider automating vendoring for offline environments to avoid future Clippy fetch delays

### Milestone 2 – Config Hardening _(Done)_
- **Summary**: externalize runtime configuration with documented environment profiles
- **Work since last update**:
  - Wired in `dotenvy` loader with `ULTRASAFE_ENV_FILE` / `ULTRASAFE_ENV` precedence and runtime logging
  - Normalised checked-in profiles to `config/dev.env`, `config/test.env`, and `config/prod.env`
  - Expanded `docs/configuration.md` to cover loader behaviour, bundled profiles, and every env toggle
  - Added production secret-handling guidance and strict validation for `ULTRASAFE_ALLOWED_ORIGINS`
  - Re-ran the full formatter/linter/test sweep via `scripts/check.sh`
- **Tests**:
  - `./scripts/check.sh` → ✅
- **Next step**: Define scope for Milestone 3 (e.g., security posture or gameplay iteration) and draft its entry
- **Open issues / decisions**: Consider whether to vendor env files or supply checks to ensure required variables are set in non-test modes

### Milestone 3 – Security Surface _(Done)_
- **Summary**: lock down transport and admin routes with TLS, CORS controls, and token auth
- **Work since last update**:
  - Added optional HTTPS listener with Rustls, supporting filesystem PEMs or in-memory self-signed certificates
  - Introduced admin bearer-token middleware protecting `/stats`, `/metrics`, and `/reset`, and widened CORS allow headers to include `Authorization`
  - Documented TLS/env usage and curl examples for tokenised access in `docs/configuration.md`
  - Extended unit coverage for origin validation and reran the full check script
- **Tests**:
  - `./scripts/check.sh` → ✅
- **Next step**: Schedule manual TLS/token smoke test in staging, then scope Milestone 4 (persistence & round management)
- **Open issues / decisions**: Decide how production deployments will provision certificates (files vs. automated issuance) before launch

### Milestone 4 – Persistence & Round Management _(Done)_
- **Summary**: add optional SQLite persistence and admin-controlled round rotation
- **Work since last update**:
  - Gated SQLite logging behind `ULTRASAFE_DB_ENABLE` and enforced path validation
  - Added `/round/rotate` admin endpoint plus configuration docs and schema snippet for migrations
  - Extended state tests with feature-gated persistence coverage using a temp database
  - Ran `./scripts/check.sh` and a dedicated `cargo test --features persistence_sqlite`
- **Tests**:
  - `./scripts/check.sh` → ✅
  - `cargo test --features persistence_sqlite` → ✅
- **Next step**: Plan Milestone 5 scope (observability) and create its working branch
- **Open issues / decisions**: Consider adding a scheduled rotation timer if operators need automatic cycling in production

### Milestone 5 – Observability _(Done)_
- **Summary**: improve logging/metrics guidance and provide synthetic monitoring helpers
- **Work since last update**:
  - Added `ULTRASAFE_LOG_FORMAT` toggle to emit JSON logs and documented the logging/metrics workflow
  - Shipped Prometheus scrape example plus synthetic SSE/guess client script for dashboards and smoke tests
  - Updated configuration docs with logging guidance and script usage tips
  - Ran `./scripts/check.sh` to cover fmt/clippy/tests
- **Tests**:
  - `./scripts/check.sh` → ✅
- **Next step**: Begin Milestone 6 (deployment packaging) with container/build artifact tooling
- **Open issues / decisions**: Consider adding structured spans for SSE events if downstream log aggregation requires them

### Milestone 6 – Deployment Packaging _(Done)_
- **Summary**: deliver container/build artifacts suitable for production release
- **Work since last update**:
  - Added multi-stage Dockerfile, `.dockerignore`, and helper script for consistent image builds
  - Authored deployment guide covering Docker usage, persistence mounts, and systemd service template
  - Documented CI/build expectations and cross-linked packaging docs in the repo index
  - Ran `./scripts/check.sh` to re-verify fmt/clippy/tests post-changes
- **Tests**:
  - `./scripts/check.sh` → ✅
- **Next step**: Kick off Milestone 7 (gameplay rules & client reference)
- **Open issues / decisions**: Decide if CI should push images automatically or produce signed binaries for air-gapped installs

### Milestone 7 – Game-Play Rules & Client Reference _(Done)_
- **Summary**: document gameplay mechanics and ship polished client references
- **Work since last update**:
  - Authored gameplay handbook covering payloads, rate limits, and reference tooling
  - Improved guesser CLI help/exit behaviour and added example brute-force + SSE scripts
  - Updated repository docs to link the handbook and reference assets
  - Ran `./scripts/check.sh` to validate changes
- **Tests**:
  - `./scripts/check.sh` → ✅
- **Next step**: Initiate Milestone 8 (security/load tests) with dedicated stress tooling
- **Open issues / decisions**: Consider exit-code conventions for partial wins in future advanced clients

### Milestone 8 – Security/Load Tests _(Done)_
- **Summary**: validate lockouts and traps under stress and capture recommended thresholds
- **Work since last update**:
  - Added `loadtest/hammer.py` hammer script plus load-testing handbook
  - Documented expected lock thresholds and reporting workflow
  - Ran `./scripts/check.sh` to ensure baseline tests still pass
- **Tests**:
  - `./scripts/check.sh` → ✅
- **Next step**: Begin Milestone 9 (production launch checklist)
- **Open issues / decisions**: Consider automating hammer execution in CI once staging infrastructure is available

### Milestone 9 – Production Launch Checklist _(Done)_
- **Summary**: compile operational checklist for pre-launch readiness
- **Work since last update**:
  - Authored production runbook covering staging dry-run, launch, backups, and rollback steps
  - Added README pointers for operators and recorded findings in work notes
  - Ran `./scripts/check.sh` to keep baseline tests passing
- **Tests**:
  - `./scripts/check.sh` → ✅
- **Next step**: Move to Milestone 10 (post-launch iterations)
- **Open issues / decisions**: Finalise long-term backup storage strategy with ops

### Milestone 10 – Post-Launch Iterations _(Done)_
- **Summary**: improve challenge, community, and scoring analytics post-launch
- **Work since last update**:
  - Added feature-flagged extended stats and `/leaderboard` endpoint for A/B experimentation
  - Surfaced trap hit and lock event analytics in `/stats` when enabled
  - Updated gameplay handbook with tooling references and new feature descriptions
  - Ran `./scripts/check.sh` to validate the changes
- **Tests**:
  - `./scripts/check.sh` → ✅
- **Next step**: Collect real-world feedback and decide which features graduate from experimental to default
- **Open issues / decisions**: Monitor payload size impact of extended stats before enabling by default

### Milestone 11 – Security Hardening II _(Done)_
- **Summary**: tighten network access and request integrity controls
- **Work since last update**:
  - Added IP allow/block lists with hot reload endpoint and middleware enforcement
  - Introduced optional HMAC validation for `/event` payloads via `ULTRASAFE_HMAC_ENABLE`
  - Gated the legacy `/graphql` endpoint behind a feature flag
  - Documented new toggles and updated example env files
- **Tests**:
  - `./scripts/check.sh` → ✅
- **Next step**: Prepare Milestone 12 (performance profiling & tuning)
- **Open issues / decisions**: Decide whether to integrate IP/HMAC settings into automated deployment tooling

### Milestone 12 – Performance Profiling & Tuning _(Done)_
- **Summary**: measure hot paths and provide tooling for ongoing performance analysis
- **Work since last update**:
  - Added Criterion bench suite (`core_benches`) and `scripts/profile.sh` for repeatable profiling
  - Optimized `normalize_msg` allocations and secret generation RNG usage
  - Captured guidance in `docs/performance/README.md` for future profiling runs
  - Ran `./scripts/check.sh` to include benches in the regression suite
- **Tests**:
  - `./scripts/check.sh` → ✅
- **Next step**: Kick off Milestone 13 (observability automation) focusing on CI load smoke tests
- **Open issues / decisions**: Establish performance targets (latency/RPS) informed by hammer benchmarks

### Milestone 13 – Observability Automation _(Done)_
- **Summary**: automate request tracing and provide repeatable smoke checks/dashboards
- **Work since last update**:
  - Added `TraceLayer` request logging with request IDs, latency, and remote IP fields
  - Delivered `scripts/ci-smoke.sh` to build, launch, hammer, and validate the server locally
  - Checked in starter Grafana dashboards under `docs/observability/dashboards/`
  - Ran `./scripts/check.sh` to validate the changes
- **Tests**:
  - `./scripts/check.sh` → ✅
- **Next step**: Begin Milestone 14 (performance targets) using the new automation as baseline
- **Open issues / decisions**: Decide on thresholds for CI hammer success/failure criteria

### Milestone 14 – Performance Targets _(Done)_
- **Summary**: capture baseline metrics, optimize hot paths, and document tuning guidance
- **Work since last update**:
  - Captured Criterion baselines and optimized `calc_bulls_cows_bytes` (~40% faster) and `normalize_msg` (~6–12% faster)
  - Documented profiling workflow and results in `docs/performance/README.md`
  - `scripts/profile.sh` + benches now ready for ongoing regression tracking
  - Ran `./scripts/check.sh` to ensure benchmarks stay green
- **Tests**:
  - `./scripts/check.sh` → ✅
- **Next step**: Kick off Milestone 15 (offline & edge packaging refinements)
- **Open issues / decisions**: Define target hammer thresholds for automated smoke jobs

### Milestone 15 – Offline & Edge Deployments _(In progress)_
- **Summary**: deliver self-contained distribution artifacts and offline deployment guidance
- **Work since last update**:
  - Created `feature/milestone-15` branch and documented todo list in work notes
- **Tests**:
  - _(not yet run)_
- **Next step**: Implement tarball dist script, update deployment/offline docs, and prep runbook changes

### Milestone 16 – Trusted Proxies & Per-IP Limits _(Done)_
- **Summary**: stop spoofed client IPs and curb noisy neighbours without regressing existing locks
- **Work since last update**:
  - Added `ULTRASAFE_TRUSTED_PROXIES` parsing, trusted-hop enforcement in `extract_client_ip`, and coverage for trusted/untrusted headers
  - Implemented per-IP sliding window limiter with configurable window/threshold, plus unit tests for cross-IP isolation and global lock interaction
  - Updated configuration docs, sample env profiles, and milestone log; ran the full check script
- **Tests**:
  - `./scripts/check.sh` → ✅
- **Next step**: Draft Milestone 17 (Metrics V2) plan and branch scaffold
- **Open issues / decisions**: Determine offline crate mirror process for CI integration

### Milestone 17 – Metrics V2 _(Done)_
- **Summary**: instrument request latency/volume and defensive actions for Prometheus dashboards and SLOs
- **Work since last update**:
  - Added `ultrasafe_http_requests_total` counter (method/path/status), latency histogram, and middleware wiring for short-circuited responses
  - Extended lock metrics to `lock_events_total{kind="global|per_ip"}` and introduced `ip_denied_total` / `hmac_failures_total`
  - Updated docs with latency/error SLO guidance and refreshed `ultrasafe-metrics` Grafana dashboard panels
- **Tests**:
  - `./scripts/check.sh` → ✅
- **Next step**: Plan Milestone 18 (Persistence Evolution & Retention) and branch handoff

### Milestone 18 – Persistence Evolution & Retention _(In progress)_
- **Summary**: harden the optional SQLite path with retention, schema migrations, and export tooling
- **Work since last update**:
  - Tuned SQLite startup (WAL, synchronous, checkpoint cadence) and introduced schema versioning + covering indexes
  - Added batched retention pruning with configurable horizon, plus a feature-gated CLI exporter for JSON/CSV snapshots
  - Updated configuration/deployment docs with retention knobs, export workflow, and persistence-monitoring guidance
- **Tests**:
  - `./scripts/check.sh` → ✅
  - `cargo test --features persistence_sqlite` → ✅
- **Next step**: Finalise Milestone 18 documentation, run a persistence-enabled smoke, and prep Milestone 19 branch once changes land

### Milestone 19 – API + Contract Clarity _(In progress)_
- **Summary**: surface a formal contract, tighten error shapes, and keep GraphQL opt-in
- **Work since last update**:
  - Added `/openapi.json` (spec in `docs/api/openapi.json`) covering `/event`, `/attack`, `/stats`, `/metrics`, and `/health`
  - Normalised JSON errors to `{ "error": { "code", "message" } }` with a shared helper and updated docs/tests
  - Moved GraphQL behind a cargo feature (default-off) while keeping runtime toggle for builds that opt-in
- **Tests**:
  - `./scripts/check.sh` → ✅
  - `cargo test --features persistence_sqlite` → ✅
- **Next step**: Refresh docs/API clients against the new spec, then hand off to Milestone 20 planning

### Milestone 20 – Supply Chain & Release Hardening _(In progress)_
- **Summary**: produce SBOM-aware artifacts, integrate advisory checks, and document signed releases
- **Work since last update**:
  - Extended `scripts/check.sh` to run `cargo audit` / `cargo vet` when available
  - Enhanced `scripts/dist.sh` with optional SBOM extraction (`DIST_SBOM=1`), SHA256 manifests, and GPG signing
  - Added release runbook (`docs/release/README.md`) and cross-linked deployment docs
- **Tests**:
  - `./scripts/check.sh` → ✅
- **Next step**: Finalise release notes, publish checksums/signatures alongside the tarball, and tag the release candidate

### Milestone 21 – Branch Governance & Compliance _(In progress)_
- **Summary**: enforce branch protections, document emergency procedures, and formalise review expectations.
- **Work since last update**:
  - Added branch governance runbook covering protection settings, labels, and emergency hotfix steps (`docs/runbooks/branch-protection.md`).
  - Updated CONTRIBUTING with review SLAs and label lifecycle guidance.
  - Created PR label automation workflow (`.github/workflows/pr-labels.yml`) to apply `needs-review` on new pull requests and ensure labels exist.
- **Tests**:
  - _(workflow will run on next pull request)_
- **Next step**: Capture actual GitHub branch protection settings in work notes and confirm admins align with the runbook.
- **Open issues / decisions**: Identify secondary maintainer for emergency approvals.

### Milestone 22 – Coverage & Quality Signals _(Not started)_
- **Summary**: surface coverage metrics and quality gates to maintainers and stakeholders.
- **Work since last update**: _(none)_
- **Tests**: _(not yet run)_
- **Next step**: Evaluate Codecov vs. self-hosted Pages for tarpaulin output and add the chosen destination to the plan.
- **Open issues / decisions**: Decide if nightly lint (`cargo udeps`) should block merges or report informationally.

### Milestone 23 – Integration & Smoke Testing _(Not started)_
- **Summary**: run end-to-end smoke tests in CI using the real binary and helper scripts.
- **Work since last update**: _(none)_
- **Tests**: _(not yet run)_
- **Next step**: Design the CI job blueprint (ports, env files, persistence toggle) and ensure scripts are idempotent for CI usage.
- **Open issues / decisions**: Confirm acceptable runtime for integration jobs to keep the pipeline under 10 minutes.

### Milestone 24 – Release Automation & Container Hardening _(Not started)_
- **Summary**: automate Docker image publication and scan artifacts during release tags.
- **Work since last update**: _(none)_
- **Tests**: _(not yet run)_
- **Next step**: Choose the vulnerability scanner (Trivy/Grype) and capture baseline run instructions in docs.
- **Open issues / decisions**: Determine registry destination (GHCR vs. Docker Hub) and required secrets.

### Milestone 25 – Changelog & Executive Reporting _(Not started)_
- **Summary**: maintain forward-looking communication artifacts for leadership and community updates.
- **Work since last update**: _(none)_
- **Tests**: _(not yet run)_
- **Next step**: Draft `CHANGELOG.md` structure and outline the executive summary content requirements.
- **Open issues / decisions**: Decide cadence for publishing executive summaries (quarterly vs. milestone-based).

> Add, update, or close milestones as the project evolves. When a milestone is completed, move it to an archive section at the bottom of this file together with any retrospective notes.
