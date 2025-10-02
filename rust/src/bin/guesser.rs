use futures_util::StreamExt;
use reqwest::StatusCode;
use serde::Deserialize;
use std::{
    collections::HashSet,
    env,
    error::Error,
    process,
    str::FromStr,
    time::{Duration, Instant},
};
use tokio::{sync::mpsc, task::JoinHandle, time::sleep};
use tracing::{error, info, warn};
use tracing_subscriber::EnvFilter;

#[path = "../guesser.rs"]
mod guesser;

use guesser::{CandidateSpace, Feedback, GuessResponse, StatsSnapshot, StrategyKind};

const DEFAULT_URL: &str = "http://127.0.0.1:8088/event";
const DEFAULT_TRAPS: &str = "000000,123456,111111";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

struct Args {
    url: String,
    method: MethodKind,
    strategy: StrategyKind,
    rate: f64,
    max_guesses: usize,
    pin_len_override: Option<usize>,
    ip_override: Option<String>,
    traps: HashSet<u32>,
    quiet: bool,
    lock_sleep: Duration,
    bayes_url: Option<String>,
    bayes_token: Option<String>,
    sse_url: Option<String>,
}

fn print_usage() {
    eprintln!("Rust UltraSafe guesser");
    eprintln!("Usage: cargo run --bin guesser -- [flags]\n");
    eprintln!("Flags:");
    eprintln!("  --url <u>           Submission endpoint (default {DEFAULT_URL})");
    eprintln!("  --method <m>       Method: http (default)");
    eprintln!("  --strategy <s>     Strategy: binary|sequential|random (default binary)");
    eprintln!("  --rate <r>         Requests per second throttle (default 8.0)");
    eprintln!("  --max-guesses <n>  Stop after N guesses (default 256)");
    eprintln!("  --pin-len <n>      Override pin length (fetch /stats otherwise)");
    eprintln!("  --ip <addr>        IP override when submitting guesses");
    eprintln!("  --traps <list>     Comma-separated trap PINs (default common traps)");
    eprintln!("  --lock-sleep-ms <n>Sleep between locked responses (default 1000)");
    eprintln!("  --bayes-token <t>  Bearer token for /bayes-update (optional)");
    eprintln!("  --bayes-url <u>    Override /bayes-update URL (default derived from --url)");
    eprintln!("  --sse-url <u>      Override SSE stream URL (default derived from --url)");
    eprintln!("  --quiet            Less verbose logging");
    eprintln!("  -h, --help         Show this help message");
}

fn parse_args() -> Result<Args, String> {
    let mut args = env::args().skip(1);
    let mut config = Args {
        url: DEFAULT_URL.to_string(),
        method: MethodKind::Http,
        strategy: StrategyKind::Binary,
        rate: 8.0,
        max_guesses: 256,
        pin_len_override: None,
        ip_override: None,
        traps: parse_trap_list(DEFAULT_TRAPS, None),
        quiet: false,
        lock_sleep: Duration::from_millis(1000),
        bayes_url: None,
        bayes_token: None,
        sse_url: None,
    };

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--url" => {
                config.url = args
                    .next()
                    .ok_or_else(|| "expected value after --url".to_string())?;
            }
            "--method" => {
                let value = args
                    .next()
                    .ok_or_else(|| "expected value after --method".to_string())?;
                config.method = MethodKind::from_str(&value)?;
            }
            "--strategy" => {
                let value = args
                    .next()
                    .ok_or_else(|| "expected value after --strategy".to_string())?;
                config.strategy = StrategyKind::from_str(&value)?;
            }
            "--rate" => {
                let value = args
                    .next()
                    .ok_or_else(|| "expected value after --rate".to_string())?;
                config.rate = value
                    .parse::<f64>()
                    .map_err(|e| format!("invalid rate {value}: {e}"))?;
            }
            "--max-guesses" => {
                let value = args
                    .next()
                    .ok_or_else(|| "expected value after --max-guesses".to_string())?;
                config.max_guesses = value
                    .parse::<usize>()
                    .map_err(|e| format!("invalid max-guesses {value}: {e}"))?;
            }
            "--pin-len" => {
                let value = args
                    .next()
                    .ok_or_else(|| "expected value after --pin-len".to_string())?;
                config.pin_len_override = Some(
                    value
                        .parse::<usize>()
                        .map_err(|e| format!("invalid pin length {value}: {e}"))?,
                );
            }
            "--ip" => {
                config.ip_override = Some(
                    args.next()
                        .ok_or_else(|| "expected value after --ip".to_string())?,
                );
            }
            "--traps" => {
                let raw = args
                    .next()
                    .ok_or_else(|| "expected value after --traps".to_string())?;
                config.traps = parse_trap_list(&raw, config.pin_len_override);
            }
            "--quiet" => config.quiet = true,
            "--lock-sleep-ms" => {
                let value = args
                    .next()
                    .ok_or_else(|| "expected value after --lock-sleep-ms".to_string())?;
                let ms: u64 = value
                    .parse()
                    .map_err(|e| format!("invalid lock sleep {value}: {e}"))?;
                config.lock_sleep = Duration::from_millis(ms);
            }
            "--bayes-url" => {
                config.bayes_url = Some(
                    args.next()
                        .ok_or_else(|| "expected value after --bayes-url".to_string())?,
                );
            }
            "--bayes-token" => {
                config.bayes_token = Some(
                    args.next()
                        .ok_or_else(|| "expected value after --bayes-token".to_string())?,
                );
            }
            "--sse-url" => {
                config.sse_url = Some(
                    args.next()
                        .ok_or_else(|| "expected value after --sse-url".to_string())?,
                );
            }
            "-h" | "--help" => {
                print_usage();
                process::exit(0);
            }
            other => return Err(format!("unknown argument '{other}'")),
        }
    }

    Ok(config)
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
    let args = parse_args().map_err(|e| {
        print_usage();
        e
    })?;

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

    let trap_seed = args.traps.clone();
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
    let mut attempt = 0usize;
    let mut last_guess_time = Instant::now() - delay;

    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let mut sse_handle = spawn_sse_listener(sse_url.clone(), event_tx);

    loop {
        tokio::select! {
            Some(event) = event_rx.recv() => {
                match event {
                    StreamEvent::Round { round, pin_len } => {
                        info!(round, pin_len, "new round announced");
                        space = CandidateSpace::new(
                            pin_len,
                            args.strategy,
                            normalize_traps(trap_seed.clone(), pin_len),
                        );
                        attempt = 0;
                        last_guess_time = Instant::now() - delay;
                    }
                    StreamEvent::Lockdown { until } => {
                        let remaining = until.saturating_sub(current_ts());
                        warn!(remaining, "lockdown in effect");
                    }
                    StreamEvent::Win => info!("round resolved"),
                }
                continue;
            }
            else => {
                // fall through when no SSE event
            }
        }
        if attempt >= args.max_guesses {
            return Err(format!("exceeded max guesses ({})", args.max_guesses).into());
        }

        let elapsed = last_guess_time.elapsed();
        if delay > elapsed {
            sleep(delay - elapsed).await;
        }
        last_guess_time = Instant::now();

        let guess = match space.select_next() {
            Some(g) => g,
            None => return Err("candidate space exhausted".into()),
        };

        info!(attempt = attempt + 1, guess = %guess, "submitting guess");

        let feedback =
            submit_guess(&client, &submit_url, &guess, args.ip_override.as_deref()).await?;

        if feedback.locked {
            warn!(sleep_ms = args.lock_sleep.as_millis() as u64, "server locked; backing off");
            sleep(args.lock_sleep).await;
            continue;
        }

        attempt += 1;

        let guess_value = guess.parse::<u32>().unwrap_or(0);
        space.apply_feedback(guess_value, &feedback);

        if feedback.ok {
            info!(attempts = attempt, guess = %guess, "PIN cracked");
            break;
        }

        if let Some(ref hl) = feedback.higher_lower {
            info!(too_low = hl.too_low, too_high = hl.too_high, "higher/lower feedback");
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
    Ok(())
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
            let body: GuessResponse = resp.json().await?;
            Ok(Feedback::from_response(body))
        }
        StatusCode::TOO_MANY_REQUESTS => {
            let body: AttemptResponse =
                resp.json().await.unwrap_or(AttemptResponse { error: None });
            Err(format!(
                "rate limited: {}",
                body.error.unwrap_or_else(|| "too_many_requests".into())
            )
            .into())
        }
        status => {
            let text = resp.text().await.unwrap_or_default();
            Err(format!("server responded with {}: {}", status, text).into())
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
    loop {
        match reqwest::get(url).await {
            Ok(response) => {
                if !response.status().is_success() {
                    sleep(Duration::from_secs(1)).await;
                    continue;
                }
                let mut stream = response.bytes_stream();
                let mut event = String::new();
                while let Some(chunk) = stream.next().await {
                    let chunk = match chunk {
                        Ok(c) => c,
                        Err(_) => break,
                    };
                    if let Ok(text) = std::str::from_utf8(&chunk) {
                        for line in text.split('\n') {
                            if line.starts_with("event:") {
                                event = line[6..].trim().to_string();
                            } else if line.starts_with("data:") {
                                handle_sse_event(&event, line[5..].trim(), &tx);
                            }
                        }
                    }
                }
            }
            Err(err) => {
                warn!(?err, "sse connect error");
            }
        }
        sleep(Duration::from_secs(1)).await;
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
    if event.is_empty() {
        return;
    }
    let Ok(json) = serde_json::from_str::<serde_json::Value>(payload) else {
        return;
    };
    match json.get("type").and_then(|v| v.as_str()) {
        Some("round") => {
            let round = json
                .get("data")
                .and_then(|d| d.get("round"))
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            let pin_len = json
                .get("data")
                .and_then(|d| d.get("pin_len"))
                .and_then(|v| v.as_u64())
                .unwrap_or(6) as usize;
            let _ = tx.send(StreamEvent::Round { round, pin_len });
        }
        Some("lockdown") => {
            let until = json
                .get("data")
                .and_then(|d| d.get("until"))
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            let _ = tx.send(StreamEvent::Lockdown { until });
        }
        Some("win") => {
            let _ = tx.send(StreamEvent::Win);
        }
        _ => {}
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
            Err(format!("bayes update failed ({}): {}", status, text).into())
        }
    }
}
