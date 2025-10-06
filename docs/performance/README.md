# Performance Profiling Guide

Milestone 12 introduces tooling to benchmark and profile the UltraSafe server.

## Benchmarks (Criterion)

The `rust/benches/core_benches.rs` suite exercises hot helpers such as `normalize_msg` and bull/cow calculations.

```bash
cd rust
cargo bench --bench core_benches
```

Benchmark artifacts (including HTML reports) will be written under `target/criterion/`.

## Profiling Script

Use the helper script to run benchmarks and, when available, generate a flamegraph:

```bash
./scripts/profile.sh
```

- Runs `cargo bench --bench core_benches` by default.
- If `cargo-flamegraph` is installed, captures a flamegraph focused on `normalize_msg`.
- Accepts extra arguments passed through to Criterion benches.

## Request Tracing & Logs

- `TraceLayer` emits log spans with `request_id`, `method`, `path`, `status`, `latency_ms`, and `remote_ip`. The fields appear in both text and JSON log formats (controlled by `ULTRASAFE_LOG_FORMAT`).
- Log aggregators (e.g., Loki) can slice on `request_id` to correlate traces; the sample dashboard under `docs/observability/dashboards/` expects these fields.

## Optimization Notes

- `normalize_msg` now minimizes allocations by pre-sizing the output string and padding digits manually.
- `choose_secret` reuses a single RNG instance during secret generation to reduce per-digit overhead.
- `calc_bulls_cows_bytes` uses tight loops to cut execution time by ~40% in benchmarks.
- Use the hammer script (`loadtest/hammer.py`) to validate improvements under realistic load after adjustments.

Capture profiling results (summaries, actionable findings) in the milestone log or work notes so future iterations can compare trends.
