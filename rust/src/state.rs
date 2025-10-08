//! Game state and helpers for UltraSafe (Rust)
//! - In-memory state behind RwLock
//! - Round lifecycle, normalization, attempt processing
//! - Broadcasts SSE frames via a tokio broadcast channel

use std::{
    collections::{HashMap, HashSet, VecDeque},
    net::IpAddr,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::Result;
use dashmap::DashMap;
use ipnet::IpNet;
use rand::Rng;
use serde::{Deserialize, Serialize};
use tokio::{
    sync::{broadcast, RwLock},
    time::sleep,
};

use prometheus::{
    Encoder, Gauge, HistogramOpts, HistogramVec, IntCounter, IntCounterVec, IntGauge, Opts,
    Registry, TextEncoder,
};
use tracing::{error, info};

use crate::security::{load_ip_policy_from_env, IpPolicy};
#[cfg(feature = "persistence_sqlite")]
use crate::storage::{AttemptRecord, SqliteStore};

#[derive(Clone)]
pub struct Config {
    pub host: String,
    pub port: u16,
    pub ws_path: String,
    pub allowed_origins: Vec<String>,

    pub pin_env: Option<String>,
    pub pin_min: usize,
    pub pin_max: usize,
    pub lock_window: i64,
    pub lock_threshold: usize,
    pub lock_duration: i64,
    pub per_ip_window: i64,
    pub per_ip_threshold: usize,
    pub traps_raw: String,
    pub round_cooldown: i64,

    pub enable_h3: bool,
    #[cfg_attr(not(feature = "h3"), allow(dead_code))]
    pub h3_host: String,
    #[cfg_attr(not(feature = "h3"), allow(dead_code))]
    pub h3_port: u16,

    pub tls_enable: bool,
    pub tls_cert_path: Option<String>,
    pub tls_key_path: Option<String>,
    pub tls_self_signed: bool,
    pub tls_self_signed_hosts: Vec<String>,
    pub admin_token: Option<String>,

    pub feedback_higher_lower: bool,
    pub feedback_bulls_cows: bool,
    pub enable_bayes_endpoint: bool,
    pub bayes_token: Option<String>,
    pub bayes_rate_limit: usize,
    pub bayes_rate_window: i64,
    pub enable_metrics_game: bool,
    #[cfg_attr(not(feature = "persistence_sqlite"), allow(dead_code))]
    pub sqlite_enable: bool,
    pub sqlite_path: Option<String>,
    pub sqlite_retention_days: u32,
    pub sqlite_prune_batch: u32,
    pub feature_extended_stats: bool,
    pub feature_leaderboard_api: bool,
    pub ip_allow: Vec<IpNet>,
    pub ip_block: Vec<IpNet>,
    pub trusted_proxies: Vec<IpNet>,
    pub hmac_enable: bool,
    pub hmac_key: Option<Vec<u8>>,
    pub feature_graphql_enable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Event {
    pub id: u64,
    pub ts: i64,
    pub ip: String,
    pub ok: bool,
    pub msg: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ua: Option<String>,
    pub method: String,
    pub proto: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub blocked: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub too_low: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub too_high: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bulls: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cows: Option<u8>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Winner {
    pub ip: String,
    pub ts: i64,
    pub attempts: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LeaderRec {
    pub wins: u64,
    pub best_attempts: Option<u64>,
    pub last_win_ts: i64,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct GuessResponse {
    pub ok: bool,
    pub msg: String,
    pub round: u64,
    pub cracked: bool,
    pub locked: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub too_low: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub too_high: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bulls: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cows: Option<u8>,
}

#[derive(Debug, Clone)]
pub struct BayesSpace {
    pin_len: usize,
    possible: Vec<bool>,
    remaining: u32,
    low: u32,
    high: u32,
    last_update_ts: i64,
}

impl BayesSpace {
    fn new(pin_len: usize, now: i64) -> Self {
        let size = 10usize.pow(pin_len as u32).max(1);
        let remaining = size as u32;
        Self {
            pin_len,
            possible: vec![true; size],
            remaining,
            low: 0,
            high: remaining.saturating_sub(1),
            last_update_ts: now,
        }
    }

    fn apply(&mut self, guess_digits: &str, response: &GuessResponse, now: i64) {
        if guess_digits.len() != self.pin_len {
            return;
        }
        let guess_idx = match guess_digits.parse::<u32>() {
            Ok(v) => v,
            Err(_) => return,
        };

        if response.ok {
            for slot in &mut self.possible {
                *slot = false;
            }
            let idx = guess_idx as usize;
            if idx < self.possible.len() {
                self.possible[idx] = true;
                self.remaining = 1;
                self.low = guess_idx;
                self.high = guess_idx;
            } else {
                self.remaining = 0;
                self.low = 0;
                self.high = 0;
            }
            self.last_update_ts = now;
            return;
        }

        self.remove_candidate(guess_idx);

        if response.too_low == Some(true) {
            self.remove_leq(guess_idx);
        }
        if response.too_high == Some(true) {
            self.remove_geq(guess_idx);
        }

        if response.bulls.is_some() || response.cows.is_some() {
            let bulls = response.bulls;
            let cows = response.cows;
            self.filter_bulls_cows(guess_digits.as_bytes(), bulls, cows);
        }

        self.sync_bounds();
        self.last_update_ts = now;
    }

    fn remove_candidate(&mut self, idx: u32) {
        let index = idx as usize;
        if index >= self.possible.len() {
            return;
        }
        if self.possible[index] {
            self.possible[index] = false;
            self.remaining = self.remaining.saturating_sub(1);
        }
    }

    fn remove_leq(&mut self, value: u32) {
        if self.remaining == 0 {
            return;
        }
        let upper = value.min(self.high) as usize;
        for idx in 0..=upper {
            self.remove_candidate(idx as u32);
        }
    }

    fn remove_geq(&mut self, value: u32) {
        if self.remaining == 0 {
            return;
        }
        let lower = value as usize;
        let upper = self.high as usize;
        if lower > upper {
            return;
        }
        for idx in lower..=upper {
            self.remove_candidate(idx as u32);
        }
    }

    fn filter_bulls_cows(&mut self, guess_bytes: &[u8], bulls: Option<u8>, cows: Option<u8>) {
        if bulls.is_none() && cows.is_none() {
            return;
        }

        let mut digits = vec![b'0'; self.pin_len];
        for (idx, slot) in self.possible.iter_mut().enumerate() {
            if !*slot {
                continue;
            }
            write_digits(idx as u32, &mut digits);
            let (cb, cc) = calc_bulls_cows_bytes(&digits, guess_bytes);
            if bulls.map(|b| b != cb).unwrap_or(false) || cows.map(|c| c != cc).unwrap_or(false) {
                *slot = false;
                self.remaining = self.remaining.saturating_sub(1);
            }
        }
    }

    fn sync_bounds(&mut self) {
        while self.low <= self.high {
            if self.is_available(self.low) {
                break;
            }
            if self.low == u32::MAX {
                break;
            }
            self.low = self.low.saturating_add(1);
        }

        while self.high >= self.low {
            if self.is_available(self.high) {
                break;
            }
            if self.high == 0 {
                break;
            }
            self.high = self.high.saturating_sub(1);
        }
    }

    fn is_available(&self, value: u32) -> bool {
        let idx = value as usize;
        idx < self.possible.len() && self.possible[idx]
    }

    fn entropy_bits(&self) -> f64 {
        if self.remaining == 0 {
            0.0
        } else {
            (self.remaining as f64).log2()
        }
    }

    fn samples(&self, limit: usize) -> Vec<String> {
        if self.remaining == 0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut idx = self.low as usize;
        while idx < self.possible.len() && out.len() < limit {
            if self.possible[idx] {
                out.push(format!("{:0width$}", idx, width = self.pin_len));
            }
            idx += 1;
        }
        out
    }
}

struct GameMetrics {
    registry: Registry,
    guesses_total: IntCounter,
    guesses_round: IntGauge,
    current_round: IntGauge,
    pin_entropy_bits: Gauge,
    remaining_candidates: IntGauge,
    lock_events: IntCounterVec,
    http_requests: IntCounterVec,
    http_latency: HistogramVec,
    ip_denied_total: IntCounter,
    hmac_failures_total: IntCounter,
}

impl GameMetrics {
    fn new() -> Result<Self, prometheus::Error> {
        let registry = Registry::new_custom(Some("ultrasafe".into()), None)?;

        let guesses_total = IntCounter::with_opts(Opts::new(
            "guesses_total",
            "Total guesses submitted across rounds",
        ))?;
        registry.register(Box::new(guesses_total.clone()))?;

        let guesses_round = IntGauge::with_opts(Opts::new(
            "guesses_current_round",
            "Guesses made in the active round",
        ))?;
        registry.register(Box::new(guesses_round.clone()))?;

        let current_round =
            IntGauge::with_opts(Opts::new("current_round", "Current round number"))?;
        registry.register(Box::new(current_round.clone()))?;

        let pin_entropy_bits = Gauge::with_opts(Opts::new(
            "pin_entropy_bits",
            "Estimated entropy of remaining candidates (bits)",
        ))?;
        registry.register(Box::new(pin_entropy_bits.clone()))?;

        let remaining_candidates = IntGauge::with_opts(Opts::new(
            "remaining_candidates",
            "Number of remaining candidate PINs",
        ))?;
        registry.register(Box::new(remaining_candidates.clone()))?;

        let lock_events = IntCounterVec::new(
            Opts::new(
                "lock_events_total",
                "Total lock events triggered, labeled by source",
            ),
            &["kind"],
        )?;
        registry.register(Box::new(lock_events.clone()))?;

        let http_requests = IntCounterVec::new(
            Opts::new(
                "http_requests_total",
                "Total HTTP requests handled by method, path, and status",
            ),
            &["method", "path", "status"],
        )?;
        registry.register(Box::new(http_requests.clone()))?;

        let mut latency_opts = HistogramOpts::new(
            "http_request_duration_seconds",
            "Latency of HTTP requests handled by UltraSafe",
        );
        latency_opts.buckets = vec![0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0];
        let http_latency = HistogramVec::new(latency_opts, &["method", "path", "status"])?;
        registry.register(Box::new(http_latency.clone()))?;

        let ip_denied_total = IntCounter::with_opts(Opts::new(
            "ip_denied_total",
            "Total requests denied by IP policy",
        ))?;
        registry.register(Box::new(ip_denied_total.clone()))?;

        let hmac_failures_total = IntCounter::with_opts(Opts::new(
            "hmac_failures_total",
            "Total HMAC validation failures",
        ))?;
        registry.register(Box::new(hmac_failures_total.clone()))?;

        guesses_round.set(0);
        current_round.set(0);
        pin_entropy_bits.set(0.0);
        remaining_candidates.set(0);

        Ok(Self {
            registry,
            guesses_total,
            guesses_round,
            current_round,
            pin_entropy_bits,
            remaining_candidates,
            lock_events,
            http_requests,
            http_latency,
            ip_denied_total,
            hmac_failures_total,
        })
    }

    fn observe_round_start(&self, round: u64, remaining: Option<u32>, entropy_bits: Option<f64>) {
        self.current_round.set(round as i64);
        self.guesses_round.set(0);
        if let Some(rem) = remaining {
            self.remaining_candidates.set(rem as i64);
        }
        if let Some(ent) = entropy_bits {
            self.pin_entropy_bits.set(ent);
        }
    }

    fn observe_guess(&self, round: u64, remaining: Option<u32>, entropy_bits: Option<f64>) {
        self.current_round.set(round as i64);
        self.guesses_total.inc();
        self.guesses_round.inc();
        if let Some(rem) = remaining {
            self.remaining_candidates.set(rem as i64);
        }
        if let Some(ent) = entropy_bits {
            self.pin_entropy_bits.set(ent);
        }
    }

    fn observe_lock(&self, kind: &str) {
        self.lock_events.with_label_values(&[kind]).inc();
    }

    fn observe_http_request(&self, method: &str, path: &str, status: u16, latency: Duration) {
        let status_label = status.to_string();
        let labels = [method, path, status_label.as_str()];
        self.http_requests.with_label_values(&labels).inc();
        self.http_latency
            .with_label_values(&labels)
            .observe(latency.as_secs_f64());
    }

    fn observe_ip_denied(&self) {
        self.ip_denied_total.inc();
    }

    fn observe_hmac_failure(&self) {
        self.hmac_failures_total.inc();
    }

    fn gather(&self) -> Option<String> {
        let mut buffer = Vec::new();
        let encoder = TextEncoder::new();
        let families = self.registry.gather();
        encoder.encode(&families, &mut buffer).ok()?;
        String::from_utf8(buffer).ok()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CircuitBreakerState {
    Closed,
    Open,
}

#[derive(Debug, Clone)]
pub struct CircuitBreaker {
    pub state: CircuitBreakerState,
    pub consecutive_failures: u32,
    pub open_until: i64,
}

impl Default for CircuitBreaker {
    fn default() -> Self {
        Self {
            state: CircuitBreakerState::Closed,
            consecutive_failures: 0,
            open_until: 0,
        }
    }
}

#[derive(Debug, Default)]
pub struct GameState {
    pub round: u64,
    pub secret_pin: String,
    pub cracked: bool,
    pub winner: Option<Winner>,

    pub attempts_total: u64,
    pub success_total: u64,
    pub by_ip: DashMap<String, u64>,
    pub by_msg: HashMap<String, u64>,
    pub by_method: HashMap<String, u64>,
    pub events: VecDeque<Event>, // capped 1000
    pub lock_until: i64,
    pub traps: HashSet<String>,
    pub rate_window: VecDeque<i64>,
    pub per_ip_windows: DashMap<String, VecDeque<i64>>,
    pub leaderboard: HashMap<String, LeaderRec>,
    pub trap_hits: HashMap<String, u64>,
    pub lock_events: u64,

    pub next_id: u64,
    pub bayes_space: Option<BayesSpace>,
    pub bayes_rate_window: VecDeque<i64>,
    pub circuit_breaker: CircuitBreaker,
}

impl GameState {
    fn register_per_ip_attempt(&self, ip: &str, now: i64, threshold: usize, window: i64) -> bool {
        if threshold == 0 || window <= 0 {
            return false;
        }

        let mut entry = self.per_ip_windows.entry(ip.to_string()).or_default();
        entry.push_back(now);
        let cutoff = now - window;
        while let Some(&ts) = entry.front() {
            if ts < cutoff {
                entry.pop_front();
            } else {
                break;
            }
        }
        while entry.len() > threshold.saturating_add(1) {
            entry.pop_front();
        }
        entry.len() > threshold
    }
}

#[derive(Clone)]
pub struct App {
    pub cfg: Arc<Config>,
    pub state: Arc<RwLock<GameState>>,
    pub tx: broadcast::Sender<SseFrame>,
    metrics: Option<Arc<GameMetrics>>,
    #[cfg(feature = "persistence_sqlite")]
    pub store: Option<SqliteStore>,
    pub ip_policy: Arc<RwLock<IpPolicy>>,
}

#[derive(Clone, Debug)]
pub struct SseFrame {
    pub event: &'static str,
    pub json: String,
}

pub fn now_ts() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::from_secs(0))
        .as_secs() as i64
}

#[derive(Debug, Serialize)]
pub struct BayesSnapshot {
    pub round: u64,
    pub pin_len: usize,
    pub remaining: u32,
    pub entropy_bits: f64,
    pub samples: Vec<String>,
    pub last_update_ts: i64,
}

impl App {
    pub fn new(cfg: Config) -> Self {
        let (tx, _rx) = broadcast::channel(1024);
        #[cfg(feature = "persistence_sqlite")]
        let retention_seconds = if cfg.sqlite_retention_days > 0 {
            Some((cfg.sqlite_retention_days as i64).saturating_mul(86_400))
        } else {
            None
        };
        #[cfg(feature = "persistence_sqlite")]
        let prune_stride = cfg.sqlite_prune_batch.max(1) as usize;
        #[cfg(feature = "persistence_sqlite")]
        let store = if cfg.sqlite_enable {
            cfg.sqlite_path.as_ref().and_then(|path| {
                match SqliteStore::new(path.as_str(), retention_seconds, prune_stride) {
                    Ok(db) => Some(db),
                    Err(err) => {
                        error!(path = %path, ?err, "failed to open sqlite store");
                        None
                    }
                }
            })
        } else {
            None
        };

        let ip_policy = IpPolicy::new(cfg.ip_allow.clone(), cfg.ip_block.clone());

        let metrics = if cfg.enable_metrics_game {
            match GameMetrics::new() {
                Ok(m) => Some(Arc::new(m)),
                Err(err) => {
                    error!(?err, "failed to initialise metrics registry");
                    None
                }
            }
        } else {
            None
        };

        Self {
            cfg: Arc::new(cfg),
            state: Arc::new(RwLock::new(GameState::default())),
            tx,
            metrics,
            #[cfg(feature = "persistence_sqlite")]
            store,
            ip_policy: Arc::new(RwLock::new(ip_policy)),
        }
    }

    pub async fn start_round(&self) {
        let now = now_ts();
        let mut st = self.state.write().await;
        st.round += 1;
        st.cracked = false;
        st.winner = None;
        st.lock_until = 0;
        st.rate_window.clear();
        // choose secret
        st.secret_pin = choose_secret(self.cfg.pin_env.clone(), self.cfg.pin_min, self.cfg.pin_max);
        // rebuild traps
        st.traps = build_traps(&self.cfg.traps_raw, st.secret_pin.len());
        let pin_len = st.secret_pin.len();
        if self.cfg.enable_bayes_endpoint {
            st.bayes_space = Some(BayesSpace::new(pin_len, now));
        } else {
            st.bayes_space = None;
        }
        st.bayes_rate_window.clear();
        let round_no = st.round;
        drop(st);
        if let Some(metrics) = &self.metrics {
            let total = 10u32.saturating_pow(pin_len as u32);
            let entropy = (total as f64).log2();
            metrics.observe_round_start(round_no, Some(total), Some(entropy));
        }
        // Announce round
        let payload = serde_json::json!({ "type":"round", "ts": now_ts(), "data": {"round": round_no, "pin_len": pin_len} });
        if let Some(json) = serialize_json(&payload, "round event") {
            let _ = self.tx.send(SseFrame {
                event: "round",
                json,
            });
        }
        info!(round = round_no, pin_len, "round armed");
    }

    pub async fn stats_json(&self) -> serde_json::Value {
        let st = self.state.read().await;
        // top lists
        let mut top_ips: Vec<(String, u64)> = st
            .by_ip
            .iter()
            .map(|e| (e.key().clone(), *e.value()))
            .collect();
        top_ips.sort_by(|a, b| b.1.cmp(&a.1));
        top_ips.truncate(10);
        let mut top_vecs: Vec<(String, u64)> =
            st.by_msg.iter().map(|(k, v)| (k.clone(), *v)).collect();
        top_vecs.sort_by(|a, b| b.1.cmp(&a.1));
        top_vecs.truncate(10);
        let mut top_methods: Vec<(String, u64)> =
            st.by_method.iter().map(|(k, v)| (k.clone(), *v)).collect();
        top_methods.sort_by(|a, b| b.1.cmp(&a.1));
        top_methods.truncate(10);
        // recent
        let recent: Vec<Event> = st.events.iter().take(50).cloned().collect();
        // per_minute
        let cutoff = now_ts() - 60;
        let per_minute: usize = st
            .events
            .iter()
            .take_while(|_| true)
            .filter(|e| e.ts >= cutoff)
            .count();
        // leaderboard top 10
        let mut lb: Vec<(String, LeaderRec)> = st
            .leaderboard
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        lb.sort_by(|a, b| {
            let (aw, bw) = (a.1.wins, b.1.wins);
            if bw != aw {
                return bw.cmp(&aw);
            }
            let ab = a.1.best_attempts.unwrap_or(u64::MAX);
            let bb = b.1.best_attempts.unwrap_or(u64::MAX);
            ab.cmp(&bb)
        });
        lb.truncate(10);
        let mut trap_hits_sorted: Vec<(String, u64)> =
            st.trap_hits.iter().map(|(k, v)| (k.clone(), *v)).collect();
        trap_hits_sorted.sort_by(|a, b| b.1.cmp(&a.1));
        trap_hits_sorted.truncate(10);
        let bayes_summary = st.bayes_space.as_ref().map(|space| {
            serde_json::json!({
                "remaining": space.remaining,
                "entropy_bits": space.entropy_bits(),
                "samples": space.samples(5),
                "last_update_ts": space.last_update_ts,
            })
        });
        let mut stats = serde_json::json!({
            "attempts_total": st.attempts_total,
            "success_total": st.success_total,
            "unique_ips": st.by_ip.len(),
            "top_ips": top_ips.into_iter().map(|(k,v)| serde_json::json!([k, v])).collect::<Vec<_>>(),
            "top_vectors": top_vecs.into_iter().map(|(k,v)| serde_json::json!([k, v])).collect::<Vec<_>>(),
            "top_methods": top_methods.into_iter().map(|(k,v)| serde_json::json!([k, v])).collect::<Vec<_>>(),
            "total": st.attempts_total,
            "per_minute": per_minute,
            "recent": recent,
            "round": st.round,
            "pin_len": st.secret_pin.len(),
            "cracked": st.cracked,
            "winner_ip": st.winner.as_ref().map(|w| w.ip.clone()),
            "winner_ts": st.winner.as_ref().map(|w| w.ts),
            "attempts_to_solve": st.winner.as_ref().map(|w| w.attempts),
            "lock_until": st.lock_until,
            "leaderboard": lb.into_iter().map(|(ip,rec)| serde_json::json!([ip, rec.wins, rec.best_attempts])).collect::<Vec<_>>(),
            "bayes": bayes_summary
        });
        if self.cfg.feature_extended_stats {
            if let Some(obj) = stats.as_object_mut() {
                obj.insert(
                    "trap_hits".to_string(),
                    serde_json::json!(trap_hits_sorted
                        .into_iter()
                        .map(|(k, v)| serde_json::json!([k, v]))
                        .collect::<Vec<_>>()),
                );
                obj.insert("lock_events".to_string(), serde_json::json!(st.lock_events));
            }
        }
        stats
    }

    pub async fn publish_stats(&self) {
        let snap = self.stats_json().await;
        let payload = serde_json::json!({"type":"stats","ts": now_ts(),"data": snap});
        if let Some(json) = serialize_json(&payload, "stats event") {
            let _ = self.tx.send(SseFrame {
                event: "stats",
                json,
            });
        }
    }

    pub async fn reload_ip_policy(&self) -> Result<(usize, usize)> {
        let policy = load_ip_policy_from_env()?;
        let allow = policy.allow_len();
        let block = policy.block_len();
        let mut guard = self.ip_policy.write().await;
        *guard = policy;
        Ok((allow, block))
    }

    pub async fn check_ip_allowed(&self, ip: IpAddr) -> bool {
        let guard = self.ip_policy.read().await;
        guard.check(ip)
    }

    pub async fn bayes_snapshot(&self) -> Option<BayesSnapshot> {
        if !self.cfg.enable_bayes_endpoint {
            return None;
        }
        let st = self.state.read().await;
        let space = st.bayes_space.as_ref()?;
        Some(BayesSnapshot {
            round: st.round,
            pin_len: space.pin_len,
            remaining: space.remaining,
            entropy_bits: space.entropy_bits(),
            samples: space.samples(10),
            last_update_ts: space.last_update_ts,
        })
    }

    pub async fn consume_bayes_quota(&self, now: i64) -> bool {
        if !self.cfg.enable_bayes_endpoint {
            return true;
        }
        if self.cfg.bayes_rate_limit == 0 {
            return true;
        }
        let mut st = self.state.write().await;
        st.bayes_rate_window.push_back(now);
        let cutoff = now - self.cfg.bayes_rate_window;
        while let Some(&ts) = st.bayes_rate_window.front() {
            if ts < cutoff {
                st.bayes_rate_window.pop_front();
            } else {
                break;
            }
        }
        while st.bayes_rate_window.len() > self.cfg.bayes_rate_limit.saturating_add(1) {
            st.bayes_rate_window.pop_front();
        }
        st.bayes_rate_window.len() <= self.cfg.bayes_rate_limit
    }

    pub fn gather_metrics(&self) -> Option<String> {
        self.metrics.as_ref().and_then(|m| m.gather())
    }

    pub fn record_http_request(&self, method: &str, path: &str, status: u16, latency: Duration) {
        if let Some(metrics) = &self.metrics {
            metrics.observe_http_request(method, path, status, latency);
        }
    }

    pub fn record_ip_denied(&self) {
        if let Some(metrics) = &self.metrics {
            metrics.observe_ip_denied();
        }
    }

    pub fn record_hmac_failure(&self) {
        if let Some(metrics) = &self.metrics {
            metrics.observe_hmac_failure();
        }
    }

    fn compute_bulls_cows(&self, secret: &str, guess: &str) -> (u8, u8) {
        if secret.len() != guess.len() {
            return (0, 0);
        }

        if !secret.chars().all(|c| c.is_ascii_digit()) || !guess.chars().all(|c| c.is_ascii_digit())
        {
            return (0, 0);
        }

        calc_bulls_cows_bytes(secret.as_bytes(), guess.as_bytes())
    }

    pub async fn process_attempt(
        &self,
        ip: String,
        raw_msg: String,
        method: &str,
        ua: Option<String>,
        proto: &str,
        port: Option<u16>,
    ) -> GuessResponse {
        let now = now_ts();
        let metrics = self.metrics.clone();
        let mut st = self.state.write().await;

        let round = st.round;
        let secret_pin = st.secret_pin.clone();
        let pin_len = secret_pin.len().max(1);
        let cracked_before = st.cracked;
        let msg = normalize_msg(&raw_msg, pin_len);

        if st.circuit_breaker.state == CircuitBreakerState::Open {
            if now < st.circuit_breaker.open_until {
                return GuessResponse {
                    ok: false,
                    msg: msg.clone(),
                    round,
                    cracked: cracked_before,
                    locked: true,
                    too_low: None,
                    too_high: None,
                    bulls: None,
                    cows: None,
                };
            } else {
                st.circuit_breaker.state = CircuitBreakerState::Closed;
                st.circuit_breaker.consecutive_failures = 0;
            }
        }

        let per_ip_locked =
            st.register_per_ip_attempt(&ip, now, self.cfg.per_ip_threshold, self.cfg.per_ip_window);
        let locked = (st.lock_until > 0 && now < st.lock_until) || per_ip_locked;

        let mut response = GuessResponse {
            ok: false,
            msg: msg.clone(),
            round,
            cracked: cracked_before,
            locked,
            too_low: None,
            too_high: None,
            bulls: None,
            cows: None,
        };

        if locked {
            if per_ip_locked {
                if let Some(metrics) = &metrics {
                    metrics.observe_lock("per_ip");
                }
            }
            st.next_id += 1;
            let evt = Event {
                id: st.next_id,
                ts: now,
                ip: ip.clone(),
                ok: false,
                msg: msg.clone(),
                ua,
                method: method.to_string(),
                proto: proto.to_string(),
                port,
                blocked: true,
                too_low: None,
                too_high: None,
                bulls: None,
                cows: None,
            };
            record_event(&mut st, &evt);
            if self.cfg.feature_extended_stats {
                st.lock_events = st.lock_events.saturating_add(1);
                if st.traps.contains(&evt.msg) {
                    *st.trap_hits.entry(evt.msg.clone()).or_default() += 1;
                }
            }
            let _ = self.publish_message(evt.clone()).await;
            #[cfg(feature = "persistence_sqlite")]
            self.persist_attempt(&evt, &response, &mut st);
            return response;
        }

        if self.cfg.feedback_higher_lower {
            if let (Some(secret_val), Some(guess_val)) =
                (parse_pin_value(&secret_pin), parse_pin_value(&msg))
            {
                match guess_val.cmp(&secret_val) {
                    std::cmp::Ordering::Less => {
                        response.too_low = Some(true);
                        response.too_high = Some(false);
                    }
                    std::cmp::Ordering::Greater => {
                        response.too_low = Some(false);
                        response.too_high = Some(true);
                    }
                    std::cmp::Ordering::Equal => {
                        response.too_low = Some(false);
                        response.too_high = Some(false);
                    }
                }
            }
        }

        if self.cfg.feedback_bulls_cows {
            if let Some(guess_digits) = pin_digits(&msg) {
                let (bulls, cows) = self.compute_bulls_cows(&secret_pin, guess_digits);
                response.bulls = Some(bulls);
                response.cows = Some(cows);
            }
        }

        let mut trap_payload: Option<serde_json::Value> = None;
        let mut winner_ip: Option<String> = None;
        let mut attempts_to_solve: u64 = 0;
        let mut first_win = false;
        let mut bayes_snapshot: Option<(u32, f64)> = None;

        let ok = msg == format!("PIN {}", st.secret_pin);
        st.next_id += 1;
        let evt = Event {
            id: st.next_id,
            ts: now,
            ip: ip.clone(),
            ok,
            msg: msg.clone(),
            ua: ua.clone(),
            method: method.to_string(),
            proto: proto.to_string(),
            port,
            blocked: false,
            too_low: response.too_low,
            too_high: response.too_high,
            bulls: response.bulls,
            cows: response.cows,
        };
        record_event(&mut st, &evt);
        if self.cfg.feature_extended_stats && st.traps.contains(&evt.msg) {
            *st.trap_hits.entry(evt.msg.clone()).or_default() += 1;
        }
        if st.traps.contains(&evt.msg) {
            trap_payload = Some(
                serde_json::json!({"type":"trap","ts": now, "data": {"ip": ip.clone(), "msg": msg.clone()}}),
            );
        }

        if let Some(space) = st.bayes_space.as_mut() {
            if let Some(digits) = pin_digits(&msg) {
                space.apply(digits, &response, now);
                bayes_snapshot = Some((space.remaining, space.entropy_bits()));
            }
        }

        if ok && !st.cracked {
            st.cracked = true;
            attempts_to_solve = st.attempts_total;
            st.winner = Some(Winner {
                ip: ip.clone(),
                ts: now,
                attempts: attempts_to_solve,
            });
            let rec = st.leaderboard.entry(ip.clone()).or_default();
            rec.wins += 1;
            if rec
                .best_attempts
                .map(|b| attempts_to_solve < b)
                .unwrap_or(true)
            {
                rec.best_attempts = Some(attempts_to_solve);
            }
            rec.last_win_ts = now;
            first_win = true;
            winner_ip = Some(ip.clone());
        }

        response.ok = ok;
        response.cracked = st.cracked;
        response.round = st.round;

        if let Some(trap) = trap_payload {
            if let Some(json) = serialize_json(&trap, "trap event") {
                let _ = self.tx.send(SseFrame {
                    event: "trap",
                    json,
                });
            }
        }

        let _ = self.publish_message(evt.clone()).await;

        if let Some(metrics) = &metrics {
            let (remaining, entropy) = bayes_snapshot
                .map(|(rem, ent)| (Some(rem), Some(ent)))
                .unwrap_or((None, None));
            metrics.observe_guess(round, remaining, entropy);
        }

        let until = self.increment_rate_and_maybe_lock(&mut st, now);
        if until > 0 {
            let ld = serde_json::json!({"type":"lockdown","ts": now, "data": {"until": until}});
            if let Some(json) = serialize_json(&ld, "lockdown event") {
                let _ = self.tx.send(SseFrame {
                    event: "lockdown",
                    json,
                });
            }
            if let Some(metrics) = &metrics {
                metrics.observe_lock("global");
            }
        }

        if first_win {
            let round_no = response.round;
            let attempts = attempts_to_solve;
            let win = serde_json::json!({"type":"win","ts": now, "data": {"ip": winner_ip.clone().unwrap_or_default(), "attempts": attempts, "round": round_no}});
            if let Some(json) = serialize_json(&win, "win event") {
                let _ = self.tx.send(SseFrame { event: "win", json });
            }
            let app = self.clone();
            tokio::spawn(async move {
                sleep(Duration::from_secs(app.cfg.round_cooldown as u64)).await;
                app.start_round().await;
            });
        }

        response.locked = response.locked || st.lock_until > now;
        if self.cfg.feature_extended_stats && response.locked {
            st.lock_events = st.lock_events.saturating_add(1);
        }

        #[cfg(feature = "persistence_sqlite")]
        self.persist_attempt(&evt, &response, &mut st);

        response
    }

    #[cfg(feature = "persistence_sqlite")]
    fn persist_attempt(&self, evt: &Event, resp: &GuessResponse, st: &mut GameState) {
        if let Some(store) = &self.store {
            let record = AttemptRecord {
                id: evt.id,
                ts: evt.ts,
                round: resp.round,
                ip: &evt.ip,
                msg: &evt.msg,
                ok: evt.ok,
                blocked: evt.blocked,
                method: &evt.method,
                proto: &evt.proto,
                ua: evt.ua.as_deref(),
                port: evt.port,
                too_low: resp.too_low,
                too_high: resp.too_high,
                bulls: resp.bulls,
                cows: resp.cows,
            };
            if let Err(err) = store.record_attempt(&record) {
                error!(attempt_id = evt.id, ?err, "failed to persist attempt");
                st.circuit_breaker.consecutive_failures += 1;
                if st.circuit_breaker.consecutive_failures > 5 {
                    st.circuit_breaker.state = CircuitBreakerState::Open;
                    st.circuit_breaker.open_until = now_ts() + 30;
                }
            } else {
                st.circuit_breaker.consecutive_failures = 0;
                st.circuit_breaker.state = CircuitBreakerState::Closed;
            }
        }
    }

    async fn publish_message(&self, evt: Event) {
        let payload = serde_json::json!({"type":"attack","ts": evt.ts, "data": evt});
        if let Some(json) = serialize_json(&payload, "attack event") {
            let _ = self.tx.send(SseFrame {
                event: "message",
                json,
            });
        }
    }

    pub fn increment_rate_and_maybe_lock(&self, st: &mut GameState, now: i64) -> i64 {
        st.rate_window.push_back(now);
        let cutoff = now - self.cfg.lock_window;
        while let Some(&t) = st.rate_window.front() {
            if t < cutoff {
                st.rate_window.pop_front();
            } else {
                break;
            }
        }
        if st.rate_window.len() >= self.cfg.lock_threshold && st.lock_until <= now {
            st.lock_until = now + self.cfg.lock_duration;
            st.lock_until
        } else {
            0
        }
    }
}

#[cfg(test)]
pub fn baseline_config() -> Config {
    Config {
        host: "127.0.0.1".to_string(),
        port: 18088,
        ws_path: "/ws".to_string(),
        allowed_origins: vec!["*".to_string()],
        pin_env: Some("123456".to_string()),
        pin_min: 6,
        pin_max: 6,
        lock_window: 60,
        lock_threshold: 10_000,
        lock_duration: 30,
        per_ip_window: 60,
        per_ip_threshold: 0,
        traps_raw: "".to_string(),
        round_cooldown: 1,
        enable_h3: false,
        h3_host: "127.0.0.1".to_string(),
        h3_port: 8443,
        tls_enable: false,
        tls_cert_path: None,
        tls_key_path: None,
        tls_self_signed: false,
        tls_self_signed_hosts: Vec::new(),
        admin_token: None,
        feedback_higher_lower: false,
        feedback_bulls_cows: false,
        enable_bayes_endpoint: false,
        bayes_token: None,
        bayes_rate_limit: 30,
        bayes_rate_window: 60,
        enable_metrics_game: false,
        sqlite_enable: false,
        sqlite_path: None,
        sqlite_retention_days: 0,
        sqlite_prune_batch: 500,
        feature_extended_stats: false,
        feature_leaderboard_api: false,
        ip_allow: Vec::new(),
        ip_block: Vec::new(),
        trusted_proxies: Vec::new(),
        hmac_enable: false,
        hmac_key: None,
        feature_graphql_enable: true,
    }
}

fn record_event(st: &mut GameState, evt: &Event) {
    st.attempts_total += 1;
    if evt.ok {
        st.success_total += 1;
    }
    *st.by_ip.entry(evt.ip.clone()).or_default() += 1;
    *st.by_msg.entry(evt.msg.clone()).or_insert(0) += 1;
    *st.by_method.entry(evt.method.clone()).or_insert(0) += 1;
    st.events.push_front(evt.clone());
    while st.events.len() > 1000 {
        st.events.pop_back();
    }
}

fn choose_secret(pin_env: Option<String>, pin_min: usize, pin_max: usize) -> String {
    if let Some(pin) = pin_env {
        let d: String = pin.chars().filter(|c| c.is_ascii_digit()).collect();
        let n = d.len().clamp(4, 8);
        return format!("{:0>width$}", &d[..n], width = n);
    }
    let mut rng = rand::thread_rng();
    let len = rng.gen_range(pin_min..=pin_max).max(1);
    let mut s = String::with_capacity(len);
    for _ in 0..len {
        s.push(char::from(b'0' + rng.gen_range(0..10) as u8));
    }
    s
}

fn build_traps(raw: &str, pin_len: usize) -> HashSet<String> {
    raw.split(',')
        .filter_map(|t| {
            let d: String = t.trim().chars().filter(|c| c.is_ascii_digit()).collect();
            if d.is_empty() {
                None
            } else {
                Some(format!("PIN {:0>width$}", d, width = pin_len.max(1)))
            }
        })
        .collect()
}

fn parse_pin_value(msg: &str) -> Option<u64> {
    pin_digits(msg)?.parse::<u64>().ok()
}

pub fn normalize_msg(raw: &str, pin_len: usize) -> String {
    let s = raw.trim();
    if s.chars().all(|c| c.is_ascii_digit()) {
        let len = pin_len.max(1);
        let digits = if s.len() > len {
            &s[s.len() - len..]
        } else {
            s
        };
        let mut out = String::with_capacity(4 + len);
        out.push_str("PIN ");
        for _ in 0..(len.saturating_sub(digits.len())) {
            out.push('0');
        }
        out.push_str(digits);
        out
    } else {
        s.chars().take(200).collect()
    }
}

fn pin_digits(msg: &str) -> Option<&str> {
    let digits = msg.strip_prefix("PIN ").unwrap_or(msg).trim();
    if digits.chars().all(|c| c.is_ascii_digit()) {
        Some(digits)
    } else {
        None
    }
}

fn write_digits(mut value: u32, out: &mut [u8]) {
    for digit in out.iter_mut().rev() {
        *digit = b'0' + (value % 10) as u8;
        value /= 10;
    }
}

pub fn calc_bulls_cows_bytes(secret: &[u8], guess: &[u8]) -> (u8, u8) {
    let mut bulls = 0u8;
    let mut secret_counts = [0u8; 10];
    let mut guess_counts = [0u8; 10];

    let mut idx = 0usize;
    let len = secret.len().min(guess.len());

    while idx < len {
        let s = secret[idx];
        let g = guess[idx];
        if s == g {
            bulls += 1;
        } else {
            secret_counts[(s - b'0') as usize] += 1;
            guess_counts[(g - b'0') as usize] += 1;
        }
        idx += 1;
    }

    let mut cows = 0u8;
    idx = 0;
    while idx < 10 {
        cows += secret_counts[idx].min(guess_counts[idx]);
        idx += 1;
    }

    (bulls, cows)
}

fn serialize_json<T: Serialize>(value: &T, context: &str) -> Option<String> {
    match serde_json::to_string(value) {
        Ok(json) => Some(json),
        Err(err) => {
            error!(%context, ?err, "failed to serialize JSON payload");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_config(secret: &str, higher_lower: bool, bulls_cows: bool) -> Config {
        test_config_full(secret, higher_lower, bulls_cows, false, false)
    }

    fn test_config_full(
        secret: &str,
        higher_lower: bool,
        bulls_cows: bool,
        bayes: bool,
        metrics: bool,
    ) -> Config {
        Config {
            host: "127.0.0.1".to_string(),
            port: 18088,
            ws_path: "/ws".to_string(),
            allowed_origins: vec!["*".to_string()],
            pin_env: Some(secret.to_string()),
            pin_min: secret.len(),
            pin_max: secret.len(),
            lock_window: 60,
            lock_threshold: 10_000,
            lock_duration: 30,
            per_ip_window: 60,
            per_ip_threshold: 0,
            traps_raw: "".to_string(),
            round_cooldown: 1,
            enable_h3: false,
            h3_host: "127.0.0.1".to_string(),
            h3_port: 8443,
            tls_enable: false,
            tls_cert_path: None,
            tls_key_path: None,
            tls_self_signed: false,
            tls_self_signed_hosts: Vec::new(),
            admin_token: None,
            feedback_higher_lower: higher_lower,
            feedback_bulls_cows: bulls_cows,
            enable_bayes_endpoint: bayes,
            bayes_token: None,
            bayes_rate_limit: 30,
            bayes_rate_window: 60,
            enable_metrics_game: metrics,
            sqlite_enable: false,
            sqlite_path: None,
            sqlite_retention_days: 0,
            sqlite_prune_batch: 500,
            feature_extended_stats: false,
            feature_leaderboard_api: false,
            ip_allow: Vec::new(),
            ip_block: Vec::new(),
            trusted_proxies: Vec::new(),
            hmac_enable: false,
            hmac_key: None,
            feature_graphql_enable: true,
        }
    }

    async fn prepared_app(secret: &str, higher_lower: bool, bulls_cows: bool) -> App {
        let app = App::new(test_config(secret, higher_lower, bulls_cows));
        app.start_round().await;
        app
    }

    #[test]
    fn compute_bulls_cows_counts_reordered_digits() {
        let app = App::new(test_config("654321", false, true));
        let (bulls, cows) = app.compute_bulls_cows("654321", "123456");
        assert_eq!((bulls, cows), (0, 6));
    }

    #[tokio::test]
    async fn guess_response_includes_higher_lower_feedback() {
        let app = prepared_app("555555", true, false).await;

        let low = app
            .process_attempt(
                "1.1.1.1".to_string(),
                "000000".to_string(),
                "TEST",
                None,
                "HTTP/1.1",
                Some(8088),
            )
            .await;
        assert_eq!(low.too_low, Some(true));
        assert_eq!(low.too_high, Some(false));

        let high = app
            .process_attempt(
                "1.1.1.1".to_string(),
                "999999".to_string(),
                "TEST",
                None,
                "HTTP/1.1",
                Some(8088),
            )
            .await;
        assert_eq!(high.too_low, Some(false));
        assert_eq!(high.too_high, Some(true));

        let exact = app
            .process_attempt(
                "1.1.1.1".to_string(),
                "555555".to_string(),
                "TEST",
                None,
                "HTTP/1.1",
                Some(8088),
            )
            .await;
        assert!(exact.ok);
        assert_eq!(exact.too_low, Some(false));
        assert_eq!(exact.too_high, Some(false));
    }

    #[tokio::test]
    async fn higher_lower_feedback_limits_candidate_space() {
        let app = prepared_app("555555", true, false).await;
        let mut lo: u32 = 0;
        let mut hi: u32 = 999_999;
        let guesses = [500_000_u32, 625_000, 562_500];

        for guess in guesses {
            let payload = format!("{guess:06}");
            let resp = app
                .process_attempt(
                    "2.2.2.2".to_string(),
                    payload,
                    "TEST",
                    None,
                    "HTTP/1.1",
                    Some(8088),
                )
                .await;

            if resp.ok {
                hi = guess;
                lo = guess;
                break;
            }

            if resp.too_low == Some(true) {
                lo = lo.max(guess.saturating_add(1));
            }
            if resp.too_high == Some(true) {
                hi = hi.min(guess.saturating_sub(1));
            }
        }

        let remaining = hi.saturating_sub(lo) + 1;
        assert!(remaining <= 100_000, "remaining candidates {remaining}");
    }

    #[tokio::test]
    async fn feedback_disabled_matches_legacy_shape() {
        let app = prepared_app("555555", false, false).await;
        let resp = app
            .process_attempt(
                "9.9.9.9".to_string(),
                "123456".to_string(),
                "TEST",
                None,
                "HTTP/1.1",
                Some(8088),
            )
            .await;
        assert_eq!(resp.too_low, None);
        assert_eq!(resp.too_high, None);
        assert_eq!(resp.bulls, None);
        assert_eq!(resp.cows, None);
    }

    #[tokio::test]
    async fn bulls_cows_feedback_surfaces_when_enabled() {
        let app = prepared_app("123456", false, true).await;
        let resp = app
            .process_attempt(
                "8.8.8.8".to_string(),
                "654321".to_string(),
                "TEST",
                None,
                "HTTP/1.1",
                Some(8088),
            )
            .await;
        assert_eq!(resp.bulls, Some(0));
        assert_eq!(resp.cows, Some(6));
        assert_eq!(resp.too_low, None);
        assert_eq!(resp.too_high, None);
    }

    #[tokio::test]
    async fn higher_lower_and_bulls_cows_coexist() {
        let app = prepared_app("555555", true, true).await;
        let resp = app
            .process_attempt(
                "1.2.3.4".to_string(),
                "565656".to_string(),
                "TEST",
                None,
                "HTTP/1.1",
                Some(8088),
            )
            .await;
        assert_eq!(resp.too_low, Some(false));
        assert_eq!(resp.too_high, Some(true));
        assert_eq!(resp.bulls, Some(3));
        assert_eq!(resp.cows, Some(0));
    }

    #[tokio::test]
    async fn bayes_snapshot_available_when_enabled() {
        let mut cfg = test_config_full("123456", false, true, true, false);
        cfg.bayes_token = Some("token".to_string());
        let app = App::new(cfg);
        app.start_round().await;
        assert!(app.bayes_snapshot().await.is_some());
    }

    #[tokio::test]
    async fn metrics_toggle_controls_output() {
        let cfg = test_config_full("789012", false, false, false, true);
        let app = App::new(cfg);
        app.start_round().await;
        let metrics = app.gather_metrics();
        assert!(metrics.is_some());
    }

    #[tokio::test]
    async fn metrics_record_per_ip_lockouts() {
        let mut cfg = test_config_full("123456", false, false, false, true);
        cfg.per_ip_threshold = 1;
        cfg.per_ip_window = 60;
        let app = App::new(cfg);
        app.start_round().await;

        let _ = app
            .process_attempt(
                "203.0.113.10".to_string(),
                "000000".to_string(),
                "POST",
                None,
                "HTTP/1.1",
                None,
            )
            .await;

        let resp = app
            .process_attempt(
                "203.0.113.10".to_string(),
                "000001".to_string(),
                "POST",
                None,
                "HTTP/1.1",
                None,
            )
            .await;
        assert!(resp.locked);

        let metrics = app.gather_metrics().expect("metrics available");
        assert!(
            metrics.contains(r#"lock_events_total{kind="per_ip"} 1"#),
            "per-ip lock counter missing:\n{metrics}"
        );
    }

    #[tokio::test]
    async fn metrics_record_global_lockouts() {
        let mut cfg = test_config_full("123456", false, false, false, true);
        cfg.lock_threshold = 2;
        cfg.lock_window = 60;
        cfg.lock_duration = 5;
        cfg.per_ip_threshold = 0;
        let app = App::new(cfg);
        app.start_round().await;

        for attempt in 0..2 {
            let resp = app
                .process_attempt(
                    "198.51.100.42".to_string(),
                    format!("PIN 00000{attempt}"),
                    "POST",
                    None,
                    "HTTP/1.1",
                    None,
                )
                .await;
            if attempt < 1 {
                assert!(!resp.locked, "first attempt should not be locked: {resp:?}");
            }
        }

        let metrics = app.gather_metrics().expect("metrics available");
        assert!(
            metrics.contains(r#"lock_events_total{kind="global"} 1"#),
            "global lock counter missing:\n{metrics}"
        );
    }

    #[tokio::test]
    async fn rate_limiter_locks_out_bursts() {
        let mut cfg = test_config("123456", false, false);
        cfg.lock_threshold = 10;
        cfg.lock_duration = 5;
        let app = App::new(cfg);
        app.start_round().await;

        for _ in 0..9 {
            let resp = app
                .process_attempt(
                    "3.3.3.3".to_string(),
                    "000000".to_string(),
                    "TEST",
                    None,
                    "HTTP/1.1",
                    Some(8088),
                )
                .await;
            assert!(!resp.locked);
        }

        let resp = app
            .process_attempt(
                "3.3.3.3".to_string(),
                "000000".to_string(),
                "TEST",
                None,
                "HTTP/1.1",
                Some(8088),
            )
            .await;
        assert!(resp.locked);
    }

    #[tokio::test]
    async fn per_ip_limit_blocks_repeated_attempts() {
        let mut cfg = baseline_config();
        cfg.per_ip_threshold = 2;
        cfg.per_ip_window = 60;
        let app = App::new(cfg);
        app.start_round().await;

        let ip = "203.0.113.10".to_string();
        for attempt in 0..2 {
            let resp = app
                .process_attempt(
                    ip.clone(),
                    format!("PIN 00000{attempt}"),
                    "POST",
                    None,
                    "HTTP/1.1",
                    None,
                )
                .await;
            assert!(
                !resp.locked,
                "attempt {attempt} unexpectedly locked: {resp:?}"
            );
        }

        let resp = app
            .process_attempt(
                ip.clone(),
                "PIN 000002".to_string(),
                "POST",
                None,
                "HTTP/1.1",
                None,
            )
            .await;
        assert!(
            resp.locked,
            "per-IP limiter did not trigger on third attempt"
        );
    }

    #[tokio::test]
    async fn per_ip_limit_isolated_across_clients() {
        let mut cfg = baseline_config();
        cfg.per_ip_threshold = 1;
        cfg.per_ip_window = 60;
        let app = App::new(cfg);
        app.start_round().await;

        let ip_a = "198.51.100.1".to_string();
        let ip_b = "198.51.100.2".to_string();

        let first = app
            .process_attempt(
                ip_a.clone(),
                "PIN 000000".to_string(),
                "POST",
                None,
                "HTTP/1.1",
                None,
            )
            .await;
        assert!(!first.locked);

        let second = app
            .process_attempt(
                ip_a.clone(),
                "PIN 000001".to_string(),
                "POST",
                None,
                "HTTP/1.1",
                None,
            )
            .await;
        assert!(second.locked, "second attempt from same IP should lock");

        let other = app
            .process_attempt(
                ip_b.clone(),
                "PIN 000000".to_string(),
                "POST",
                None,
                "HTTP/1.1",
                None,
            )
            .await;
        assert!(
            !other.locked,
            "per-IP limiter incorrectly affected different client"
        );
    }

    #[tokio::test]
    async fn global_lock_remains_effective_with_per_ip_limiter() {
        let mut cfg = baseline_config();
        cfg.lock_threshold = 3;
        cfg.lock_duration = 10;
        cfg.per_ip_threshold = 0;
        let app = App::new(cfg);
        app.start_round().await;

        let ip = "203.0.113.42".to_string();
        for idx in 0..2 {
            let resp = app
                .process_attempt(
                    ip.clone(),
                    format!("PIN 00000{idx}"),
                    "POST",
                    None,
                    "HTTP/1.1",
                    None,
                )
                .await;
            assert!(
                !resp.locked,
                "global lock tripped too early on attempt {idx}: {resp:?}"
            );
        }

        let resp = app
            .process_attempt(
                ip.clone(),
                "PIN 000002".to_string(),
                "POST",
                None,
                "HTTP/1.1",
                None,
            )
            .await;
        assert!(resp.locked, "global lock was not enforced");
    }

    #[cfg(feature = "persistence_sqlite")]
    #[tokio::test]
    async fn persistence_writes_attempts() {
        use rusqlite::Connection;
        use tempfile::tempdir;

        let dir = tempdir().expect("temp dir");
        let db_path = dir.path().join("attempts.db");

        let mut cfg = test_config("123456", false, false);
        cfg.sqlite_enable = true;
        cfg.sqlite_path = Some(db_path.to_string_lossy().into_owned());

        let app = App::new(cfg);
        app.start_round().await;

        let _ = app
            .process_attempt(
                "7.7.7.7".to_string(),
                "000000".to_string(),
                "TEST",
                None,
                "HTTP/1.1",
                Some(8088),
            )
            .await;

        let conn = Connection::open(db_path).expect("open sqlite");
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM guesses", [], |row| row.get(0))
            .expect("count rows");
        assert_eq!(count, 1);
    }

    #[tokio::test]
    async fn extended_stats_capture_trap_hits() {
        let mut cfg = test_config("123456", false, false);
        cfg.feature_extended_stats = true;
        cfg.traps_raw = "000000".to_string();
        let app = App::new(cfg);
        app.start_round().await;

        let _ = app
            .process_attempt(
                "1.1.1.1".to_string(),
                "000000".to_string(),
                "TEST",
                None,
                "HTTP/1.1",
                Some(8088),
            )
            .await;

        let stats = app.stats_json().await;
        assert!(stats.get("trap_hits").is_some());
    }

    #[tokio::test]
    async fn extended_stats_track_lock_events() {
        let mut cfg = test_config("123456", false, false);
        cfg.feature_extended_stats = true;
        cfg.lock_threshold = 1;
        cfg.lock_window = 60;
        cfg.lock_duration = 5;
        let app = App::new(cfg);
        app.start_round().await;

        let _ = app
            .process_attempt(
                "2.2.2.2".to_string(),
                "111111".to_string(),
                "TEST",
                None,
                "HTTP/1.1",
                Some(8088),
            )
            .await;

        let resp = app
            .process_attempt(
                "2.2.2.2".to_string(),
                "222222".to_string(),
                "TEST",
                None,
                "HTTP/1.1",
                Some(8088),
            )
            .await;

        assert!(resp.locked);
        let stats = app.stats_json().await;
        assert!(
            stats
                .get("lock_events")
                .and_then(|v| v.as_u64())
                .unwrap_or(0)
                >= 1
        );
    }
}
