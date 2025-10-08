//! UltraSafe server (Rust) — HTTP/1.1/2 + WS (axum), optional HTTP/3 over QUIC.
//! Keeps JSON shapes and SSE frames compatible with the existing React client.

mod h3;
mod http;
mod security;
mod state;
#[cfg(feature = "persistence_sqlite")]
mod storage;
mod ws;

use anyhow::{bail, Context, Result};
use axum_server::{tls_rustls::RustlsConfig, Handle};
use hyper::Uri;
use security::parse_ip_list;
use state::{App, Config};
use std::{env, net::SocketAddr, path::Path, time::Duration};
use tokio::{net::TcpListener, signal};
use tracing::{error, info, warn};

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<String> = env::args().collect();
    let test_mode = args.iter().any(|a| a == "--test-mode");

    init_tracing(if test_mode { "debug" } else { "info" });

    let env_file = load_env()?;
    match env_file {
        Some(path) => info!(path = %path, "loaded environment file"),
        None => info!("using process environment (no .env file loaded)"),
    }

    let cfg = build_config(test_mode)?;
    if test_mode {
        info!("test mode enabled");
    }
    info!(
        host = %cfg.host,
        port = cfg.port,
        ws_path = %cfg.ws_path,
        enable_h3 = cfg.enable_h3,
        enable_tls = cfg.tls_enable,
        tls_self_signed = cfg.tls_self_signed,
        feedback_higher_lower = cfg.feedback_higher_lower,
        feedback_bulls_cows = cfg.feedback_bulls_cows,
        enable_bayes_endpoint = cfg.enable_bayes_endpoint,
        enable_metrics = cfg.enable_metrics_game,
        sqlite = cfg.sqlite_path.as_deref().unwrap_or("<none>"),
        "config loaded"
    );

    let app = App::new(cfg.clone());

    app.start_round().await;

    let app_stats = app.clone();
    tokio::spawn(async move {
        loop {
            app_stats.publish_stats().await;
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    });

    let router = http::app_router(app.clone());
    let addr: SocketAddr = format!("{}:{}", cfg.host, cfg.port)
        .parse()
        .with_context(|| "invalid bind address")?;
    let make_svc = router.into_make_service_with_connect_info::<SocketAddr>();

    if app.cfg.enable_h3 {
        #[cfg(feature = "h3")]
        {
            match rcgen::generate_simple_self_signed(vec![app.cfg.h3_host.clone()]) {
                Ok(cert) => match (cert.serialize_der(), cert.serialize_private_key_der()) {
                    (Ok(cert_der), key_der) => {
                        let app2 = app.clone();
                        tokio::spawn(async move {
                            h3::imp::start_h3(
                                app2,
                                app.cfg.h3_host.clone(),
                                app.cfg.h3_port,
                                cert_der,
                                key_der,
                            )
                            .await;
                        });
                    }
                    (Err(err), _) => warn!(?err, "failed to serialize H3 certificate"),
                },
                Err(err) => warn!(?err, "failed to generate H3 certificate"),
            }
        }
        #[cfg(not(feature = "h3"))]
        {
            warn!("UltraSafe H3 disabled (feature not enabled)");
        }
    }

    if cfg.tls_enable {
        let tls_config = build_tls_config(&cfg).await?;
        info!(address = %addr, "UltraSafe listening (TLS)");
        let handle = Handle::new();
        let server = axum_server::bind_rustls(addr, tls_config)
            .handle(handle.clone())
            .serve(make_svc);
        tokio::pin!(server);
        tokio::select! {
            res = &mut server => res.context("server error"),
            _ = shutdown_signal() => {
                handle.graceful_shutdown(Some(Duration::from_secs(5)));
                (&mut server).await.context("server error")
            }
        }
    } else {
        let listener = TcpListener::bind(addr)
            .await
            .with_context(|| format!("failed to bind on {addr}"))?;
        match listener.local_addr() {
            Ok(actual) => info!(address = %actual, "UltraSafe listening"),
            Err(err) => warn!(?err, "unable to determine bound address"),
        }

        axum::serve(listener, make_svc)
            .with_graceful_shutdown(shutdown_signal())
            .await
            .context("server error")
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(err) = signal::ctrl_c().await {
            error!(?err, "failed to install Ctrl+C handler");
        }
    };
    #[cfg(unix)]
    let terminate = async {
        use tokio::signal::unix::{signal, SignalKind};
        match signal(SignalKind::terminate()) {
            Ok(mut term) => {
                term.recv().await;
            }
            Err(err) => error!(?err, "failed to install terminate handler"),
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! { _ = ctrl_c => {}, _ = terminate => {} }
}

fn init_tracing(level: &str) {
    let env_filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(level));

    let log_format = env::var("ULTRASAFE_LOG_FORMAT")
        .unwrap_or_else(|_| String::from("text"))
        .to_ascii_lowercase();

    match log_format.as_str() {
        "json" => {
            let _ = tracing_subscriber::fmt()
                .with_env_filter(env_filter.clone())
                .with_target(false)
                .json()
                .with_span_list(false)
                .with_current_span(false)
                .try_init();
        }
        _ => {
            let _ = tracing_subscriber::fmt()
                .with_env_filter(env_filter)
                .with_target(false)
                .try_init();
        }
    }
}

fn load_env() -> Result<Option<String>> {
    if let Ok(path) = env::var("ULTRASAFE_ENV_FILE") {
        dotenvy::from_filename(&path)
            .with_context(|| format!("failed to load env file from ULTRASAFE_ENV_FILE ({path})"))?;
        return Ok(Some(path));
    }

    if let Ok(profile) = env::var("ULTRASAFE_ENV") {
        let candidate = format!("config/{profile}.env");
        if Path::new(&candidate).exists() {
            dotenvy::from_filename(&candidate)
                .with_context(|| format!("failed to load env profile '{profile}'"))?;
            return Ok(Some(candidate));
        } else {
            warn!(profile = %profile, path = %candidate, "env profile not found, falling back");
        }
    }

    if Path::new(".env").exists() {
        dotenvy::from_filename(".env").context("failed to load .env file")?;
        return Ok(Some(".env".to_string()));
    }

    Ok(None)
}

fn build_config(test_mode: bool) -> Result<Config> {
    let allowed_origins = env::var("ULTRASAFE_ALLOWED_ORIGINS")
        .map(|s| {
            s.split(',')
                .filter_map(|token| {
                    let trimmed = token.trim();
                    if trimmed.is_empty() {
                        None
                    } else {
                        Some(trimmed.to_string())
                    }
                })
                .collect()
        })
        .unwrap_or_else(|_| Vec::new());

    let tls_self_signed_hosts = env::var("ULTRASAFE_TLS_SELF_SIGNED_HOSTS")
        .map(|s| {
            s.split(',')
                .filter_map(|token| {
                    let trimmed = token.trim();
                    if trimmed.is_empty() {
                        None
                    } else {
                        Some(trimmed.to_string())
                    }
                })
                .collect()
        })
        .unwrap_or_else(|_| Vec::new());

    let admin_token = env::var("ULTRASAFE_ADMIN_TOKEN")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let ip_allow = match env::var("ULTRASAFE_IP_ALLOW") {
        Ok(raw) if !raw.trim().is_empty() => parse_ip_list(&raw)?,
        _ => Vec::new(),
    };
    let ip_block = match env::var("ULTRASAFE_IP_BLOCK") {
        Ok(raw) if !raw.trim().is_empty() => parse_ip_list(&raw)?,
        _ => Vec::new(),
    };
    let trusted_proxies = match env::var("ULTRASAFE_TRUSTED_PROXIES") {
        Ok(raw) if !raw.trim().is_empty() => parse_ip_list(&raw)?,
        _ => Vec::new(),
    };

    let mut cfg = Config {
        host: env::var("ULTRASAFE_HOST").unwrap_or_else(|_| "127.0.0.1".to_string()),
        port: parse_env("ULTRASAFE_PORT", 8088)?,
        ws_path: env::var("ULTRASAFE_WS_PATH").unwrap_or_else(|_| "/ws".to_string()),
        allowed_origins,
        pin_env: env::var("ULTRASAFE_PIN").ok(),
        pin_min: parse_env("ULTRASAFE_PIN_MIN", 4)?,
        pin_max: parse_env("ULTRASAFE_PIN_MAX", 6)?,
        lock_window: parse_env("ULTRASAFE_LOCK_WINDOW", 5)?,
        lock_threshold: parse_env("ULTRASAFE_LOCK_THRESHOLD", 80)?,
        lock_duration: parse_env("ULTRASAFE_LOCK_DURATION", 10)?,
        per_ip_window: parse_env("ULTRASAFE_PERIP_WINDOW", 60)?,
        per_ip_threshold: parse_env("ULTRASAFE_PERIP_THRESHOLD", 0)?,
        traps_raw: env::var("ULTRASAFE_TRAPS").unwrap_or_else(|_| "0000,1234,1111".to_string()),
        round_cooldown: parse_env("ULTRASAFE_ROUND_COOLDOWN", 5)?,
        enable_h3: parse_bool("ULTRASAFE_ENABLE_H3"),
        h3_host: env::var("ULTRASAFE_H3_HOST").unwrap_or_else(|_| "127.0.0.1".to_string()),
        h3_port: parse_env("ULTRASAFE_H3_PORT", 8443)?,
        tls_enable: parse_bool("ULTRASAFE_TLS_ENABLE"),
        tls_cert_path: env::var("ULTRASAFE_TLS_CERT_PATH")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        tls_key_path: env::var("ULTRASAFE_TLS_KEY_PATH")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        tls_self_signed: parse_bool("ULTRASAFE_TLS_SELF_SIGNED"),
        tls_self_signed_hosts,
        admin_token,
        feedback_higher_lower: parse_bool("ULTRASAFE_FEEDBACK_HIGHER_LOWER"),
        feedback_bulls_cows: parse_bool("ULTRASAFE_FEEDBACK_BULLS_COWS"),
        enable_bayes_endpoint: parse_bool("ULTRASAFE_BAYES_ENABLE"),
        bayes_token: env::var("ULTRASAFE_BAYES_TOKEN").ok(),
        bayes_rate_limit: parse_env("ULTRASAFE_BAYES_RATE_LIMIT", 30)?,
        bayes_rate_window: parse_env("ULTRASAFE_BAYES_RATE_WINDOW", 60)?,
        enable_metrics_game: parse_bool("ULTRASAFE_METRICS_GAME"),
        sqlite_enable: parse_bool("ULTRASAFE_DB_ENABLE"),
        sqlite_path: env::var("ULTRASAFE_DB_PATH").ok(),
        sqlite_retention_days: parse_env("ULTRASAFE_DB_RETENTION_DAYS", 0)?,
        sqlite_prune_batch: parse_env("ULTRASAFE_DB_PRUNE_BATCH", 500)?,
        feature_extended_stats: parse_bool("ULTRASAFE_FEATURE_EXTENDED_STATS"),
        feature_leaderboard_api: parse_bool("ULTRASAFE_FEATURE_LEADERBOARD"),
        ip_allow,
        ip_block,
        trusted_proxies,
        hmac_enable: parse_bool("ULTRASAFE_HMAC_ENABLE"),
        hmac_key: env::var("ULTRASAFE_HMAC_KEY")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map(|s| s.into_bytes()),
        feature_graphql_enable: parse_bool("ULTRASAFE_GRAPHQL_ENABLE"),
    };

    if test_mode {
        cfg.host = "127.0.0.1".to_string();
        cfg.port = 8088;
        cfg.pin_env = Some("123456".to_string());
        cfg.pin_min = 6;
        cfg.pin_max = 6;
        cfg.feedback_higher_lower = true;
        cfg.feedback_bulls_cows = true;
        cfg.enable_metrics_game = true;
        cfg.tls_enable = false;
        cfg.sqlite_enable = false;
        cfg.feature_extended_stats = false;
        cfg.feature_leaderboard_api = false;
        cfg.feature_graphql_enable = true;
        cfg.hmac_enable = false;
    }

    validate_config(cfg)
}

fn parse_env<T>(key: &str, default: T) -> Result<T>
where
    T: std::str::FromStr,
    T::Err: std::error::Error + Send + Sync + 'static,
{
    match env::var(key) {
        Ok(val) => val
            .parse::<T>()
            .with_context(|| format!("invalid value for {key}")),
        Err(env::VarError::NotPresent) => Ok(default),
        Err(err) => Err(err).with_context(|| format!("failed to read {key}")),
    }
}

fn parse_bool(key: &str) -> bool {
    matches!(
        env::var(key).ok().as_deref(),
        Some("1" | "true" | "TRUE" | "yes" | "on")
    )
}

fn validate_config(mut cfg: Config) -> Result<Config> {
    validate_allowed_origins(&cfg.allowed_origins)?;
    if cfg.sqlite_enable {
        if !cfg!(feature = "persistence_sqlite") {
            warn!("ULTRASAFE_DB_ENABLE ignored (binary built without persistence_sqlite feature)");
            cfg.sqlite_enable = false;
        } else if cfg.sqlite_path.as_deref().unwrap_or("").is_empty() {
            bail!("ULTRASAFE_DB_PATH must be set when ULTRASAFE_DB_ENABLE=1");
        }
    }
    if cfg.tls_enable {
        if cfg.tls_self_signed {
            if cfg.tls_cert_path.is_some() || cfg.tls_key_path.is_some() {
                warn!("TLS self-signed mode ignores provided cert/key paths");
            }
        } else {
            if cfg.tls_cert_path.as_deref().unwrap_or("").is_empty() {
                bail!("ULTRASAFE_TLS_CERT_PATH must be set when TLS is enabled");
            }
            if cfg.tls_key_path.as_deref().unwrap_or("").is_empty() {
                bail!("ULTRASAFE_TLS_KEY_PATH must be set when TLS is enabled");
            }
        }
    }
    if cfg.hmac_enable && cfg.hmac_key.as_ref().map(|k| k.is_empty()).unwrap_or(true) {
        bail!("ULTRASAFE_HMAC_KEY must be set when HMAC validation is enabled");
    }
    if cfg.pin_min == 0 || cfg.pin_max == 0 {
        bail!("pin length must be >= 1");
    }
    if cfg.pin_min > cfg.pin_max {
        bail!("pin min cannot exceed pin max");
    }
    if cfg.lock_threshold == 0 {
        bail!("lock threshold must be > 0");
    }
    if cfg.lock_duration == 0 {
        bail!("lock duration must be > 0");
    }
    if cfg.per_ip_threshold > 0 && cfg.per_ip_window <= 0 {
        bail!("ULTRASAFE_PERIP_WINDOW must be > 0 when ULTRASAFE_PERIP_THRESHOLD is set");
    }
    if cfg.per_ip_threshold == 0 && cfg.per_ip_window < 0 {
        bail!("ULTRASAFE_PERIP_WINDOW cannot be negative");
    }
    if cfg.sqlite_prune_batch == 0 {
        bail!("ULTRASAFE_DB_PRUNE_BATCH must be > 0");
    }
    if cfg.enable_bayes_endpoint && cfg.bayes_token.as_deref().unwrap_or("").is_empty() {
        bail!("ULTRASAFE_BAYES_TOKEN must be set when bayes endpoint is enabled");
    }
    Ok(cfg)
}

fn validate_allowed_origins(origins: &[String]) -> Result<()> {
    if origins.is_empty() {
        return Ok(());
    }

    let mut saw_wildcard = false;
    for origin in origins {
        if origin == "*" {
            saw_wildcard = true;
            continue;
        }

        let parsed: Uri = origin
            .parse()
            .with_context(|| format!("invalid origin '{origin}'"))?;

        let Some(scheme) = parsed.scheme_str() else {
            bail!("origin '{origin}' must include a scheme (http or https)");
        };
        if scheme != "http" && scheme != "https" {
            bail!("origin '{origin}' must use http or https scheme");
        }

        if parsed.host().is_none() {
            bail!("origin '{origin}' must include a host");
        }

        if let Some(path_and_query) = parsed.path_and_query() {
            if path_and_query.path() != "/" || path_and_query.query().is_some() {
                bail!("origin '{origin}' cannot include a path or query");
            }
        }
    }

    if saw_wildcard && origins.len() > 1 {
        bail!("'ULTRASAFE_ALLOWED_ORIGINS' cannot mix '*' with explicit origins");
    }

    Ok(())
}

async fn build_tls_config(cfg: &Config) -> Result<RustlsConfig> {
    if cfg.tls_self_signed {
        let hosts = if cfg.tls_self_signed_hosts.is_empty() {
            if cfg.host == "0.0.0.0" {
                vec!["localhost".to_string()]
            } else {
                vec![cfg.host.clone()]
            }
        } else {
            cfg.tls_self_signed_hosts.clone()
        };
        let cert = rcgen::generate_simple_self_signed(hosts.clone())
            .with_context(|| format!("failed to generate self-signed certificate for {hosts:?}"))?;
        let cert_pem = cert
            .serialize_pem()
            .context("failed to serialize self-signed certificate")?;
        let key_pem = cert.serialize_private_key_pem();
        RustlsConfig::from_pem(cert_pem.into_bytes(), key_pem.into_bytes())
            .await
            .context("failed to build rustls config from self-signed cert")
    } else {
        let cert_path = cfg
            .tls_cert_path
            .as_ref()
            .context("ULTRASAFE_TLS_CERT_PATH must be set when TLS is enabled")?;
        let key_path = cfg
            .tls_key_path
            .as_ref()
            .context("ULTRASAFE_TLS_KEY_PATH must be set when TLS is enabled")?;
        RustlsConfig::from_pem_file(cert_path, key_path)
            .await
            .with_context(|| {
                format!("failed to load TLS certificate ({cert_path}) or key ({key_path})")
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowed_origins_accepts_valid_entries() {
        let origins = vec!["https://game.example".to_string()];
        assert!(validate_allowed_origins(&origins).is_ok());
    }

    #[test]
    fn allowed_origins_rejects_path_segments() {
        let origins = vec!["https://game.example/admin".to_string()];
        assert!(validate_allowed_origins(&origins).is_err());
    }

    #[test]
    fn allowed_origins_rejects_mixed_wildcard() {
        let origins = vec!["*".to_string(), "https://example".to_string()];
        assert!(validate_allowed_origins(&origins).is_err());
    }
}
