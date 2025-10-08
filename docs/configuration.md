# Configuration

The Rust server is configured via environment variables. You can set them directly or let the server load a profile before startup.

## Environment Loading

The server uses `dotenvy` to hydrate the process environment before reading configuration. Sources are evaluated in order; the first readable file wins:

1. **`ULTRASAFE_ENV_FILE`** - absolute or relative path to a specific `.env` file.

   ```bash
   ULTRASAFE_ENV_FILE=/path/to/custom.env cargo run
   ```

2. **`config/<ULTRASAFE_ENV>.env`** - named profile in the repository's `config/` directory.

   ```bash
   ULTRASAFE_ENV=dev cargo run          # loads config/dev.env if present
   ULTRASAFE_ENV=prod cargo run -- --h3 # loads config/prod.env
   ```

3. **`.env`** in the project root.

If none of the above exists, the server falls back to whatever variables are already present. The chosen file (or the absence of one) is logged on startup.

### Creating a new profile

Copy any existing file under `config/` and customise it:

```bash
cp config/dev.env config/my-lab.env
ULTRASAFE_ENV=my-lab cargo run
```

## Bundled Profiles

These ready-to-edit profiles live under `config/`:

| File             | Use case                                                                 |
| ---------------- | ------------------------------------------------------------------------ |
| `config/dev.env` | Local development defaults: localhost bind, verbose feedback, metrics on. |
| `config/test.env`| Integration or load testing: network bind, mixed feedback, metrics on.    |
| `config/prod.env`| Hardened production example: public bind, minimal feedback, metrics off.  |

Any file ending in `.env` will be picked up by the loader when referenced via `ULTRASAFE_ENV`.

## Production Secrets & Profiles

- Do not commit production `.env` files. Keep them outside the repository (e.g., `/etc/ultrasafe/prod.env`) and point `ULTRASAFE_ENV_FILE` at that path in systemd or the process manager.
- Store high-sensitivity values such as `ULTRASAFE_BAYES_TOKEN` and database paths in the external file and ensure file permissions limit access to the service account.
- For container deployments, inject the same variables via secrets management (Docker secrets, Kubernetes `Secret`, etc.) and set `ULTRASAFE_ENV_FILE` only when a file-based workflow is required.

## Persistence (SQLite)

- Build the server with `--features persistence_sqlite` to include the SQLite backend.
- Enable durable logging by setting `ULTRASAFE_DB_ENABLE=1` and pointing `ULTRASAFE_DB_PATH` at a writable location (e.g., `/var/lib/ultrasafe/attempts.db`).
- The server auto-generates and evolves the schema on startup, but you can pre-create the database with:

  ```bash
  mkdir -p /var/lib/ultrasafe
  sqlite3 /var/lib/ultrasafe/attempts.db < docs/tooling/sqlite-schema.sql
  ```

- Administrative endpoints (`/stats`, `/metrics`, `/reset`, `/round/rotate`) require a bearer token once `ULTRASAFE_ADMIN_TOKEN` is set.
- `ULTRASAFE_DB_RETENTION_DAYS` configures rolling retention; once set, older rows are pruned in small batches (`ULTRASAFE_DB_PRUNE_BATCH`, default `500`) and the WAL is checkpointed to keep disk usage predictable.
- Use the feature-gated exporter to archive data before pruning:

  ```bash
  cargo run --features persistence_sqlite --bin export -- --db /var/lib/ultrasafe/attempts.db --format json --since 1720000000
  ```

  Supported formats are `json` (default JSONL) and `csv`; optional `--since` / `--until` arguments accept UNIX seconds.

## Logging & Metrics

- Choose structured output by exporting `ULTRASAFE_LOG_FORMAT=json`; omit or set to `text` for the default human-readable logs. JSON logs omit span nesting to keep ingestion lightweight.
- `/metrics` exposes Prometheus-compatible counters and gauges. Use the sample scrape job in `docs/tooling/prometheus-scrape.yml` to bootstrap a configuration.
- For synthetic traffic during dashboards/sizing, run `scripts/synthetic-client.py` to stream `/sse` and send random guesses:

  ```bash
  ./scripts/synthetic-client.py --origin http://127.0.0.1:8088 --rate 5
  ```

- Key series:
  - `ultrasafe_http_requests_total{method,path,status}` and `ultrasafe_http_request_duration_seconds_bucket{…}` power request rate and latency dashboards (see `docs/observability/dashboards/ultrasafe-metrics.json`).
  - `ultrasafe_lock_events_total{kind="global|per_ip"}`, `ultrasafe_ip_denied_total`, and `ultrasafe_hmac_failures_total` track defensive actions.
- Suggested SLO guardrails: keep `histogram_quantile(0.95, rate(ultrasafe_http_request_duration_seconds_bucket[5m])) < 0.25` seconds and `histogram_quantile(0.99, ...) < 1` second, while error responses (`status="4xx"`/`"5xx"`) stay below 0.1% of the overall request rate.
- `GET /openapi.json` returns the OpenAPI contract for the JSON and metrics endpoints.

## Feature Toggles

- `ULTRASAFE_FEATURE_EXTENDED_STATS=1` adds trap analytics (hit counts and lock events) to `/stats`.
- `ULTRASAFE_FEATURE_LEADERBOARD=1` exposes `GET /leaderboard` for an at-a-glance win table.
- `ULTRASAFE_FEATURE_GRAPHQL=1` (set via `ULTRASAFE_GRAPHQL_ENABLE`) enables the legacy `/graphql` endpoint when the binary is built with `--features graphql`; disabled by default.

## Network Controls & Integrity

- `ULTRASAFE_IP_ALLOW` / `ULTRASAFE_IP_BLOCK` accept comma-separated IPs or CIDR ranges; allowlist entries take precedence over block rules.
- `ULTRASAFE_TRUSTED_PROXIES` enumerates reverse proxy IPs/CIDRs whose `X-Forwarded-For` headers should be trusted. Connections from any other peer use the socket address instead.
- Call `POST /admin/ip-reload` (admin token required) to reload allow/block lists after updating environment variables.
- `ULTRASAFE_HMAC_ENABLE=1` enforces `X-Signature: sha256=<hex>` HMAC headers on `/event` payloads. Set `ULTRASAFE_HMAC_KEY` to the shared secret used by clients.
- All security toggles default to disabled; enable them per environment and document workflows in runbooks.

When running behind load balancers (e.g., AWS ALB, Cloudflare, NGINX), add their published source ranges to `ULTRASAFE_TRUSTED_PROXIES`. This keeps spoofed `X-Forwarded-For` values from untrusted clients from bypassing IP policy decisions.

## Rate Limiting & Lockouts

- `ULTRASAFE_LOCK_WINDOW`, `ULTRASAFE_LOCK_THRESHOLD`, and `ULTRASAFE_LOCK_DURATION` continue to govern the global lock that protects the game board.
- `ULTRASAFE_PERIP_WINDOW` and `ULTRASAFE_PERIP_THRESHOLD` optionally enforce a per-client sliding window. Set the threshold to `0` (default) to disable; otherwise, the `ULTRASAFE` API responds with the standard locked payload once an individual IP exceeds the configured attempts.
## TLS & Admin Access

- Toggle TLS by setting `ULTRASAFE_TLS_ENABLE=1`. Supply `ULTRASAFE_TLS_CERT_PATH` and `ULTRASAFE_TLS_KEY_PATH` for filesystem certificates, or set `ULTRASAFE_TLS_SELF_SIGNED=1` to generate an ephemeral dev certificate.
- When using the self-signed flow, optionally provide comma-separated hostnames or IPs via `ULTRASAFE_TLS_SELF_SIGNED_HOSTS` (falls back to the configured bind host or `localhost`).
- Protect administrative routes (`/stats`, `/metrics`, `/reset`) by setting `ULTRASAFE_ADMIN_TOKEN` to a shared secret. Clients must send `Authorization: Bearer <token>` to access those endpoints.
- Example curl invocation against an HTTPS server with admin token enabled:

```bash
curl -k https://127.0.0.1:8443/stats \
  -H "Authorization: Bearer $ULTRASAFE_ADMIN_TOKEN"
```

## Environment Variables

| Variable | Default | Description |
| -------- | ------- | ----------- |
| `ULTRASAFE_ENV_FILE` | (unset) | Path to an explicit `.env` file to load before anything else. |
| `ULTRASAFE_ENV` | (unset) | Profile name resolved to `config/<value>.env`. |
| `ULTRASAFE_HOST` | `127.0.0.1` | Listen address for the HTTP server. |
| `ULTRASAFE_PORT` | `8088` | TCP port for HTTP/1.1 and WS endpoints. |
| `ULTRASAFE_WS_PATH` | `/ws` | WebSocket upgrade path. |
| `ULTRASAFE_ALLOWED_ORIGINS` | *(empty)* | Comma-separated CORS allow list; entries must be `http(s)://host[:port]` or a single `*`. |
| `ULTRASAFE_PIN` | (unset) | Fixed PIN for the round; omit to randomise every round. |
| `ULTRASAFE_PIN_MIN` | `4` | Minimum PIN length in digits. |
| `ULTRASAFE_PIN_MAX` | `6` | Maximum PIN length in digits. |
| `ULTRASAFE_LOCK_WINDOW` | `5` | Sliding window (seconds) for lockout calculations. |
| `ULTRASAFE_LOCK_THRESHOLD` | `80` | Number of attempts allowed inside the window. |
| `ULTRASAFE_LOCK_DURATION` | `10` | Lockout duration in seconds once the threshold is hit. |
| `ULTRASAFE_PERIP_WINDOW` | `60` | Sliding window (seconds) for the per-IP limiter. |
| `ULTRASAFE_PERIP_THRESHOLD` | `0` | Attempts allowed per IP within the window (`0` disables). |
| `ULTRASAFE_TRAPS` | `0000,1234,1111` | Comma-separated list of trap PINs that trigger lockdown feedback. |
| `ULTRASAFE_ROUND_COOLDOWN` | `5` | Cooldown (seconds) after a win before the next round can start. |
| `ULTRASAFE_DB_ENABLE` | `false` | Enable SQLite persistence (requires build with `--features persistence_sqlite`). |
| `ULTRASAFE_DB_PATH` | (unset) | Path to the SQLite database file used when persistence is enabled. |
| `ULTRASAFE_DB_RETENTION_DAYS` | `0` | Retention horizon for SQLite data (0 disables pruning). |
| `ULTRASAFE_DB_PRUNE_BATCH` | `500` | Number of inserts between retention sweeps; must be > 0. |
| `ULTRASAFE_LOG_FORMAT` | `text` | Log output format: `text` (default) or `json`. |
| `ULTRASAFE_FEATURE_EXTENDED_STATS` | `false` | Include trap hit and lock event analytics in `/stats`. |
| `ULTRASAFE_FEATURE_LEADERBOARD` | `false` | Enable the `/leaderboard` API endpoint. |
| `ULTRASAFE_IP_ALLOW` | *(empty)* | Comma-separated IPs/CIDR ranges allowed to access the server. |
| `ULTRASAFE_IP_BLOCK` | *(empty)* | Comma-separated IPs/CIDR ranges denied when not explicitly allowed. |
| `ULTRASAFE_TRUSTED_PROXIES` | *(empty)* | Reverse proxy IPs/CIDRs allowed to supply trusted `X-Forwarded-For` headers. |
| `ULTRASAFE_HMAC_ENABLE` | `false` | Require HMAC signatures on `/event` payloads. |
| `ULTRASAFE_HMAC_KEY` | (unset) | Shared secret for HMAC validation. |
| `ULTRASAFE_GRAPHQL_ENABLE` | `false` | Serve the legacy `/graphql` endpoint (disabled by default). |
| `ULTRASAFE_TLS_ENABLE` | `false` | Enable HTTPS listener using Rustls. |
| `ULTRASAFE_TLS_CERT_PATH` | (unset) | Path to PEM-encoded certificate for TLS mode. |
| `ULTRASAFE_TLS_KEY_PATH` | (unset) | Path to PEM-encoded private key for TLS mode. |
| `ULTRASAFE_TLS_SELF_SIGNED` | `false` | Generate an in-memory self-signed certificate for local development. |
| `ULTRASAFE_TLS_SELF_SIGNED_HOSTS` | *(empty)* | Optional comma-separated hostnames/IPs for the self-signed certificate SAN list. |
| `ULTRASAFE_ADMIN_TOKEN` | (unset) | Bearer token required to access `/stats`, `/metrics`, `/reset`, and `/round/rotate` when set. |
| `ULTRASAFE_ENABLE_H3` | `false` | Enable experimental HTTP/3 endpoint (requires `--features h3`). |
| `ULTRASAFE_H3_HOST` | `127.0.0.1` | Bind host for the HTTP/3 listener. |
| `ULTRASAFE_H3_PORT` | `8443` | Port for HTTP/3. |
| `ULTRASAFE_FEEDBACK_HIGHER_LOWER` | `false` | Emit higher/lower hints. |
| `ULTRASAFE_FEEDBACK_BULLS_COWS` | `false` | Emit bulls/cows hints. |
| `ULTRASAFE_BAYES_ENABLE` | `false` | Enable the Bayesian assistant endpoint. |
| `ULTRASAFE_BAYES_TOKEN` | (unset) | Required bearer token when the Bayes endpoint is enabled. |
| `ULTRASAFE_BAYES_RATE_LIMIT` | `30` | Requests allowed per rate window for Bayes updates. |
| `ULTRASAFE_BAYES_RATE_WINDOW` | `60` | Bayes rate limiting window in seconds. |
| `ULTRASAFE_METRICS_GAME` | `false` | Enable the `/metrics/game` Prometheus endpoint. |

Values are read once during startup. Update the environment file and restart the process when changes are needed.
