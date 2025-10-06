# Offline Tooling Notes

`cargo clippy` and other Rust tooling need access to the crates.io registry to download dependency sources. In hardened or air-gapped environments you have two options:

1. **Pre-fetch dependencies before entering the restricted network.**
   ```bash
   cargo fetch --locked
   cargo clippy --all-targets --all-features
   ```
   The downloaded crates are stored under `$CARGO_HOME/registry`. Copy that directory/`~/.cargo` into the target environment.

2. **Vendor dependencies into the repository** (preferred for permanent offline work).
   ```bash
   # Run once in a networked environment
   cargo vendor --versioned-dirs vendor

   # Update .cargo/config.toml to point to the vendored directory:
   [source.crates-io]
   replace-with = "vendored-sources"

   [source.vendored-sources]
   directory = "vendor"
   ```
   Commit the `vendor/` directory (or place it on shared storage) so CI and local developers can build without the public registry.

Until one of these strategies is in place, `cargo clippy` will fail in a network-restricted lab with errors similar to `Could not resolve host: static.crates.io`.

## Shipping Binaries

Use `./scripts/dist.sh` in a networked workspace to produce a tarball containing the release binary, sample configuration, and documentation. Copy the resulting archive to the offline host, extract, and run `bin/ultrasafe-rs` (see `docs/deployment/README.md` for systemd examples).
