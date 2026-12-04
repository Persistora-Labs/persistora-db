//! OIDC bearer-token support for the API (resource server only; ADR 0016).
//!
//! [`Oidc`] holds the validated configuration and, per issuer, a bounded JWKS cache.
//! Keys are fetched only from the operator-configured `jwks_uri`:
//!
//! - HTTPS only (plain HTTP only with the test-only `allow_insecure_http`);
//! - the host is resolved first, and every address must be public unless
//!   `allow_private_networks` is set; the connection is pinned to the checked addresses,
//!   so DNS rebinding cannot redirect it;
//! - no redirects, no proxies, short timeouts, at most 64 KiB read, at most 32 keys;
//! - refresh after `jwks_cache_seconds`, or early when a token names an unknown key id,
//!   but never more than once per `jwks_min_refresh_seconds` per issuer (single-flight);
//! - a failed refresh keeps the last good keys for at most one hour, then fails closed.

use jsonwebtoken::jwk::JwkSet;
use persistora_auth::oidc::{
    IssuerConfig, JwtError, MAX_JWKS_BYTES, OidcConfig, VerifiedToken, is_public_ip, key_id,
    parse_jwks, unverified_issuer, verify,
};
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, RwLock};
use url::Url;

/// Last good keys stay usable this long after their refresh first failed.
const MAX_STALE: Duration = Duration::from_secs(3600);
const FETCH_TIMEOUT: Duration = Duration::from_secs(5);

struct Cached {
    keys: Arc<JwkSet>,
    fetched_at: Option<Instant>,
    last_attempt: Option<Instant>,
}

struct IssuerState {
    cfg: IssuerConfig,
    jwks_uri: Url,
    cache: RwLock<Cached>,
    refresh: Mutex<()>,
}

/// The server's OIDC configuration and key caches.
pub struct Oidc {
    cfg: OidcConfig,
    issuers: Vec<IssuerState>,
}

impl std::fmt::Debug for Oidc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Oidc")
            .field(
                "issuers",
                &self
                    .cfg
                    .issuers
                    .iter()
                    .map(|i| &i.issuer)
                    .collect::<Vec<_>>(),
            )
            .finish()
    }
}

impl Oidc {
    pub fn new(cfg: OidcConfig) -> anyhow::Result<Self> {
        cfg.validate()?;
        // Process-wide JWT crypto backend: the pure-Rust one (installing twice is fine).
        let _ = jsonwebtoken::crypto::rust_crypto::DEFAULT_PROVIDER.install_default();
        let mut issuers = Vec::new();
        for i in &cfg.issuers {
            let jwks_uri = Url::parse(&i.jwks_uri)?;
            if jwks_uri.scheme() == "https" && !cfg!(feature = "tls") {
                anyhow::bail!(
                    "PERSISTORA_OIDC_CONFIG: {} uses https, which needs a server built with --features tls \
                     (release images are)",
                    i.jwks_uri
                );
            }
            issuers.push(IssuerState {
                cfg: i.clone(),
                jwks_uri,
                cache: RwLock::new(Cached {
                    keys: Arc::new(JwkSet { keys: Vec::new() }),
                    fetched_at: None,
                    last_attempt: None,
                }),
                refresh: Mutex::new(()),
            });
        }
        Ok(Self { cfg, issuers })
    }

    pub fn config(&self) -> &OidcConfig {
        &self.cfg
    }

    /// Whether `issuer` is configured (exact match).
    pub fn trusts(&self, issuer: &str) -> bool {
        self.cfg.issuer(issuer).is_some()
    }

    /// Verifies a bearer JWT: picks the configured issuer by the (unverified) `iss`, then
    /// verifies the token with that issuer's keys. Scopes are checked by the caller.
    pub async fn verify(&self, token: &str) -> Result<(VerifiedToken, &IssuerConfig), JwtError> {
        let iss = unverified_issuer(token)?;
        let st = self
            .issuers
            .iter()
            .find(|i| i.cfg.issuer == iss)
            .ok_or(JwtError::UnknownIssuer)?;
        let kid = key_id(token)?;
        let keys = self.keys(st, kid.as_deref()).await?;
        verify(token, &st.cfg, &keys).map(|v| (v, &st.cfg))
    }

    async fn keys(&self, st: &IssuerState, kid: Option<&str>) -> Result<Arc<JwkSet>, JwtError> {
        let ttl = Duration::from_secs(self.cfg.jwks_cache_seconds);
        let min_gap = Duration::from_secs(self.cfg.jwks_min_refresh_seconds);
        let usable = |c: &Cached| {
            let fresh = c.fetched_at.is_some_and(|t| t.elapsed() < ttl);
            let has_kid = kid.is_none_or(|k| c.keys.find(k).is_some());
            fresh && has_kid
        };
        {
            let c = st.cache.read().await;
            if usable(&c) {
                return Ok(c.keys.clone());
            }
        }
        // Single flight per issuer: one fetch at a time; others then reuse its result.
        let _guard = st.refresh.lock().await;
        {
            let c = st.cache.read().await;
            if usable(&c) {
                return Ok(c.keys.clone());
            }
            if c.last_attempt.is_some_and(|t| t.elapsed() < min_gap) {
                return keep_or_fail(&c);
            }
        }
        let fetched = fetch_jwks(&st.jwks_uri, self.cfg.allow_private_networks).await;
        let mut c = st.cache.write().await;
        c.last_attempt = Some(Instant::now());
        match fetched {
            Ok(keys) => {
                tracing::info!(issuer = %st.cfg.issuer, keys = keys.keys.len(), "fetched OIDC signing keys");
                c.keys = Arc::new(keys);
                c.fetched_at = Some(Instant::now());
                Ok(c.keys.clone())
            }
            Err(e) => {
                tracing::warn!(issuer = %st.cfg.issuer, error = %e, "OIDC signing key refresh failed");
                keep_or_fail(&c)
            }
        }
    }

    /// OAuth 2.0 Protected Resource Metadata (RFC 9728) for this API, when a resource
    /// identifier is configured.
    pub fn resource_metadata(&self) -> Option<Value> {
        let resource = self.cfg.resource.as_ref()?;
        let mut scopes: Vec<&str> = self
            .cfg
            .issuers
            .iter()
            .flat_map(|i| i.required_scopes.iter().map(String::as_str))
            .collect();
        scopes.sort_unstable();
        scopes.dedup();
        Some(json!({
            "resource": resource,
            "authorization_servers": self.cfg.issuers.iter().map(|i| &i.issuer).collect::<Vec<_>>(),
            "bearer_methods_supported": ["header"],
            "scopes_supported": scopes,
            "resource_name": "Persistora DB",
        }))
    }

    /// `WWW-Authenticate` for a 401 (RFC 6750 §3, RFC 9728 §5.1).
    pub fn challenge(&self, error: Option<&str>) -> String {
        let mut c = String::from("Bearer realm=\"persistora\"");
        if let Some(e) = error {
            c.push_str(&format!(", error=\"{e}\""));
        }
        if let Some(r) = &self.cfg.resource
            && let Ok(u) = Url::parse(r)
        {
            c.push_str(&format!(", resource_metadata=\"{}\"", metadata_url(&u)));
        }
        c
    }
}

/// `https://host/.well-known/oauth-protected-resource[/path]` (RFC 9728 §3.1).
pub fn metadata_url(resource: &Url) -> String {
    let path = resource.path().trim_end_matches('/');
    let mut origin = resource.origin().ascii_serialization();
    origin.push_str("/.well-known/oauth-protected-resource");
    origin.push_str(path);
    origin
}

fn keep_or_fail(c: &Cached) -> Result<Arc<JwkSet>, JwtError> {
    match c.fetched_at {
        Some(t) if t.elapsed() < MAX_STALE && !c.keys.keys.is_empty() => Ok(c.keys.clone()),
        _ => Err(JwtError::KeysUnavailable),
    }
}

/// Fetches and parses a JWKS with the SSRF and size protections described above.
pub async fn fetch_jwks(uri: &Url, allow_private: bool) -> Result<JwkSet, String> {
    let host = uri.host_str().ok_or("JWKS URI has no host")?.to_owned();
    let port = uri.port_or_known_default().ok_or("JWKS URI has no port")?;
    let addrs: Vec<SocketAddr> = tokio::time::timeout(
        FETCH_TIMEOUT,
        tokio::net::lookup_host((host.as_str(), port)),
    )
    .await
    .map_err(|_| "DNS lookup timed out".to_string())?
    .map_err(|e| format!("DNS lookup failed: {e}"))?
    .collect();
    if addrs.is_empty() {
        return Err("JWKS host has no addresses".into());
    }
    if !allow_private && let Some(a) = addrs.iter().find(|a| !is_public_ip(a.ip())) {
        return Err(format!(
            "JWKS host resolves to the non-public address {} (set allow_private_networks for an in-cluster identity provider)",
            a.ip()
        ));
    }
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .timeout(FETCH_TIMEOUT)
        .connect_timeout(Duration::from_secs(3))
        .resolve_to_addrs(&host, &addrs)
        .build()
        .map_err(|e| format!("HTTP client: {e}"))?;
    let mut resp = client
        .get(uri.clone())
        .header(
            reqwest::header::ACCEPT,
            "application/json, application/jwk-set+json",
        )
        .send()
        .await
        .map_err(|e| format!("request failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let mut body = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("read failed: {e}"))?
    {
        if body.len() + chunk.len() > MAX_JWKS_BYTES {
            return Err(format!("JWKS larger than {MAX_JWKS_BYTES} bytes"));
        }
        body.extend_from_slice(&chunk);
    }
    parse_jwks(&body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_urls_follow_rfc_9728() {
        let u = |s: &str| metadata_url(&Url::parse(s).unwrap());
        assert_eq!(
            u("https://api.example.com"),
            "https://api.example.com/.well-known/oauth-protected-resource"
        );
        assert_eq!(
            u("https://api.example.com/"),
            "https://api.example.com/.well-known/oauth-protected-resource"
        );
        assert_eq!(
            u("https://mcp.example.com/mcp"),
            "https://mcp.example.com/.well-known/oauth-protected-resource/mcp"
        );
        assert_eq!(
            u("https://h.example:8443/a/b"),
            "https://h.example:8443/.well-known/oauth-protected-resource/a/b"
        );
    }

    #[tokio::test]
    async fn the_fetcher_refuses_private_addresses_unless_allowed() {
        let uri = Url::parse("http://127.0.0.1:9/jwks").unwrap();
        let e = fetch_jwks(&uri, false).await.unwrap_err();
        assert!(e.contains("non-public"), "{e}");
        let metadata = Url::parse("http://169.254.169.254/latest/meta-data").unwrap();
        assert!(
            fetch_jwks(&metadata, false)
                .await
                .unwrap_err()
                .contains("non-public")
        );
    }

    #[test]
    fn metadata_and_challenge() {
        let cfg = OidcConfig::from_json(
            r#"{"issuers":[{"issuer":"http://127.0.0.1:1/r","jwks_uri":"http://127.0.0.1:1/c","audiences":["a"],
                "required_scopes":["persistora"]}],"resource":"http://127.0.0.1:2/api",
                "allow_private_networks":true,"allow_insecure_http":true}"#,
        )
        .unwrap();
        let o = Oidc::new(cfg).unwrap();
        let m = o.resource_metadata().unwrap();
        assert_eq!(m["authorization_servers"], json!(["http://127.0.0.1:1/r"]));
        assert_eq!(m["scopes_supported"], json!(["persistora"]));
        assert_eq!(
            o.challenge(Some("invalid_token")),
            "Bearer realm=\"persistora\", error=\"invalid_token\", resource_metadata=\"http://127.0.0.1:2/.well-known/oauth-protected-resource/api\""
        );
        assert!(o.trusts("http://127.0.0.1:1/r") && !o.trusts("http://127.0.0.1:1/r/"));
    }
}
