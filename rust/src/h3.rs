//! Optional HTTP/3 (QUIC) server. Enabled with feature "h3" and env ULTRASAFE_ENABLE_H3=true.
//! Minimal adapter that serves a subset of routes compatible with the UI.

#[cfg(feature = "h3")]
pub mod imp {
    use std::{net::SocketAddr, sync::Arc, time::Duration};
    use futures::StreamExt;
    use h3::server::Server;
    use h3_quinn::Connection;
    use quinn::{Endpoint, ServerConfig};
    use crate::state::{App, now_ts};
    use http::{Request, Response, StatusCode, Method};
    use bytes::Bytes;

    pub async fn start_h3(app: App, host: String, port: u16, cert_der: Vec<u8>, key_der: Vec<u8>) {
        let addr: SocketAddr = format!("{}:{}", host, port).parse().unwrap();
        let server_config = configure_server(cert_der, key_der);
        let (_endpoint, mut incoming) = Endpoint::server(server_config, addr).expect("quinn server");
        println!("UltraSafe H3 listening on https://{}:{}", host, port);
        tokio::spawn(async move {
            while let Some(conn) = incoming.next().await {
                if let Ok(new_conn) = conn.await { let app = app.clone(); tokio::spawn(async move { handle_connection(app, new_conn).await; }); }
            }
        });
    }

    fn configure_server(cert_der: Vec<u8>, key_der: Vec<u8>) -> ServerConfig {
        let cert = rustls::Certificate(cert_der);
        let key = rustls::PrivateKey(key_der);
        let mut tls_config = rustls::ServerConfig::builder().with_safe_defaults().with_no_client_auth().with_single_cert(vec![cert], key).unwrap();
        tls_config.alpn_protocols = vec![b"h3".to_vec()];
        ServerConfig::with_crypto(Arc::new(tls_config))
    }

    async fn handle_connection(app: App, conn: quinn::Connection) {
        let mut h3_conn = Server::new(Connection::new(conn)).await.unwrap();
        while let Some((req, mut stream)) = h3_conn.accept().await.unwrap() {
            let (parts, _body) = req.into_parts();
            let path = parts.uri.path().to_string();
            let method = parts.method.clone();
            let resp = route(&app, method, path).await;
            let (parts, body) = resp.into_parts();
            let mut builder = http::Response::builder().status(parts.status);
            let headers = builder.headers_mut().unwrap();
            headers.insert("content-type", parts.headers.get("content-type").cloned().unwrap_or_else(|| http::HeaderValue::from_static("application/json")));
            let _ = stream.send_response(builder.body(())?).await;
            let _ = stream.send_data(Bytes::from(body)).await;
            let _ = stream.finish().await;
        }
    }

    async fn route(app: &App, method: Method, path: String) -> Response<Vec<u8>> {
        match (method, path.as_str()) {
            (Method::GET, "/health") => json_response(http::StatusCode::OK, b"{\"ok\":true}".to_vec()),
            (Method::GET, "/stats") => json_response(http::StatusCode::OK, serde_json::to_vec(&app.stats_json().await).unwrap()),
            // SSE over h3 is non-trivial; omit for minimal demo
            _ => json_response(http::StatusCode::NOT_FOUND, b"{}".to_vec()),
        }
    }

    fn json_response(status: StatusCode, body: Vec<u8>) -> Response<Vec<u8>> {
        let mut r = Response::builder().status(status).header("content-type", "application/json").body(body).unwrap();
        r
    }
}

#[cfg(not(feature = "h3"))]
pub mod imp {
    use crate::state::App;
    pub async fn start_h3(_app: App, _host: String, _port: u16, _cert_der: Vec<u8>, _key_der: Vec<u8>) {
        println!("UltraSafe H3 disabled (feature not enabled)");
    }
}

