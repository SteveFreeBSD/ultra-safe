#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")"/.. && pwd)"
cd "$repo_root/rust"

cargo fmt --all
cargo clippy --all-targets --all-features
cargo test
