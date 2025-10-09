# Security Policy

UltraSafe is a local hacking game, but we still treat security disclosures and dependency health seriously. This document explains how to report vulnerabilities and what support window we provide.

## Reporting a vulnerability

- **Private reports (preferred)**: Use GitHub’s [private vulnerability reporting](https://github.com/SteveFreeBSD/ultra-safe/security/advisories/new) feature. Only the maintainers will see your report.
- **Email**: If you cannot access GitHub advisories, email the repository owner at <security@stevefreebsd.dev>.

Please include as much detail as possible—affected endpoints, reproduction steps, logs, and any suggested fixes. We aim to acknowledge reports within **2 business days** and provide an initial remediation plan within **7 business days**.

## Supported versions

| Version | Supported | Notes |
|---------|-----------|-------|
| `main`  | ✅         | Active development branch; receives fixes and features.
| Tags `v1.x` | ✅     | Latest minor release will receive security patches.
| Older tags (`v0.x`) | ❌ | No longer maintained. Please upgrade.

## Disclosing responsibly

- Do not publicly disclose vulnerabilities before we publish a fix or advisory.
- Avoid exploiting vulnerabilities beyond what is necessary to prove impact.
- Coordinate release timing with the maintainers when possible.

## Dependency health

- `./scripts/check.sh` runs Clippy, tests, and optional security tooling (cargo audit/vet) locally.
- GitHub Actions CI ensures every pull request passes the standard checks on Ubuntu.
- We periodically run `cargo audit` and `cargo deny` to track vulnerable dependencies. Issues are documented in GitHub Issues with the `security` label.

Thank you for helping keep UltraSafe secure.
