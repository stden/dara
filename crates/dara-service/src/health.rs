//! `/health`, `/live`, and extensible `/readyz` probe payloads and routers.

use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

use axum::{extract::State, handler::Handler, http::StatusCode, routing::get, Json, Router};
use serde::{Deserialize, Serialize};

/// High-level service health status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HealthStatus {
    /// Service is fully operational.
    #[default]
    Ok,
    /// Service is operational with non-critical degradation.
    Degraded,
    /// Service cannot serve traffic normally.
    Unhealthy,
}

impl HealthStatus {
    /// Static lowercase identifier for the status.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Degraded => "degraded",
            Self::Unhealthy => "unhealthy",
        }
    }
}

/// Rich `/health` payload with service metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthResponse {
    pub status: HealthStatus,
    pub service: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uptime_secs: Option<u64>,
}

impl HealthResponse {
    /// Create a health payload with explicit status and service name.
    #[must_use]
    pub fn new(status: HealthStatus, service: impl Into<String>) -> Self {
        Self {
            status,
            service: service.into(),
            version: None,
            message: None,
            uptime_secs: None,
        }
    }

    /// Create an `ok` health payload.
    #[must_use]
    pub fn ok(service: impl Into<String>) -> Self {
        Self::new(HealthStatus::Ok, service)
    }

    /// Create a `degraded` health payload.
    #[must_use]
    pub fn degraded(service: impl Into<String>) -> Self {
        Self::new(HealthStatus::Degraded, service)
    }

    /// Create an `unhealthy` health payload.
    #[must_use]
    pub fn unhealthy(service: impl Into<String>) -> Self {
        Self::new(HealthStatus::Unhealthy, service)
    }

    /// Attach a semantic version string.
    #[must_use]
    pub fn with_version(mut self, version: impl Into<String>) -> Self {
        self.version = Some(version.into());
        self
    }

    /// Attach a human-readable status message.
    #[must_use]
    pub fn with_message(mut self, message: impl Into<String>) -> Self {
        self.message = Some(message.into());
        self
    }

    /// Attach process uptime in seconds.
    #[must_use]
    pub const fn with_uptime(mut self, uptime_secs: u64) -> Self {
        self.uptime_secs = Some(uptime_secs);
        self
    }

    /// Returns `true` when `status == HealthStatus::Ok`.
    #[must_use]
    pub fn is_healthy(&self) -> bool {
        self.status == HealthStatus::Ok
    }
}

/// Minimal `{"status": "ok"}` payload for lightweight `/health` checks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimpleHealthResponse {
    pub status: String,
}

impl SimpleHealthResponse {
    /// Build `{"status": "ok"}`.
    #[must_use]
    pub fn ok() -> Self {
        Self {
            status: "ok".to_string(),
        }
    }
}

/// Liveness payload for `/live` and `/health/live`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LivenessResponse {
    pub status: String,
}

impl LivenessResponse {
    /// Build `{"status": "alive"}`.
    #[must_use]
    pub fn alive() -> Self {
        Self {
            status: "alive".to_string(),
        }
    }
}

impl Default for LivenessResponse {
    fn default() -> Self {
        Self::alive()
    }
}

/// Status of a single dependency evaluated during `/readyz`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DependencyStatus {
    pub healthy: bool,
    pub critical: bool,
}

/// Structured readiness payload returned by `/readyz` and `/health/ready`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadinessResponse {
    pub ready: bool,
    pub service: String,
    pub checks: BTreeMap<String, DependencyStatus>,
}

type CheckFuture = Pin<Box<dyn Future<Output = bool> + Send + 'static>>;
type CheckFn = Arc<dyn Fn() -> CheckFuture + Send + Sync>;

#[derive(Clone)]
struct RegisteredCheck {
    name: String,
    critical: bool,
    run: CheckFn,
}

/// Extensible async dependency readiness registry for `/readyz`.
///
/// Critical check failures mark `ready = false` and return `503 Service Unavailable`.
/// Non-critical check failures are reported in `checks` while keeping `ready = true`.
#[derive(Clone)]
pub struct ReadinessRegistry {
    service: String,
    checks: Vec<RegisteredCheck>,
}

impl ReadinessRegistry {
    /// Create a new readiness registry for `service`.
    #[must_use]
    pub fn new(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
            checks: Vec::new(),
        }
    }

    /// Register a critical async dependency check (for example PostgreSQL or Qdrant).
    #[must_use]
    pub fn with_critical_check<F, Fut>(mut self, name: impl Into<String>, check: F) -> Self
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = bool> + Send + 'static,
    {
        self.checks.push(RegisteredCheck {
            name: name.into(),
            critical: true,
            run: Arc::new(move || Box::pin(check())),
        });
        self
    }

    /// Register a non-critical async dependency check (for example optional warm cache).
    #[must_use]
    pub fn with_optional_check<F, Fut>(mut self, name: impl Into<String>, check: F) -> Self
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = bool> + Send + 'static,
    {
        self.checks.push(RegisteredCheck {
            name: name.into(),
            critical: false,
            run: Arc::new(move || Box::pin(check())),
        });
        self
    }

    /// Evaluate all registered checks and produce a [`ReadinessResponse`].
    pub async fn evaluate(&self) -> ReadinessResponse {
        let mut results = BTreeMap::new();
        let mut ready = true;
        for item in &self.checks {
            let healthy = (item.run)().await;
            if item.critical && !healthy {
                ready = false;
            }
            results.insert(
                item.name.clone(),
                DependencyStatus {
                    healthy,
                    critical: item.critical,
                },
            );
        }
        ReadinessResponse {
            ready,
            service: self.service.clone(),
            checks: results,
        }
    }
}

/// Default `/health` handler returning `200 OK` with `{"status": "ok"}`.
pub async fn health_handler() -> Json<SimpleHealthResponse> {
    Json(SimpleHealthResponse::ok())
}

/// Default `/live` handler returning `200 OK` with `{"status": "alive"}`.
pub async fn liveness_handler() -> Json<LivenessResponse> {
    Json(LivenessResponse::alive())
}

async fn readiness_handler(
    State(registry): State<ReadinessRegistry>,
) -> (StatusCode, Json<ReadinessResponse>) {
    let report = registry.evaluate().await;
    let status = if report.ready {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (status, Json(report))
}

/// Router exposing `GET /health`.
pub fn health_router() -> Router {
    health_router_with(health_handler)
}

/// Router exposing `GET /health` with a custom handler.
pub fn health_router_with<H, T, S>(handler: H) -> Router<S>
where
    H: Handler<T, S> + Clone + Send + Sync + 'static,
    T: 'static,
    S: Clone + Send + Sync + 'static,
{
    Router::new().route("/health", get(handler))
}

/// Router exposing `GET /live` and `GET /health/live`.
pub fn liveness_router() -> Router {
    Router::new()
        .route("/live", get(liveness_handler))
        .route("/health/live", get(liveness_handler))
}

/// Router exposing `GET /readyz` and `GET /health/ready` backed by `registry`.
pub fn readiness_router(registry: ReadinessRegistry) -> Router {
    Router::new()
        .route("/readyz", get(readiness_handler))
        .route("/health/ready", get(readiness_handler))
        .with_state(registry)
}

/// Combined probe router mounting `/health`, `/live`, `/health/live`, `/readyz`, and `/health/ready`.
pub fn probes_router(registry: ReadinessRegistry) -> Router {
    Router::new()
        .merge(health_router())
        .merge(liveness_router())
        .merge(readiness_router(registry))
}
