# Contributing to UltraSafe

Thank you for your interest in improving UltraSafe! This guide explains how to set up a development environment, add features or fixes, and collaborate with the maintainers. By contributing, you agree to follow the [Code of Conduct](CODE_OF_CONDUCT.md).

## Table of contents

1. [Project overview](#project-overview)
2. [Ways to contribute](#ways-to-contribute)
3. [Development environment](#development-environment)
4. [Branching & workflow](#branching--workflow)
5. [Coding standards](#coding-standards)
6. [Testing expectations](#testing-expectations)
7. [Documentation expectations](#documentation-expectations)
8. [Pull requests](#pull-requests)
9. [Release contributions](#release-contributions)
10. [Questions?](#questions)

## Project overview

- **Server**: `rust/` contains the Rust implementation of the UltraSafe game server.
- **Docs**: `docs/` holds gameplay, configuration, observability, runbooks, and roadmap content. These files are treated as code and should stay in sync with behavior changes.
- **Tooling**: `scripts/` includes helper commands such as `check.sh` (fmt + clippy + tests) and `synthetic-client.py` for end‑to‑end verification.

If you are new to the project, start with `README.md`, `rust/README.md`, and `docs/gameplay/handbook.md`.

## Ways to contribute

- Report bugs using GitHub Issues with reproduction steps and environment details.
- Suggest new features or gameplay tweaks via Issues or Discussions.
- Improve documentation or examples.
- Tackle issues labeled `good first issue` (when available) or ask maintainers for guidance before starting larger work.

## Development environment

1. Install the Rust toolchain (`rustup`, stable channel) and Python 3.10+ for helper scripts.
2. Clone the repository and run the standard checks once to confirm your setup:

   ```bash
   ./scripts/check.sh
   ```

3. Optional but recommended: install `cargo-audit`, `cargo-deny`, and `cargo-tarpaulin` to run extended checks locally.

## Branching & workflow

- Fork the repository or create a feature branch off `main` (e.g., `feature/graph-telemetry`).
- Keep branches focused; separate unrelated changes to ease reviews.
- Sync regularly with `main` to minimize merge conflicts.

## Coding standards

- Follow idiomatic Rust. Prefer small, well-named modules and functions; document public APIs with Rustdoc comments.
- Keep optional features (e.g., `graphql`, `h3`, `persistence_sqlite`) buildable and covered.
- Avoid introducing new warnings—Clippy warnings are treated as errors in CI.
- Prefer ASCII source files unless a feature specifically requires Unicode.

## Testing expectations

Before opening a pull request:

```bash
./scripts/check.sh
```

This runs formatting, Clippy, and the full test suite. Add targeted benches or property tests when touching performance- or security-critical code. If you modify persistence or API contracts, include integration tests or updates to OpenAPI fixtures under `docs/api/`.

## Documentation expectations

- Update `docs/milestone-log.md` and relevant handbook/runbook sections when behavior changes.
- Keep `README.md` or `rust/README.md` aligned with new features.
- For significant features, add a short note under `docs/work-notes/` (using the templates provided) describing the change and testing performed.

## Pull requests

- Fill out the PR template completely. Include the issue/milestone link, test commands, and rollback plan.
- Ensure commits are clean and focused. Rebase/squash as needed before requesting review.
- At least one maintainer review is required; CI must be green before merging.
- Address reviewer feedback promptly and courteously.
- Pull requests automatically receive the `needs-review` label. Maintain the label lifecycle:
  - Leave `needs-review` in place until a maintainer has approved the change.
  - Maintainers may add `automerge` after approval and passing checks to indicate the change is ready to merge once requirements are satisfied.

## Review expectations & SLAs

- **Response time**: reviewers aim to respond within **2 business days**. If no response arrives, ping the assigned reviewer or reassign to another maintainer listed in CODEOWNERS.
- **Blocking feedback**: highlight blocking items explicitly (e.g., “Blocking: ...”) and provide actionable guidance.
- **Follow-up commits**: push updates to the same branch; the workflow configuration dismisses stale approvals so reviewers re-confirm changes.
- **Escalations**: for urgent fixes, follow the emergency process defined in `docs/runbooks/branch-protection.md` and record decisions in work notes.

## Release contributions

- Use `scripts/dist.sh` to produce release artifacts and follow `docs/release/README.md` for signing, checksums, and SBOM generation.
- Update `CHANGELOG.md` (if present) and tag releases following semantic versioning (e.g., `v1.2.0`).

## Questions?

Open a GitHub Issue or reach out to the maintainers via the contact information in `SECURITY.md`. We appreciate your help building UltraSafe!
