# Release Hardening Checklist

Use this checklist to prepare a signed, SBOM-backed release candidate.

## 1. Tooling Prerequisites

Install the optional tooling:

```bash
cargo install cargo-audit cargo-auditable cargo-vet auditable
```

> `cargo auditable` embeds SBOM metadata; `auditable` extracts a JSON SBOM from the finished binary.

## 2. Pre-flight Verification

Run the full verification sweep (automatically runs `cargo audit` / `cargo vet` when available):

```bash
./scripts/check.sh
```

For persistence builds, also run:

```bash
cargo test --features persistence_sqlite
```

## 3. Build Artifacts + SBOM

Create the offline tarball, SBOM, and checksums:

```bash
DIST_SBOM=1 ./scripts/dist.sh
```

Outputs:

- `ultrasafe-<version>.tar.gz` – release tarball
- `ultrasafe-<version>.tar.gz.sha256` – checksum manifest
- `dist/sbom-ultrasafe.json` – CycloneDX JSON SBOM (when `auditable` is installed)

## 4. Optional Signing

Generate an ASCII-armored detached signature by exporting your GPG key (example below uses `release@ultrasafe`):

```bash
DIST_SIGN=1 DIST_SIGN_KEY=release@ultrasafe ./scripts/dist.sh
```

This produces `ultrasafe-<version>.tar.gz.asc` alongside the archive.

Share your public key so consumers can verify the signature. The repository includes `release/keys/ultrasafe-signing-publickey.asc` (ASCII-armored) for the primary maintainer; attach an updated key if you rotate credentials.

To verify a release locally:

```bash
gpg --import release/keys/ultrasafe-signing-publickey.asc
gpg --verify ultrasafe-<version>.tar.gz.asc ultrasafe-<version>.tar.gz
```

## 5. Release Notes & Publication

1. Attach the tarball, checksum, SBOM, and signature to the release.
2. Reference `/openapi.json` in the announcement so API consumers can regenerate clients.
3. Mention that GraphQL is disabled by default and requires `--features graphql` at build time.

## 6. Post-release Follow-up

- Record the release details (version, commit, checksums) in the runbook/project tracker.
- Schedule a recurring `cargo audit` run to monitor advisory updates.
- Capture any new vendoring/third-party changes in `cargo-vet` once audits are ready.
