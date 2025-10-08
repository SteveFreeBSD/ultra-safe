#!/usr/bin/env bash
set -euo pipefail

BASE_URL=${BASE_URL:-http://127.0.0.1:8088}
HEADER="Content-Type: application/json"

echo "== GET /health"
health=$(curl -sS "$BASE_URL/health")
echo "$health"
if ! grep -q '"ok":true' <<<"$health"; then
  echo "expected health check to return ok" >&2
  exit 1
fi

echo "== POST /event?feedback=higher_lower"
hl=$(curl -sS -X POST "$BASE_URL/event?feedback=higher_lower" -H "$HEADER" -d '{"msg":"000000"}')
echo "$hl"
if ! grep -q '"too_low":true' <<<"$hl"; then
  echo "expected higher/lower feedback" >&2
  exit 1
fi

echo "== POST /event?feedback=bulls_cows"
bc=$(curl -sS -X POST "$BASE_URL/event?feedback=bulls_cows" -H "$HEADER" -d '{"msg":"654321"}')
echo "$bc"
if ! grep -q '"bulls":0' <<<"$bc" || ! grep -q '"cows":6' <<<"$bc"; then
  echo "expected bulls=0 and cows=6" >&2
  exit 1
fi

echo "== POST /event (crack)"
win=$(curl -sS -X POST "$BASE_URL/event" -H "$HEADER" -d '{"msg":"123456"}')
echo "$win"
if ! grep -q '"ok":true' <<<"$win"; then
  echo "expected crack confirmation" >&2
  exit 1
fi

echo "== GET /digest"
if ! curl -sf "$BASE_URL/digest"; then
  echo "digest endpoint unavailable (ignored)" >&2
fi
echo "Test complete!"
