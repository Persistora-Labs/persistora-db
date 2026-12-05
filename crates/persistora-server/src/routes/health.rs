use crate::AppState;
use crate::error::{ApiError, ApiResult};
use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use persistora_auth::{constant_time_eq, hash_key};
use persistora_core::api::HealthResponse;

/// Liveness: the process is up and serving HTTP. Does not touch the database.
#[utoipa::path(get, path = "/health", tag = "operations",
    responses((status = 200, body = HealthResponse)))]
pub async fn health() -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok".into(),
        version: env!("CARGO_PKG_VERSION").into(),
    })
}

/// Readiness: the database is reachable, all migrations this binary expects are
/// applied, pgvector is at least 0.8.0, and the server is not shutting down.
#[utoipa::path(get, path = "/ready", tag = "operations",
    responses((status = 200, body = HealthResponse), (status = 503, body = HealthResponse)))]
pub async fn ready(State(st): State<AppState>) -> Response {
    let schema_ok = matches!(st.store.schema_status().await, Ok(s) if s.is_ready());
    st.metrics.schema_ready.set(i64::from(schema_ok));
    // An older pgvector passes the schema check, but HNSW search would fail (D4).
    let pgvector_ok = matches!(st.store.pgvector_status().await, Ok(s) if s.is_supported());
    st.metrics.pgvector_supported.set(i64::from(pgvector_ok));
    let ok = schema_ok && pgvector_ok && !st.draining.load(std::sync::atomic::Ordering::Relaxed);
    let body = Json(HealthResponse {
        status: if ok { "ready" } else { "not_ready" }.into(),
        version: env!("CARGO_PKG_VERSION").into(),
    });
    if ok {
        (StatusCode::OK, body).into_response()
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, body).into_response()
    }
}

/// Prometheus text exposition. Protected by `PERSISTORA_METRICS_TOKEN` when configured.
#[utoipa::path(get, path = "/metrics", tag = "operations",
    responses((status = 200, description = "Prometheus text format", content_type = "text/plain")))]
pub async fn metrics(State(st): State<AppState>, headers: HeaderMap) -> ApiResult<Response> {
    if let Some(expected) = &st.settings.metrics_token_hash {
        let given = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .map(hash_key)
            .unwrap_or_default();
        if !constant_time_eq(&given, expected) {
            return Err(ApiError::unauthorized());
        }
    }
    let (size, idle) = st.store.pool_stats();
    st.metrics
        .db_pool
        .with_label_values(&["total"])
        .set(i64::from(size));
    st.metrics
        .db_pool
        .with_label_values(&["idle"])
        .set(idle as i64);
    st.metrics
        .db_pool
        .with_label_values(&["in_use"])
        .set(i64::from(size).saturating_sub(idle as i64));
    Ok((
        [(header::CONTENT_TYPE, "text/plain; version=0.0.4")],
        st.metrics.render(),
    )
        .into_response())
}

/// OAuth 2.0 Protected Resource Metadata (RFC 9728) when OIDC and a resource identifier
/// are configured; 404 otherwise.
pub async fn protected_resource_metadata(
    axum::extract::State(st): axum::extract::State<crate::AppState>,
) -> Result<Json<serde_json::Value>, crate::error::ApiError> {
    st.settings
        .oidc
        .as_ref()
        .and_then(|o| o.resource_metadata())
        .map(Json)
        .ok_or_else(crate::error::ApiError::not_found)
}

pub async fn openapi() -> Json<utoipa::openapi::OpenApi> {
    Json(crate::openapi::spec())
}
