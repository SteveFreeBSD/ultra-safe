//! Axum HTTP server: routes, SSE, GraphQL, CORS
use std::{net::SocketAddr, time::Duration};

use axum::{
    extract::DefaultBodyLimit,
    extract::{ConnectInfo, State},
    http::{header, header::HeaderName, HeaderMap, HeaderValue, Request, StatusCode},
    middleware::Next,
    response::{
        sse::{Event, Sse},
        IntoResponse, Response,
    },
    routing::{any, get, post},
    Json, Router,
};
use futures::{Stream, StreamExt};
use once_cell::sync::Lazy;
use serde::Serialize;
use serde_json::json;
use tokio_stream::wrappers::BroadcastStream;
use tracing::{error, warn};

use crate::state::{now_ts, App, BayesSnapshot, LeaderRec, SseFrame};
use regex::Regex;

static GRAPHQL_REGEX: Lazy<Option<Regex>> =
    Lazy::new(
        || match Regex::new(r#"crack\s*\(\s*pin\s*:\s*"([0-9]{1,8})"\s*\)"#) {
            Ok(re) => Some(re),
            Err(err) => {
                error!(?err, "failed to compile GraphQL regex");
                None
            }
        },
    );

static GUESS_PAYLOAD_REGEX: Lazy<Option<Regex>> = Lazy::new(|| match Regex::new(r"^[0-9]{4,6}$") {
    Ok(re) => Some(re),
    Err(err) => {
        error!(?err, "failed to compile guess payload regex");
        None
    }
});

pub fn app_router(app: App) -> Router {
    let ws_path = app.cfg.ws_path.clone();
    let admin_routes = Router::new()
        .route("/stats", get(stats))
        .route("/reset", get(reset))
        .route("/metrics", get(metrics))
        .route("/round/rotate", post(rotate_round))
        .route_layer(axum::middleware::from_fn_with_state(
            app.clone(),
            admin_token_mw,
        ));

    let mut router = Router::new()
        .route("/health", get(health))
        .merge(admin_routes)
        .route("/sse", get(sse))
        .route("/event", post(post_event))
        .route("/attack", post(post_event))
        .route("/graphql", post(graphql))
        .route("/bayes-update", post(bayes_update))
        .route(&ws_path, get(crate::ws::ws_upgrade))
        .route("/*path", any(options_preflight))
        .layer(axum::middleware::from_fn_with_state(app.clone(), cors_mw))
        .layer(DefaultBodyLimit::max(1024));

    if app.cfg.feature_leaderboard_api {
        router = router.route("/leaderboard", get(leaderboard));
    }

    router.with_state(app)
}

async fn cors_mw(
    State(app): State<App>,
    req: Request<axum::body::Body>,
    next: Next,
) -> Result<Response, Response> {
    let origin = req.headers().get(header::ORIGIN).cloned();
    let mut res = next.run(req).await;

    if let Some(origin) = origin {
        if let Ok(origin_str) = origin.to_str() {
            if app.cfg.allowed_origins.contains(&"*".to_string())
                || app.cfg.allowed_origins.contains(&origin_str.to_string())
            {
                res.headers_mut()
                    .insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin);
            }
        }
    }

    apply_common_headers(res.headers_mut());
    Ok(res)
}

async fn admin_token_mw(
    State(app): State<App>,
    req: Request<axum::body::Body>,
    next: Next,
) -> Result<Response, Response> {
    let expected = app
        .cfg
        .admin_token
        .as_deref()
        .filter(|token| !token.is_empty());

    if let Some(expected) = expected {
        let provided = req
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .map(|value| {
                if let Some(rest) = value.strip_prefix("Bearer ") {
                    rest.trim()
                } else if let Some(rest) = value.strip_prefix("bearer ") {
                    rest.trim()
                } else {
                    value.trim()
                }
            });

        if provided != Some(expected) {
            warn!(path = %req.uri(), "admin token rejected");
            let mut res = (
                StatusCode::UNAUTHORIZED,
                Json(json!({"error": "unauthorized"})),
            )
                .into_response();
            res.headers_mut().insert(
                header::WWW_AUTHENTICATE,
                HeaderValue::from_static("Bearer realm=\"UltraSafe\""),
            );
            apply_common_headers(res.headers_mut());
            return Err(res);
        }
    }

    Ok(next.run(req).await)
}

fn apply_common_headers(headers: &mut HeaderMap) {
    headers.insert(header::VARY, HeaderValue::from_static("Origin"));
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("GET, POST, OPTIONS"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static("Content-Type, Authorization"),
    );
    headers.insert(
        HeaderName::from_static("access-control-allow-private-network"),
        HeaderValue::from_static("true"),
    );
    headers.insert(
        header::ACCESS_CONTROL_MAX_AGE,
        HeaderValue::from_static("600"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    headers.insert(
        header::STRICT_TRANSPORT_SECURITY,
        HeaderValue::from_static("max-age=31536000; includeSubDomains"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'self'"),
    );
}

async fn options_preflight() -> Response {
    let mut res = Response::new(axum::body::Body::empty());
    *res.status_mut() = StatusCode::NO_CONTENT;
    res.headers_mut()
        .insert("Content-Length", HeaderValue::from_static("0"));
    apply_common_headers(res.headers_mut());
    res
}

async fn health() -> impl IntoResponse {
    Json(json!({"ok": true}))
}

async fn stats(State(app): State<App>) -> impl IntoResponse {
    Json(app.stats_json().await)
}

async fn leaderboard(State(app): State<App>) -> impl IntoResponse {
    if !app.cfg.feature_leaderboard_api {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "leaderboard_disabled"})),
        );
    }

    let st = app.state.read().await;
    let mut board: Vec<(String, LeaderRec)> = st
        .leaderboard
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    board.sort_by(|a, b| {
        let (aw, bw) = (a.1.wins, b.1.wins);
        if bw != aw {
            return bw.cmp(&aw);
        }
        let ab = a.1.best_attempts.unwrap_or(u64::MAX);
        let bb = b.1.best_attempts.unwrap_or(u64::MAX);
        ab.cmp(&bb)
    });
    (
        StatusCode::OK,
        Json(json!({
            "leaderboard": board
                .into_iter()
                .map(|(ip, rec)| json!({
                    "ip": ip,
                    "wins": rec.wins,
                    "best_attempts": rec.best_attempts,
                    "last_win_ts": rec.last_win_ts
                }))
                .collect::<Vec<_>>()
        })),
    )
}

async fn rotate_round(State(app): State<App>) -> impl IntoResponse {
    app.start_round().await;
    let st = app.state.read().await;
    Json(json!({"ok": true, "round": st.round, "pin_len": st.secret_pin.len()}))
}

async fn reset(
    State(app): State<App>,
    axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> impl IntoResponse {
    let full = q
        .get("full")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true") || v.eq_ignore_ascii_case("yes"))
        .unwrap_or(false);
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
    let _ = app.start_round().await;
    Json(json!({"ok": true}))
}

#[derive(serde::Deserialize)]
struct AttemptIn {
    msg: String,
    #[serde(default)]
    ip: Option<String>,
}

async fn post_event(
    State(app): State<App>,
    headers: HeaderMap,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(body): Json<AttemptIn>,
) -> impl IntoResponse {
    if let Some(re) = &*GUESS_PAYLOAD_REGEX {
        if !re.is_match(&body.msg) {
            warn!(guess = %body.msg, "invalid guess payload");
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({"error": "bad_request"})),
            )
                .into_response();
        }
    }

    let ip = body.ip.unwrap_or_else(|| addr.ip().to_string());
    let proto = "HTTP/1.1".to_string();
    let ua = headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let port = Some(app.cfg.port);
    let outcome = app
        .process_attempt(ip, body.msg, "HTTP1", ua, &proto, port)
        .await;
    (StatusCode::OK, Json(outcome)).into_response()
}

async fn graphql(
    State(app): State<App>,
    headers: HeaderMap,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(body): Json<serde_json::Value>,
) -> impl IntoResponse {
    let q = body.get("query").and_then(|v| v.as_str()).unwrap_or("");
    let Some(re) = &*GRAPHQL_REGEX else {
        error!("GraphQL regex unavailable");
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"errors":[{"message":"unavailable"}]})),
        );
    };
    let Some(cap) = re.captures(q) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"errors":[{"message":"bad_request"}]})),
        );
    };
    let Some(pin_match) = cap.get(1) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"errors":[{"message":"bad_request"}]})),
        );
    };
    let pin = pin_match.as_str().to_string();
    let ip = addr.ip().to_string();
    let ua = headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let outcome = app
        .process_attempt(ip, pin, "GraphQL", ua, "GraphQL", Some(app.cfg.port))
        .await;
    let resp = json!({"data": {"crack": {"ok": outcome.ok, "round": outcome.round, "cracked": outcome.cracked, "locked": outcome.locked}}});
    (StatusCode::OK, Json(resp))
}

async fn bayes_update(State(app): State<App>, headers: HeaderMap) -> impl IntoResponse {
    if !app.cfg.enable_bayes_endpoint {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "bayes_disabled"})),
        );
    }

    let expected = match app.cfg.bayes_token.as_deref() {
        Some(token) if !token.is_empty() => token,
        _ => {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({"error": "bayes_token_missing"})),
            )
        }
    };

    let auth_header = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let provided = auth_header.strip_prefix("Bearer ").unwrap_or(auth_header);
    if provided != expected {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({"error": "unauthorized"})),
        );
    }

    let now = now_ts();
    if !app.consume_bayes_quota(now).await {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({"error": "rate_limited"})),
        );
    }

    let snapshot = match app.bayes_snapshot().await {
        Some(s) => s,
        None => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({"error": "unavailable"})),
            )
        }
    };

    let BayesSnapshot {
        round,
        pin_len,
        remaining,
        entropy_bits,
        samples,
        last_update_ts,
    } = snapshot;

    let response = json!({
        "round": round,
        "pin_len": pin_len,
        "remaining": remaining,
        "entropy_bits": entropy_bits,
        "samples": samples,
        "last_update_ts": last_update_ts,
        "ts": now,
    });
    (StatusCode::OK, Json(response))
}

async fn metrics(State(app): State<App>) -> Response {
    if !app.cfg.enable_metrics_game {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "metrics_disabled"})),
        )
            .into_response();
    }

    match app.gather_metrics() {
        Some(text) => {
            let mut response = Response::new(axum::body::Body::from(text));
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/plain; version=0.0.4; charset=utf-8"),
            );
            response
        }
        None => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"error": "metrics_unavailable"})),
        )
            .into_response(),
    }
}

fn build_sse_event(event: &'static str, value: serde_json::Value, context: &str) -> Option<Event> {
    serialize_json(&value, context).map(|data| Event::default().event(event).data(data))
}

fn serialize_json<T: Serialize>(value: &T, context: &str) -> Option<String> {
    match serde_json::to_string(value) {
        Ok(json) => Some(json),
        Err(err) => {
            error!(%context, ?err, "failed to serialize SSE payload");
            None
        }
    }
}

async fn sse(
    State(app): State<App>,
) -> Sse<impl Stream<Item = Result<Event, std::convert::Infallible>>> {
    // Prepare a stream of SSE events from broadcast channel
    let rx = app.tx.subscribe();
    let bstream = BroadcastStream::new(rx).filter_map(|res| async move { res.ok() });
    let stream = bstream.map(|frame: SseFrame| {
        let ev = Event::default().event(frame.event).data(frame.json);
        Ok::<_, std::convert::Infallible>(ev)
    });

    // Send initial hello and stats (and retry)
    let mut init_events: Vec<Result<Event, std::convert::Infallible>> =
        vec![Ok(Event::default().retry(Duration::from_millis(2000)))];
    if let Some(event) = build_sse_event(
        "hello",
        json!({"type":"hello","ts": now_ts(),"data": {"message":"welcome"}}),
        "sse hello",
    ) {
        init_events.push(Ok(event));
    }
    if let Some(event) = build_sse_event(
        "stats",
        json!({"type":"stats","ts": now_ts(),"data": app.stats_json().await}),
        "sse stats",
    ) {
        init_events.push(Ok(event));
    }
    let init_stream = futures::stream::iter(init_events);

    // Also prime recent events
    let recent = {
        app.state
            .read()
            .await
            .events
            .iter()
            .rev()
            .take(10)
            .cloned()
            .collect::<Vec<_>>()
    };
    let mut primed: Vec<Result<Event, std::convert::Infallible>> = Vec::new();
    for e in recent {
        let payload = json!({"type":"attack","ts": e.ts, "data": e});
        if let Some(event) = build_sse_event("message", payload, "sse recent attack") {
            primed.push(Ok(event));
        }
    }
    let prime_stream = futures::stream::iter(primed);

    let full = init_stream.chain(prime_stream).chain(stream);
    Sse::new(full).keep_alive(
        axum::response::sse::KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text(": keepalive"),
    )
}
