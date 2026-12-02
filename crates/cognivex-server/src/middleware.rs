use crate::AppState;
use crate::error::{ApiError, REQUEST_ID};
use axum::extract::{MatchedPath, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use cognivex_auth::{RateDecision, hash_key, parse_bearer};
use cognivex_storage::Ctx;
use std::time::Instant;
use uuid::Uuid;

pub const REQUEST_ID_HEADER: &str = "x-request-id";

fn request_id_from(req: &Request) -> String {
    req.headers()
        .get(REQUEST_ID_HEADER)
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.is_empty() && s.len() <= 128 && s.chars().all(|c| c.is_ascii_graphic()))
        .map(str::to_string)
        .unwrap_or_else(|| Uuid::now_v7().to_string())
}

/// Outermost middleware: request id, deadline, metrics, access log.
pub async fn observe(State(st): State<AppState>, req: Request, next: Next) -> Response {
    let start = Instant::now();
    let request_id = request_id_from(&req);
    let method = req.method().as_str().to_string();
    let route = req
        .extensions()
        .get::<MatchedPath>()
        .map(|m| m.as_str().to_string())
        .unwrap_or_else(|| "unmatched".to_string());
    let timeout = st.settings.request_timeout;

    let rid = request_id.clone();
    let mut resp = REQUEST_ID
        .scope(rid.clone(), async move {
            match tokio::time::timeout(timeout, next.run(req)).await {
                Ok(r) => r,
                Err(_) => ApiError::new(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "timeout",
                    "request exceeded the server deadline",
                )
                .into_response(),
            }
        })
        .await;

    if let Ok(v) = HeaderValue::from_str(&request_id) {
        resp.headers_mut().insert(REQUEST_ID_HEADER, v);
    }
    let status = resp.status().as_u16();
    let elapsed = start.elapsed();
    st.metrics
        .http_requests
        .with_label_values(&[method.as_str(), route.as_str(), &status.to_string()])
        .inc();
    st.metrics
        .http_duration
        .with_label_values(&[method.as_str(), route.as_str()])
        .observe(elapsed.as_secs_f64());
    tracing::info!(
        request_id = %request_id,
        method = %method,
        route = %route,
        status,
        latency_ms = elapsed.as_millis() as u64,
        "request"
    );
    resp
}

/// Authenticates the agent API key, applies its rate limit, and attaches a `Ctx`.
/// Tenant and agent identity come only from the credential, never from the request.
pub async fn authenticate(
    State(st): State<AppState>,
    mut req: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let header = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    let Some(header) = header else {
        st.metrics
            .auth_failures
            .with_label_values(&["missing"])
            .inc();
        return Err(ApiError::unauthorized());
    };
    let Ok(key) = parse_bearer(header) else {
        st.metrics
            .auth_failures
            .with_label_values(&["malformed"])
            .inc();
        return Err(ApiError::unauthorized());
    };
    let principal = match st.store.principal_for_key_hash(&hash_key(key)).await? {
        Some(p) => p,
        None => {
            st.metrics
                .auth_failures
                .with_label_values(&["unknown"])
                .inc();
            return Err(ApiError::unauthorized());
        }
    };
    if let RateDecision::Deny(wait) = st
        .limiter
        .check(principal.agent_id, principal.rate_limit_per_minute)
    {
        st.metrics.rate_limited.inc();
        return Err(ApiError::rate_limited(wait));
    }
    let request_id = crate::error::current_request_id();
    req.extensions_mut().insert(Ctx {
        principal,
        request_id,
    });
    Ok(next.run(req).await)
}
