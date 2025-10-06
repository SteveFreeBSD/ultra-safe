#!/usr/bin/env python3
"""Generate synthetic load against the UltraSafe server.

Features:
- Streams the `/sse` endpoint and prints heartbeat summaries.
- Sends random PIN guesses at a configurable rate in a background thread.

Example:
    ./scripts/synthetic-client.py --origin http://127.0.0.1:8088 --rate 5
"""

from __future__ import annotations

import argparse
import json
import random
import string
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from typing import Optional


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="Synthetic UltraSafe exerciser")
    parser.add_argument(
        "--origin",
        default="http://127.0.0.1:8088",
        help="Server origin (protocol://host:port)",
    )
    parser.add_argument(
        "--rate",
        type=float,
        default=2.0,
        help="Guesses per second to submit",
    )
    parser.add_argument(
        "--auth-token",
        help="Optional bearer token for admin/protected routes",
    )
    parser.add_argument(
        "--verbose",
        action="store_true",
        help="Print every SSE message instead of periodic summaries",
    )
    return parser.parse_args()


def build_request(origin: str, path: str, data: Optional[bytes] = None, token: Optional[str] = None) -> urllib.request.Request:
    url = urllib.parse.urljoin(origin, path)
    headers = {"User-Agent": "ultrasafe-synthetic-client/1.0"}
    if token:
        headers["Authorization"] = f"Bearer {token}"
    if data is not None:
        headers["Content-Type"] = "application/json"
    return urllib.request.Request(url, data=data, headers=headers)


def sse_listener(origin: str, token: Optional[str], verbose: bool) -> None:
    req = build_request(origin, "/sse", token=token)
    req.add_header("Accept", "text/event-stream")
    try:
        with urllib.request.urlopen(req) as resp:
            counter = 0
            start = time.time()
            for raw in resp:
                line = raw.decode("utf-8", "ignore").strip()
                if not line:
                    continue
                if verbose:
                    print(f"[SSE] {line}")
                if line.startswith("data:"):
                    counter += 1
                    if not verbose and counter % 50 == 0:
                        elapsed = time.time() - start
                        print(f"[SSE] received {counter} events in {elapsed:.1f}s")
    except KeyboardInterrupt:
        return
    except urllib.error.URLError as exc:
        print(f"[SSE] stream error: {exc}", file=sys.stderr)


def guess_worker(origin: str, token: Optional[str], rate: float) -> None:
    interval = 1.0 / rate if rate > 0 else 0.0
    try:
        while True:
            pin = "".join(random.choice(string.digits) for _ in range(6))
            payload = json.dumps({"msg": pin}).encode("utf-8")
            req = build_request(origin, "/event", data=payload, token=token)
            try:
                with urllib.request.urlopen(req) as resp:
                    if resp.status >= 400:
                        body = resp.read().decode("utf-8", "ignore")
                        print(f"[POST] {resp.status}: {body}", file=sys.stderr)
            except urllib.error.HTTPError as exc:
                body = exc.read().decode("utf-8", "ignore")
                print(f"[POST] {exc.code}: {body}", file=sys.stderr)
            except urllib.error.URLError as exc:
                print(f"[POST] network error: {exc}", file=sys.stderr)
            if interval > 0:
                time.sleep(interval)
    except KeyboardInterrupt:
        return


def main() -> None:
    args = parse_args()

    listener = threading.Thread(
        target=sse_listener, args=(args.origin, args.auth_token, args.verbose), daemon=True
    )
    listener.start()

    try:
        guess_worker(args.origin, args.auth_token, args.rate)
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
