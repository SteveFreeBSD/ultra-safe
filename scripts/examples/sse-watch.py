#!/usr/bin/env python3
"""Minimal SSE watcher for UltraSafe."""

from __future__ import annotations

import argparse
import urllib.request


def main() -> None:
    parser = argparse.ArgumentParser(description="UltraSafe SSE watcher")
    parser.add_argument("origin", nargs="?", default="http://127.0.0.1:8088")
    args = parser.parse_args()

    req = urllib.request.Request(
        f"{args.origin.rstrip('/')}/sse",
        headers={"Accept": "text/event-stream", "User-Agent": "ultrasafe-sse-watch/1.0"},
    )

    with urllib.request.urlopen(req) as resp:
        print(f"Connected to {args.origin} (status {resp.status})")
        for raw in resp:
            line = raw.decode("utf-8", "ignore").strip()
            if not line:
                continue
            print(line)


if __name__ == "__main__":
    main()
