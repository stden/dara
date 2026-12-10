#![allow(clippy::unwrap_used, clippy::expect_used)]

mod edge_cases;
mod flow;
#[cfg(feature = "sqlx-postgres")]
mod postgres;
