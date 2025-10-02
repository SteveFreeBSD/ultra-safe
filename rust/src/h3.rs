//! Optional HTTP/3 (QUIC) server. Enabled with feature "h3" and env ULTRASAFE_ENABLE_H3=true.
//! Minimal adapter that serves a subset of routes compatible with the UI.

#[cfg(feature = "h3")]
pub mod imp {
    use anyhow::{Context, Result};
    use crate::state::{now_ts, App};
    use bytes::Bytes;
    use futures::StreamExt;
    use h3::server::Server;
    use h3_quinn::Connection;
    use http::{Method, Request, Response, StatusCode};
    use quinn::{Endpoint, ServerConfig};
    use std::{net::SocketAddr, sync::Arc, time::Duration};
    use tracing::{error, info, warn};

    pub async fn start_h3(app: App, host: String, port: u16, cert_der: Vec<u8>, key_der: Vec<u8>) {
        if let Err(err) = start_inner(app, host, port, cert_der, key_der).await {
            error!(?err, "h3 server terminated");
        }
    }

    async fn start_inner(
        app: App,
        host: String,
        port: u16,
        cert_der: Vec<u8>,
        key_der: Vec<u8>,
    ) -> Result<()> {
        let addr: SocketAddr = format!("{}:{}", host, port)
            .parse()
            .with_context(|| "invalid H3 bind address")?;
        let server_config = configure_server(cert_der, key_der)?;
        let (_endpoint, mut incoming) = Endpoint::server(server_config, addr)
            .with_context(|| "failed to start QUIC endpoint")?;
        info!("UltraSafe H3 listening", host = %host, port);
        tokio::spawn(async move {
            while let Some(conn) = incoming.next().await {
                match conn.await {
                    Ok(new_conn) => {
                        let app = app.clone();
                        tokio::spawn(async move {
                            if let Err(err) = handle_connection(app, new_conn).await {
                                error!(?err, "h3 connection error");
                            }
                        });
                    }
                    Err(err) => warn!(?err, "failed to accept H3 connection"),
                }
            }
        });
        Ok(())
    }

    fn configure_server(cert_der: Vec<u8>, key_der: Vec<u8>) -> Result<ServerConfig> {
        let cert = rustls::Certificate(cert_der);
        let key = rustls::PrivateKey(key_der);
        let mut tls_config = rustls::ServerConfig::builder()
            .with_safe_defaults()
            .with_no_client_auth()
            .with_single_cert(vec![cert], key)
            .with_context(|| "failed to configure H3 certificate")?;
        tls_config.alpn_protocols = vec![b"h3".to_vec()];
        Ok(ServerConfig::with_crypto(Arc::new(tls_config)))
    }

    async fn handle_connection(app: App, conn: quinn::Connection) -> Result<()> {
        let mut h3_conn = Server::new(Connection::new(conn))
            .await
            .with_context(|| "failed to negotiate H3 connection")?;
        while let Some(result) = h3_conn.accept().await {
            let (req, mut stream) = result.with_context(|| "failed to accept H3 stream")?;
            let (parts, _body) = req.into_parts();
            let path = parts.uri.path().to_string();
            let method = parts.method.clone();
            let resp = route(&app, method, path).await;
            let (parts, body) = resp.into_parts();
            let mut response = Response::new(());
            *response.status_mut() = parts.status;
            let content_type = parts
                .headers
                .get("content-type")
                .cloned()
                .unwrap_or_else(|| http::HeaderValue::from_static("application/json"));
            response
                .headers_mut()
                .insert("content-type", content_type);

            stream
                .send_response(response)
                .await
                .with_context(|| "failed to send H3 headers")?;
            stream
                .send_data(Bytes::from(body))
                .await
                .with_context(|| "failed to send H3 body")?;
            stream
                .finish()
                .await
                .with_context(|| "failed to finish H3 stream")?;
        }
        Ok(())
    }

    async fn route(app: &App, method: Method, path: String) -> Response<Vec<u8>> {
        match (method, path.as_str()) {
            (Method::GET, "/health") => {
                json_response(http::StatusCode::OK, b"{\"ok\":true}".to_vec())
            }
            (Method::GET, "/stats") => match serde_json::to_vec(&app.stats_json().await) {
                Ok(bytes) => json_response(http::StatusCode::OK, bytes),
                Err(err) => {
                    error!(?err, "failed to serialize stats for H3");
                    json_response(http::StatusCode::INTERNAL_SERVER_ERROR, b"{}".to_vec())
                }
            },
            // SSE over h3 is non-trivial; omit for minimal demo
            _ => json_response(http::StatusCode::NOT_FOUND, b"{}".to_vec()),
        }
    }

    fn json_response(status: StatusCode, body: Vec<u8>) -> Response<Vec<u8>> {
        let mut res = Response::new(body);
        *res.status_mut() = status;
        res.headers_mut()
            .insert("content-type", http::HeaderValue::from_static("application/json"));
        res
    }
}

#[cfg(not(feature = "h3"))]
pub mod imp {
    use crate::state::App;
    use tracing::info;
    pub async fn start_h3(
        _app: App,
        _host: String,
        _port: u16,
        _cert_der: Vec<u8>,
        _key_der: Vec<u8>,
    ) {
        info!("UltraSafe H3 disabled (feature not enabled)");
    }
}
