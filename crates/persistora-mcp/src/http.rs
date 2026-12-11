//! MCP Streamable HTTP transport: one endpoint (`POST /mcp`), JSON responses.
//!
//! - **Stateless.** No `Mcp-Session-Id` is issued; every request stands alone. `GET` (a
//!   server-to-client SSE stream) and `DELETE` (session end) answer 405, as the
//!   specification allows.
//! - **Identity from the caller's credentials only.** Every request carries the caller's
//!   own agent API key (`Authorization: Bearer cvx_...`). The tool calls of that request
//!   run as that agent: its tenant, role, rate limit and audit identity. The transport
//!   holds no key of its own and never logs the header.
//! - **DNS-rebinding protection.** A request that carries an `Origin` header is served
//!   only if that origin is in the configured allow-list (none by default). Requests
//!   without `Origin`, which are not from browsers, are served. The binary binds to
//!   loopback unless told otherwise (`main.rs`).
//! - Batches (JSON arrays) are rejected, as in protocol version 2025-06-18 and later.
//!   Bodies are limited to [`MAX_BODY_BYTES`].
//! - **OAuth resource mode (opt-in, [`OAuthResource`]).** The endpoint publishes OAuth
//!   2.0 Protected Resource Metadata (RFC 9728) naming the operator's authorization
//!   servers, answers a missing or rejected credential with `401` and a
//!   `WWW-Authenticate` challenge carrying `resource_metadata` (as MCP authorization
//!   requires), and checks each bearer credential with the API before serving it. The
//!   credential is then used for the tool calls: the API validates it again on every
//!   call (issuer, audience = this MCP resource, expiry, scope, identity binding). The
//!   adapter is not an authorization server and never mints or exchanges tokens.

use crate::{HttpBackend, McpServer, SUPPORTED_PROTOCOL_VERSIONS, ToolBackend};
use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Largest accepted request body (same bound as one stdio line).
pub const MAX_BODY_BYTES: usize = 4 * 1024 * 1024;
const PROTOCOL_VERSION_HEADER: &str = "mcp-protocol-version";

/// The outcome of checking a bearer credential in OAuth resource mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CredentialCheck {
    Valid,
    /// Unknown, expired, unbound or otherwise rejected: `401 invalid_token`.
    Invalid,
    /// Valid but missing a required scope: `403 insufficient_scope`.
    InsufficientScope,
    /// The API could not be asked: `503`.
    Unavailable,
}

/// Builds the backend for one request from the caller's credential.
pub trait BackendFactory: Send + Sync + 'static {
    type Backend: ToolBackend + 'static;
    fn for_key(&self, api_key: &str) -> Self::Backend;
    /// Checks a credential before the request is served (OAuth resource mode only).
    fn check(&self, _credential: &str) -> impl Future<Output = CredentialCheck> + Send {
        async { CredentialCheck::Valid }
    }
}

/// How long a credential the API accepted is not asked about again. Only the
/// pre-check is cached: every tool call is still authorized by the API.
const CHECK_TTL: Duration = Duration::from_secs(30);
const CHECK_CACHE_MAX: usize = 4096;

/// Production factory: the REST client with the caller's credential (the HTTP
/// connection pool is shared; the credential is per request).
pub struct ApiBackends {
    pub client: persistora_client::Client,
    /// SHA-256 of recently accepted credentials (never the credentials themselves).
    checked: Mutex<HashMap<[u8; 32], Instant>>,
}

impl ApiBackends {
    pub fn new(client: persistora_client::Client) -> Self {
        Self {
            client,
            checked: Mutex::new(HashMap::new()),
        }
    }
}

impl BackendFactory for ApiBackends {
    type Backend = HttpBackend;
    fn for_key(&self, api_key: &str) -> HttpBackend {
        HttpBackend {
            client: self.client.clone().with_api_key(api_key),
        }
    }

    async fn check(&self, credential: &str) -> CredentialCheck {
        let digest: [u8; 32] = Sha256::digest(credential.as_bytes()).into();
        let now = Instant::now();
        {
            let cache = self.checked.lock().expect("cache lock");
            if cache
                .get(&digest)
                .is_some_and(|t| now.duration_since(*t) < CHECK_TTL)
            {
                return CredentialCheck::Valid;
            }
        }
        // Only a successful answer proves the credential, so only it is cached. A 429 may
        // come from the API's pre-authentication limiter, which answers before it looks at
        // the credential: let the request through (every tool call is still authorized by
        // the API) but ask again next time.
        let (outcome, confirmed) = match self.client.clone().with_api_key(credential).whoami().await
        {
            Ok(_) => (CredentialCheck::Valid, true),
            Err(persistora_client::ClientError::Api { status: 401, .. }) => {
                (CredentialCheck::Invalid, false)
            }
            Err(persistora_client::ClientError::Api {
                status: 403, code, ..
            }) if code == "insufficient_scope" => (CredentialCheck::InsufficientScope, false),
            Err(persistora_client::ClientError::Api { status, .. }) if status < 500 => {
                (CredentialCheck::Valid, false)
            }
            Err(_) => (CredentialCheck::Unavailable, false),
        };
        if confirmed {
            let mut cache = self.checked.lock().expect("cache lock");
            if cache.len() >= CHECK_CACHE_MAX {
                cache.retain(|_, t| now.duration_since(*t) < CHECK_TTL);
                if cache.len() >= CHECK_CACHE_MAX {
                    cache.clear();
                }
            }
            cache.insert(digest, now);
        }
        outcome
    }
}

/// OAuth 2.0 protected resource settings of this MCP endpoint (RFC 9728).
#[derive(Debug, Clone)]
pub struct OAuthResource {
    /// This endpoint's resource identifier, e.g. `https://mcp.example.com/mcp`. Tokens
    /// must name it as their audience (configure it in the API's `audiences`).
    pub resource: String,
    /// Issuer URLs of the authorization servers clients should use.
    pub authorization_servers: Vec<String>,
    /// Scopes a client should request.
    pub scopes_supported: Vec<String>,
}

fn is_local_http(u: &str) -> bool {
    ["http://127.0.0.1", "http://localhost", "http://[::1]"]
        .iter()
        .any(|p| {
            u.strip_prefix(p)
                .is_some_and(|r| r.is_empty() || r.starts_with([':', '/']))
        })
}

fn check_url(what: &str, u: &str) -> anyhow::Result<()> {
    let ok = (u.starts_with("https://") || is_local_http(u))
        && u.len() <= 512
        && !u.contains(['"', '\\', ' ', '#', '?'])
        && !u.chars().any(char::is_control);
    anyhow::ensure!(
        ok,
        "{what} must be an https:// URL without query or fragment (http only for localhost): {u}"
    );
    Ok(())
}

impl OAuthResource {
    pub fn new(resource: &str, authorization_servers: &str, scopes: &str) -> anyhow::Result<Self> {
        check_url("PERSISTORA_MCP_RESOURCE", resource)?;
        let authorization_servers: Vec<String> = authorization_servers
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        anyhow::ensure!(
            (1..=16).contains(&authorization_servers.len()),
            "PERSISTORA_MCP_AUTHORIZATION_SERVERS must list 1..=16 issuer URLs"
        );
        for a in &authorization_servers {
            check_url("PERSISTORA_MCP_AUTHORIZATION_SERVERS", a)?;
        }
        let scopes_supported: Vec<String> = scopes
            .split([',', ' '])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
        anyhow::ensure!(
            scopes_supported.iter().all(|s| s
                .bytes()
                .all(|b| b.is_ascii_graphic() && b != b'"' && b != b'\\')),
            "PERSISTORA_MCP_SCOPES must be space- or comma-separated scope tokens"
        );
        Ok(Self {
            resource: resource.to_string(),
            authorization_servers,
            scopes_supported,
        })
    }

    /// `scheme://host/.well-known/oauth-protected-resource[/path]` (RFC 9728 §3.1).
    pub fn metadata_url(&self) -> String {
        let (scheme, rest) = self.resource.split_once("://").unwrap_or(("https", ""));
        let (host, path) = rest.split_once('/').map_or((rest, ""), |(h, p)| (h, p));
        let path = path.trim_end_matches('/');
        let mut u = format!("{scheme}://{host}/.well-known/oauth-protected-resource");
        if !path.is_empty() {
            u.push('/');
            u.push_str(path);
        }
        u
    }

    fn metadata(&self) -> Value {
        json!({
            "resource": self.resource,
            "authorization_servers": self.authorization_servers,
            "bearer_methods_supported": ["header"],
            "scopes_supported": self.scopes_supported,
            "resource_name": "Persistora DB (MCP)",
        })
    }

    fn challenge(&self, error: Option<&str>) -> String {
        let mut c = String::from("Bearer realm=\"persistora-mcp\"");
        if let Some(e) = error {
            c.push_str(&format!(", error=\"{e}\""));
        }
        if error == Some("insufficient_scope") && !self.scopes_supported.is_empty() {
            c.push_str(&format!(", scope=\"{}\"", self.scopes_supported.join(" ")));
        }
        c.push_str(&format!(", resource_metadata=\"{}\"", self.metadata_url()));
        c
    }
}

pub struct HttpConfig<F: BackendFactory> {
    pub backends: F,
    pub allow_delete: bool,
    /// Let `lifecycle_apply` run with `dry_run: false`.
    pub allow_lifecycle_apply: bool,
    /// Let `branch_merge` write approved branch changes.
    pub allow_branch_merge: bool,
    /// Exact `Origin` values (scheme://host[:port]) allowed to call the endpoint.
    pub allowed_origins: Vec<String>,
    /// OAuth resource mode (`None`: agent API keys only, no metadata).
    pub oauth: Option<OAuthResource>,
}

/// The `/mcp` router, plus protected resource metadata in OAuth resource mode.
pub fn router<F: BackendFactory>(cfg: HttpConfig<F>) -> Router {
    Router::new()
        .route(
            "/mcp",
            post(handle::<F>).get(not_allowed).delete(not_allowed),
        )
        .route(
            "/.well-known/oauth-protected-resource",
            axum::routing::get(metadata::<F>),
        )
        .route(
            "/.well-known/oauth-protected-resource/mcp",
            axum::routing::get(metadata::<F>),
        )
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(Arc::new(cfg))
}

async fn metadata<F: BackendFactory>(State(cfg): State<Arc<HttpConfig<F>>>) -> Response {
    match &cfg.oauth {
        Some(o) => axum::Json(o.metadata()).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

fn challenged(mut r: Response, challenge: String) -> Response {
    if let Ok(v) = HeaderValue::from_str(&challenge) {
        r.headers_mut().insert(header::WWW_AUTHENTICATE, v);
    }
    r
}

fn error(status: StatusCode, code: i64, message: &str) -> Response {
    let body = json!({"jsonrpc": "2.0", "id": null, "error": {"code": code, "message": message}});
    (status, axum::Json(body)).into_response()
}

async fn not_allowed() -> Response {
    let mut r = error(
        StatusCode::METHOD_NOT_ALLOWED,
        -32600,
        "this server is stateless and offers no SSE stream: use POST",
    );
    r.headers_mut()
        .insert(header::ALLOW, HeaderValue::from_static("POST"));
    r
}

fn header_str(h: &HeaderMap, name: impl header::AsHeaderName) -> Option<&str> {
    h.get(name).and_then(|v| v.to_str().ok())
}

/// `Authorization: Bearer <key>` (scheme case-insensitive), or `None`.
fn bearer(h: &HeaderMap) -> Option<&str> {
    let v = header_str(h, header::AUTHORIZATION)?;
    let (scheme, key) = v.split_once(' ')?;
    let key = key.trim();
    (scheme.eq_ignore_ascii_case("bearer") && !key.is_empty()).then_some(key)
}

fn accepts_json(h: &HeaderMap) -> bool {
    match header_str(h, header::ACCEPT) {
        None => true,
        Some(a) => a.split(',').any(|t| {
            let t = t.split(';').next().unwrap_or("").trim();
            t == "application/json" || t == "application/*" || t == "*/*"
        }),
    }
}

async fn handle<F: BackendFactory>(
    State(cfg): State<Arc<HttpConfig<F>>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if let Some(origin) = header_str(&headers, header::ORIGIN)
        && !cfg.allowed_origins.iter().any(|o| o == origin)
    {
        return error(StatusCode::FORBIDDEN, -32600, "origin not allowed");
    }
    let Some(key) = bearer(&headers) else {
        let r = error(
            StatusCode::UNAUTHORIZED,
            -32001,
            "missing bearer credential (agent API key or access token)",
        );
        let challenge = cfg
            .oauth
            .as_ref()
            .map_or_else(|| "Bearer".to_string(), |o| o.challenge(None));
        return challenged(r, challenge);
    };
    if let Some(o) = &cfg.oauth {
        match cfg.backends.check(key).await {
            CredentialCheck::Valid => {}
            CredentialCheck::Invalid => {
                return challenged(
                    error(
                        StatusCode::UNAUTHORIZED,
                        -32001,
                        "invalid bearer credential",
                    ),
                    o.challenge(Some("invalid_token")),
                );
            }
            CredentialCheck::InsufficientScope => {
                return challenged(
                    error(StatusCode::FORBIDDEN, -32001, "insufficient scope"),
                    o.challenge(Some("insufficient_scope")),
                );
            }
            CredentialCheck::Unavailable => {
                return error(
                    StatusCode::SERVICE_UNAVAILABLE,
                    -32603,
                    "the Persistora API is unavailable",
                );
            }
        }
    }
    if let Some(v) = header_str(&headers, PROTOCOL_VERSION_HEADER)
        && !SUPPORTED_PROTOCOL_VERSIONS.contains(&v)
    {
        return error(
            StatusCode::BAD_REQUEST,
            -32600,
            "unsupported MCP-Protocol-Version",
        );
    }
    let json_body = header_str(&headers, header::CONTENT_TYPE)
        .and_then(|c| c.split(';').next())
        .is_some_and(|c| c.trim().eq_ignore_ascii_case("application/json"));
    if !json_body {
        return error(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            -32600,
            "Content-Type must be application/json",
        );
    }
    if !accepts_json(&headers) {
        return error(
            StatusCode::NOT_ACCEPTABLE,
            -32600,
            "this server answers with application/json",
        );
    }
    let msg: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => return error(StatusCode::BAD_REQUEST, -32700, "parse error"),
    };
    if msg.is_array() {
        return error(
            StatusCode::BAD_REQUEST,
            -32600,
            "JSON-RPC batches are not supported",
        );
    }
    if msg.get("method").is_none() {
        // A JSON-RPC response from the client (this server sends no requests) is
        // accepted without a body; anything else without a method is invalid.
        return if msg.get("result").is_some() || msg.get("error").is_some() {
            StatusCode::ACCEPTED.into_response()
        } else {
            error(StatusCode::BAD_REQUEST, -32600, "invalid request")
        };
    }
    let server = McpServer::with_permissions(
        cfg.backends.for_key(key),
        crate::Permissions {
            allow_delete: cfg.allow_delete,
            allow_lifecycle_apply: cfg.allow_lifecycle_apply,
            allow_branch_merge: cfg.allow_branch_merge,
        },
    );
    match server.handle(msg).await {
        // Requests get their JSON-RPC response (results and errors alike).
        Some(v) => (StatusCode::OK, axum::Json(v)).into_response(),
        // Notifications get none.
        None => StatusCode::ACCEPTED.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Tool;

    /// Reports which key its request carried, so tests can check per-request identity.
    struct KeyEcho(String);
    impl ToolBackend for KeyEcho {
        async fn call(&self, _tool: Tool) -> Result<Value, String> {
            Ok(json!({"key": self.0}))
        }
    }
    struct KeyEchoes;
    impl BackendFactory for KeyEchoes {
        type Backend = KeyEcho;
        fn for_key(&self, api_key: &str) -> KeyEcho {
            KeyEcho(api_key.to_string())
        }
    }

    async fn serve() -> String {
        let app = router(HttpConfig {
            backends: KeyEchoes,
            allow_delete: false,
            allow_lifecycle_apply: false,
            allow_branch_merge: false,
            allowed_origins: vec!["http://localhost:6274".into()],
            oauth: None,
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        format!("http://{addr}/mcp")
    }

    fn post(url: &str, key: Option<&str>, body: &str) -> reqwest::RequestBuilder {
        post_as(
            url,
            key,
            body,
            "application/json",
            "application/json, text/event-stream",
        )
    }

    fn post_as(
        url: &str,
        key: Option<&str>,
        body: &str,
        content_type: &str,
        accept: &str,
    ) -> reqwest::RequestBuilder {
        let mut rb = reqwest::Client::new()
            .post(url)
            .header("content-type", content_type)
            .header("accept", accept)
            .body(body.to_string());
        if let Some(k) = key {
            rb = rb.bearer_auth(k);
        }
        rb
    }

    const INIT: &str = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#;
    const CALL: &str = r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"memory_get","arguments":{"id":"00000000-0000-0000-0000-000000000001"}}}"#;

    #[tokio::test]
    async fn requests_answer_json_and_notifications_202() {
        let url = serve().await;
        let r = post(&url, Some("cvx_a"), INIT).send().await.unwrap();
        assert_eq!(r.status(), 200);
        assert!(
            r.headers()["content-type"]
                .to_str()
                .unwrap()
                .starts_with("application/json")
        );
        assert!(r.headers().get("mcp-session-id").is_none(), "stateless");
        let v: Value = r.json().await.unwrap();
        assert_eq!(v["result"]["protocolVersion"], "2025-06-18");

        let r = post(
            &url,
            Some("cvx_a"),
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        )
        .header(PROTOCOL_VERSION_HEADER, "2025-06-18")
        .send()
        .await
        .unwrap();
        assert_eq!(r.status(), 202);
        assert!(r.bytes().await.unwrap().is_empty());
        // A JSON-RPC response from the client is accepted the same way.
        let r = post(
            &url,
            Some("cvx_a"),
            r#"{"jsonrpc":"2.0","id":3,"result":{}}"#,
        )
        .send()
        .await
        .unwrap();
        assert_eq!(r.status(), 202);
    }

    #[tokio::test]
    async fn every_request_runs_as_its_own_key() {
        let url = serve().await;
        for key in ["cvx_alice", "cvx_bob", "cvx_alice"] {
            let v: Value = post(&url, Some(key), CALL)
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
            assert_eq!(v["result"]["structuredContent"]["key"], key);
        }
    }

    #[tokio::test]
    async fn rejects_missing_keys_foreign_origins_and_bad_requests() {
        let url = serve().await;
        let r = post(&url, None, INIT).send().await.unwrap();
        assert_eq!(r.status(), 401);
        assert_eq!(r.headers()["www-authenticate"], "Bearer");
        let r = post(&url, None, INIT)
            .header("authorization", "Basic abc")
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 401);

        // DNS rebinding: a browser page from another origin.
        let r = post(&url, Some("cvx_a"), INIT)
            .header("origin", "http://evil.example")
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 403);
        let r = post(&url, Some("cvx_a"), INIT)
            .header("origin", "http://localhost:6274")
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);

        let r = post(&url, Some("cvx_a"), INIT)
            .header(PROTOCOL_VERSION_HEADER, "1999-01-01")
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 400);
        let r = post_as(&url, Some("cvx_a"), INIT, "text/plain", "application/json")
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 415);
        let r = post_as(&url, Some("cvx_a"), INIT, "application/json", "text/html")
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 406);
        let r = post(&url, Some("cvx_a"), &format!("[{INIT}]"))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 400);
        let r = post(&url, Some("cvx_a"), "{not json").send().await.unwrap();
        assert_eq!(r.status(), 400);
        let v: Value = r.json().await.unwrap();
        assert_eq!(v["error"]["code"], -32700);
        let big = format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"ping","params":{{"x":"{}"}}}}"#,
            "a".repeat(MAX_BODY_BYTES)
        );
        let r = post(&url, Some("cvx_a"), &big).send().await.unwrap();
        assert_eq!(r.status(), 413);

        for method in [reqwest::Method::GET, reqwest::Method::DELETE] {
            let r = reqwest::Client::new()
                .request(method, &url)
                .bearer_auth("cvx_a")
                .send()
                .await
                .unwrap();
            assert_eq!(r.status(), 405);
            assert_eq!(r.headers()["allow"], "POST");
        }
    }

    /// RUSTSEC-2026-0650: before serde_json 1.0.157, a body nesting
    /// "$serde_json::private::RawValue" strings escaped the 128-level depth limit and
    /// overflowed the stack (sqlx enables raw_value). It must be a parse error, and the
    /// server must keep serving.
    #[tokio::test]
    async fn raw_value_nesting_cannot_overflow_the_stack() {
        let mut nested = "1".to_string();
        for _ in 0..400 {
            let text = format!("{}{nested}{}", "[".repeat(120), "]".repeat(120))
                .replace('\\', "\\u005c")
                .replace('"', "\\u0022");
            nested = format!(r#"{{"$serde_json::private::RawValue":"{text}"}}"#);
        }
        assert!(
            nested.len() < MAX_BODY_BYTES,
            "the attack fits in one request"
        );
        let url = serve().await;
        let r = post(&url, Some("cvx_a"), &nested).send().await.unwrap();
        assert_eq!(r.status(), 400);
        let v: Value = r.json().await.unwrap();
        assert_eq!(v["error"]["code"], -32700);
        let r = post(&url, Some("cvx_a"), INIT).send().await.unwrap();
        assert_eq!(r.status(), 200);
    }

    /// Accepts "good", refuses "narrow" for scope, rejects everything else.
    struct Checked;
    impl BackendFactory for Checked {
        type Backend = KeyEcho;
        fn for_key(&self, api_key: &str) -> KeyEcho {
            KeyEcho(api_key.to_string())
        }
        async fn check(&self, credential: &str) -> CredentialCheck {
            match credential {
                "good" => CredentialCheck::Valid,
                "narrow" => CredentialCheck::InsufficientScope,
                "down" => CredentialCheck::Unavailable,
                _ => CredentialCheck::Invalid,
            }
        }
    }

    async fn serve_oauth() -> (String, String) {
        let oauth = OAuthResource::new(
            "https://mcp.example.test/mcp",
            "https://idp.example.test/realms/a, https://idp2.example.test",
            "persistora",
        )
        .unwrap();
        let app = router(HttpConfig {
            backends: Checked,
            allow_delete: false,
            allow_lifecycle_apply: false,
            allow_branch_merge: false,
            allowed_origins: vec![],
            oauth: Some(oauth),
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (format!("http://{addr}/mcp"), format!("http://{addr}"))
    }

    const META: &str =
        "resource_metadata=\"https://mcp.example.test/.well-known/oauth-protected-resource/mcp\"";

    #[tokio::test]
    async fn oauth_mode_publishes_metadata_and_challenges() {
        let (url, base) = serve_oauth().await;
        for path in [
            "/.well-known/oauth-protected-resource/mcp",
            "/.well-known/oauth-protected-resource",
        ] {
            let m: Value = reqwest::get(format!("{base}{path}"))
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
            assert_eq!(m["resource"], "https://mcp.example.test/mcp");
            assert_eq!(
                m["authorization_servers"],
                json!([
                    "https://idp.example.test/realms/a",
                    "https://idp2.example.test"
                ])
            );
            assert_eq!(m["scopes_supported"], json!(["persistora"]));
            assert_eq!(m["bearer_methods_supported"], json!(["header"]));
        }

        // No credential: 401 pointing at the metadata (MCP authorization discovery).
        let r = post(&url, None, INIT).send().await.unwrap();
        assert_eq!(r.status(), 401);
        let c = r.headers()["www-authenticate"].to_str().unwrap().to_owned();
        assert!(c.starts_with("Bearer ") && c.contains(META), "{c}");
        assert!(!c.contains("error="), "{c}");

        // Rejected credential: 401 invalid_token, and the backend is never built.
        let r = post(&url, Some("forged"), CALL).send().await.unwrap();
        assert_eq!(r.status(), 401);
        let c = r.headers()["www-authenticate"].to_str().unwrap().to_owned();
        assert!(
            c.contains("error=\"invalid_token\"") && c.contains(META),
            "{c}"
        );

        // Under-scoped: 403 insufficient_scope with the scope to request.
        let r = post(&url, Some("narrow"), CALL).send().await.unwrap();
        assert_eq!(r.status(), 403);
        let c = r.headers()["www-authenticate"].to_str().unwrap().to_owned();
        assert!(
            c.contains("error=\"insufficient_scope\"") && c.contains("scope=\"persistora\""),
            "{c}"
        );

        // API down: 503, not a false 401.
        let r = post(&url, Some("down"), CALL).send().await.unwrap();
        assert_eq!(r.status(), 503);

        // Accepted: served as that credential.
        let r = post(&url, Some("good"), CALL).send().await.unwrap();
        assert_eq!(r.status(), 200);
        let v: Value = r.json().await.unwrap();
        let text = v["result"]["content"][0]["text"].as_str().unwrap();
        assert!(
            text.contains("\"key\":\"good\"") || text.contains("good"),
            "{v}"
        );
    }

    #[tokio::test]
    async fn without_oauth_there_is_no_metadata() {
        let url = serve().await;
        let base = url.trim_end_matches("/mcp");
        let r = reqwest::get(format!("{base}/.well-known/oauth-protected-resource"))
            .await
            .unwrap();
        assert_eq!(r.status(), 404);
    }

    #[test]
    fn oauth_settings_are_validated() {
        let ok = OAuthResource::new(
            "https://mcp.example.test/mcp/",
            "https://idp.example.test",
            "",
        )
        .unwrap();
        assert_eq!(
            ok.metadata_url(),
            "https://mcp.example.test/.well-known/oauth-protected-resource/mcp"
        );
        let root = OAuthResource::new("https://mcp.example.test", "https://i.test", "a b").unwrap();
        assert_eq!(
            root.metadata_url(),
            "https://mcp.example.test/.well-known/oauth-protected-resource"
        );
        assert_eq!(root.scopes_supported, vec!["a", "b"]);
        assert!(
            OAuthResource::new(
                "http://127.0.0.1:8765/mcp",
                "http://localhost:8080/realms/x",
                ""
            )
            .is_ok()
        );
        for (resource, servers, scopes) in [
            ("http://mcp.example.test/mcp", "https://i.test", ""),
            ("https://mcp.example.test/mcp?x=1", "https://i.test", ""),
            ("https://mcp.example.test/mcp", "", ""),
            ("https://mcp.example.test/mcp", "http://i.test", ""),
            ("https://mcp.example.test/mcp", "https://i.test/\"x", ""),
            ("http://localhost.evil.test/mcp", "https://i.test", ""),
            ("https://mcp.example.test/mcp", "https://i.test", "a\"b"),
        ] {
            assert!(
                OAuthResource::new(resource, servers, scopes).is_err(),
                "{resource} {servers} {scopes}"
            );
        }
    }
    /// A stand-in for the API's `GET /v1/agents/me` that answers with the scripted
    /// statuses in order (the last one repeats) and counts the requests it got.
    async fn scripted_api(
        statuses: &'static [u16],
    ) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let hits = std::sync::Arc::new(AtomicUsize::new(0));
        let seen = hits.clone();
        let app = axum::Router::new().route(
            "/v1/agents/me",
            axum::routing::get(move || {
                let n = seen.fetch_add(1, Ordering::SeqCst);
                let status = statuses[n.min(statuses.len() - 1)];
                async move {
                    let body = match status {
                        200 => json!({
                            "id": uuid::Uuid::nil(), "tenant_id": uuid::Uuid::nil(), "name": "stub",
                            "role": "reader", "rate_limit_per_minute": 60,
                            "query_timeout_ms": 1000, "disabled": false,
                            "created_at": "2026-01-01T00:00:00Z"
                        }),
                        429 => json!({"error": {"code": "rate_limited", "message": "slow down"}}),
                        _ => json!({"error": {"code": "unauthorized", "message": "no"}}),
                    };
                    (StatusCode::from_u16(status).unwrap(), axum::Json(body))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (format!("http://{addr}"), hits)
    }

    /// Phase 2 (F-A3): a 429 does not prove the credential (the API's pre-authentication
    /// limiter answers before checking it), so it is never cached as accepted.
    #[tokio::test]
    async fn a_rate_limited_pre_check_is_not_cached() {
        let (url, hits) = scripted_api(&[429, 401]).await;
        let b = ApiBackends::new(persistora_client::Client::new(url).unwrap());
        assert_eq!(b.check("cvx_not_a_real_key").await, CredentialCheck::Valid);
        assert_eq!(
            b.check("cvx_not_a_real_key").await,
            CredentialCheck::Invalid,
            "the second check must ask the API again"
        );
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    /// A credential the API accepted is not asked about again within the TTL.
    #[tokio::test]
    async fn an_accepted_pre_check_is_cached() {
        let (url, hits) = scripted_api(&[200, 401]).await;
        let b = ApiBackends::new(persistora_client::Client::new(url).unwrap());
        assert_eq!(b.check("cvx_not_a_real_key").await, CredentialCheck::Valid);
        assert_eq!(b.check("cvx_not_a_real_key").await, CredentialCheck::Valid);
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(b.check("cvx_other_key").await, CredentialCheck::Invalid);
    }
}
