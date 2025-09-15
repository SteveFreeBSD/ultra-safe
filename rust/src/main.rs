//! UltraSafe server (Rust) — HTTP/1.1/2 + WS (axum), optional HTTP/3 over QUIC.
//! Keeps JSON shapes and SSE frames compatible with the existing React client.

mod state;
mod http;
mod ws;
mod h3;

use std::{env, net::SocketAddr, sync::Arc, time::Duration};
use axum::{Router, extract::connect_info::IntoMakeServiceWithConnectInfo};
use tokio::signal;
use state::{App, Config};

#[tokio::main]
async fn main() {
    // Env config
    let host = env::var("ULTRASAFE_HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
    let port: u16 = env::var("ULTRASAFE_PORT").ok().and_then(|s| s.parse().ok()).unwrap_or(8088);
    let ws_path = env::var("ULTRASAFE_WS_PATH").unwrap_or_else(|_| "/ws".to_string());

    let cfg = Config{
        host: host.clone(),
        port,
        ws_path: ws_path.clone(),
        pin_env: env::var("ULTRASAFE_PIN").ok(),
        pin_min: env::var("ULTRASAFE_PIN_MIN").ok().and_then(|s| s.parse().ok()).unwrap_or(4),
        pin_max: env::var("ULTRASAFE_PIN_MAX").ok().and_then(|s| s.parse().ok()).unwrap_or(6),
        lock_window: env::var("ULTRASAFE_LOCK_WINDOW").ok().and_then(|s| s.parse().ok()).unwrap_or(5),
        lock_threshold: env::var("ULTRASAFE_LOCK_THRESHOLD").ok().and_then(|s| s.parse().ok()).unwrap_or(80),
        lock_duration: env::var("ULTRASAFE_LOCK_DURATION").ok().and_then(|s| s.parse().ok()).unwrap_or(10),
        traps_raw: env::var("ULTRASAFE_TRAPS").unwrap_or_else(|_| "0000,1234,1111".to_string()),
        round_cooldown: env::var("ULTRASAFE_ROUND_COOLDOWN").ok().and_then(|s| s.parse().ok()).unwrap_or(5),
        enable_h3: env::var("ULTRASAFE_ENABLE_H3").map(|v| matches!(&*v, "1"|"true"|"TRUE"|"yes"|"on")).unwrap_or(false),
        h3_host: env::var("ULTRASAFE_H3_HOST").unwrap_or_else(|_| "127.0.0.1".to_string()),
        h3_port: env::var("ULTRASAFE_H3_PORT").ok().and_then(|s| s.parse().ok()).unwrap_or(8443),
    };

    let app = App::new(cfg);

    // Arm initial round and start periodic stats
    app.start_round().await;
    let app_stats = app.clone();
    tokio::spawn(async move {
        loop { app_stats.publish_stats().await; tokio::time::sleep(Duration::from_secs(2)).await; }
    });

    // HTTP server
    let router = http::app_router(app.clone());
    let addr: SocketAddr = format!("{}:{}", host, port).parse().unwrap();
    let make_svc = router.into_make_service_with_connect_info::<SocketAddr>();
    println!("UltraSafe listening on {}:{} (try http://{}/health)", host, port, format!("{}:{}", host, port));

    // Optional HTTP/3 (feature+env)
    if app.cfg.enable_h3 {
        // Generate self-signed certs (dev)
        #[cfg(feature = "h3")]
        {
            let cert = rcgen::generate_simple_self_signed(vec![app.cfg.h3_host.clone()]).unwrap();
            let cert_der = cert.serialize_der().unwrap();
            let key_der = cert.serialize_private_key_der();
            let app2 = app.clone();
            tokio::spawn(async move { h3::imp::start_h3(app2, app.cfg.h3_host.clone(), app.cfg.h3_port, cert_der, key_der).await; });
        }
        #[cfg(not(feature = "h3"))]
        {
            println!("UltraSafe H3 disabled (feature not enabled)");
        }
    }

    axum::Server::bind(&addr)
        .serve(make_svc)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .unwrap();
}

async fn shutdown_signal() {
    let ctrl_c = async {
        signal::ctrl_c().await.expect("failed to install Ctrl+C handler");
    };
    #[cfg(unix)]
    let terminate = async {
        use tokio::signal::unix::{signal, SignalKind};
        let mut term = signal(SignalKind::terminate()).expect("failed to install signal handler");
        term.recv().await;
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! { _ = ctrl_c => {}, _ = terminate => {} }
}

