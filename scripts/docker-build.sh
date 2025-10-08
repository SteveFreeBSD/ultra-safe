#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")"/.. && pwd)"
tag="${1:-ultrasafe:dev}"

docker build -t "$tag" -f "$repo_root/Dockerfile" "$repo_root"
