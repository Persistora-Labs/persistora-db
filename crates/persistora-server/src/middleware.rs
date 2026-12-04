use crate::AppState;
use crate::error::{ApiError, REQUEST_ID};
use axum::extract::{ConnectInfo, MatchedPath, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use persistora_auth::oidc::looks_like_jwt;
use persistora_auth::{RateDecision, hash_key, parse_bearer};
use persistora_core::Principal;
use persistora_storage::{AuditEvent, Ctx};
use serde_json::json;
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

/// The client's IP for pre-authentication limiting. `None` when the TCP peer is
/// unknown (a server started without connect info): limiting is then skipped.
pub fn client_ip(st: &AppState, req: &Request) -> Option<IpAddr> {
    let peer = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip());
    // Repeated header lines are one comma-separated list, in order.
    let forwarded = st.settings.client_ip_header.as_ref().and_then(|name| {
        req.headers()
            .get_all(name)
            .iter()
            .map(|v| v.to_str())
            .collect::<Result<Vec<_>, _>>()
            .ok()
            .filter(|v| !v.is_empty())
            .map(|v| v.join(","))
    });
    resolve_client_ip(peer, forwarded.as_deref(), &st.settings.trusted_proxies)
}

/// Pick the client address from the TCP peer and a forwarding header.
///
/// The header is honored only when the TCP peer is a trusted proxy: otherwise anyone
/// who can reach the server directly could choose their identity (and so evade the
/// pre-auth limiter) by sending the header. The list is walked from the right
/// (entries appended by the proxies nearest to us), skipping trusted proxies; the
/// first untrusted address is the client. An unparseable entry stops the walk at the
/// last trusted hop, which is then used.
pub fn resolve_client_ip(
    peer: Option<IpAddr>,
    forwarded: Option<&str>,
    trusted: &[ipnet::IpNet],
) -> Option<IpAddr> {
    let peer = peer?.to_canonical();
    let is_trusted = |ip: &IpAddr| trusted.iter().any(|n| n.contains(ip));
    let Some(list) = forwarded else {
        return Some(peer);
    };
    if !is_trusted(&peer) {
        return Some(peer);
    }
    let mut client = peer;
    for entry in list.rsplit(',') {
        match entry.trim().parse::<IpAddr>().map(|ip| ip.to_canonical()) {
            Ok(ip) if is_trusted(&ip) => client = ip,
            Ok(ip) => return Some(ip),
            Err(_) => break,
        }
    }
    Some(client)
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
    // The attempt is reserved atomically up front and refunded (permit dropped) unless
    // it fails authentication, so concurrent attempts cannot overshoot the budget.
    let permit = match client_ip(&st, &req).map(|ip| st.preauth.acquire(ip)) {
        Some(Err(wait)) => {
            st.metrics.preauth_rejected.inc();
            return Err(ApiError::rate_limited(wait));
        }
        Some(Ok(p)) => Some(p),
        None => None,
    };
    let header = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    let challenge = |e: ApiError| match &st.settings.oidc {
        Some(o) => e.with_challenge(o.challenge(None)),
        None => e,
    };
    let Some(header) = header else {
        st.metrics
            .auth_failures
            .with_label_values(&["missing"])
            .inc();
        return Err(challenge(ApiError::unauthorized()));
    };
    let principal = match parse_bearer(header) {
        Ok(key) => match st.store.principal_for_key_hash(&hash_key(key)).await? {
            Some(p) => p,
            None => {
                st.metrics
                    .auth_failures
                    .with_label_values(&["unknown"])
                    .inc();
                if let Some(p) = permit {
                    p.failed();
                }
                return Err(challenge(ApiError::unauthorized()));
            }
        },
        Err(_) => match (&st.settings.oidc, bearer_token(header)) {
            (Some(oidc), Some(token)) if looks_like_jwt(token) => {
                match principal_from_jwt(&st, oidc, token).await {
                    Ok(p) => p,
                    Err(e) => {
                        if let Some(p) = permit {
                            p.failed();
                        }
                        return Err(e);
                    }
                }
            }
            _ => {
                st.metrics
                    .auth_failures
                    .with_label_values(&["malformed"])
                    .inc();
                if let Some(p) = permit {
                    p.failed();
                }
                return Err(challenge(ApiError::unauthorized()));
            }
        },
    };
    drop(permit);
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

/// The credential of an `Authorization: Bearer` header (scheme case-insensitive).
fn bearer_token(header: &str) -> Option<&str> {
    let (scheme, token) = header.split_once(' ')?;
    let token = token.trim();
    (scheme.eq_ignore_ascii_case("bearer") && !token.is_empty()).then_some(token)
}

/// Authenticates an OIDC access token: verified signature and claims, an active
/// identity binding to an enabled agent, and the issuer's required scopes. Tokens never
/// choose a tenant or agent; the binding does. Failures are counted by reason; failures
/// of tokens with a valid signature are also audited (ids, issuer and a subject hash
/// only), against the bound tenant when there is one.
async fn principal_from_jwt(
    st: &AppState,
    oidc: &crate::oidc::Oidc,
    token: &str,
) -> Result<Principal, ApiError> {
    let fail = |reason: &str| {
        st.metrics.auth_failures.with_label_values(&[reason]).inc();
    };
    let invalid = || ApiError::unauthorized().with_challenge(oidc.challenge(Some("invalid_token")));
    let (verified, issuer) = match oidc.verify(token).await {
        Ok(v) => v,
        Err(e) => {
            fail(e.code());
            tracing::info!(reason = e.code(), "bearer token rejected");
            return Err(invalid());
        }
    };
    let audit =
        |tenant: Option<uuid::Uuid>, agent: Option<uuid::Uuid>, details: serde_json::Value| {
            let ev = AuditEvent {
                tenant_id: tenant,
                agent_id: agent,
                action: "auth.oidc",
                resource_type: Some("agent"),
                resource_id: agent,
                outcome: "denied",
                request_id: crate::error::current_request_id(),
                details,
            };
            let store = st.store.clone();
            tokio::spawn(async move {
                if let Err(err) = store.audit(&ev).await {
                    tracing::warn!(error = %err, "failed to write authentication audit event");
                }
            });
        };
    let subject_hash = hex::encode(&hash_key(&verified.subject)[..8]);
    let Some(bound) = st
        .store
        .principal_for_identity(&verified.issuer, &verified.subject)
        .await?
    else {
        fail("jwt_unmapped");
        tracing::info!(issuer = %verified.issuer, subject_sha256 = %subject_hash, "bearer token has no identity binding");
        audit(
            None,
            None,
            json!({"reason": "unmapped_identity", "issuer": verified.issuer, "subject_sha256": subject_hash}),
        );
        return Err(invalid());
    };
    let Some(principal) = bound.principal else {
        fail("jwt_agent_disabled");
        audit(
            Some(bound.tenant_id),
            Some(bound.agent_id),
            json!({"reason": "agent_disabled", "identity_id": bound.identity_id, "issuer": verified.issuer}),
        );
        return Err(invalid());
    };
    let missing = verified.missing_scopes(&issuer.required_scopes);
    if !missing.is_empty() {
        fail("jwt_scope");
        audit(
            Some(bound.tenant_id),
            Some(bound.agent_id),
            json!({"reason": "insufficient_scope", "identity_id": bound.identity_id,
                   "issuer": verified.issuer, "missing_scopes": missing}),
        );
        let scope = issuer.required_scopes.join(" ");
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "insufficient_scope",
            format!(
                "the token lacks the required scope(s): {}",
                missing.join(" ")
            ),
        )
        .with_challenge(format!(
            "Bearer realm=\"persistora\", error=\"insufficient_scope\", scope=\"{scope}\""
        )));
    }
    Ok(principal)
}

#[cfg(test)]
mod tests {
    use super::resolve_client_ip;
    use std::net::IpAddr;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }
    fn nets(s: &[&str]) -> Vec<ipnet::IpNet> {
        s.iter().map(|n| n.parse().unwrap()).collect()
    }

    #[test]
    fn header_is_ignored_from_untrusted_peers() {
        let trusted = nets(&["10.0.0.0/8"]);
        // A client connecting directly cannot choose its identity.
        assert_eq!(
            resolve_client_ip(Some(ip("203.0.113.5")), Some("198.51.100.1"), &trusted),
            Some(ip("203.0.113.5"))
        );
        // No trusted proxies configured: the header is never used.
        assert_eq!(
            resolve_client_ip(Some(ip("10.0.0.1")), Some("198.51.100.1"), &[]),
            Some(ip("10.0.0.1"))
        );
    }

    #[test]
    fn trusted_proxy_chain_yields_first_untrusted_hop() {
        let trusted = nets(&["10.0.0.0/8", "192.168.1.1/32"]);
        let peer = Some(ip("10.0.0.7"));
        // A spoofed leftmost entry is not used: the proxy appended the real address.
        assert_eq!(
            resolve_client_ip(peer, Some("1.2.3.4, 203.0.113.9"), &trusted),
            Some(ip("203.0.113.9"))
        );
        // Trusted hops (proxy chains) are skipped.
        assert_eq!(
            resolve_client_ip(peer, Some("203.0.113.9, 192.168.1.1, 10.1.2.3"), &trusted),
            Some(ip("203.0.113.9"))
        );
        // All hops trusted: the leftmost.
        assert_eq!(
            resolve_client_ip(peer, Some("10.9.9.9"), &trusted),
            Some(ip("10.9.9.9"))
        );
        // Garbage stops the walk at the last trusted hop.
        assert_eq!(
            resolve_client_ip(peer, Some("203.0.113.9, nonsense, 10.1.2.3"), &trusted),
            Some(ip("10.1.2.3"))
        );
        assert_eq!(resolve_client_ip(peer, Some(""), &trusted), peer);
        // No header: the peer.
        assert_eq!(resolve_client_ip(peer, None, &trusted), peer);
        assert_eq!(resolve_client_ip(None, Some("203.0.113.9"), &trusted), None);
    }

    #[test]
    fn ipv4_mapped_peers_match_ipv4_networks() {
        let trusted = nets(&["10.0.0.0/8"]);
        assert_eq!(
            resolve_client_ip(Some(ip("::ffff:10.0.0.7")), Some("203.0.113.9"), &trusted),
            Some(ip("203.0.113.9"))
        );
    }
}
