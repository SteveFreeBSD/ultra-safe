//! Optional HTTP/3 (QUIC) server. Enabled with feature "h3" and env ULTRASAFE_ENABLE_H3=true.
//! Minimal adapter that serves a subset of routes compatible with the UI.

#[cfg(feature = "h3")]
pub mod imp {
    use crate::state::App;
    use ::http::{HeaderValue, Method, Response, StatusCode};
    use anyhow::{Context, Result};
    use bytes::Bytes;
    use h3::server;
    use h3_quinn::Connection;
    use quinn::crypto::rustls::QuicServerConfig;
    use quinn::{Endpoint, Incoming, ServerConfig};
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
    use std::{future::IntoFuture, net::SocketAddr, sync::Arc};
    use tracing::{error, info};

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
        let addr: SocketAddr = format!("{host}:{port}")
            .parse()
            .with_context(|| "invalid H3 bind address")?;
        let server_config = configure_server(cert_der, key_der)?;
        let endpoint = Endpoint::server(server_config, addr)
            .with_context(|| "failed to start QUIC endpoint")?;
        info!(host = %host, port = port, "UltraSafe H3 listening");
        tokio::spawn(async move {
            while let Some(incoming) = endpoint.accept().await {
                let app = app.clone();
                tokio::spawn(async move {
                    if let Err(err) = handle_connection(app, incoming).await {
                        error!(?err, "h3 connection error");
                    }
                });
            }
        });
        Ok(())
    }

    fn configure_server(cert_der: Vec<u8>, key_der: Vec<u8>) -> Result<ServerConfig> {
        let cert = CertificateDer::from(cert_der);
        let key: PrivateKeyDer<'static> = PrivatePkcs8KeyDer::from(key_der).into();
        let mut tls_config = rustls::ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(vec![cert], key)
            .with_context(|| "failed to configure H3 certificate")?;
        tls_config.alpn_protocols = vec![b"h3".to_vec()];
        let quic_config = QuicServerConfig::try_from(tls_config)
            .with_context(|| "failed to build QUIC TLS config")?;
        Ok(ServerConfig::with_crypto(Arc::new(quic_config)))
    }

    async fn handle_connection(app: App, incoming: Incoming) -> Result<()> {
        let conn = incoming
            .into_future()
            .await
            .with_context(|| "failed to establish QUIC connection")?;
        let quinn_conn = Connection::new(conn);
        let mut h3_conn = server::builder()
            .build(quinn_conn)
            .await
            .with_context(|| "failed to negotiate H3 connection")?;
        while let Some(resolver) = h3_conn
            .accept()
            .await
            .with_context(|| "failed to accept H3 stream")?
        {
            let (req, mut stream) = resolver
                .resolve_request()
                .await
                .with_context(|| "failed to resolve H3 request")?;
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
                .unwrap_or_else(|| HeaderValue::from_static("application/json"));
            response.headers_mut().insert("content-type", content_type);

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
            (Method::GET, "/health") => json_response(StatusCode::OK, b"{\"ok\":true}".to_vec()),
            (Method::GET, "/stats") => match serde_json::to_vec(&app.stats_json().await) {
                Ok(bytes) => json_response(StatusCode::OK, bytes),
                Err(err) => {
                    error!(?err, "failed to serialize stats for H3");
                    json_response(StatusCode::INTERNAL_SERVER_ERROR, b"{}".to_vec())
                }
            },
            // SSE over h3 is non-trivial; omit for minimal demo
            _ => json_response(StatusCode::NOT_FOUND, b"{}".to_vec()),
        }
    }

    fn json_response(status: StatusCode, body: Vec<u8>) -> Response<Vec<u8>> {
        let mut res = Response::new(body);
        *res.status_mut() = status;
        res.headers_mut().insert(
            "content-type",
            http::HeaderValue::from_static("application/json"),
        );
        res
    }
}

#[cfg(not(feature = "h3"))]
pub mod imp {
    use crate::state::App;
    use tracing::info;
    #[allow(dead_code)]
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
