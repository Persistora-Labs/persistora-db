//! `cognivex-mcp`: MCP stdio server. Configure your MCP host with:
//!
//! ```json
//! { "command": "cognivex-mcp",
//!   "env": { "COGNIVEX_URL": "http://127.0.0.1:8080", "COGNIVEX_API_KEY": "cvx_..." } }
//! ```
//!
//! stdout carries only JSON-RPC messages; diagnostics go to stderr.

use cognivex_client::Client;
use cognivex_mcp::{HttpBackend, McpServer};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

/// Lines longer than this are rejected to bound memory use.
const MAX_LINE_BYTES: usize = 4 * 1024 * 1024;

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    // Informational flags work without credentials (image smoke tests, operators).
    if let Some(arg) = std::env::args().nth(1) {
        match arg.as_str() {
            "--version" | "-V" => {
                println!("cognivex-mcp {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--help" | "-h" => {
                println!(
                    "cognivex-mcp {}: MCP stdio server for Cognivex DB\n\n\
                     Environment:\n  \
                     COGNIVEX_URL               server URL (default http://127.0.0.1:8080)\n  \
                     COGNIVEX_API_KEY           agent API key (required)\n  \
                     COGNIVEX_MCP_ALLOW_DELETE  expose memory_delete when \"true\"",
                    env!("CARGO_PKG_VERSION")
                );
                return Ok(());
            }
            other => anyhow::bail!("unknown argument {other:?} (try --help)"),
        }
    }
    let url = std::env::var("COGNIVEX_URL").unwrap_or_else(|_| "http://127.0.0.1:8080".into());
    let key = std::env::var("COGNIVEX_API_KEY")
        .map_err(|_| anyhow::anyhow!("COGNIVEX_API_KEY must be set to an agent API key"))?;
    let allow_delete = std::env::var("COGNIVEX_MCP_ALLOW_DELETE").is_ok_and(|v| v == "true");
    let server = McpServer::new(
        HttpBackend {
            client: Client::new(url)?.with_api_key(key),
        },
        allow_delete,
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
