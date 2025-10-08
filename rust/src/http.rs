//! Axum HTTP server: routes, SSE, GraphQL, CORS
use std::{net::IpAddr, net::SocketAddr, sync::Arc, time::Duration, time::Instant};

use axum::{
    body::{Body, Bytes},
    extract::{ConnectInfo, DefaultBodyLimit, State},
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
use hex::decode;
use hmac::{Hmac, Mac};
use ipnet::IpNet;
use once_cell::sync::Lazy;
use serde::Serialize;
use serde_json::json;
use sha2::Sha256;
use tokio_stream::wrappers::BroadcastStream;
use tower_http::trace::TraceLayer;
use tracing::{error, warn};
use uuid::Uuid;

use crate::state::{now_ts, App, BayesSnapshot, LeaderRec, SseFrame};
use regex::Regex;

#[cfg(feature = "graphql")]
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

type HmacSha256 = Hmac<Sha256>;

const OPENAPI_SPEC: &str = include_str!("../../docs/api/openapi.json");

#[derive(Serialize)]
struct ApiError {
    error: ApiErrorBody,
}

#[derive(Serialize)]
struct ApiErrorBody {
    code: &'static str,
    message: &'static str,
}

fn error_response(status: StatusCode, code: &'static str, message: &'static str) -> Response {
    let payload = Json(ApiError {
        error: ApiErrorBody { code, message },
    });
    let mut res = (status, payload).into_response();
    apply_common_headers(res.headers_mut());
    res
}

pub fn app_router(app: App) -> Router {
    let ws_path = app.cfg.ws_path.clone();
    let trace_trusted = Arc::new(app.cfg.trusted_proxies.clone());
    let admin_routes = Router::new()
        .route("/stats", get(stats))
        .route("/reset", get(reset))
        .route("/metrics", get(metrics))
        .route("/round/rotate", post(rotate_round))
        .route("/admin/ip-reload", post(ip_reload))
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
        .route("/bayes-update", post(bayes_update))
        .route("/openapi.json", get(openapi_spec))
        .route(&ws_path, get(crate::ws::ws_upgrade))
        .route("/*path", any(options_preflight))
        .layer(
            TraceLayer::new_for_http()
                .make_span_with({
                    let trace_trusted = Arc::clone(&trace_trusted);
                    move |request: &Request<_>| {
                        let request_id = Uuid::new_v4();
                        let method = request.method().clone();
                        let path = request.uri().path().to_string();
                        let remote = extract_client_ip(request, trace_trusted.as_ref())
                            .map(|ip| ip.to_string())
                            .unwrap_or_else(|| "<unknown>".to_string());
                        tracing::info_span!(
                            "http.request",
                            request_id = %request_id,
                            method = %method,
                            path = %path,
                            remote_ip = %remote,
                            status = tracing::field::Empty,
                            latency_ms = tracing::field::Empty
                        )
                    }
                })
                .on_response(
                    |response: &Response<_>, latency: Duration, span: &tracing::Span| {
                        span.record(
                            "status",
                            tracing::field::display(response.status().as_u16()),
                        );
                        span.record("latency_ms", tracing::field::display(latency.as_millis()));
                        tracing::info!(
                            status = response.status().as_u16(),
                            latency_ms = latency.as_millis(),
                            "request completed"
                        );
                    },
                ),
        )
        .layer(axum::middleware::from_fn_with_state(
            app.clone(),
            metrics_mw,
        ))
        .layer(axum::middleware::from_fn_with_state(app.clone(), cors_mw))
        .layer(axum::middleware::from_fn_with_state(
            app.clone(),
            ip_filter_mw,
        ))
        .layer(DefaultBodyLimit::max(1024));

    #[cfg(feature = "graphql")]
    {
        if app.cfg.feature_graphql_enable {
            router = router.route("/graphql", post(graphql));
        } else {
            router = router.route("/graphql", post(graphql_disabled));
        }
    }
    #[cfg(not(feature = "graphql"))]
    {
        if app.cfg.feature_graphql_enable {
            warn!("GraphQL requested via ULTRASAFE_GRAPHQL_ENABLE, but binary was built without the graphql feature");
        }
        router = router.route("/graphql", post(graphql_disabled));
    }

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

async fn ip_filter_mw(
    State(app): State<App>,
    req: Request<Body>,
    next: Next,
) -> Result<Response, Response> {
    if let Some(ip) = extract_client_ip(&req, &app.cfg.trusted_proxies) {
        if !app.check_ip_allowed(ip).await {
            app.record_ip_denied();
            let method = req.method().as_str().to_string();
            let path = req.uri().path().to_string();
            app.record_http_request(
                &method,
                if path.is_empty() { "/" } else { &path },
                StatusCode::FORBIDDEN.as_u16(),
                Duration::from_secs(0),
            );
            let res = error_response(
                StatusCode::FORBIDDEN,
                "forbidden",
                "IP is not permitted to access this resource",
            );
            return Err(res);
        }
    }

    Ok(next.run(req).await)
}

async fn metrics_mw(
    State(app): State<App>,
    req: Request<Body>,
    next: Next,
) -> Result<Response, Response> {
    let method = req.method().as_str().to_string();
    let path = req.uri().path().to_string();
    let start = Instant::now();
    let res = next.run(req).await;
    let latency = start.elapsed();
    let status = res.status().as_u16();
    let path_label = if path.is_empty() { "/" } else { path.as_str() };
    app.record_http_request(&method, path_label, status, latency);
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
            let method = req.method().as_str().to_string();
            let path = req.uri().path().to_string();
            app.record_http_request(
                &method,
                if path.is_empty() { "/" } else { &path },
                StatusCode::UNAUTHORIZED.as_u16(),
                Duration::from_secs(0),
            );
            let mut res = error_response(
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                "Valid admin token required",
            );
            res.headers_mut().insert(
                header::WWW_AUTHENTICATE,
                HeaderValue::from_static("Bearer realm=\"UltraSafe\""),
            );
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

fn extract_client_ip(req: &Request<Body>, trusted_proxies: &[IpNet]) -> Option<IpAddr> {
    let peer_ip = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|connect| connect.0.ip());

    if let Some(peer) = peer_ip {
        if !trusted_proxies.is_empty() && trusted_proxies.iter().any(|net| net.contains(&peer)) {
            if let Some(header) = req.headers().get("x-forwarded-for") {
                if let Ok(value) = header.to_str() {
                    if let Some(first) = value.split(',').next() {
                        if let Ok(ip) = first.trim().parse::<IpAddr>() {
                            return Some(ip);
                        }
                    }
                }
            }
        }
        return Some(peer);
    }

    None
}

fn verify_hmac(headers: &HeaderMap, key: &[u8], body: &[u8]) -> Result<(), ()> {
    let signature_header = headers
        .get("x-signature")
        .or_else(|| headers.get("X-Signature"))
        .and_then(|value| value.to_str().ok())
        .ok_or(())?;

    let signature_hex = signature_header.strip_prefix("sha256=").ok_or(())?.trim();

    let signature = decode(signature_hex).map_err(|_| ())?;
    let mut mac = HmacSha256::new_from_slice(key).map_err(|_| ())?;
    mac.update(body);
    mac.verify_slice(&signature).map_err(|_| ())
}

async fn health() -> impl IntoResponse {
    Json(json!({"ok": true}))
}

async fn stats(State(app): State<App>) -> impl IntoResponse {
    Json(app.stats_json().await)
}

async fn leaderboard(State(app): State<App>) -> impl IntoResponse {
    if !app.cfg.feature_leaderboard_api {
        return error_response(
            StatusCode::NOT_FOUND,
            "leaderboard_disabled",
            "Leaderboard API is disabled",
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
        .into_response()
}

async fn rotate_round(State(app): State<App>) -> impl IntoResponse {
    app.start_round().await;
    let st = app.state.read().await;
    Json(json!({"ok": true, "round": st.round, "pin_len": st.secret_pin.len()}))
}

async fn ip_reload(State(app): State<App>) -> impl IntoResponse {
    match app.reload_ip_policy().await {
        Ok((allow, block)) => Json(json!({
            "ok": true,
            "allow_entries": allow,
            "block_entries": block
        }))
        .into_response(),
        Err(err) => {
            error!(?err, "failed to reload ip policy");
            error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "ip_reload_failed",
                "Failed to reload IP policy",
            )
        }
    }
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
    payload: Bytes,
) -> impl IntoResponse {
    if app.cfg.hmac_enable {
        match app.cfg.hmac_key.as_deref() {
            Some(key) => {
                if verify_hmac(&headers, key, &payload).is_err() {
                    app.record_hmac_failure();
                    return error_response(
                        StatusCode::UNAUTHORIZED,
                        "unauthorized",
                        "Invalid or missing HMAC signature",
                    );
                }
            }
            None => {
                error!("HMAC enabled without key");
                app.record_hmac_failure();
                return error_response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "server_error",
                    "Server-side HMAC configuration error",
                );
            }
        }
    }

    let body: AttemptIn = match serde_json::from_slice(&payload) {
        Ok(val) => val,
        Err(err) => {
            warn!(?err, "invalid event payload json");
            return error_response(
                StatusCode::BAD_REQUEST,
                "bad_request",
                "Request body must be valid JSON",
            );
        }
    };

    if let Some(re) = &*GUESS_PAYLOAD_REGEX {
        if !re.is_match(&body.msg) {
            warn!(guess = %body.msg, "invalid guess payload");
            return error_response(
                StatusCode::BAD_REQUEST,
                "bad_request",
                "Guess payload must be numeric (4-6 digits)",
            );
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

#[cfg(feature = "graphql")]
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

async fn graphql_disabled() -> impl IntoResponse {
    error_response(
        StatusCode::NOT_FOUND,
        "graphql_disabled",
        "GraphQL API is disabled",
    )
}

async fn bayes_update(State(app): State<App>, headers: HeaderMap) -> impl IntoResponse {
    if !app.cfg.enable_bayes_endpoint {
        return error_response(
            StatusCode::NOT_FOUND,
            "bayes_disabled",
            "Bayes endpoint is disabled",
        );
    }

    let expected = match app.cfg.bayes_token.as_deref() {
        Some(token) if !token.is_empty() => token,
        _ => {
            return error_response(
                StatusCode::FORBIDDEN,
                "bayes_token_missing",
                "Bayes token is not configured",
            )
        }
    };

    let auth_header = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let provided = auth_header.strip_prefix("Bearer ").unwrap_or(auth_header);
    if provided != expected {
        return error_response(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "Bayes token invalid",
        );
    }

    let now = now_ts();
    if !app.consume_bayes_quota(now).await {
        return error_response(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            "Bayes quota exceeded",
        );
    }

    let snapshot = match app.bayes_snapshot().await {
        Some(s) => s,
        None => {
            return error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "unavailable",
                "No Bayes snapshot available",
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
    (StatusCode::OK, Json(response)).into_response()
}

async fn openapi_spec() -> Response {
    let mut res = Response::new(axum::body::Body::from(OPENAPI_SPEC));
    res.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    apply_common_headers(res.headers_mut());
    res
}

async fn metrics(State(app): State<App>) -> Response {
    if !app.cfg.enable_metrics_game {
        return error_response(
            StatusCode::NOT_FOUND,
            "metrics_disabled",
            "Metrics endpoint is disabled",
        );
    }

    match app.gather_metrics() {
        Some(text) => {
            let mut response = Response::new(axum::body::Body::from(text));
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/plain; version=0.0.4; charset=utf-8"),
            );
            apply_common_headers(response.headers_mut());
            response
        }
        None => error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "metrics_unavailable",
            "Metrics data is not currently available",
        ),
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

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::to_bytes, http::Request};
    use serde_json::Value;
    use std::net::SocketAddr;
    use tower::ServiceExt;

    #[tokio::test]
    #[cfg(feature = "graphql")]
    async fn graphql_respects_feature_toggle() {
        let mut cfg = crate::state::baseline_config();
        cfg.feature_graphql_enable = false;
        cfg.admin_token = Some("admin".to_string());
        let app = App::new(cfg);
        app.start_round().await;
        let router = app_router(app);

        let req = Request::builder()
            .method("POST")
            .uri("/graphql")
            .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 8088))))
            .header("Content-Type", "application/json")
            .body(Body::from("{\"query\":\"\"}"))
            .unwrap();

        let res = router.oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn hmac_enforced_when_enabled() {
        let mut cfg = crate::state::baseline_config();
        cfg.hmac_enable = true;
        cfg.hmac_key = Some(b"secret".to_vec());
        cfg.admin_token = Some("admin".to_string());
        let app = App::new(cfg);
        app.start_round().await;
        let router = app_router(app.clone());

        let body = b"{\"msg\":\"123456\"}";
        let mut mac = HmacSha256::new_from_slice(b"secret").unwrap();
        mac.update(body);
        let sig = format!("sha256={}", hex::encode(mac.finalize().into_bytes()));

        let valid_req = Request::builder()
            .method("POST")
            .uri("/event")
            .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 8088))))
            .header("Content-Type", "application/json")
            .header("X-Signature", sig)
            .body(Body::from(body.as_slice()))
            .unwrap();
        let ok = router.clone().oneshot(valid_req).await.unwrap();
        assert_eq!(ok.status(), StatusCode::OK);

        let invalid_req = Request::builder()
            .method("POST")
            .uri("/event")
            .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 8088))))
            .header("Content-Type", "application/json")
            .header("X-Signature", "sha256=deadbeef")
            .body(Body::from(body.as_slice()))
            .unwrap();
        let invalid = router.clone().oneshot(invalid_req).await.unwrap();
        assert_eq!(invalid.status(), StatusCode::UNAUTHORIZED);

        let missing_req = Request::builder()
            .method("POST")
            .uri("/event")
            .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 8088))))
            .header("Content-Type", "application/json")
            .body(Body::from(body.as_slice()))
            .unwrap();
        let missing = router.oneshot(missing_req).await.unwrap();
        assert_eq!(missing.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn metrics_capture_http_requests() {
        let mut cfg = crate::state::baseline_config();
        cfg.enable_metrics_game = true;
        cfg.admin_token = Some("admin".to_string());
        let app = App::new(cfg);
        app.start_round().await;
        let router = app_router(app.clone());

        let req = Request::builder()
            .method("GET")
            .uri("/health")
            .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 8088))))
            .body(Body::empty())
            .unwrap();

        let res = router.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        let metrics = app.gather_metrics().unwrap();
        assert!(
            metrics.contains(r#"http_requests_total{method="GET",path="/health",status="200"} 1"#),
            "http request counter missing:\n{metrics}"
        );
        assert!(
            metrics.contains(
                r#"http_request_duration_seconds_count{method="GET",path="/health",status="200"} 1"#
            ),
            "http request histogram count missing:\n{metrics}"
        );
    }

    #[tokio::test]
    async fn metrics_track_ip_denials() {
        let mut cfg = crate::state::baseline_config();
        cfg.enable_metrics_game = true;
        cfg.ip_allow = crate::security::parse_ip_list("10.0.0.0/24").unwrap();
        cfg.admin_token = Some("admin".to_string());
        let app = App::new(cfg);
        app.start_round().await;
        let router = app_router(app.clone());

        let req = Request::builder()
            .method("GET")
            .uri("/health")
            .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 8088))))
            .body(Body::empty())
            .unwrap();

        let res = router.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::FORBIDDEN);

        let metrics = app.gather_metrics().unwrap();
        assert!(
            metrics.contains(r#"ip_denied_total 1"#),
            "ip_denied_total counter missing:\n{metrics}"
        );
        assert!(
            metrics.contains(r#"http_requests_total{method="GET",path="/health",status="403"} 1"#),
            "http request counter missing 403 entry:\n{metrics}"
        );
    }

    #[tokio::test]
    async fn metrics_track_hmac_failures() {
        let mut cfg = crate::state::baseline_config();
        cfg.enable_metrics_game = true;
        cfg.hmac_enable = true;
        cfg.hmac_key = Some(b"secret".to_vec());
        cfg.admin_token = Some("admin".to_string());
        let app = App::new(cfg);
        app.start_round().await;
        let router = app_router(app.clone());

        let body = b"{\"msg\":\"123456\"}";
        let req = Request::builder()
            .method("POST")
            .uri("/event")
            .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 8088))))
            .header("Content-Type", "application/json")
            .header("X-Signature", "sha256=deadbeef")
            .body(Body::from(body.as_slice()))
            .unwrap();

        let res = router.oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);

        let metrics = app.gather_metrics().unwrap();
        assert!(
            metrics.contains(r#"hmac_failures_total 1"#),
            "hmac_failures_total counter missing:\n{metrics}"
        );
        assert!(
            metrics.contains(r#"http_requests_total{method="POST",path="/event",status="401"} 1"#),
            "http request counter missing 401 entry:\n{metrics}"
        );
    }

    #[tokio::test]
    async fn openapi_route_returns_spec() {
        let mut cfg = crate::state::baseline_config();
        cfg.admin_token = Some("admin".to_string());
        let app = App::new(cfg);
        app.start_round().await;
        let router = app_router(app);

        let req = Request::builder()
            .method("GET")
            .uri("/openapi.json")
            .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 8088))))
            .body(Body::empty())
            .unwrap();

        let res = router.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let content_type = res
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        assert!(content_type.starts_with("application/json"));

        let body = to_bytes(res.into_body(), 128 * 1024).await.unwrap();
        let spec: Value = serde_json::from_slice(&body).expect("valid openapi json");
        assert!(spec["paths"]["/event"]["post"].is_object());
        assert_eq!(
            spec["components"]["schemas"]["GuessResponse"]["type"],
            "object"
        );
    }

    #[tokio::test]
    async fn ip_policy_allows_and_blocks() {
        let mut cfg = crate::state::baseline_config();
        cfg.ip_allow = crate::security::parse_ip_list("10.0.0.0/24").unwrap();
        cfg.ip_block = crate::security::parse_ip_list("10.0.0.100").unwrap();
        cfg.admin_token = Some("admin".to_string());
        let app = App::new(cfg);
        app.start_round().await;
        let router = app_router(app.clone());

        let allowed = Request::builder()
            .uri("/health")
            .extension(ConnectInfo(SocketAddr::from(([10, 0, 0, 42], 8088))))
            .body(Body::empty())
            .unwrap();
        let allowed_res = router.clone().oneshot(allowed).await.unwrap();
        assert_eq!(allowed_res.status(), StatusCode::OK);

        let blocked = Request::builder()
            .uri("/health")
            .extension(ConnectInfo(SocketAddr::from(([192, 168, 1, 1], 8088))))
            .body(Body::empty())
            .unwrap();
        let blocked_res = router.clone().oneshot(blocked).await.unwrap();
        assert_eq!(blocked_res.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn ip_reload_updates_policy() {
        let mut cfg = crate::state::baseline_config();
        cfg.admin_token = Some("admin".to_string());
        let app = App::new(cfg);
        app.start_round().await;
        let router = app_router(app.clone());

        std::env::set_var("ULTRASAFE_IP_ALLOW", "172.16.0.0/16");
        std::env::set_var("ULTRASAFE_IP_BLOCK", "");

        let reload = Request::builder()
            .method("POST")
            .uri("/admin/ip-reload")
            .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 8088))))
            .header("Authorization", "Bearer admin")
            .body(Body::empty())
            .unwrap();
        let reload_res = router.clone().oneshot(reload).await.unwrap();
        assert_eq!(reload_res.status(), StatusCode::OK);

        let body = to_bytes(reload_res.into_body(), 16 * 1024).await.unwrap();
        let json: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["allow_entries"].as_u64(), Some(1));

        let allowed = Request::builder()
            .uri("/health")
            .extension(ConnectInfo(SocketAddr::from(([172, 16, 0, 42], 8088))))
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            router.clone().oneshot(allowed).await.unwrap().status(),
            StatusCode::OK
        );

        let blocked = Request::builder()
            .uri("/health")
            .extension(ConnectInfo(SocketAddr::from(([10, 0, 0, 1], 8088))))
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            router.oneshot(blocked).await.unwrap().status(),
            StatusCode::FORBIDDEN
        );

        std::env::remove_var("ULTRASAFE_IP_ALLOW");
        std::env::remove_var("ULTRASAFE_IP_BLOCK");
    }

    #[test]
    fn extract_client_ip_uses_forwarded_when_proxy_trusted() {
        let mut cfg = crate::state::baseline_config();
        cfg.trusted_proxies = crate::security::parse_ip_list("127.0.0.1").unwrap();
        let app = App::new(cfg);

        let req = Request::builder()
            .uri("/health")
            .extension(app.clone())
            .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 15000))))
            .header("X-Forwarded-For", "203.0.113.10, 10.0.0.1")
            .body(Body::empty())
            .unwrap();

        let extracted = extract_client_ip(&req, &app.cfg.trusted_proxies).unwrap();
        assert_eq!(extracted, IpAddr::from([203, 0, 113, 10]));
    }

    #[test]
    fn extract_client_ip_falls_back_to_socket_when_proxy_untrusted() {
        let mut cfg = crate::state::baseline_config();
        cfg.trusted_proxies = crate::security::parse_ip_list("192.168.1.0/24").unwrap();
        let app = App::new(cfg);

        let req = Request::builder()
            .uri("/health")
            .extension(app.clone())
            .extension(ConnectInfo(SocketAddr::from(([10, 0, 0, 1], 15000))))
            .header("X-Forwarded-For", "198.51.100.7")
            .body(Body::empty())
            .unwrap();

        let extracted = extract_client_ip(&req, &app.cfg.trusted_proxies).unwrap();
        assert_eq!(extracted, IpAddr::from([10, 0, 0, 1]));
    }
}
