#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")"/.. && pwd)"
cd "$repo_root"

CARGO_BIN=${CARGO_BIN:-cargo}
RUST_DIR="$repo_root/rust"
TARGET_DIR=${RUST_TARGET_DIR:-target}
DIST_DIR="${DIST_DIR:-dist}"
VERSION=${DIST_VERSION:-$(git describe --tags --dirty --always 2>/dev/null || echo dev)}
ARCHIVE="ultrasafe-${VERSION}.tar.gz"

rm -rf "$DIST_DIR"
mkdir -p "$DIST_DIR/bin" "$DIST_DIR/config"

pushd "$RUST_DIR" >/dev/null
$CARGO_BIN build --release --bin ultrasafe-rs
popd >/dev/null

cp "$RUST_DIR/$TARGET_DIR/release/ultrasafe-rs" "$DIST_DIR/bin/"

cp config/*.env "$DIST_DIR/config/"
cp docs/deployment/README.md "$DIST_DIR/" 2>/dev/null || true
cp docs/configuration.md "$DIST_DIR/" 2>/dev/null || true

cat > "$DIST_DIR/README-dist.md" <<'README'
# UltraSafe Offline Package

Contents:
- `bin/ultrasafe-rs` – release binary
- `config/*.env` – sample environment profiles
- `docs` – key deployment/configuration references

## Usage

1. Copy contents to the target host.
2. Export or edit the desired env file.
3. Run `bin/ultrasafe-rs` (see docs/deployment/README.md for systemd examples).
README

tar -C "$DIST_DIR" -czf "$ARCHIVE" .

echo "Created $ARCHIVE"
