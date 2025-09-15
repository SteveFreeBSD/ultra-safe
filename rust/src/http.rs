//! Axum HTTP server: routes, SSE, GraphQL, CORS
use std::{net::SocketAddr, sync::Arc, time::Duration};

use axum::{Router, routing::{get, post, any}, extract::{State, ConnectInfo, Request}, response::{IntoResponse, Response, sse::{Event, Sse}}, http::{HeaderMap, HeaderValue, StatusCode, Method}, Json};
use futures::{Stream, StreamExt};
use serde_json::json;
use tokio_stream::{wrappers::BroadcastStream, StreamMap};

use crate::state::{App, SseFrame, now_ts, normalize_msg};
use regex::Regex;

pub fn app_router(app: App) -> Router {
    let cors_layer = axum::middleware::from_fn(cors_mw);

    let ws_path = app.cfg.ws_path.clone();
    Router::new()
        .route("/health", get(health))
        .route("/stats", get(stats))
        .route("/sse", get(sse))
        .route("/event", post(post_event))
        .route("/attack", post(post_event))
        .route("/reset", get(reset))
        .route("/graphql", post(graphql))
        .route(&ws_path, get(crate::ws::ws_upgrade))
        .route("/*path", any(options_preflight))
        .with_state(app)
        .layer(cors_layer)
}

async fn cors_mw(mut req: Request, next: axum::middleware::Next) -> Result<Response, Response> {
    // Preflight handled explicitly in options_preflight
    let mut res = next.run(req).await;
    let headers = res.headers_mut();
    apply_common_headers(headers);
    Ok(res)
}

fn apply_common_headers(headers: &mut HeaderMap) {
    headers.insert("Access-Control-Allow-Origin", HeaderValue::from_static("*"));
    headers.insert("Vary", HeaderValue::from_static("Origin"));
    headers.insert("Access-Control-Allow-Methods", HeaderValue::from_static("GET, POST, OPTIONS"));
    headers.insert("Access-Control-Allow-Headers", HeaderValue::from_static("Content-Type"));
    headers.insert("Access-Control-Allow-Private-Network", HeaderValue::from_static("true"));
    headers.insert("Access-Control-Max-Age", HeaderValue::from_static("600"));
    headers.insert("Cache-Control", HeaderValue::from_static("no-cache"));
}

async fn options_preflight() -> Response {
    let mut res = Response::builder()
        .status(StatusCode::NO_CONTENT)
        .header("Content-Length", "0")
        .body(axum::body::Body::empty())
        .unwrap();
    apply_common_headers(res.headers_mut());
    res
}

async fn health() -> impl IntoResponse {
    Json(json!({"ok": true}))
}

async fn stats(State(app): State<App>) -> impl IntoResponse {
    Json(app.stats_json().await)
}

async fn reset(State(app): State<App>, axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String,String>>) -> impl IntoResponse {
    let full = q.get("full").map(|v| v == "1" || v.eq_ignore_ascii_case("true") || v.eq_ignore_ascii_case("yes") ).unwrap_or(false);
    if full {
        let mut st = app.state.write().await;
        *st = Default::default();
    } else {
        // clear round-only bits
        let mut st = app.state.write().await;
        st.events.clear();
        st.rate_window.clear();
        st.lock_until = 0;
        st.cracked = false;
        st.winner = None;
    }
    drop(app.start_round().await);
    Json(json!({"ok": true}))
}

#[derive(serde::Deserialize)]
struct AttemptIn { msg: String, #[serde(default)] ip: Option<String> }

async fn post_event(State(app): State<App>, headers: HeaderMap, ConnectInfo(addr): ConnectInfo<SocketAddr>, Json(body): Json<AttemptIn>, req: Request) -> impl IntoResponse {
    let ip = body.ip.unwrap_or_else(|| addr.ip().to_string());
    // HTTP version string
    let proto = match req.version() {
        hyper::Version::HTTP_09 => "HTTP/0.9",
        hyper::Version::HTTP_10 => "HTTP/1.0",
        hyper::Version::HTTP_11 => "HTTP/1.1",
        hyper::Version::HTTP_2 => "HTTP/2",
        hyper::Version::HTTP_3 => "HTTP/3",
        _ => "HTTP/1.1",
    }.to_string();
    let ua = headers.get("user-agent").and_then(|v| v.to_str().ok()).map(|s| s.to_string());
    let port = Some(app.cfg.port);
    let (_ok, _locked, _msg) = app.process_attempt(ip, body.msg, "HTTP1", ua, &proto, port).await;
    (StatusCode::NO_CONTENT, "")
}

async fn graphql(State(app): State<App>, headers: HeaderMap, ConnectInfo(addr): ConnectInfo<SocketAddr>, Json(body): Json<serde_json::Value>) -> impl IntoResponse {
    let q = body.get("query").and_then(|v| v.as_str()).unwrap_or("");
    let re = Regex::new(r#"crack\s*\(\s*pin\s*:\s*\"([0-9]{1,8})\"\s*\)"#).unwrap();
    let Some(cap) = re.captures(q) else {
        return (StatusCode::BAD_REQUEST, Json(json!({"errors":[{"message":"bad_request"}]})));
    };
    let pin = cap.get(1).unwrap().as_str().to_string();
    let ip = addr.ip().to_string();
    let ua = headers.get("user-agent").and_then(|v| v.to_str().ok()).map(|s| s.to_string());
    let (ok, locked, msg) = app.process_attempt(ip, pin, "GraphQL", ua, "GraphQL", Some(app.cfg.port)).await;
    let resp = json!({"data": {"crack": {"ok": ok, "round": app.state.read().await.round, "cracked": app.state.read().await.cracked, "locked": locked}}});
    (StatusCode::OK, Json(resp))
}

async fn sse(State(app): State<App>) -> Sse<impl Stream<Item = Result<Event, std::convert::Infallible>>> {
    // Prepare a stream of SSE events from broadcast channel
    let rx = app.tx.subscribe();
    let bstream = BroadcastStream::new(rx).filter_map(|res| async move { res.ok() });
    let stream = bstream.map(|frame: SseFrame| {
        let ev = Event::default().event(frame.event).data(frame.json);
        Ok::<_, std::convert::Infallible>(ev)
    });

    // Send initial hello and stats (and retry)
    let hello = Event::default().event("hello").data(serde_json::to_string(&json!({"type":"hello","ts": now_ts(),"data": {"message":"welcome"}})).unwrap());
    let init = Event::default().event("stats").data(serde_json::to_string(&json!({"type":"stats","ts": now_ts(),"data": app.stats_json().await})).unwrap());
    let init_stream = futures::stream::iter(vec![
        Ok::<_, std::convert::Infallible>(Event::default().retry(Duration::from_millis(2000))),
        Ok(hello),
        Ok(init),
    ]);

    // Also prime recent events
    let recent = { app.state.read().await.events.iter().rev().take(10).cloned().collect::<Vec<_>>() };
    let mut primed: Vec<Result<Event, std::convert::Infallible>> = Vec::new();
    for e in recent { let payload = json!({"type":"attack","ts": e.ts, "data": e}); primed.push(Ok(Event::default().event("message").data(serde_json::to_string(&payload).unwrap()))); }
    let prime_stream = futures::stream::iter(primed);

    let full = init_stream.chain(prime_stream).chain(stream);
    Sse::new(full).keep_alive(axum::response::sse::KeepAlive::new().interval(Duration::from_secs(15)).text(": keepalive"))
}

