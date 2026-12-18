//! HTTP plumbing shared by the services: the health probe and the request
//! trace layer.

use std::time::Duration;

use axum::{
    Json, Router,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use sea_orm::{ConnectionTrait, DatabaseBackend, DatabaseConnection, Statement};
use serde::Serialize;
use tower_http::trace::{DefaultMakeSpan, DefaultOnFailure, TraceLayer};
use tracing::{Level, Span, debug, error, warn};

/// Requests slower than this are logged at `warn`, so latency regressions are
/// visible without a benchmark run.
const SLOW_REQUEST: Duration = Duration::from_millis(100);

/// Body of the health probe.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct HealthResponse {
    pub status: &'static str,
    pub database: &'static str,
}

/// Liveness probe that also proves the database answers a query.
pub async fn database_health(db: &DatabaseConnection) -> Response {
    let statement = Statement::from_string(DatabaseBackend::Postgres, "SELECT 1".to_owned());

    match db.query_one_raw(statement).await {
        Ok(_) => (
            StatusCode::OK,
            Json(HealthResponse {
                status: "ok",
                database: "ok",
            }),
        )
            .into_response(),
        Err(err) => {
            error!(error = %err, "health check failed");

            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(HealthResponse {
                    status: "degraded",
                    database: "down",
                }),
            )
                .into_response()
        }
    }
}

/// Wraps `router` with the services' request tracing: one span per request,
/// `warn` for slow responses and a default failure handler.
pub fn with_request_trace<S>(router: Router<S>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    router.layer(
        TraceLayer::new_for_http()
            .make_span_with(DefaultMakeSpan::new().include_headers(false))
            .on_response(on_response)
            .on_failure(DefaultOnFailure::new().level(Level::WARN)),
    )
}

fn on_response(response: &Response, latency: Duration, _span: &Span) {
    let status = response.status();
    let latency_ms = latency.as_millis();

    if latency >= SLOW_REQUEST {
        warn!(%status, latency_ms, "slow request");
    } else {
        debug!(%status, latency_ms, "request finished");
    }
}
