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
USE_SBOM=${DIST_SBOM:-0}
if [[ "$USE_SBOM" != "0" ]] && command -v cargo-auditable >/dev/null 2>&1; then
  "$CARGO_BIN" auditable build --release --bin ultrasafe-rs
  if command -v auditable >/dev/null 2>&1; then
    auditable extract "$RUST_DIR/$TARGET_DIR/release/ultrasafe-rs" \
      --format json \
      --output "$DIST_DIR/sbom-ultrasafe.json"
  else
    echo "auditable extractor not found; skipping SBOM extraction" >&2
  fi
else
  $CARGO_BIN build --release --bin ultrasafe-rs
fi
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

if command -v sha256sum >/dev/null 2>&1; then
  sha256sum "$ARCHIVE" > "${ARCHIVE}.sha256"
elif command -v shasum >/dev/null 2>&1; then
  shasum -a 256 "$ARCHIVE" > "${ARCHIVE}.sha256"
else
  echo "sha256 tooling not found; skipping checksum" >&2
fi

if [[ "${DIST_SIGN:-0}" != "0" ]] && command -v gpg >/dev/null 2>&1; then
  SIGN_KEY_ARGS=()
  if [[ -n "${DIST_SIGN_KEY:-}" ]]; then
    SIGN_KEY_ARGS+=(--default-key "$DIST_SIGN_KEY")
  fi
  gpg --batch --yes --armor --detach-sign "${SIGN_KEY_ARGS[@]}" "$ARCHIVE"
else
  if [[ "${DIST_SIGN:-0}" != "0" ]]; then
    echo "gpg not found; skipping signature" >&2
  fi
fi

echo "Created $ARCHIVE"
