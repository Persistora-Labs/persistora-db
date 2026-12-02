use crate::AppState;
use crate::error::{ApiError, REQUEST_ID};
use axum::extract::{ConnectInfo, MatchedPath, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use cognivex_auth::{RateDecision, hash_key, parse_bearer};
use cognivex_storage::Ctx;
use std::net::{IpAddr, SocketAddr};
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

/// The client's IP: from the configured trusted-proxy header when present and
/// parseable, else the TCP peer address. `None` when neither is known (e.g. a server
/// started without connect info), in which case pre-auth limiting is skipped.
pub fn client_ip(st: &AppState, req: &Request) -> Option<IpAddr> {
    if let Some(name) = &st.settings.client_ip_header
        && let Some(v) = req.headers().get(name).and_then(|v| v.to_str().ok())
        // X-Forwarded-For: the rightmost entry was added by the nearest (trusted) proxy.
        && let Some(ip) = v.rsplit(',').next().and_then(|s| s.trim().parse().ok())
    {
        return Some(ip);
    }
    req.extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip())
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
    st.metrics.http_in_flight.inc();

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
    st.metrics.http_in_flight.dec();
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
    // Pre-authentication abuse protection: a client that keeps presenting invalid
    // credentials is rejected without a database lookup until its budget refills.
    let ip = client_ip(&st, &req);
    if let Some(ip) = ip
        && let Some(wait) = st.preauth.blocked(ip)
    {
        st.metrics.preauth_rejected.inc();
        return Err(ApiError::rate_limited(wait));
    }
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
        if let Some(ip) = ip {
            st.preauth.record_failure(ip);
        }
        return Err(ApiError::unauthorized());
    };
    let principal = match st.store.principal_for_key_hash(&hash_key(key)).await? {
        Some(p) => p,
        None => {
            st.metrics
                .auth_failures
                .with_label_values(&["unknown"])
                .inc();
            if let Some(ip) = ip {
                st.preauth.record_failure(ip);
            }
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
