//! HTTP server bootstrap shared by the services.

use std::{io, net::SocketAddr};

use axum::Router;
use tracing::info;

/// Binds `0.0.0.0:$PORT` (or `default_port`) and serves `app` until shutdown.
pub async fn serve(app: Router, default_port: u16) -> io::Result<()> {
    let port = std::env::var("PORT")
        .ok()
        .and_then(|port| port.parse().ok())
        .unwrap_or(default_port);
    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    let listener = tokio::net::TcpListener::bind(addr).await?;

    info!(address = %format!("http://{addr}"), "listening");

    axum::serve(listener, app).await
}
