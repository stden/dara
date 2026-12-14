#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{process::Command, time::Duration};

use axum::{routing::get, Router};
use dara_service::{serve, serve_with_connect_info, HttpBind};

fn spawn_signal_sender(signal: &'static str) -> tokio::task::JoinHandle<()> {
    let pid = std::process::id().to_string();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(5)).await;
            let _ = Command::new("kill").args([signal, &pid]).status();
        }
    })
}

#[tokio::test]
async fn serve_and_serve_with_connect_info_exit_cleanly_on_sigterm() {
    dara_service::init_tracing();
    #[cfg(unix)]
    let _keep_term =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).unwrap();
    #[cfg(unix)]
    let _keep_int =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt()).unwrap();

    let app = Router::new().route("/health", get(|| async { "ok" }));
    let bind = HttpBind::new("127.0.0.1", 0);

    let sender1 = spawn_signal_sender("-TERM");
    serve(app.clone(), &bind).await.unwrap();
    sender1.abort();
    let _ = sender1.await;

    let sender2 = spawn_signal_sender("-INT");
    serve_with_connect_info(app, &bind).await.unwrap();
    sender2.abort();
    let _ = sender2.await;
}
