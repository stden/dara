//! TCP listener binding and graceful-shutdown Axum server runners.

use std::{future::Future, io, net::SocketAddr, pin::Pin};

use axum::Router;
use dara_config::HttpServerConfig;
use thiserror::Error;
use tokio::net::TcpListener;
use tracing::info;

/// Errors returned while binding or serving an Axum application.
#[derive(Debug, Error)]
pub enum BootstrapError {
    /// Failed to bind TCP listener to the requested address.
    #[error("failed to bind TCP listener on {address}: {source}")]
    Bind {
        address: String,
        #[source]
        source: io::Error,
    },
    /// Fatal I/O error encountered while running the HTTP server.
    #[error("HTTP server error: {0}")]
    Serve(#[source] io::Error),
}

/// Host and port pair for binding a TCP listener.
///
/// Unlike [`HttpServerConfig`], `port` may be `0` in tests so the operating
/// system assigns an ephemeral port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpBind {
    /// Interface or hostname (for example `"0.0.0.0"` or `"127.0.0.1"`).
    pub host: String,
    /// TCP port (`0` selects an OS-assigned ephemeral port).
    pub port: u16,
}

impl Default for HttpBind {
    fn default() -> Self {
        Self {
            host: "0.0.0.0".to_string(),
            port: 3000,
        }
    }
}

impl HttpBind {
    /// Construct a bind specification from host and port.
    #[must_use]
    pub fn new(host: impl Into<String>, port: u16) -> Self {
        Self {
            host: host.into(),
            port,
        }
    }

    /// Format as `"host:port"` (wrapping bare IPv6 addresses in brackets).
    #[must_use]
    pub fn address(&self) -> String {
        if self.host.contains(':') && !self.host.starts_with('[') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }
}

impl From<HttpServerConfig> for HttpBind {
    fn from(cfg: HttpServerConfig) -> Self {
        Self::new(cfg.host.as_str(), cfg.port.get())
    }
}

impl From<&HttpServerConfig> for HttpBind {
    fn from(cfg: &HttpServerConfig) -> Self {
        Self::new(cfg.host.as_str(), cfg.port.get())
    }
}

/// Bind a [`TcpListener`] to `bind`.
pub async fn bind_tcp_listener(bind: &HttpBind) -> Result<TcpListener, BootstrapError> {
    let address = bind.address();
    TcpListener::bind(&address)
        .await
        .map_err(|source| BootstrapError::Bind { address, source })
}

/// Serve `app` on `bind` with graceful `SIGINT` / `SIGTERM` shutdown.
pub async fn serve(app: Router, bind: &HttpBind) -> Result<(), BootstrapError> {
    serve_with_shutdown(app, bind, shutdown_signal()).await
}

/// Serve `app` on `bind` until `signal` resolves.
pub async fn serve_with_shutdown<F>(
    app: Router,
    bind: &HttpBind,
    signal: F,
) -> Result<(), BootstrapError>
where
    F: Future<Output = ()> + Send + 'static,
{
    serve_with_shutdown_boxed(app, bind, Box::pin(signal)).await
}

async fn serve_with_shutdown_boxed(
    app: Router,
    bind: &HttpBind,
    signal: Pin<Box<dyn Future<Output = ()> + Send>>,
) -> Result<(), BootstrapError> {
    let listener = bind_tcp_listener(bind).await?;
    info!(listener = ?listener, "HTTP server listening");

    axum::serve(listener, app)
        .with_graceful_shutdown(signal)
        .await
        .map_err(BootstrapError::Serve)
}

/// Serve `app` on `0.0.0.0:port` with graceful shutdown.
pub async fn serve_on_port(app: Router, port: u16) -> Result<(), BootstrapError> {
    serve(app, &HttpBind::new("0.0.0.0", port)).await
}

/// Serve `app` with `ConnectInfo<SocketAddr>` extraction enabled until `signal` resolves.
pub async fn serve_with_connect_info_and_shutdown<F>(
    app: Router,
    bind: &HttpBind,
    signal: F,
) -> Result<(), BootstrapError>
where
    F: Future<Output = ()> + Send + 'static,
{
    serve_with_connect_info_boxed(app, bind, Box::pin(signal)).await
}

async fn serve_with_connect_info_boxed(
    app: Router,
    bind: &HttpBind,
    signal: Pin<Box<dyn Future<Output = ()> + Send>>,
) -> Result<(), BootstrapError> {
    let listener = bind_tcp_listener(bind).await?;
    info!(listener = ?listener, "HTTP server listening (with ConnectInfo)");

    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(signal)
    .await
    .map_err(BootstrapError::Serve)
}

/// Serve `app` with `ConnectInfo<SocketAddr>` extraction enabled and graceful shutdown.
pub async fn serve_with_connect_info(app: Router, bind: &HttpBind) -> Result<(), BootstrapError> {
    serve_with_connect_info_and_shutdown(app, bind, shutdown_signal()).await
}

/// Serve `app` on `0.0.0.0:port` with `ConnectInfo<SocketAddr>` extraction enabled.
pub async fn serve_on_port_with_connect_info(app: Router, port: u16) -> Result<(), BootstrapError> {
    serve_with_connect_info(app, &HttpBind::new("0.0.0.0", port)).await
}

/// Race `ctrl_c` and `terminate` shutdown futures cleanly.
pub async fn wait_for_shutdown<F1, F2>(ctrl_c: F1, terminate: F2)
where
    F1: Future<Output = ()>,
    F2: Future<Output = ()>,
{
    let is_sigint = tokio::select! {
        () = ctrl_c => true,
        () = terminate => false,
    };
    log_shutdown_kind(is_sigint);
}

fn log_shutdown_kind(is_sigint: bool) {
    if is_sigint {
        info!("SIGINT received, starting graceful shutdown");
    } else {
        info!("SIGTERM received, starting graceful shutdown");
    }
}

/// Wait for `SIGINT` (Ctrl+C) or Unix `SIGTERM`.
pub async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        for mut sig in
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).into_iter()
        {
            let _ = sig.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    wait_for_shutdown(ctrl_c, terminate).await;
}
