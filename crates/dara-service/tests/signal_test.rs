#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{process::Command, time::Duration};

use axum::{routing::get, Router};
use dara_service::{serve, serve_with_connect_info, HttpBind};

#[tokio::test]
async fn serve_and_serve_with_connect_info_exit_cleanly_on_sigterm() {
    let app = Router::new().route("/health", get(|| async { "ok" }));
    let bind = HttpBind::new("127.0.0.1", 0);

    let pid = std::process::id().to_string();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(35)).await;
        let _ = Command::new("kill").args(["-TERM", &pid]).status();
    });
    serve(app.clone(), &bind).await.unwrap();

    let pid2 = std::process::id().to_string();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(35)).await;
        let _ = Command::new("kill").args(["-INT", &pid2]).status();
    });
    serve_with_connect_info(app, &bind).await.unwrap();
}
