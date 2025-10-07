# Deployment Guide

This guide covers producing and running a container image for the UltraSafe Rust server.

## Build the Docker Image

Use the provided multi-stage Dockerfile to build a slim runtime image:

```bash
./scripts/docker-build.sh ultrasafe:latest
```

The image ships with sample configuration files under `/app/config`. Override environment variables at runtime as needed.

## Run the Container

```bash
docker run --rm -p 8088:8088 \
  -e ULTRASAFE_HOST=0.0.0.0 \
  -e ULTRASAFE_ENV=prod \
  --name ultrasafe ultrasafe:latest
```

Mount a host directory when enabling persistence:

```bash
docker run --rm -p 8088:8088 \
  -e ULTRASAFE_DB_ENABLE=1 \
  -e ULTRASAFE_DB_PATH=/data/attempts.db \
  -v $(pwd)/data:/data \
  ultrasafe:latest
```

### Retention & WAL hygiene

- Set `ULTRASAFE_DB_RETENTION_DAYS` to keep the on-disk database bounded. Rows older than the horizon are pruned in batches (`ULTRASAFE_DB_PRUNE_BATCH`, default `500`) and the WAL is checkpointed to prevent runaway growth.
- Before tightening retention, export a snapshot:

  ```bash
  cargo run --features persistence_sqlite --bin export -- --db /data/attempts.db --format csv --since 1720000000
  ```

  The exporter emits JSONL by default; CSV is available via `--format csv`. Optional `--since/--until` arguments accept UNIX-second timestamps.

## Systemd Service (Binary Deploy)

For environments that prefer direct binaries:

```ini
[Unit]
Description=UltraSafe Server
After=network.target

[Service]
ExecStart=/usr/local/bin/ultrasafe-rs
Restart=on-failure
Environment="ULTRASAFE_ENV=prod"
EnvironmentFile=-/etc/ultrasafe.env
WorkingDirectory=/opt/ultrasafe

[Install]
WantedBy=multi-user.target
```

Ensure `/etc/ultrasafe.env` contains sensitive overrides (e.g., `ULTRASAFE_ADMIN_TOKEN`).

## Offline Tarball Distribution

To build a self-contained tarball (binary + sample configs + docs):

```bash
./scripts/dist.sh
```

The script produces `ultrasafe-<version>.tar.gz` containing:

- `bin/ultrasafe-rs` – release binary
- `config/*.env` – sample environment profiles
- `README-dist.md`, `docs/` – deployment/config references

Extract on the target host and run `bin/ultrasafe-rs` (see systemd example above). No Docker runtime is required.

For hardened release steps (SBOM, checksums, signatures) see `docs/release/README.md`.

## CI / Build Notes

- Run `./scripts/check.sh` before packaging to verify fmt/clippy/tests.
- Use `cargo build --release --manifest-path rust/Cargo.toml --bin ultrasafe-rs` for binary artifacts.
- Container builds rely on `Dockerfile`; integrate with CI by calling `docker build -t ultrasafe:$GIT_SHA .`.
