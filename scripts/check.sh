#!/usr/bin/env bash
set -euo pipefail

# --- Colors and Helpers ---
if [[ -t 1 ]]; then
  # Shell is interactive, use colors
  c_green=$(tput setaf 2)
  c_reset=$(tput sgr0)
else
  # No colors
  c_green=""
  c_reset=""
fi

info() {
  echo "${c_green}==>${c_reset} $*"
}

# --- Main Script ---
repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")"/.. && pwd)"
cd "$repo_root/rust"

info "Checking formatting..."
cargo fmt --all -- --check

info "Running linter (clippy)..."
cargo clippy --all-targets --all-features -- -D warnings

info "Running tests..."
cargo test --all-targets --all-features -- "$@"

info "All checks passed!"
