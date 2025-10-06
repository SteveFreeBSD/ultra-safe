#!/usr/bin/env python3
"""Hammer UltraSafe with concurrent guess traffic."""

from __future__ import annotations

import argparse
import asyncio
import json
import random
import string
import time
from typing import Optional

import aiohttp


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="UltraSafe load-test hammer")
    parser.add_argument(
        "--origin",
        default="http://127.0.0.1:8088",
        help="Base origin for the server (default: http://127.0.0.1:8088)",
    )
    parser.add_argument(
        "--duration",
        type=int,
        default=30,
        help="Duration to run the hammer (seconds)",
    )
    parser.add_argument(
        "--concurrency",
        type=int,
        default=10,
        help="Number of concurrent workers",
    )
    parser.add_argument(
        "--rate",
        type=float,
        default=5.0,
        help="Requests per second per worker",
    )
    parser.add_argument(
        "--pin-len",
        type=int,
        default=6,
        help="PIN length to generate guesses for",
    )
    parser.add_argument(
        "--admin-token",
        help="Optional bearer token for protected endpoints",
    )
    return parser.parse_args()


def random_pin(pin_len: int) -> str:
    return "".join(random.choice(string.digits) for _ in range(pin_len))


async def submit_guess(session: aiohttp.ClientSession, origin: str, pin: str) -> tuple[bool, bool]:
    payload = json.dumps({"msg": pin})
    async with session.post(f"{origin}/event", data=payload) as resp:
        data = await resp.json()
        return data.get("cracked", False), data.get("locked", False)


async def worker(
    wid: int,
    session: aiohttp.ClientSession,
    origin: str,
    pin_len: int,
    rate: float,
    stop_at: float,
    metrics: dict[str, int],
    lock: asyncio.Lock,
) -> None:
    interval = 1.0 / rate if rate > 0 else 0.0
    while time.time() < stop_at:
        pin = random_pin(pin_len)
        try:
            cracked, locked = await submit_guess(session, origin, pin)
        except Exception:
            async with lock:
                metrics["errors"] += 1
        else:
            async with lock:
                metrics["total"] += 1
                if cracked:
                    metrics["cracked"] += 1
                if locked:
                    metrics["locked"] += 1
        if interval > 0:
            await asyncio.sleep(interval)


async def run(args: argparse.Namespace) -> None:
    headers = {"User-Agent": "ultrasafe-hammer/0.1", "Content-Type": "application/json"}
    if args.admin_token:
        headers["Authorization"] = f"Bearer {args.admin_token}"

    timeout = aiohttp.ClientTimeout(total=None, sock_connect=5, sock_read=30)
    async with aiohttp.ClientSession(headers=headers, timeout=timeout) as session:
        metrics = {"total": 0, "cracked": 0, "locked": 0, "errors": 0}
        lock = asyncio.Lock()
        stop_at = time.time() + args.duration

        tasks = [
            asyncio.create_task(
                worker(i, session, args.origin, args.pin_len, args.rate, stop_at, metrics, lock)
            )
            for i in range(max(args.concurrency, 1))
        ]
        await asyncio.gather(*tasks)

        print("=== Hammer Summary ===")
        print(json.dumps(metrics, indent=2))
        rps = metrics["total"] / max(args.duration, 1)
        print(f"Effective RPS: {rps:.2f}")


def main() -> None:
    args = parse_args()
    try:
        asyncio.run(run(args))
    except KeyboardInterrupt:
        print("Interrupted")


if __name__ == "__main__":
    main()
