# Production Launch Checklist

## 1. Preflight

- [ ] Confirm latest `main` merged into release branch.
- [ ] Run `./scripts/check.sh` locally and ensure CI is green.
- [ ] Review `docs/milestone-log.md` for outstanding follow-ups.
- [ ] Ensure `config/prod.env` reflects production overrides (host, TLS, admin token).

## 2. Staging Dry Run

1. Build image: `./scripts/docker-build.sh ultrasafe:staging`.
2. Deploy to staging using the Docker run instructions from `docs/deployment/README.md`.
3. Execute:
   - `loadtest/hammer.py --origin https://staging.example --duration 60 --concurrency 20 --rate 8`
   - `scripts/synthetic-client.py --origin https://staging.example --rate 2`
4. Validate:
   - `/stats` reflects expected lockouts and resets.
   - Prometheus scrape succeeds using `docs/tooling/prometheus-scrape.yml`.
   - Logs satisfy observability requirements (`ULTRASAFE_LOG_FORMAT=json`).

Document staging metrics (per-minute rates, lockouts, CPU) in the release ticket.

## 3. Secrets & Credentials

- [ ] Rotate `ULTRASAFE_ADMIN_TOKEN` and update deployment manifests.
- [ ] If Bayes endpoint enabled, rotate `ULTRASAFE_BAYES_TOKEN`.
- [ ] Store secrets in vault/systemd drop-in files; verify file permissions (`600`).

## 4. Backups & Snapshots

- Persistence enabled (`ULTRASAFE_DB_ENABLE=1`)?
  - [ ] Ensure `/data` volume backed by snapshots (e.g., nightly snapshot job).
  - [ ] Capture ad-hoc backup: `sqlite3 /data/attempts.db "VACUUM;"` followed by copy to object storage.
- [ ] Record backup location and retention policy in ops wiki.

## 5. Launch Day Procedure

1. Stop legacy instance (if any).
2. Deploy new container:

   ```bash
   docker run -d --restart=always \
     -p 8088:8088 \
     --env-file /etc/ultrasafe.env \
     -v /var/lib/ultrasafe:/data \
     --name ultrasafe ultrasafe:latest
   ```

3. Verify health:
   - `curl http://localhost:8088/health`
   - `curl http://localhost:8088/stats | jq '.round, .per_minute'`
   - `loadtest/hammer.py --origin http://localhost:8088 --duration 30 --concurrency 10 --rate 4`

4. Announce availability to stakeholders.

## 6. Post-Launch Monitoring

- [ ] Grafana dashboard receiving metrics.
- [ ] Alerts configured for lockouts > threshold, error rates, CPU spikes.
- [ ] Schedule weekly review of `docs/milestone-log.md` to capture new tasks.

## 7. Rollback Plan

- Keep last known-good Docker image tag accessible.
- Document rollback command:

```bash
docker service update --image ultrasafe:<previous-tag> ultrasafe
```

- Ensure database snapshot prior to launch is retained until stability confirmed.

This runbook should be updated whenever deployment tooling or infrastructure architecture changes.
