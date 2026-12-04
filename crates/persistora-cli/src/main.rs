//! `persistora` — command-line client for Persistora DB. Prints JSON to stdout.

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use persistora_client::Client;
use persistora_core::api::*;
use persistora_core::{Fact, MemoryType, RelationType, Role, Visibility};
use serde::Serialize;
use uuid::Uuid;

#[derive(Parser)]
#[command(
    name = "persistora",
    version,
    about = "Persistora DB command-line client"
)]
struct Cli {
    /// Server base URL.
    #[arg(
        long,
        env = "PERSISTORA_URL",
        default_value = "http://127.0.0.1:8080",
        global = true
    )]
    url: String,
    /// Agent API key.
    #[arg(
        long,
        env = "PERSISTORA_API_KEY",
        hide_env_values = true,
        global = true
    )]
    api_key: Option<String>,
    /// Operator admin token (only for `admin` commands).
    #[arg(
        long,
        env = "PERSISTORA_ADMIN_TOKEN",
        hide_env_values = true,
        global = true
    )]
    admin_token: Option<String>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Liveness and readiness of the server.
    Health,
    /// Operator commands (require PERSISTORA_ADMIN_TOKEN).
    Admin {
        #[command(subcommand)]
        cmd: AdminCmd,
    },
    /// Agent identity commands.
    Agent {
        #[command(subcommand)]
        cmd: AgentCmd,
    },
    /// Memory commands.
    Memory {
        #[command(subcommand)]
        cmd: MemoryCmd,
    },
    /// Run one read-only SELECT of the SQL subset over the authorized virtual tables
    /// (memories, memory_versions, memory_relationships, memory_segments, agents,
    /// audit_events). See docs/SQL.md.
    Query {
        /// The query, e.g. "SELECT content FROM memories WHERE entity = $1 LIMIT 5".
        sql: String,
        /// Value for $1, $2, … in order (typed by the column it is compared with).
        #[arg(long = "param", short = 'p')]
        params: Vec<String>,
        /// Print the full JSON response instead of a table.
        #[arg(long)]
        json: bool,
    },
    /// Compile authorized, currently valid memories into a token budget (approximate).
    Context {
        query: Option<String>,
        #[arg(long)]
        max_tokens: u32,
        /// Only memories whose fact is about this entity.
        #[arg(long)]
        entity: Option<String>,
        #[arg(long = "type", value_parser = parse_type)]
        memory_types: Vec<MemoryType>,
        /// Point in valid time (default: now).
        #[arg(long)]
        valid_at: Option<DateTime<Utc>>,
        /// Print only the compiled context text instead of the full JSON response.
        #[arg(long)]
        text: bool,
    },
    /// The change feed: committed, content-free events this agent may read, one JSON
    /// object per line. Resume with `--after <cursor>`; `--follow` keeps polling.
    Events {
        /// Start after this cursor, or `now` (default: the oldest retained event).
        #[arg(long)]
        after: Option<String>,
        /// Only these types (comma-separated), e.g. `memory.created,memory.updated`.
        #[arg(long)]
        types: Option<String>,
        /// Only events about this memory.
        #[arg(long)]
        memory_id: Option<Uuid>,
        /// Keep polling for new events (Ctrl+C to stop).
        #[arg(long)]
        follow: bool,
        /// Poll interval with --follow, in milliseconds.
        #[arg(long, default_value_t = 1000)]
        poll_ms: u64,
    },
    /// Memory lifecycle: policies (admin), read-only preview, and apply (a dry run
    /// unless `--execute`).
    Lifecycle {
        #[command(subcommand)]
        cmd: LifecycleCmd,
    },
    /// Memory snapshots (experimental): durable, read-only sets of memory versions.
    /// Every read is authorized now; see docs/SNAPSHOTS.md.
    Snapshot {
        #[command(subcommand)]
        cmd: SnapshotCmd,
    },
    /// Writable memory branches (experimental): a private copy-on-write overlay on a
    /// snapshot, three-way comparison and explicit, token-checked merge. See
    /// docs/BRANCHES.md.
    Branch {
        #[command(subcommand)]
        cmd: BranchCmd,
    },
}

#[derive(Subcommand)]
enum BranchCmd {
    /// Branch a snapshot you can open (writer or admin).
    Create {
        #[arg(long)]
        snapshot: Uuid,
        #[arg(long)]
        name: String,
        #[arg(long)]
        description: Option<String>,
    },
    /// Your branches (every branch for admins), newest first.
    List,
    /// Inspect one branch.
    Get { id: Uuid },
    /// Discard the branch and its unmerged changes. Memories are never touched.
    Delete { id: Uuid },
    /// The branch's changes.
    Changes { id: Uuid },
    /// Add a branch-local memory.
    Add {
        id: Uuid,
        #[arg(long = "type", value_parser = parse_type)]
        memory_type: MemoryType,
        #[arg(long)]
        content: String,
        #[arg(long)]
        importance: Option<f32>,
        #[arg(long)]
        confidence: Option<f32>,
        /// Let other agents of the tenant read the memory once merged.
        #[arg(long)]
        shared: bool,
        #[command(flatten)]
        fact: FactArgs,
    },
    /// Override fields of a captured memory (replaces an earlier override).
    Override {
        id: Uuid,
        memory_id: Uuid,
        #[arg(long)]
        content: Option<String>,
        #[arg(long)]
        importance: Option<f32>,
        #[arg(long)]
        confidence: Option<f32>,
        #[command(flatten)]
        fact: FactArgs,
    },
    /// Hide a captured memory in the branch (merging it deletes the memory).
    Hide { id: Uuid, memory_id: Uuid },
    /// Drop one unmerged change.
    Revert { id: Uuid, change_id: Uuid },
    /// The branch view you may read now (one page; pass `--cursor` for the next).
    Memories {
        id: Uuid,
        #[arg(long)]
        limit: Option<u32>,
        #[arg(long)]
        cursor: Option<Uuid>,
    },
    /// Hybrid search over the branch view.
    Search {
        id: Uuid,
        query: String,
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Compile context from the branch view.
    Context {
        id: Uuid,
        query: Option<String>,
        #[arg(long)]
        max_tokens: u32,
        /// Print only the compiled context text.
        #[arg(long)]
        text: bool,
    },
    /// Three-way comparison (snapshot, branch, current memory) with a merge token for
    /// every approvable change.
    Compare { id: Uuid },
    /// Merge the approved changes in one transaction (all or nothing). Each `--item` is
    /// `CHANGE_ID:TOKEN` from `compare`; nothing is merged without one.
    Merge {
        id: Uuid,
        #[arg(long = "item", required = true, value_parser = parse_merge_item)]
        items: Vec<MergeItem>,
        #[arg(long)]
        reason: Option<String>,
    },
}

fn parse_merge_item(s: &str) -> Result<MergeItem, String> {
    let (c, t) = s.split_once(':').ok_or("--item must be CHANGE_ID:TOKEN")?;
    Ok(MergeItem {
        change_id: c.parse().map_err(|e| format!("change id: {e}"))?,
        token: t.to_owned(),
    })
}

#[derive(Subcommand)]
enum SnapshotCmd {
    /// Capture the live memories you can read now (writer or admin).
    Create {
        #[arg(long)]
        name: String,
        #[arg(long)]
        description: Option<String>,
        /// Let every agent of the tenant open it (items are still checked per agent).
        #[arg(long)]
        shared: bool,
        /// Only memories whose fact is about this entity.
        #[arg(long)]
        entity: Option<String>,
        #[arg(long = "type", value_parser = parse_type)]
        memory_types: Vec<MemoryType>,
    },
    /// Snapshots you can open, newest first.
    List,
    /// Inspect one snapshot.
    Get { id: Uuid },
    /// Captured memories you may read now (one page; pass `--cursor` for the next).
    Memories {
        id: Uuid,
        #[arg(long)]
        limit: Option<u32>,
        #[arg(long)]
        cursor: Option<Uuid>,
    },
    /// Hybrid search over the captured versions.
    Search {
        id: Uuid,
        query: String,
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Compile context from the snapshot (`valid_at` defaults to the capture time).
    Context {
        id: Uuid,
        query: Option<String>,
        #[arg(long)]
        max_tokens: u32,
        #[arg(long)]
        entity: Option<String>,
        /// Print only the compiled context text.
        #[arg(long)]
        text: bool,
    },
    /// Content-free differences between the snapshot and live memory.
    Diff {
        id: Uuid,
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Delete the snapshot (creator or admin). Memories are never touched.
    Delete { id: Uuid },
}

#[derive(Subcommand)]
enum LifecycleCmd {
    /// List the tenant's lifecycle policies.
    Policies,
    /// Create a policy (admin) from a JSON file (`-` for stdin), e.g.
    /// `{"name":"stale-working","action":"expire","expire_after_hours":24,
    ///   "match":{"unchanged_for_hours":72,"memory_types":["working"]}}`.
    CreatePolicy { file: String },
    /// Enable a policy (admin).
    Enable { id: Uuid },
    /// Disable a policy (admin).
    Disable { id: Uuid },
    /// Delete a policy (admin).
    DeletePolicy { id: Uuid },
    /// Recommendations with reasons; never changes anything.
    Preview {
        /// Only this policy (repeatable). Default: every enabled policy.
        #[arg(long = "policy")]
        policies: Vec<Uuid>,
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Re-check and apply recommendations. Without `--execute` this is a dry run.
    Apply {
        /// `POLICY_ID:MEMORY_ID:EXPECTED_VERSION` (repeatable).
        #[arg(long = "item")]
        items: Vec<String>,
        /// A saved `lifecycle preview` output: every recommendation the caller may
        /// apply (`can_apply`).
        #[arg(long)]
        from_preview: Option<String>,
        /// Really apply. Without it nothing changes.
        #[arg(long)]
        execute: bool,
    },
}

fn read_file_or_stdin(file: &str) -> Result<String> {
    if file == "-" {
        Ok(std::io::read_to_string(std::io::stdin())?)
    } else {
        std::fs::read_to_string(file).with_context(|| format!("read {file}"))
    }
}

fn parse_apply_item(s: &str) -> Result<LifecycleApplyItem> {
    let parts: Vec<&str> = s.split(':').collect();
    let [p, m, v] = parts.as_slice() else {
        anyhow::bail!("--item must be POLICY_ID:MEMORY_ID:EXPECTED_VERSION");
    };
    Ok(LifecycleApplyItem {
        policy_id: p.parse().context("policy id")?,
        memory_id: m.parse().context("memory id")?,
        expected_version: v.parse().context("expected version")?,
    })
}

/// A structured fact given as `--entity E --attribute A --value V`.
#[derive(clap::Args)]
struct FactArgs {
    /// Fact entity, e.g. `customer:acme`.
    #[arg(long, requires_all = ["attribute", "value"])]
    entity: Option<String>,
    #[arg(long, requires_all = ["entity", "value"])]
    attribute: Option<String>,
    #[arg(long, requires_all = ["entity", "attribute"])]
    value: Option<String>,
}

impl FactArgs {
    fn into_fact(self) -> Option<Fact> {
        Some(Fact {
            entity: self.entity?,
            attribute: self.attribute?,
            value: self.value?,
        })
    }
}

#[derive(Subcommand)]
enum AdminCmd {
    /// Create a tenant and its admin agent; prints the admin API key once.
    CreateTenant {
        #[arg(long)]
        name: String,
        #[arg(long)]
        admin_agent_name: Option<String>,
    },
}

#[derive(Subcommand)]
enum AgentCmd {
    /// Show the authenticated agent.
    Whoami,
    /// Create an agent in your tenant (admin role); prints its API key once.
    Create {
        #[arg(long)]
        name: String,
        #[arg(long, value_parser = parse_role, default_value = "writer")]
        role: Role,
        #[arg(long)]
        rate_limit_per_minute: Option<u32>,
        #[arg(long)]
        query_timeout_ms: Option<u32>,
    },
    /// Bind an OIDC identity to an agent (admin role): access tokens from ISSUER whose
    /// `sub` is SUBJECT then act as that agent. The issuer must be configured on the
    /// server (PERSISTORA_OIDC_CONFIG).
    BindIdentity {
        agent_id: Uuid,
        #[arg(long)]
        issuer: String,
        #[arg(long)]
        subject: String,
    },
    /// List an agent's OIDC identity bindings (admin role).
    Identities { agent_id: Uuid },
    /// Revoke an OIDC identity binding (admin role, idempotent).
    RevokeIdentity { agent_id: Uuid, identity_id: Uuid },
}

#[derive(Subcommand)]
enum MemoryCmd {
    /// Store a memory.
    Add {
        #[arg(long = "type", value_parser = parse_type, default_value = "semantic")]
        memory_type: MemoryType,
        /// Memory content (use `-` to read from stdin).
        content: String,
        /// Metadata as a JSON object.
        #[arg(long)]
        metadata: Option<String>,
        #[arg(long)]
        importance: Option<f32>,
        #[arg(long)]
        confidence: Option<f32>,
        #[arg(long)]
        source: Option<String>,
        #[arg(long)]
        user_id: Option<String>,
        #[arg(long)]
        ttl_seconds: Option<i64>,
        #[arg(long)]
        shared: bool,
        #[arg(long)]
        idempotency_key: Option<String>,
        /// Embedding as a JSON array of floats (requires --embedding-model).
        #[arg(long)]
        embedding: Option<String>,
        #[arg(long)]
        embedding_model: Option<String>,
        #[command(flatten)]
        fact: FactArgs,
    },
    /// Import memories from a JSON Lines file (one create request per line, the body of
    /// `POST /v1/memories`) with `POST /v1/memories/batch`. Prints one summary per batch.
    Import {
        /// JSONL file (use `-` for stdin).
        file: String,
        /// Items per request (the server allows up to its max_batch_items, default 500).
        #[arg(long, default_value_t = 100)]
        batch_size: usize,
        /// Write the valid items of a batch even if others fail (default: all or nothing
        /// per batch; earlier batches stay committed either way).
        #[arg(long)]
        partial: bool,
    },
    /// Export every memory you can read as JSON Lines that `memory import` accepts:
    /// current versions only, no embeddings, ids, history or relations. Each line has the
    /// idempotency key `export:<id>:v<version>`, so re-importing it is a no-op.
    Export {
        /// Output file (default: stdout).
        #[arg(long)]
        out: Option<String>,
        #[arg(long = "type", value_parser = parse_type)]
        memory_type: Option<MemoryType>,
        /// Only memories with a structured fact about this entity.
        #[arg(long)]
        entity: Option<String>,
    },
    /// Check a proposed fact (or a stored memory's fact) for conflicts. Deterministic.
    Conflicts {
        #[command(flatten)]
        fact: FactArgs,
        /// Check a stored memory instead of a proposed fact.
        #[arg(long, conflicts_with_all = ["entity", "attribute", "value"])]
        memory_id: Option<Uuid>,
        #[arg(long)]
        confidence: Option<f32>,
        #[arg(long)]
        valid_from: Option<DateTime<Utc>>,
        #[arg(long)]
        limit: Option<u32>,
    },
    /// End a memory's validity in favour of a newer one (keeps history).
    Supersede {
        id: Uuid,
        #[arg(long = "by")]
        superseded_by: Uuid,
        #[arg(long)]
        expected_version: Option<i32>,
        #[arg(long)]
        reason: Option<String>,
    },
    /// Assert a relationship `SOURCE --type--> TARGET`.
    Relate {
        source: Uuid,
        target: Uuid,
        #[arg(long = "type", value_parser = parse_relation)]
        relation_type: RelationType,
        #[arg(long)]
        reason: Option<String>,
        #[arg(long)]
        confidence: Option<f32>,
    },
    /// Bounded relationship traversal around a memory.
    Graph {
        id: Uuid,
        #[arg(long)]
        depth: Option<u32>,
        /// Comma-separated relation types.
        #[arg(long)]
        types: Option<String>,
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Fetch a memory (optionally as recorded at a past instant).
    Get {
        id: Uuid,
        #[arg(long)]
        as_of: Option<DateTime<Utc>>,
    },
    /// Update a memory (creates a new version).
    Update {
        id: Uuid,
        #[arg(long)]
        content: Option<String>,
        #[arg(long)]
        metadata: Option<String>,
        #[arg(long)]
        importance: Option<f32>,
        #[arg(long)]
        confidence: Option<f32>,
        #[arg(long)]
        expected_version: Option<i32>,
        #[arg(long)]
        reason: Option<String>,
    },
    /// Delete a memory (soft by default; --purge erases history, admin only).
    Delete {
        id: Uuid,
        #[arg(long)]
        purge: bool,
    },
    /// Hybrid search.
    Search {
        query: Option<String>,
        #[arg(long, default_value_t = 10)]
        limit: u32,
        #[arg(long = "type", value_parser = parse_type)]
        memory_types: Vec<MemoryType>,
        /// Metadata containment filter as JSON.
        #[arg(long)]
        metadata: Option<String>,
        #[arg(long)]
        as_of: Option<DateTime<Utc>>,
        #[arg(long)]
        valid_at: Option<DateTime<Utc>>,
    },
    /// Version history.
    History {
        id: Uuid,
        #[arg(long)]
        limit: Option<u32>,
        #[arg(long)]
        after_version: Option<i32>,
    },
}

fn parse_role(s: &str) -> Result<Role, String> {
    s.parse()
}
fn parse_type(s: &str) -> Result<MemoryType, String> {
    s.parse()
}
fn parse_relation(s: &str) -> Result<RelationType, String> {
    s.parse()
}

fn json_arg(field: &str, s: Option<String>) -> Result<Option<serde_json::Value>> {
    s.map(|v| serde_json::from_str(&v).with_context(|| format!("--{field} must be valid JSON")))
        .transpose()
}

/// A plain-text table of a query result. Cells are single-line and cut at 60 characters
/// (memory content is data: control characters are shown escaped, never interpreted).
fn print_table(r: &QueryResponse) {
    const MAX: usize = 60;
    let cell = |v: &serde_json::Value| -> String {
        let s = match v {
            serde_json::Value::Null => "NULL".to_string(),
            serde_json::Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        let s: String = s.chars().flat_map(char::escape_default).collect();
        if s.chars().count() > MAX {
            format!("{}…", s.chars().take(MAX - 1).collect::<String>())
        } else {
            s
        }
    };
    let rows: Vec<Vec<String>> = r
        .rows
        .iter()
        .map(|row| row.iter().map(cell).collect())
        .collect();
    let mut widths: Vec<usize> = r.columns.iter().map(|c| c.name.chars().count()).collect();
    for row in &rows {
        for (w, c) in widths.iter_mut().zip(row) {
            *w = (*w).max(c.chars().count());
        }
    }
    let line = |cells: Vec<&str>| {
        cells
            .iter()
            .zip(&widths)
            .map(|(c, w)| format!("{c:<w$}"))
            .collect::<Vec<_>>()
            .join(" | ")
    };
    println!(
        "{}",
        line(r.columns.iter().map(|c| c.name.as_str()).collect())
    );
    println!(
        "{}",
        widths
            .iter()
            .map(|w| "-".repeat(*w))
            .collect::<Vec<_>>()
            .join("-+-")
    );
    for row in &rows {
        println!("{}", line(row.iter().map(String::as_str).collect()));
    }
    println!(
        "({} row{}{}; snapshot {}; {} ms)",
        r.row_count,
        if r.row_count == 1 { "" } else { "s" },
        r.next_offset
            .map(|o| format!("; more: OFFSET {o}"))
            .unwrap_or_default(),
        r.snapshot_time.to_rfc3339(),
        r.took_ms
    );
}

fn print<T: Serialize>(v: &T) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(v)?);
    Ok(())
}

/// Parses arguments, accepting the pre-rebrand `COGNIVEX_*` environment variables when
/// the `PERSISTORA_*` ones are unset (persistora_core::compat, docs/REBRANDING.md).
fn parse_cli() -> Cli {
    let (cmd, legacy) = persistora_core::compat::with_legacy_env(Cli::command());
    persistora_core::compat::warn_legacy_in_use(&legacy);
    let mut matches = cmd.get_matches();
    Cli::from_arg_matches_mut(&mut matches).unwrap_or_else(|e| e.format(&mut Cli::command()).exit())
}

#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

async fn run() -> Result<()> {
    let cli = parse_cli();
    let mut client = Client::new(&cli.url)?;
    if let Some(k) = cli.api_key {
        client = client.with_api_key(k);
    }
    if let Some(t) = cli.admin_token {
        client = client.with_admin_token(t);
    }

    match cli.cmd {
        Cmd::Health => {
            let h = client.health().await?;
            let ready = client.ready().await?;
            print(
                &serde_json::json!({ "status": h.status, "version": h.version, "ready": ready }),
            )?;
            if !ready {
                anyhow::bail!("server is not ready");
            }
            Ok(())
        }
        Cmd::Admin {
            cmd:
                AdminCmd::CreateTenant {
                    name,
                    admin_agent_name,
                },
        } => print(
            &client
                .create_tenant(&CreateTenantRequest {
                    name,
                    admin_agent_name,
                })
                .await?,
        ),
        Cmd::Agent { cmd } => match cmd {
            AgentCmd::Whoami => print(&client.whoami().await?),
            AgentCmd::Create {
                name,
                role,
                rate_limit_per_minute,
                query_timeout_ms,
            } => print(
                &client
                    .create_agent(&CreateAgentRequest {
                        name,
                        role,
                        rate_limit_per_minute,
                        query_timeout_ms,
                    })
                    .await?,
            ),
            AgentCmd::BindIdentity {
                agent_id,
                issuer,
                subject,
            } => print(
                &client
                    .create_agent_identity(
                        agent_id,
                        &CreateAgentIdentityRequest { issuer, subject },
                    )
                    .await?,
            ),
            AgentCmd::Identities { agent_id } => {
                print(&client.list_agent_identities(agent_id).await?)
            }
            AgentCmd::RevokeIdentity {
                agent_id,
                identity_id,
            } => print(&client.revoke_agent_identity(agent_id, identity_id).await?),
        },
        Cmd::Memory { cmd } => match cmd {
            MemoryCmd::Add {
                memory_type,
                content,
                metadata,
                importance,
                confidence,
                source,
                user_id,
                ttl_seconds,
                shared,
                idempotency_key,
                embedding,
                embedding_model,
                fact,
            } => {
                let content = if content == "-" {
                    std::io::read_to_string(std::io::stdin())?
                } else {
                    content
                };
                let embedding: Option<Vec<f32>> = embedding
                    .map(|e| {
                        serde_json::from_str(&e)
                            .context("--embedding must be a JSON array of numbers")
                    })
                    .transpose()?;
                let req = CreateMemoryRequest {
                    memory_type,
                    content,
                    metadata: json_arg("metadata", metadata)?,
                    importance,
                    confidence,
                    source,
                    user_id,
                    ttl_seconds,
                    visibility: shared.then_some(Visibility::Tenant),
                    idempotency_key,
                    embedding,
                    embedding_model,
                    fact: fact.into_fact(),
                    ..Default::default()
                };
                print(&client.create_memory(&req).await?)
            }
            MemoryCmd::Import {
                file,
                batch_size,
                partial,
            } => {
                let text = if file == "-" {
                    let mut s = String::new();
                    std::io::Read::read_to_string(&mut std::io::stdin(), &mut s)?;
                    s
                } else {
                    std::fs::read_to_string(&file).with_context(|| format!("read {file}"))?
                };
                let mut items = Vec::new();
                for (n, line) in text.lines().enumerate() {
                    if line.trim().is_empty() {
                        continue;
                    }
                    items.push(
                        serde_json::from_str::<CreateMemoryRequest>(line).with_context(|| {
                            format!("line {}: not a memory create request", n + 1)
                        })?,
                    );
                }
                let size = batch_size.max(1);
                let mut rejected = false;
                for (b, chunk) in items.chunks(size).enumerate() {
                    let r = client
                        .create_memories_batch(&BatchCreateMemoriesRequest {
                            memories: chunk.to_vec(),
                            atomic: Some(!partial),
                        })
                        .await?;
                    println!(
                        "{}",
                        serde_json::json!({
                            "batch": b,
                            "first_line_item": b * size,
                            "committed": r.committed,
                            "created": r.created,
                            "idempotent_replays": r.idempotent_replays,
                            "deduplicated": r.deduplicated,
                            "failed": r.failed,
                            "errors": r.results.iter().filter(|x| x.error.is_some()).map(|x| serde_json::json!({
                                "item": b * size + x.index as usize,
                                "error": x.error,
                            })).collect::<Vec<_>>(),
                        })
                    );
                    if !r.committed {
                        rejected = true;
                        break;
                    }
                }
                if rejected {
                    anyhow::bail!("a batch was rejected; later batches were not sent");
                }
                Ok(())
            }
            MemoryCmd::Export {
                out,
                memory_type,
                entity,
            } => {
                use std::io::Write;
                let mut w: Box<dyn Write> = match &out {
                    Some(path) => Box::new(std::io::BufWriter::new(
                        std::fs::File::create(path).with_context(|| format!("create {path}"))?,
                    )),
                    None => Box::new(std::io::BufWriter::new(std::io::stdout().lock())),
                };
                let (mut cursor, mut n) = (None, 0usize);
                loop {
                    let page = client
                        .list_memories(&ListMemoriesParams {
                            limit: Some(100),
                            cursor: cursor.clone(),
                            memory_type,
                            fact_entity: entity.clone(),
                            ..Default::default()
                        })
                        .await?;
                    for m in &page.memories {
                        let line =
                            serde_json::to_string(&persistora_core::portable::export_record(m))?;
                        writeln!(w, "{line}")?;
                        n += 1;
                    }
                    match page.next_cursor {
                        Some(c) => cursor = Some(c),
                        None => break,
                    }
                }
                w.flush()?;
                eprintln!("exported {n} memories");
                Ok(())
            }
            MemoryCmd::Conflicts {
                fact,
                memory_id,
                confidence,
                valid_from,
                limit,
            } => {
                let proposed = fact.into_fact().map(|f| ProposedMemory {
                    fact: Some(f),
                    content: None,
                    valid_from,
                    valid_to: None,
                    confidence,
                    source: None,
                });
                if proposed.is_none() && memory_id.is_none() {
                    anyhow::bail!("pass --entity/--attribute/--value or --memory-id");
                }
                print(
                    &client
                        .detect_conflicts(&DetectConflictsRequest {
                            proposed,
                            memory_id,
                            limit,
                        })
                        .await?,
                )
            }
            MemoryCmd::Supersede {
                id,
                superseded_by,
                expected_version,
                reason,
            } => print(
                &client
                    .supersede(
                        id,
                        &SupersedeRequest {
                            superseded_by,
                            expected_version,
                            reason,
                        },
                    )
                    .await?,
            ),
            MemoryCmd::Relate {
                source,
                target,
                relation_type,
                reason,
                confidence,
            } => print(
                &client
                    .create_relation(
                        source,
                        &CreateRelationRequest {
                            target_id: target,
                            relation_type,
                            reason,
                            confidence,
                        },
                    )
                    .await?,
            ),
            MemoryCmd::Graph {
                id,
                depth,
                types,
                limit,
            } => print(
                &client
                    .relationships(id, depth, types.as_deref(), limit)
                    .await?,
            ),
            MemoryCmd::Get { id, as_of } => print(&client.get_memory(id, as_of, false).await?),
            MemoryCmd::Update {
                id,
                content,
                metadata,
                importance,
                confidence,
                expected_version,
                reason,
            } => {
                let patch = UpdateMemoryRequest {
                    content,
                    metadata: json_arg("metadata", metadata)?,
                    importance,
                    confidence,
                    expected_version,
                    change_reason: reason,
                    ..Default::default()
                };
                print(&client.update_memory(id, &patch).await?)
            }
            MemoryCmd::Delete { id, purge } => print(&client.delete_memory(id, purge).await?),
            MemoryCmd::Search {
                query,
                limit,
                memory_types,
                metadata,
                as_of,
                valid_at,
            } => {
                let filters = SearchFilters {
                    memory_types: (!memory_types.is_empty()).then_some(memory_types),
                    metadata: json_arg("metadata", metadata)?,
                    valid_at,
                    ..Default::default()
                };
                let req = SearchRequest {
                    query,
                    limit: Some(limit),
                    filters: Some(filters),
                    as_of,
                    ..Default::default()
                };
                print(&client.search(&req).await?)
            }
            MemoryCmd::History {
                id,
                limit,
                after_version,
            } => print(&client.list_versions(id, limit, after_version).await?),
        },
        Cmd::Query { sql, params, json } => {
            let r = client
                .query(
                    &sql,
                    params.into_iter().map(serde_json::Value::String).collect(),
                )
                .await?;
            if json {
                print(&r)
            } else {
                print_table(&r);
                Ok(())
            }
        }
        Cmd::Context {
            query,
            max_tokens,
            entity,
            memory_types,
            valid_at,
            text,
        } => {
            let r = client
                .compile_context(&CompileContextRequest {
                    query,
                    max_tokens,
                    entity,
                    memory_types: (!memory_types.is_empty()).then_some(memory_types),
                    valid_at,
                    ..Default::default()
                })
                .await?;
            if text {
                println!("{}", r.context);
                Ok(())
            } else {
                print(&r)
            }
        }
        Cmd::Events {
            after,
            types,
            memory_id,
            follow,
            poll_ms,
        } => {
            let mut cursor = after;
            loop {
                let page = client
                    .list_events(&ListEventsParams {
                        after: cursor.clone(),
                        limit: Some(500),
                        memory_id,
                        types: types.clone(),
                    })
                    .await?;
                for e in &page.events {
                    println!("{}", serde_json::to_string(e)?);
                }
                cursor = Some(page.next_cursor);
                if !page.has_more {
                    if !follow {
                        eprintln!("next cursor: {}", cursor.as_deref().unwrap_or_default());
                        return Ok(());
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(poll_ms.max(100))).await;
                }
            }
        }
        Cmd::Snapshot { cmd } => match cmd {
            SnapshotCmd::Create {
                name,
                description,
                shared,
                entity,
                memory_types,
            } => {
                let filters = SnapshotFilters {
                    entity,
                    memory_types: (!memory_types.is_empty()).then_some(memory_types),
                    ..Default::default()
                };
                print(
                    &client
                        .create_snapshot(&CreateSnapshotRequest {
                            name,
                            description,
                            visibility: shared.then_some(Visibility::Tenant),
                            filters: (filters != SnapshotFilters::default()).then_some(filters),
                        })
                        .await?,
                )
            }
            SnapshotCmd::List => print(&client.list_snapshots().await?),
            SnapshotCmd::Get { id } => print(&client.get_snapshot(id).await?),
            SnapshotCmd::Memories { id, limit, cursor } => print(
                &client
                    .snapshot_memories(id, &ListSnapshotMemoriesParams { limit, cursor })
                    .await?,
            ),
            SnapshotCmd::Search { id, query, limit } => print(
                &client
                    .search_snapshot(
                        id,
                        &SearchRequest {
                            query: Some(query),
                            limit,
                            ..Default::default()
                        },
                    )
                    .await?,
            ),
            SnapshotCmd::Context {
                id,
                query,
                max_tokens,
                entity,
                text,
            } => {
                let r = client
                    .snapshot_context(
                        id,
                        &CompileContextRequest {
                            query,
                            max_tokens,
                            entity,
                            ..Default::default()
                        },
                    )
                    .await?;
                if text {
                    println!("{}", r.context);
                    Ok(())
                } else {
                    print(&r)
                }
            }
            SnapshotCmd::Diff { id, limit } => print(
                &client
                    .snapshot_diff(id, &SnapshotDiffParams { limit })
                    .await?,
            ),
            SnapshotCmd::Delete { id } => {
                client.delete_snapshot(id).await?;
                eprintln!("deleted snapshot {id}");
                Ok(())
            }
        },
        Cmd::Branch { cmd } => match cmd {
            BranchCmd::Create {
                snapshot,
                name,
                description,
            } => print(
                &client
                    .create_branch(&CreateBranchRequest {
                        snapshot_id: snapshot,
                        name,
                        description,
                    })
                    .await?,
            ),
            BranchCmd::List => print(&client.list_branches().await?),
            BranchCmd::Get { id } => print(&client.get_branch(id).await?),
            BranchCmd::Delete { id } => {
                client.delete_branch(id).await?;
                eprintln!("deleted branch {id}");
                Ok(())
            }
            BranchCmd::Changes { id } => print(&client.branch_changes(id).await?),
            BranchCmd::Add {
                id,
                memory_type,
                content,
                importance,
                confidence,
                shared,
                fact,
            } => {
                let memory = CreateMemoryRequest {
                    memory_type,
                    content,
                    importance,
                    confidence,
                    visibility: shared.then_some(Visibility::Tenant),
                    fact: fact.into_fact(),
                    ..Default::default()
                };
                let req = BranchChangeRequest {
                    kind: BranchChangeKind::Add,
                    memory_id: None,
                    memory: Some(memory),
                    changes: None,
                };
                print(&client.write_branch_change(id, &req).await?)
            }
            BranchCmd::Override {
                id,
                memory_id,
                content,
                importance,
                confidence,
                fact,
            } => {
                let changes = BranchOverride {
                    content,
                    importance,
                    confidence,
                    fact: fact.into_fact(),
                    ..Default::default()
                };
                let req = BranchChangeRequest {
                    kind: BranchChangeKind::Override,
                    memory_id: Some(memory_id),
                    memory: None,
                    changes: Some(changes),
                };
                print(&client.write_branch_change(id, &req).await?)
            }
            BranchCmd::Hide { id, memory_id } => {
                let req = BranchChangeRequest {
                    kind: BranchChangeKind::Hide,
                    memory_id: Some(memory_id),
                    memory: None,
                    changes: None,
                };
                print(&client.write_branch_change(id, &req).await?)
            }
            BranchCmd::Revert { id, change_id } => {
                client.revert_branch_change(id, change_id).await?;
                eprintln!("reverted change {change_id}");
                Ok(())
            }
            BranchCmd::Memories { id, limit, cursor } => print(
                &client
                    .branch_memories(id, &ListSnapshotMemoriesParams { limit, cursor })
                    .await?,
            ),
            BranchCmd::Search { id, query, limit } => print(
                &client
                    .search_branch(
                        id,
                        &SearchRequest {
                            query: Some(query),
                            limit,
                            ..Default::default()
                        },
                    )
                    .await?,
            ),
            BranchCmd::Context {
                id,
                query,
                max_tokens,
                text,
            } => {
                let r = client
                    .branch_context(
                        id,
                        &CompileContextRequest {
                            query,
                            max_tokens,
                            ..Default::default()
                        },
                    )
                    .await?;
                if text {
                    println!("{}", r.context);
                    Ok(())
                } else {
                    print(&r)
                }
            }
            BranchCmd::Compare { id } => print(&client.compare_branch(id).await?),
            BranchCmd::Merge { id, items, reason } => print(
                &client
                    .merge_branch(
                        id,
                        &MergeBranchRequest {
                            items,
                            change_reason: reason,
                        },
                    )
                    .await?,
            ),
        },
        Cmd::Lifecycle { cmd } => match cmd {
            LifecycleCmd::Policies => print(&client.lifecycle_policies().await?),
            LifecycleCmd::CreatePolicy { file } => {
                let req: CreateLifecyclePolicyRequest =
                    serde_json::from_str(&read_file_or_stdin(&file)?).context("policy JSON")?;
                print(&client.create_lifecycle_policy(&req).await?)
            }
            LifecycleCmd::Enable { id } => {
                print(&client.set_lifecycle_policy_enabled(id, true).await?)
            }
            LifecycleCmd::Disable { id } => {
                print(&client.set_lifecycle_policy_enabled(id, false).await?)
            }
            LifecycleCmd::DeletePolicy { id } => {
                client.delete_lifecycle_policy(id).await?;
                eprintln!("deleted lifecycle policy {id}");
                Ok(())
            }
            LifecycleCmd::Preview { policies, limit } => print(
                &client
                    .lifecycle_preview(&LifecyclePreviewRequest {
                        policy_ids: (!policies.is_empty()).then_some(policies),
                        limit,
                    })
                    .await?,
            ),
            LifecycleCmd::Apply {
                items,
                from_preview,
                execute,
            } => {
                let mut all: Vec<LifecycleApplyItem> = items
                    .iter()
                    .map(|i| parse_apply_item(i))
                    .collect::<Result<_>>()?;
                if let Some(f) = from_preview {
                    let prev: LifecyclePreviewResponse =
                        serde_json::from_str(&read_file_or_stdin(&f)?).context("preview JSON")?;
                    all.extend(
                        prev.recommendations
                            .into_iter()
                            .filter(|r| r.can_apply)
                            .map(|r| LifecycleApplyItem {
                                policy_id: r.policy_id,
                                memory_id: r.memory_id,
                                expected_version: r.memory_version,
                            }),
                    );
                }
                if all.is_empty() {
                    anyhow::bail!("nothing to apply: give --item or --from-preview");
                }
                if !execute {
                    eprintln!("dry run: nothing will change (add --execute to apply)");
                }
                // The server takes at most MAX_APPLY_ITEMS per call; each item is
                // independent, so chunking changes nothing but the number of calls.
                for chunk in all.chunks(persistora_core::lifecycle::MAX_APPLY_ITEMS) {
                    print(
                        &client
                            .lifecycle_apply(&LifecycleApplyRequest {
                                items: chunk.to_vec(),
                                dry_run: Some(!execute),
                            })
                            .await?,
                    )?;
                }
                Ok(())
            }
        },
    }
}
