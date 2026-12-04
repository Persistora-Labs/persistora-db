//! `cognivex-mcp`: MCP server over stdio (default) or Streamable HTTP (`--http ADDR`).
//! Configure a stdio MCP host with:
//!
//! ```json
//! { "command": "cognivex-mcp",
//!   "env": { "COGNIVEX_URL": "http://127.0.0.1:8080", "COGNIVEX_API_KEY": "cvx_..." } }
//! ```
//!
//! Over stdio, stdout carries only JSON-RPC messages; diagnostics go to stderr. Over HTTP
//! (`cognivex-mcp --http 127.0.0.1:8765`), clients POST to `/mcp` with their own agent
//! key as `Authorization: Bearer cvx_...`; see `cognivex_mcp::http`.

use cognivex_client::Client;
use cognivex_mcp::http::{ApiBackends, HttpConfig, OAuthResource, router};
use cognivex_mcp::{HttpBackend, McpServer};
use std::net::SocketAddr;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

/// Lines longer than this are rejected to bound memory use.
const MAX_LINE_BYTES: usize = 4 * 1024 * 1024;

const HELP: &str = "MCP server for Cognivex DB

Usage:
  cognivex-mcp               stdio transport
  cognivex-mcp --http ADDR   Streamable HTTP on ADDR (e.g. 127.0.0.1:8765), endpoint POST /mcp

Environment:
  COGNIVEX_URL                     server URL (default http://127.0.0.1:8080)
  COGNIVEX_API_KEY                 agent API key (stdio only, required there)
  COGNIVEX_MCP_ALLOW_DELETE        expose memory_delete when \"true\"
  COGNIVEX_MCP_ALLOW_LIFECYCLE_APPLY  lifecycle_apply may run with dry_run=false when \"true\"
  COGNIVEX_MCP_ALLOW_BRANCH_MERGE  branch_merge may write approved changes when \"true\"
  COGNIVEX_MCP_ALLOWED_ORIGINS     HTTP: comma-separated Origin values browsers may call from
  COGNIVEX_MCP_ALLOW_NON_LOOPBACK  HTTP: \"true\" to bind a non-loopback address
  COGNIVEX_MCP_RESOURCE            HTTP: this endpoint's OAuth resource URL (enables OAuth
                                   resource mode: RFC 9728 metadata and 401 challenges)
  COGNIVEX_MCP_AUTHORIZATION_SERVERS  HTTP: comma-separated issuer URLs (with RESOURCE)
  COGNIVEX_MCP_SCOPES              HTTP: scopes clients should request (default cognivex)

Over HTTP every request carries the caller's own key: Authorization: Bearer cvx_...";

fn env_true(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| v == "true")
}

fn server_url() -> String {
    std::env::var("COGNIVEX_URL").unwrap_or_else(|_| "http://127.0.0.1:8080".into())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        [] => serve_stdio().await,
        ["--http", addr] => serve_http(addr).await,
        // Informational flags work without credentials (image smoke tests, operators).
        ["--version" | "-V"] => {
            println!("cognivex-mcp {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        ["--help" | "-h"] => {
            println!("cognivex-mcp {}: {HELP}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        other => anyhow::bail!("unknown arguments {other:?} (try --help)"),
    }
}

async fn serve_stdio() -> anyhow::Result<()> {
    let key = std::env::var("COGNIVEX_API_KEY")
        .map_err(|_| anyhow::anyhow!("COGNIVEX_API_KEY must be set to an agent API key"))?;
    let server = McpServer::with_permissions(
        HttpBackend {
            client: Client::new(server_url())?.with_api_key(key),
        },
        cognivex_mcp::Permissions {
            allow_delete: env_true("COGNIVEX_MCP_ALLOW_DELETE"),
            allow_lifecycle_apply: env_true("COGNIVEX_MCP_ALLOW_LIFECYCLE_APPLY"),
            allow_branch_merge: env_true("COGNIVEX_MCP_ALLOW_BRANCH_MERGE"),
        },
    );

    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut stdout = tokio::io::stdout();
    while let Some(line) = lines.next_line().await? {
        if line.trim().is_empty() {
            continue;
        }
        let response = if line.len() > MAX_LINE_BYTES {
            Some(
                serde_json::json!({"jsonrpc": "2.0", "id": null,
                    "error": {"code": -32600, "message": "message too large"}})
                .to_string(),
            )
        } else {
            server.handle_line(&line).await
        };
        if let Some(r) = response {
            stdout.write_all(r.as_bytes()).await?;
            stdout.write_all(b"\n").await?;
            stdout.flush().await?;
        }
    }
    eprintln!("cognivex-mcp: stdin closed, exiting");
    Ok(())
}

/// Streamable HTTP: no key of its own; every request brings the caller's.
async fn serve_http(addr: &str) -> anyhow::Result<()> {
    let addr: SocketAddr = addr
        .parse()
        .map_err(|_| anyhow::anyhow!("--http needs IP:PORT, e.g. 127.0.0.1:8765"))?;
    if !addr.ip().is_loopback() && !env_true("COGNIVEX_MCP_ALLOW_NON_LOOPBACK") {
        anyhow::bail!(
            "refusing to bind {addr}: agent API keys would travel in plain HTTP. Bind a \
             loopback address, or put a TLS-terminating proxy in front and set \
             COGNIVEX_MCP_ALLOW_NON_LOOPBACK=true"
        );
    }
    let allowed_origins: Vec<String> = std::env::var("COGNIVEX_MCP_ALLOWED_ORIGINS")
        .unwrap_or_default()
        .split(',')
        .map(|o| o.trim().to_string())
        .filter(|o| !o.is_empty())
        .collect();
    let oauth = match std::env::var("COGNIVEX_MCP_RESOURCE") {
        Ok(r) if !r.trim().is_empty() => Some(OAuthResource::new(
            r.trim(),
            &std::env::var("COGNIVEX_MCP_AUTHORIZATION_SERVERS").unwrap_or_default(),
            &std::env::var("COGNIVEX_MCP_SCOPES").unwrap_or_else(|_| "cognivex".into()),
        )?),
        _ => None,
    };
    if let Some(o) = &oauth {
        eprintln!(
            "cognivex-mcp: OAuth resource {} (metadata at {})",
            o.resource,
            o.metadata_url()
        );
    }
    let app = router(HttpConfig {
        backends: ApiBackends::new(Client::new(server_url())?),
        allow_delete: env_true("COGNIVEX_MCP_ALLOW_DELETE"),
        allow_lifecycle_apply: env_true("COGNIVEX_MCP_ALLOW_LIFECYCLE_APPLY"),
        allow_branch_merge: env_true("COGNIVEX_MCP_ALLOW_BRANCH_MERGE"),
        allowed_origins,
        oauth,
    });
    let listener = tokio::net::TcpListener::bind(addr).await?;
    eprintln!(
        "cognivex-mcp: Streamable HTTP on http://{}/mcp",
        listener.local_addr()?
    );
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
