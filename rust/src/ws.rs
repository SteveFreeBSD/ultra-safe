//! WebSocket handler on the same port using axum's ws upgrade
use std::net::SocketAddr;

use axum::{extract::{State, WebSocketUpgrade, ConnectInfo}, response::IntoResponse, http::HeaderMap};
use axum::extract::ws::{Message, WebSocket};
use futures::{StreamExt, SinkExt};
use serde_json::json;

use crate::state::App;

pub async fn ws_upgrade(State(app): State<App>, headers: HeaderMap, ConnectInfo(addr): ConnectInfo<SocketAddr>, ws: WebSocketUpgrade) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_ws(socket, app, headers, addr))
}

async fn handle_ws(mut socket: WebSocket, app: App, headers: HeaderMap, addr: SocketAddr) {
    let ua = headers.get("user-agent").and_then(|v| v.to_str().ok()).map(|s| s.to_string());
    let port = Some(app.cfg.port);

    while let Some(Ok(msg)) = socket.next().await {
        let mut reply = json!({"ok": false, "msg": "", "round": app.state.read().await.round, "cracked": app.state.read().await.cracked, "locked": false});
        match msg {
            Message::Text(txt) => {
                let mut ip_hint: Option<String> = None;
                let guess = if txt.trim().starts_with('{') {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) {
                        if let Some(ip) = v.get("ip").and_then(|s| s.as_str()) { ip_hint = Some(ip.to_string()); }
                        v.get("msg").and_then(|s| s.as_str()).unwrap_or("").to_string()
                    } else { String::new() }
                } else { txt.trim().to_string() };
                let ip = ip_hint.unwrap_or_else(|| addr.ip().to_string());
                let (ok, locked, normalized) = app.process_attempt(ip, guess, "WS", ua.clone(), "WS", port).await;
                reply["ok"] = json!(ok);
                reply["msg"] = json!(normalized);
                reply["round"] = json!(app.state.read().await.round);
                reply["cracked"] = json!(app.state.read().await.cracked);
                reply["locked"] = json!(locked);
            }
            Message::Binary(_) => {},
            Message::Ping(p) => { let _ = socket.send(Message::Pong(p)).await; },
            Message::Close(_) => break,
            _ => {}
        }
        let _ = socket.send(Message::Text(reply.to_string())).await;
    }
}

