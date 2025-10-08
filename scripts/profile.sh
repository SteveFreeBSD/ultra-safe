#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")"/.. && pwd)"
cd "$repo_root/rust"

if command -v cargo-bench >/dev/null 2>&1; then
  echo "Running cargo bench..."
fi
cargo bench --bench core_benches "${@}" || exit 1

if command -v cargo-flamegraph >/dev/null 2>&1; then
  echo "Generating flamegraph for normalize_msg..."
  cargo flamegraph --bench core_benches -- --bench normalize_msg
else
  echo "(cargo-flamegraph not found; skipping flamegraph)"
fi
