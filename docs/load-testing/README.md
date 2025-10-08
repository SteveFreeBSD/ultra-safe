# Load & Abuse Testing

Milestone 8 introduces a lightweight hammer script to validate lockout behaviour and trap handling.

## Prerequisites

```bash
python3 -m venv .venv
source .venv/bin/activate
pip install aiohttp
```

## Running the Hammer

```bash
loadtest/hammer.py \
  --origin http://127.0.0.1:8088 \
  --duration 60 \
  --concurrency 20 \
  --rate 8
```

Sample output on default settings:

```json
{
  "total": 320,
  "cracked": 0,
  "locked": 12,
  "errors": 0
}
```

- With the stock configuration (`lock_threshold=80`, `lock_window=5s`), the server locks after ~16 req/s sustained.
- Increase `lock_threshold` or widen the window for higher throughput environments; the script confirms whether your adjustments meet expectations.

## Reporting

1. Run `loadtest/hammer.py` with the desired parameters.
2. Capture `curl http://127.0.0.1:8088/stats | jq '.per_minute, .lock_until'` before and after the test.
3. Record the summary plus stats deltas in `docs/work-notes/feature-milestone-8.md` (or your branch note) for auditability.

## Optional Bench Integration

For CI or automated profiling:

- Wire the hammer into a `cargo bench` harness or GitHub Action that spins up the server and executes the script.
- Gate the job behind a feature flag to avoid hammering production CI runs by default.

Use this script regularly to ensure rate-limit tuning keeps pace with gameplay changes.
