use clap::Parser;
use futures_util::StreamExt;
use reqwest::StatusCode;
use serde::Deserialize;
use std::io::{self, Write};
use std::{collections::HashSet, error::Error, process, str::FromStr, time::Duration};
use tokio::{
    sync::mpsc,
    task::JoinHandle,
    time::{interval, sleep, MissedTickBehavior},
};
use tracing::{error, info, warn};
use tracing_subscriber::EnvFilter;

#[path = "../guesser.rs"]
mod guesser;

use guesser::{CandidateSpace, Feedback, GuessResponse, StatsSnapshot, StrategyKind};

const DEFAULT_URL: &str = "http://127.0.0.1:8088/event";
const DEFAULT_TRAPS: &str = "000000,123456,111111";

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum MethodKind {
    Http,
}

impl FromStr for MethodKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "http" | "event" => Ok(Self::Http),
            other => Err(format!("unknown method '{other}'")),
        }
    }
}

#[derive(Parser, Debug)]
#[command(
    author,
    version,
    about = "Rust UltraSafe guesser",
    long_about = None,
    after_help = "Docs: see docs/gameplay/handbook.md for payloads and workflows."
)]
struct Args {
    #[arg(long, default_value_t = String::from(DEFAULT_URL), help = "Submission endpoint")]
    url: String,

    #[arg(long, value_enum, default_value_t = MethodKind::Http, help = "Method")]
    method: MethodKind,

    #[arg(long, value_enum, default_value_t = StrategyKind::Binary, help = "Strategy")]
    strategy: StrategyKind,

    #[arg(long, default_value_t = 20.0, help = "Requests per second throttle")]
    rate: f64,

    #[arg(long, default_value_t = 256, help = "Stop after N guesses")]
    max_guesses: usize,

    #[arg(long, help = "Override pin length (fetch /stats otherwise)")]
    pin_len_override: Option<usize>,

    #[arg(long, help = "IP override when submitting guesses")]
    ip_override: Option<String>,

    #[arg(long, default_value_t = String::from(DEFAULT_TRAPS), help = "Comma-separated trap PINs")]
    traps: String,

    #[arg(
        long,
        default_value_t = 1000,
        help = "Sleep between locked responses (ms)"
    )]
    lock_sleep_ms: u64,

    #[arg(long, help = "Bearer token for /bayes-update (optional)")]
    bayes_token: Option<String>,

    #[arg(long, help = "Override /bayes-update URL (default derived from --url)")]
    bayes_url: Option<String>,

    #[arg(long, help = "Override SSE stream URL (default derived from --url)")]
    sse_url: Option<String>,

    #[arg(long, help = "Interactive CLI pruning mode")]
    cli_mode: bool,

    #[arg(long, help = "Less verbose logging")]
    quiet: bool,

    #[arg(long, help = "Run 20 guesses then report the attempt count")]
    test_run: bool,
}

fn parse_trap_list(raw: &str, pin_len: Option<usize>) -> HashSet<u32> {
    let mut traps = HashSet::new();
    for token in raw.split(',') {
        let digits: String = token.chars().filter(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            continue;
        }
        if let Ok(value) = digits.parse::<u32>() {
            traps.insert(value);
        }
    }

    if let Some(len) = pin_len {
        let max = 10_u32.pow(len as u32);
        traps.retain(|v| *v < max);
    }

    traps
}

#[derive(Deserialize)]
struct AttemptResponse {
    #[serde(default)]
    error: Option<String>,
}

#[derive(serde::Serialize)]
struct AttemptRequest<'a> {
    msg: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    ip: Option<&'a str>,
}

#[tokio::main]
async fn main() {
    if let Err(err) = run().await {
        error!(?err, "guesser failed");
        process::exit(1);
    }
}

async fn run() -> Result<(), Box<dyn Error>> {
    let args = Args::parse();

    if args.cli_mode {
        init_tracing(args.quiet);
        return run_cli(&args);
    }

    let max_guesses = if args.test_run { 20 } else { args.max_guesses };

    if args.rate <= 0.0 {
        return Err("rate must be positive".into());
    }

    let (submit_url, base_url) = normalize_urls(&args.url);
    let mut bayes_url = args.bayes_url.clone();
    if bayes_url.is_none() && args.bayes_token.is_some() {
        bayes_url = Some(format!("{}/bayes-update", base_url.trim_end_matches('/')));
    }
    let sse_url = args
        .sse_url
        .clone()
        .unwrap_or_else(|| format!("{}/sse", base_url.trim_end_matches('/')));

    let client = reqwest::Client::builder()
        .user_agent("ultrasafe-rs-guesser/0.1")
        .build()?;

    let pin_len = match args.pin_len_override {
        Some(len) => len,
        None => match fetch_pin_len(&client, &base_url).await? {
            Some(len) => len,
            None => return Err("could not determine pin length; use --pin-len".into()),
        },
    };

    let trap_seed = parse_trap_list(&args.traps, Some(pin_len));
    let traps = normalize_traps(trap_seed.clone(), pin_len);
    let mut space = CandidateSpace::new(pin_len, args.strategy, traps);

    init_tracing(args.quiet);

    info!(
        strategy = %args.strategy,
        pin_len,
        rate = args.rate,
        "starting guesser"
    );

    let delay = Duration::from_secs_f64(1.0 / args.rate);
    let mut ticker = interval(delay);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
    ticker.tick().await;

    let mut attempt = 0usize;
    let mut cracked = false;
    let lock_sleep = Duration::from_millis(args.lock_sleep_ms);

    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let mut sse_handle = spawn_sse_listener(sse_url.clone(), event_tx);

    let mut sse_active = sse_handle.is_some();

    'outer: loop {
        if sse_active {
            tokio::select! {
                maybe_event = event_rx.recv() => {
                    match maybe_event {
                        Some(event) => {
                            match event {
                                StreamEvent::Round { round, pin_len } => {
                                    info!(round, pin_len, "new round announced");
                                    space = CandidateSpace::new(
                                        pin_len,
                                        args.strategy,
                                        normalize_traps(trap_seed.clone(), pin_len),
                                    );
                                    attempt = 0;
                                }
                                StreamEvent::Lockdown { until } => {
                                    let remaining = until.saturating_sub(current_ts());
                                    warn!(remaining, "lockdown in effect");
                                }
                                StreamEvent::Win => info!("round resolved"),
                            }
                            continue 'outer;
                        }
                        None => {
                            sse_active = false;
                            continue 'outer;
                        }
                    }
                }
                _ = ticker.tick() => {}
            }
        } else {
            ticker.tick().await;
        }

        if attempt >= max_guesses {
            if args.test_run {
                break;
            }
            return Err(format!("exceeded max guesses ({max_guesses})").into());
        }

        let guess = match space.select_next() {
            Some(g) => g,
            None => return Err("candidate space exhausted".into()),
        };

        info!(attempt = attempt + 1, guess = %guess, "submitting guess");

        let feedback =
            submit_guess(&client, &submit_url, &guess, args.ip_override.as_deref()).await?;

        if feedback.locked {
            warn!(
                sleep_ms = lock_sleep.as_millis(),
                "server locked; backing off"
            );
            sleep(lock_sleep).await;
            continue 'outer;
        }

        attempt += 1;

        let guess_value = match guess.parse::<u32>() {
            Ok(val) => val,
            Err(e) => {
                error!(error = %e, "failed to parse guess into u32");
                continue;
            }
        };
        space.apply_feedback(guess_value, &feedback);

        if feedback.ok {
            cracked = true;
            info!(attempts = attempt, guess = %guess, "PIN cracked");
            break;
        }

        if let Some(ref hl) = feedback.higher_lower {
            info!(
                too_low = hl.too_low,
                too_high = hl.too_high,
                "higher/lower feedback"
            );
        }
        if let Some(ref bc) = feedback.bulls_cows {
            info!(bulls = bc.bulls, cows = bc.cows, "bulls/cows feedback");
        }
        if space.using_higher_lower() || feedback.bulls_cows.is_some() {
            info!(remaining = space.count(), "candidate pool updated");
        }

        if let (Some(token), Some(url)) = (args.bayes_token.as_deref(), bayes_url.as_deref()) {
            if let Some(bayes) = fetch_bayes_update(&client, url, token).await? {
                let preview: Vec<String> = bayes.samples.iter().take(3).cloned().collect();
                info!(
                    remaining = bayes.remaining,
                    entropy_bits = bayes.entropy_bits,
                    preview = ?preview,
                    "bayes update"
                );
            }
        }
    }

    if let Some(handle) = sse_handle.take() {
        handle.abort();
    }

    if !args.test_run && !cracked {
        return Err("failed to crack PIN before exit".into());
    }

    if args.test_run {
        println!("test run finished after {attempt} guesses (cracked: {cracked})");
    }
    Ok(())
}

fn run_cli(args: &Args) -> Result<(), Box<dyn Error>> {
    let pin_len = match args.pin_len_override {
        Some(len) => len,
        None => {
            eprintln!("--pin-len is required for CLI mode");
            process::exit(1);
        }
    };

    let traps = parse_trap_list(&args.traps, Some(pin_len));
    let mut space = CandidateSpace::new(pin_len, args.strategy, traps);

    info!(
        pin_len,
        strategy = %args.strategy,
        initial_candidates = space.count(),
        "starting interactive CLI session"
    );

    let mut input_buf = String::new();
    loop {
        print!("> ");
        io::stdout().flush()?;
        input_buf.clear();
        io::stdin().read_line(&mut input_buf)?;

        let line = input_buf.trim();
        if line.is_empty() {
            continue;
        }

        let parts: Vec<&str> = line.split_whitespace().collect();
        let cmd = parts[0];

        match cmd {
            "guess" => {
                let guess = match space.select_next() {
                    Some(g) => g,
                    None => {
                        warn!("candidate space exhausted");
                        continue;
                    }
                };
                println!("{guess}");
            }
            "feedback" => {
                if parts.len() < 3 {
                    warn!("usage: feedback <guess> <feedback>");
                    warn!("  feedback examples:");
                    warn!("    feedback 123456 ok");
                    warn!("    feedback 123456 locked");
                    warn!("    feedback 123456 h (too high)");
                    warn!("    feedback 123456 l (too low)");
                    warn!("    feedback 123456 1b2c (1 bull, 2 cows)");
                    continue;
                }
                let guess_str = parts[1];
                let feedback_str = parts[2];

                let guess_val = match guess_str.parse::<u32>() {
                    Ok(val) => val,
                    Err(_) => {
                        warn!("invalid guess value: {guess_str}");
                        continue;
                    }
                };

                let feedback = match feedback_str {
                    "ok" => Feedback {
                        ok: true,
                        ..Default::default()
                    },
                    "locked" => Feedback {
                        locked: true,
                        ..Default::default()
                    },
                    "h" => Feedback {
                        higher_lower: Some(guesser::HigherLowerHint {
                            too_high: Some(true),
                            too_low: Some(false),
                        }),
                        ..Default::default()
                    },
                    "l" => Feedback {
                        higher_lower: Some(guesser::HigherLowerHint {
                            too_high: Some(false),
                            too_low: Some(true),
                        }),
                        ..Default::default()
                    },
                    fb_str => {
                        if fb_str.contains('b') || fb_str.contains('c') {
                            let (bulls, cows) = parse_cli_bulls_cows(fb_str);
                            if bulls.is_none() && cows.is_none() {
                                warn!("invalid bulls/cows feedback: {}", fb_str);
                                continue;
                            }
                            Feedback {
                                bulls_cows: Some(guesser::BullsCowsHint { bulls, cows }),
                                ..Default::default()
                            }
                        } else {
                            warn!("unknown feedback type: {}", fb_str);
                            continue;
                        }
                    }
                };

                space.apply_feedback(guess_val, &feedback);
                info!(remaining = space.count(), "candidate pool updated");
            }
            "count" => {
                println!("{}", space.count());
            }
            "exit" | "quit" => {
                break;
            }
            _ => {
                warn!("unknown command: {cmd}");
                warn!("available commands: guess, feedback, count, exit");
            }
        }
    }

    Ok(())
}

fn parse_cli_bulls_cows(s: &str) -> (Option<u8>, Option<u8>) {
    let s = s.to_lowercase();
    let mut bulls = None;
    let mut cows = None;

    if let Some(b_idx) = s.find('b') {
        if let Ok(b) = s[..b_idx].parse::<u8>() {
            bulls = Some(b);
        }
    }

    if let Some(c_idx) = s.find('c') {
        let start = if let Some(b_idx) = s.find('b') {
            b_idx + 1
        } else {
            0
        };
        if let Ok(c) = s[start..c_idx].parse::<u8>() {
            cows = Some(c);
        }
    }

    (bulls, cows)
}

fn normalize_urls(url: &str) -> (String, String) {
    if url.ends_with("/event") || url.ends_with("/attack") {
        let submit = url.to_string();
        let base = url
            .trim_end_matches("/event")
            .trim_end_matches("/attack")
            .to_string();
        (submit, base)
    } else {
        let trimmed = url.trim_end_matches('/');
        (format!("{trimmed}/event"), trimmed.to_string())
    }
}

async fn fetch_pin_len(
    client: &reqwest::Client,
    base_url: &str,
) -> Result<Option<usize>, Box<dyn Error>> {
    let stats_url = format!("{}/stats", base_url.trim_end_matches('/'));
    let resp = client.get(&stats_url).send().await?;
    if !resp.status().is_success() {
        return Ok(None);
    }
    let json: StatsSnapshot = resp.json().await?;
    Ok(json.pin_len)
}

fn normalize_traps(mut traps: HashSet<u32>, pin_len: usize) -> HashSet<u32> {
    let max = 10_u32.pow(pin_len as u32);
    traps.retain(|v| *v < max);
    traps
}

async fn submit_guess(
    client: &reqwest::Client,
    url: &str,
    guess: &str,
    ip_override: Option<&str>,
) -> Result<Feedback, Box<dyn Error>> {
    let payload = AttemptRequest {
        msg: guess,
        ip: ip_override,
    };

    let resp = client.post(url).json(&payload).send().await?;
    match resp.status() {
        StatusCode::NO_CONTENT => Ok(Feedback::legacy()),
        StatusCode::OK => {
            let body = resp.json::<GuessResponse>().await?;
            Ok(Feedback::from_response(body))
        }
        StatusCode::TOO_MANY_REQUESTS => {
            let body_text = resp.text().await.unwrap_or_default();
            let body: AttemptResponse =
                serde_json::from_str(&body_text).unwrap_or(AttemptResponse { error: None });
            Err(format!(
                "rate limited: {}",
                body.error.unwrap_or_else(|| "too_many_requests".into())
            )
            .into())
        }
        status => {
            let text = resp.text().await.unwrap_or_default();
            Err(format!("server responded with {status}: {text}").into())
        }
    }
}

#[derive(Debug)]
enum StreamEvent {
    Round { round: u64, pin_len: usize },
    Lockdown { until: i64 },
    Win,
}

fn spawn_sse_listener(
    url: String,
    tx: mpsc::UnboundedSender<StreamEvent>,
) -> Option<JoinHandle<()>> {
    if url.is_empty() {
        return None;
    }
    let handle = tokio::spawn(async move {
        if let Err(err) = sse_loop(&url, tx.clone()).await {
            error!(?err, "sse error");
        }
    });
    Some(handle)
}

async fn sse_loop(url: &str, tx: mpsc::UnboundedSender<StreamEvent>) -> Result<(), Box<dyn Error>> {
    let mut retry_delay = Duration::from_secs(1);
    let max_retry_delay = Duration::from_secs(60);

    loop {
        match reqwest::get(url).await {
            Ok(response) => {
                if !response.status().is_success() {
                    warn!(status = %response.status(), "sse stream failed, retrying...");
                    sleep(retry_delay).await;
                    retry_delay = (retry_delay * 2).min(max_retry_delay);
                    continue;
                }

                info!("sse stream connected");
                retry_delay = Duration::from_secs(1); // Reset delay on successful connection
                let mut stream = response.bytes_stream();
                let mut event = String::new();

                while let Some(chunk) = stream.next().await {
                    let chunk = match chunk {
                        Ok(c) => c,
                        Err(e) => {
                            warn!(error = %e, "sse chunk error, reconnecting...");
                            break;
                        }
                    };
                    if let Ok(text) = std::str::from_utf8(&chunk) {
                        for line in text.split('\n') {
                            if let Some(rest) = line.strip_prefix("event:") {
                                event = rest.trim().to_string();
                            } else if let Some(rest) = line.strip_prefix("data:") {
                                handle_sse_event(&event, rest.trim(), &tx);
                            }
                        }
                    }
                }
            }
            Err(err) => {
                warn!(?err, "sse connect error, retrying...");
            }
        }
        sleep(retry_delay).await;
        retry_delay = (retry_delay * 2).min(max_retry_delay);
    }
}

fn current_ts() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

fn handle_sse_event(event: &str, payload: &str, tx: &mpsc::UnboundedSender<StreamEvent>) {
    if event.is_empty() || payload.is_empty() {
        return;
    }

    let Ok(json) = serde_json::from_str::<serde_json::Value>(payload) else {
        warn!(%payload, "failed to parse sse payload as json");
        return;
    };

    let event_type = json.get("type").and_then(|v| v.as_str());
    let data = json.get("data");

    match event_type {
        Some("round") => {
            if let (Some(round), Some(pin_len)) = (
                data.and_then(|d| d.get("round")).and_then(|v| v.as_u64()),
                data.and_then(|d| d.get("pin_len")).and_then(|v| v.as_u64()),
            ) {
                let _ = tx.send(StreamEvent::Round {
                    round,
                    pin_len: pin_len as usize,
                });
            } else {
                warn!(?json, "malformed sse 'round' event");
            }
        }
        Some("lockdown") => {
            if let Some(until) = data.and_then(|d| d.get("until")).and_then(|v| v.as_i64()) {
                let _ = tx.send(StreamEvent::Lockdown { until });
            } else {
                warn!(?json, "malformed sse 'lockdown' event");
            }
        }
        Some("win") => {
            let _ = tx.send(StreamEvent::Win);
        }
        _ => {
            // unknown event type, ignore
        }
    }
}

fn init_tracing(quiet: bool) {
    let default = if quiet { "warn" } else { "info" };
    let env_filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(default));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(env_filter)
        .with_target(false)
        .try_init();
}

#[allow(dead_code)]
#[derive(Deserialize)]
struct BayesUpdatePayload {
    round: u64,
    pin_len: usize,
    remaining: u32,
    entropy_bits: f64,
    samples: Vec<String>,
    last_update_ts: i64,
    #[allow(dead_code)]
    ts: Option<i64>,
}

async fn fetch_bayes_update(
    client: &reqwest::Client,
    url: &str,
    token: &str,
) -> Result<Option<BayesUpdatePayload>, Box<dyn Error>> {
    let resp = client
        .post(url)
        .bearer_auth(token)
        .json(&serde_json::json!({}))
        .send()
        .await?;

    match resp.status() {
        StatusCode::OK => {
            let payload = resp.json::<BayesUpdatePayload>().await?;
            Ok(Some(payload))
        }
        StatusCode::NOT_FOUND => Ok(None),
        StatusCode::TOO_MANY_REQUESTS => Ok(None),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
            Err("bayes endpoint unauthorized".into())
        }
        status => {
            let text = resp.text().await.unwrap_or_default();
            Err(format!("bayes update failed ({status}): {text}").into())
        }
    }
}
