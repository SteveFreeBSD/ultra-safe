//! Game state and helpers for UltraSafe (Rust)
//! - In-memory state behind RwLock
//! - Round lifecycle, normalization, attempt processing
//! - Broadcasts SSE frames via a tokio broadcast channel

use std::{collections::{VecDeque, HashMap, HashSet}, sync::Arc, time::{SystemTime, UNIX_EPOCH, Duration}};

use rand::Rng;
use serde::{Serialize, Deserialize};
use tokio::{sync::{RwLock, broadcast}, time::sleep};

#[derive(Clone)]
pub struct Config {
    pub host: String,
    pub port: u16,
    pub ws_path: String,

    pub pin_env: Option<String>,
    pub pin_min: usize,
    pub pin_max: usize,
    pub lock_window: i64,
    pub lock_threshold: usize,
    pub lock_duration: i64,
    pub traps_raw: String,
    pub round_cooldown: i64,

    pub enable_h3: bool,
    pub h3_host: String,
    pub h3_port: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Event {
    pub id: u64,
    pub ts: i64,
    pub ip: String,
    pub ok: bool,
    pub msg: String,
    #[serde(skip_serializing_if = "Option::is_none")] pub ua: Option<String>,
    pub method: String,
    pub proto: String,
    #[serde(skip_serializing_if = "Option::is_none")] pub port: Option<u16>,
    #[serde(default, skip_serializing_if = "is_false")] pub blocked: bool,
}

fn is_false(b: &bool) -> bool { !*b }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Winner { pub ip: String, pub ts: i64, pub attempts: u64 }

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LeaderRec { pub wins: u64, pub best_attempts: Option<u64>, pub last_win_ts: i64 }

#[derive(Debug, Default)]
pub struct GameState {
    pub round: u64,
    pub secret_pin: String,
    pub cracked: bool,
    pub winner: Option<Winner>,

    pub attempts_total: u64,
    pub success_total: u64,
    pub by_ip: HashMap<String, u64>,
    pub by_msg: HashMap<String, u64>,
    pub by_method: HashMap<String, u64>,
    pub events: VecDeque<Event>, // capped 1000
    pub lock_until: i64,
    pub traps: HashSet<String>,
    pub rate_window: VecDeque<i64>,
    pub leaderboard: HashMap<String, LeaderRec>,

    pub next_id: u64,
}

#[derive(Clone)]
pub struct App {
    pub cfg: Arc<Config>,
    pub state: Arc<RwLock<GameState>>,
    pub tx: broadcast::Sender<SseFrame>,
}

#[derive(Clone, Debug)]
pub struct SseFrame { pub event: &'static str, pub json: String }

pub fn now_ts() -> i64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or(Duration::from_secs(0)).as_secs() as i64 }

impl App {
    pub fn new(cfg: Config) -> Self {
        let (tx, _rx) = broadcast::channel(1024);
        let app = Self{ cfg: Arc::new(cfg), state: Arc::new(RwLock::new(GameState::default())), tx };
        app
    }

    pub async fn start_round(&self) {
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
        let round_no = st.round;
        drop(st);
        // Announce round
        let payload = serde_json::json!({ "type":"round", "ts": now_ts(), "data": {"round": round_no, "pin_len": pin_len} });
        let _ = self.tx.send(SseFrame{ event: "round", json: serde_json::to_string(&payload).unwrap()});
        println!("Round {} armed (pin length {})", round_no, pin_len);
    }

    pub async fn stats_json(&self) -> serde_json::Value {
        let st = self.state.read().await;
        // top lists
        let mut top_ips: Vec<(String,u64)> = st.by_ip.iter().map(|(k,v)|(k.clone(),*v)).collect();
        top_ips.sort_by(|a,b| b.1.cmp(&a.1)); top_ips.truncate(10);
        let mut top_vecs: Vec<(String,u64)> = st.by_msg.iter().map(|(k,v)|(k.clone(),*v)).collect();
        top_vecs.sort_by(|a,b| b.1.cmp(&a.1)); top_vecs.truncate(10);
        let mut top_methods: Vec<(String,u64)> = st.by_method.iter().map(|(k,v)|(k.clone(),*v)).collect();
        top_methods.sort_by(|a,b| b.1.cmp(&a.1)); top_methods.truncate(10);
        // recent
        let recent: Vec<Event> = st.events.iter().take(50).cloned().collect();
        // per_minute
        let cutoff = now_ts() - 60;
        let per_minute: usize = st.events.iter().take_while(|_| true).filter(|e| e.ts >= cutoff).count();
        // leaderboard top 10
        let mut lb: Vec<(String, LeaderRec)> = st.leaderboard.iter().map(|(k,v)|(k.clone(), v.clone())).collect();
        lb.sort_by(|a,b| {
            let (aw, bw) = (a.1.wins, b.1.wins);
            if bw != aw { return bw.cmp(&aw); }
            let ab = a.1.best_attempts.unwrap_or(u64::MAX);
            let bb = b.1.best_attempts.unwrap_or(u64::MAX);
            ab.cmp(&bb)
        });
        lb.truncate(10);
        serde_json::json!({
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
            "leaderboard": lb.into_iter().map(|(ip,rec)| serde_json::json!([ip, rec.wins, rec.best_attempts])).collect::<Vec<_>>()
        })
    }

    pub async fn publish_stats(&self) {
        let snap = self.stats_json().await;
        let payload = serde_json::json!({"type":"stats","ts": now_ts(),"data": snap});
        let _ = self.tx.send(SseFrame{ event: "stats", json: serde_json::to_string(&payload).unwrap()});
    }

    pub async fn process_attempt(&self, ip: String, raw_msg: String, method: &str, ua: Option<String>, proto: &str, port: Option<u16>) -> (bool, bool, String) {
        let now = now_ts();
        // snapshot of pin length and lock
        let (pin_len, locked) = {
            let st = self.state.read().await;
            (st.secret_pin.len().max(1), st.lock_until > 0 && now < st.lock_until)
        };
        let msg = normalize_msg(&raw_msg, pin_len);
        if locked {
            let mut st = self.state.write().await;
            st.next_id += 1;
            let evt = Event{ id: st.next_id, ts: now, ip: ip.clone(), ok: false, msg: msg.clone(), ua, method: method.to_string(), proto: proto.to_string(), port, blocked: true };
            record_event(&mut *st, &evt);
            drop(st);
            self.publish_message(evt).await;
            return (false, true, msg);
        }

        // Evaluate
        let (ok, first_win, attempts_to_solve, winner_ip) = {
            let mut st = self.state.write().await;
            let ok = (msg == format!("PIN {}", st.secret_pin));
            st.next_id += 1;
            let evt = Event{ id: st.next_id, ts: now, ip: ip.clone(), ok, msg: msg.clone(), ua, method: method.to_string(), proto: proto.to_string(), port, blocked: false };
            record_event(&mut *st, &evt);
            // traps?
            let is_trap = st.traps.contains(&msg);
            drop(st);
            if is_trap {
                let trap = serde_json::json!({"type":"trap","ts": now, "data": {"ip": ip, "msg": msg}});
                let _ = self.tx.send(SseFrame{ event: "trap", json: serde_json::to_string(&trap).unwrap()});
            }
            self.publish_message(evt).await;

            // rate/lock analysis
            let until = self.increment_rate_and_maybe_lock(now).await;
            if until > 0 {
                let ld = serde_json::json!({"type":"lockdown","ts": now, "data": {"until": until}});
                let _ = self.tx.send(SseFrame{ event: "lockdown", json: serde_json::to_string(&ld).unwrap()});
            }

            // handle win side effects
            let (first_win, attempts_to_solve, winner_ip) = {
                let mut st = self.state.write().await;
                if ok && !st.cracked {
                    st.cracked = true;
                    let attempts = st.attempts_total;
                    st.winner = Some(Winner{ ip: ip.clone(), ts: now, attempts });
                    // leaderboard
                    let rec = st.leaderboard.entry(ip.clone()).or_default();
                    rec.wins += 1;
                    if rec.best_attempts.map(|b| attempts < b).unwrap_or(true) { rec.best_attempts = Some(attempts); }
                    rec.last_win_ts = now;
                    (true, attempts, Some(ip.clone()))
                } else { (false, 0, None) }
            };
            (ok, first_win, attempts_to_solve, winner_ip)
        };

        if first_win {
            let st = self.state.read().await;
            let round_no = st.round; let attempts = attempts_to_solve;
            drop(st);
            let win = serde_json::json!({"type":"win","ts": now, "data": {"ip": winner_ip.unwrap_or_default(), "attempts": attempts, "round": round_no}});
            let _ = self.tx.send(SseFrame{ event: "win", json: serde_json::to_string(&win).unwrap()});
            // schedule next round
            let app = self.clone();
            tokio::spawn(async move { sleep(Duration::from_secs(app.cfg.round_cooldown as u64)).await; app.start_round().await; });
        }

        (ok, false, msg)
    }

    async fn publish_message(&self, evt: Event) {
        let payload = serde_json::json!({"type":"attack","ts": evt.ts, "data": evt});
        let _ = self.tx.send(SseFrame{ event: "message", json: serde_json::to_string(&payload).unwrap()});
    }

    pub async fn increment_rate_and_maybe_lock(&self, now: i64) -> i64 {
        let mut st = self.state.write().await;
        st.rate_window.push_back(now);
        let cutoff = now - self.cfg.lock_window;
        while let Some(&t) = st.rate_window.front() { if t < cutoff { st.rate_window.pop_front(); } else { break; } }
        if st.rate_window.len() >= self.cfg.lock_threshold && st.lock_until <= now {
            st.lock_until = now + self.cfg.lock_duration;
            st.lock_until
        } else { 0 }
    }
}

fn record_event(st: &mut GameState, evt: &Event) {
    st.attempts_total += 1;
    if evt.ok { st.success_total += 1; }
    *st.by_ip.entry(evt.ip.clone()).or_insert(0) += 1;
    *st.by_msg.entry(evt.msg.clone()).or_insert(0) += 1;
    *st.by_method.entry(evt.method.clone()).or_insert(0) += 1;
    st.events.push_front(evt.clone());
    while st.events.len() > 1000 { st.events.pop_back(); }
}

fn choose_secret(pin_env: Option<String>, pin_min: usize, pin_max: usize) -> String {
    if let Some(pin) = pin_env { let d: String = pin.chars().filter(|c| c.is_ascii_digit()).collect(); let n = d.len().clamp(4, 8); return format!("{:0>width$}", &d[..n], width=n); }
    let len = rand::thread_rng().gen_range(pin_min..=pin_max).max(1);
    let mut s = String::with_capacity(len);
    for _ in 0..len { s.push(char::from(b'0' + (rand::thread_rng().gen_range(0..10) as u8))); }
    s
}

fn build_traps(raw: &str, pin_len: usize) -> HashSet<String> {
    raw.split(',')
        .filter_map(|t| { let d: String = t.trim().chars().filter(|c| c.is_ascii_digit()).collect(); if d.is_empty() { None } else { Some(format!("PIN {:0>width$}", d, width=pin_len.max(1))) } })
        .collect()
}

pub fn normalize_msg(raw: &str, pin_len: usize) -> String {
    let s = raw.trim();
    if s.chars().all(|c| c.is_ascii_digit()) {
        format!("PIN {:0>width$}", s, width=pin_len.max(1))
    } else { s.chars().take(200).collect() }
}

