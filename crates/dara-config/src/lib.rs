#![forbid(unsafe_code)]
//! Typed environment variable helpers and validated HTTP bind configuration.
//!
//! Provides deterministic, testable functions for reading required and optional
//! environment variables alongside [`Port`] and [`HttpServerConfig`] for service
//! startup without ad-hoc string parsing.

pub mod env;
pub mod http;

pub use env::{
    api_key, bool_var, bool_var_from, database_url, load_dotenv, optional_var, optional_var_from,
    optional_var_or, port, port_from, redis_url, required_var, required_var_from, u64_var,
    u64_var_from, ConfigError,
};
pub use http::{BindHost, HttpServerConfig, Port};
