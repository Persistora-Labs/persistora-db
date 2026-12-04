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

use crate::{HttpBackend, McpServer, SUPPORTED_PROTOCOL_VERSIONS, ToolBackend};
use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use serde_json::{Value, json};
use std::sync::Arc;

/// Largest accepted request body (same bound as one stdio line).
pub const MAX_BODY_BYTES: usize = 4 * 1024 * 1024;
const PROTOCOL_VERSION_HEADER: &str = "mcp-protocol-version";

/// Builds the backend for one request from the caller's API key.
pub trait BackendFactory: Send + Sync + 'static {
    type Backend: ToolBackend + 'static;
    fn for_key(&self, api_key: &str) -> Self::Backend;
}

/// Production factory: the REST client with the caller's key (the HTTP connection pool
/// is shared; the key is per request).
pub struct ApiBackends {
    pub client: cognivex_client::Client,
}

impl BackendFactory for ApiBackends {
    type Backend = HttpBackend;
    fn for_key(&self, api_key: &str) -> HttpBackend {
        HttpBackend {
            client: self.client.clone().with_api_key(api_key),
        }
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
}

/// The `/mcp` router.
pub fn router<F: BackendFactory>(cfg: HttpConfig<F>) -> Router {
    Router::new()
        .route(
            "/mcp",
            post(handle::<F>).get(not_allowed).delete(not_allowed),
        )
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(Arc::new(cfg))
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
        let mut r = error(
            StatusCode::UNAUTHORIZED,
            -32001,
            "missing bearer agent API key",
        );
        r.headers_mut()
            .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        return r;
    };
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
}
