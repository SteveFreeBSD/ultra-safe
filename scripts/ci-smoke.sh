#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")"/.. && pwd)"
cd "$repo_root"

CARGO_BIN=${CARGO_BIN:-cargo}
RUST_TARGET_DIR=${RUST_TARGET_DIR:-target}
SERVER_BIN="$repo_root/$RUST_TARGET_DIR/release/ultrasafe-rs"
SERVER_PORT=${ULTRASAFE_PORT:-38088}
SERVER_HOST=${ULTRASAFE_HOST:-127.0.0.1}
LOG_FILE=$(mktemp)
PID=""

cleanup() {
  if [[ -n "$PID" ]]; then
    kill "$PID" >/dev/null 2>&1 || true
    wait "$PID" 2>/dev/null || true
  fi
  rm -f "$LOG_FILE"
}
trap cleanup EXIT

export ULTRASAFE_ENV=dev
export ULTRASAFE_HOST="$SERVER_HOST"
export ULTRASAFE_PORT="$SERVER_PORT"
export ULTRASAFE_FEATURE_EXTENDED_STATS=0
export ULTRASAFE_FEATURE_LEADERBOARD=0
export ULTRASAFE_TLS_ENABLE=0

$CARGO_BIN build --release --bin ultrasafe-rs

"$SERVER_BIN" >"$LOG_FILE" 2>&1 &
PID=$!
sleep 2

curl --fail "http://$SERVER_HOST:$SERVER_PORT/health" >/dev/null

python3 -c "import aiohttp" >/dev/null 2>&1 || {
  echo "aiohttp not installed (pip install aiohttp)" >&2
  exit 1
}

python3 loadtest/hammer.py \
  --origin "http://$SERVER_HOST:$SERVER_PORT" \
  --duration 10 \
  --concurrency 5 \
  --rate 3 \
  --pin-len 6 >/dev/null

curl --fail "http://$SERVER_HOST:$SERVER_PORT/stats" >/dev/null

echo "Smoke test complete. Logs stored at $LOG_FILE"
