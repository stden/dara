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

/// Status value for simple `/health` responses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SimpleHealthStatus {
    /// Service process is responding cleanly.
    #[default]
    Ok,
}

impl SimpleHealthStatus {
    /// Static lowercase identifier for the simple health status.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
        }
    }
}

/// Minimal `{"status": "ok"}` payload for lightweight `/health` checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SimpleHealthResponse {
    pub status: SimpleHealthStatus,
}

impl SimpleHealthResponse {
    /// Build `{"status": "ok"}`.
    #[must_use]
    pub const fn ok() -> Self {
        Self {
            status: SimpleHealthStatus::Ok,
        }
    }
}

/// Status value for `/live` and `/health/live` liveness probes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LivenessStatus {
    /// Process event loop is responsive.
    #[default]
    Alive,
}

impl LivenessStatus {
    /// Static lowercase identifier for the liveness status.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Alive => "alive",
        }
    }
}

/// Liveness payload for `/live` and `/health/live`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LivenessResponse {
    pub status: LivenessStatus,
}

impl LivenessResponse {
    /// Build `{"status": "alive"}`.
    #[must_use]
    pub const fn alive() -> Self {
        Self {
            status: LivenessStatus::Alive,
        }
    }
}

/// Criticality classification of a registered readiness dependency.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckCriticality {
    /// Dependency failure makes the service not ready (`503 Service Unavailable`).
    Critical,
    /// Dependency failure is reported without failing readiness (`200 OK`).
    Optional,
}

impl CheckCriticality {
    /// Returns `true` when this dependency is critical for readiness.
    #[must_use]
    pub const fn is_critical(self) -> bool {
        matches!(self, Self::Critical)
    }
}

/// Status of a single dependency evaluated during `/readyz`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DependencyStatus {
    pub healthy: bool,
    pub criticality: CheckCriticality,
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
    criticality: CheckCriticality,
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
    pub fn with_critical_check<F, Fut>(self, name: impl Into<String>, check: F) -> Self
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = bool> + Send + 'static,
    {
        self.with_check(name, CheckCriticality::Critical, check)
    }

    /// Register a non-critical async dependency check (for example optional warm cache).
    #[must_use]
    pub fn with_optional_check<F, Fut>(self, name: impl Into<String>, check: F) -> Self
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = bool> + Send + 'static,
    {
        self.with_check(name, CheckCriticality::Optional, check)
    }

    /// Register an async dependency check with explicit [`CheckCriticality`].
    #[must_use]
    pub fn with_check<F, Fut>(
        mut self,
        name: impl Into<String>,
        criticality: CheckCriticality,
        check: F,
    ) -> Self
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = bool> + Send + 'static,
    {
        self.checks.push(RegisteredCheck {
            name: name.into(),
            criticality,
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
            if item.criticality.is_critical() && !healthy {
                ready = false;
            }
            results.insert(
                item.name.clone(),
                DependencyStatus {
                    healthy,
                    criticality: item.criticality,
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
pub fn health_router<S>() -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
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
pub fn liveness_router<S>() -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route("/live", get(liveness_handler))
        .route("/health/live", get(liveness_handler))
}

/// Router exposing `GET /readyz` and `GET /health/ready` backed by `registry`.
pub fn readiness_router<S>(registry: ReadinessRegistry) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route("/readyz", get(readiness_handler))
        .route("/health/ready", get(readiness_handler))
        .with_state(registry)
}

/// Combined probe router mounting `/health`, `/live`, `/health/live`, `/readyz`, and `/health/ready`.
pub fn probes_router<S>(registry: ReadinessRegistry) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .merge(health_router())
        .merge(liveness_router())
        .merge(readiness_router(registry))
}
