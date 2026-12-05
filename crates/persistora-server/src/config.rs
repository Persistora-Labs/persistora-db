use clap::{Args, ValueEnum};
use std::net::SocketAddr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum EmbeddingProviderKind {
    /// Clients must supply embeddings; keyword/filter search still works without them.
    None,
    /// Deterministic offline feature-hashing embeddings (lexical, NOT semantic).
    Hash,
    /// Any OpenAI-compatible `/embeddings` endpoint (Ollama, vLLM, llama.cpp, LocalAI, hosted APIs).
    Openai,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum LogFormat {
    Text,
    Json,
}

#[derive(Clone, Args)]
pub struct DbArgs {
    /// PostgreSQL URL. Use a NON-superuser role: superusers bypass row-level security.
    #[arg(long, env = "PERSISTORA_DATABASE_URL", hide_env_values = true)]
    pub database_url: String,
    #[arg(long, env = "PERSISTORA_DB_MAX_CONNECTIONS", default_value_t = 20)]
    pub db_max_connections: u32,
    /// Max time to wait for a pooled connection before failing a request with 503.
    #[arg(
        long,
        env = "PERSISTORA_DB_ACQUIRE_TIMEOUT_MS",
        default_value_t = 5_000
    )]
    pub db_acquire_timeout_ms: u64,
    /// Keep retrying the initial database connection for up to this many seconds
    /// (useful when the database starts after the application, e.g. on Kubernetes).
    #[arg(long, env = "PERSISTORA_DB_CONNECT_RETRY_SECS", default_value_t = 0)]
    pub db_connect_retry_secs: u64,
    /// HNSW search candidate list (`hnsw.ef_search`, 1..=1000). Higher values raise
    /// vector recall at the cost of CPU; the per-query value is never below the
    /// search's candidate count.
    #[arg(long, env = "PERSISTORA_HNSW_EF_SEARCH", default_value_t = persistora_storage::DEFAULT_HNSW_EF_SEARCH,
          value_parser = clap::value_parser!(u32).range(1..=1000))]
    pub hnsw_ef_search: u32,
    /// Auto vector retrieval computes exact nearest neighbours (recall 1.0) when the
    /// caller's readable candidates in the query's embedding space and filters are at
    /// most this many, and uses the HNSW index above it. 0 = never choose exact
    /// automatically. Estimates are bounded and cached per replica.
    #[arg(long, env = "PERSISTORA_EXACT_SEARCH_MAX_ROWS", default_value_t = persistora_storage::DEFAULT_EXACT_SEARCH_MAX_ROWS,
          value_parser = clap::value_parser!(u32).range(0..=1_000_000))]
    pub exact_search_max_rows: u32,
}

#[derive(Clone, Args)]
pub struct ServeArgs {
    #[command(flatten)]
    pub db: DbArgs,
    /// Listen address. Defaults to loopback; set 0.0.0.0:8080 explicitly to expose it.
    #[arg(long, env = "PERSISTORA_BIND", default_value = "127.0.0.1:8080")]
    pub bind: SocketAddr,
    /// Operator token enabling `POST /v1/admin/tenants`. Disabled when unset. Min 32 chars.
    #[arg(long, env = "PERSISTORA_ADMIN_TOKEN", hide_env_values = true)]
    pub admin_token: Option<String>,
    /// If set, `/metrics` requires `Authorization: Bearer <token>`.
    #[arg(long, env = "PERSISTORA_METRICS_TOKEN", hide_env_values = true)]
    pub metrics_token: Option<String>,
    /// Separate listen address for `/metrics` (plus `/health`, `/ready`), e.g.
    /// 0.0.0.0:9090. When set, the API listener no longer serves `/metrics`.
    #[arg(long, env = "PERSISTORA_METRICS_BIND")]
    pub metrics_bind: Option<SocketAddr>,
    /// Failed authentication attempts allowed per client IP per minute before further
    /// requests from that IP are rejected without a credential lookup. 0 disables.
    /// Enforced per replica.
    #[arg(
        long,
        env = "PERSISTORA_AUTH_FAILURES_PER_MINUTE",
        default_value_t = 120
    )]
    pub auth_failures_per_minute: u32,
    /// Header from a trusted reverse proxy that carries the client IP
    /// (`x-forwarded-for` or `x-real-ip`). Honored only for connections from
    /// `PERSISTORA_TRUSTED_PROXIES`; requires it.
    #[arg(long, env = "PERSISTORA_CLIENT_IP_HEADER")]
    pub client_ip_header: Option<String>,
    /// Comma-separated CIDRs (or addresses) of the reverse proxies allowed to set
    /// `PERSISTORA_CLIENT_IP_HEADER`, e.g. the ingress controller's pod network or the
    /// load balancer's subnets.
    #[arg(long, env = "PERSISTORA_TRUSTED_PROXIES", value_delimiter = ',')]
    pub trusted_proxies: Vec<String>,
    /// Accept OAuth 2.0 / OIDC JWT access tokens besides API keys: a JSON document with
    /// the trusted issuers, or `@/path/to/file.json` (docs/AUTHENTICATION.md). Unset:
    /// API keys only. Tokens act as an agent only through an identity binding an admin
    /// created; they never select a tenant or agent by claim.
    #[arg(long, env = "PERSISTORA_OIDC_CONFIG")]
    pub oidc_config: Option<String>,
    #[arg(
        long,
        env = "PERSISTORA_EMBEDDING_PROVIDER",
        value_enum,
        default_value = "none"
    )]
    pub embedding_provider: EmbeddingProviderKind,
    /// Output dimension of the `hash` provider (default 384). With the `openai`
    /// provider, when set, every provider vector must have exactly this dimension.
    #[arg(long, env = "PERSISTORA_EMBEDDING_DIM")]
    pub embedding_dim: Option<usize>,
    /// Base URL of an OpenAI-compatible API, e.g. http://localhost:11434/v1 for Ollama.
    #[arg(long, env = "PERSISTORA_EMBEDDING_URL", hide_env_values = true)]
    pub embedding_url: Option<String>,
    #[arg(long, env = "PERSISTORA_EMBEDDING_MODEL")]
    pub embedding_model: Option<String>,
    /// Version label stored with provider embeddings (part of the embedding space
    /// identity). Change it whenever the provider's model weights change.
    #[arg(long, env = "PERSISTORA_EMBEDDING_MODEL_VERSION")]
    pub embedding_model_version: Option<String>,
    #[arg(long, env = "PERSISTORA_EMBEDDING_API_KEY", hide_env_values = true)]
    pub embedding_api_key: Option<String>,
    /// Default TTL for `working` memories created without an explicit expiry (0 = none).
    #[arg(
        long,
        env = "PERSISTORA_WORKING_MEMORY_TTL_SECS",
        default_value_t = 86_400
    )]
    pub working_memory_ttl_secs: i64,
    #[arg(long, env = "PERSISTORA_REAPER_INTERVAL_SECS", default_value_t = 30)]
    pub reaper_interval_secs: u64,
    /// Delete change-feed events older than this many hours (0 = keep forever).
    #[arg(long, env = "PERSISTORA_EVENT_RETENTION_HOURS", default_value_t = 168)]
    pub event_retention_hours: u64,
    /// Idle poll interval of an open event stream (milliseconds, 100..=60000).
    #[arg(long, env = "PERSISTORA_EVENTS_POLL_MS", default_value_t = 1_000,
          value_parser = clap::value_parser!(u64).range(100..=60_000))]
    pub events_poll_ms: u64,
    /// Longest life of one event stream in seconds (10..=86400); clients reconnect.
    #[arg(long, env = "PERSISTORA_EVENTS_MAX_STREAM_SECS", default_value_t = 300,
          value_parser = clap::value_parser!(u64).range(10..=86_400))]
    pub events_max_stream_secs: u64,
    /// Event streams open at once on this replica (0 disables streaming).
    #[arg(long, env = "PERSISTORA_EVENTS_MAX_STREAMS", default_value_t = 100)]
    pub events_max_streams: u32,
    /// On SIGTERM, fail readiness and keep serving for this many seconds before
    /// draining (lets Kubernetes remove the pod from Service endpoints first).
    #[arg(long, env = "PERSISTORA_SHUTDOWN_DELAY_SECS", default_value_t = 0)]
    pub shutdown_delay_secs: u64,
    #[arg(long, env = "PERSISTORA_REQUEST_TIMEOUT_MS", default_value_t = 30_000)]
    pub request_timeout_ms: u64,
    #[arg(long, env = "PERSISTORA_MAX_BODY_BYTES", default_value_t = 1024 * 1024)]
    pub max_body_bytes: usize,
    /// Most items in one `POST /v1/memories/batch` (1..=1000).
    #[arg(long, env = "PERSISTORA_MAX_BATCH_ITEMS", default_value_t = 500,
          value_parser = clap::value_parser!(u32).range(1..=1000))]
    pub max_batch_items: u32,
    /// Body limit of `POST /v1/memories/batch` only (other routes keep max_body_bytes).
    #[arg(long, env = "PERSISTORA_MAX_BATCH_BODY_BYTES", default_value_t = 16 * 1024 * 1024)]
    pub max_batch_body_bytes: usize,
    /// Most memory snapshots per tenant (experimental snapshots, ADR 0015).
    #[arg(long, env = "PERSISTORA_MAX_SNAPSHOTS_PER_TENANT", default_value_t = persistora_storage::DEFAULT_MAX_SNAPSHOTS_PER_TENANT,
          value_parser = clap::value_parser!(u32).range(0..=10_000))]
    pub max_snapshots_per_tenant: u32,
    /// Most memories captured by one snapshot; larger captures fail (narrow them with
    /// filters).
    #[arg(long, env = "PERSISTORA_MAX_SNAPSHOT_ITEMS", default_value_t = persistora_storage::DEFAULT_MAX_SNAPSHOT_ITEMS,
          value_parser = clap::value_parser!(u32).range(1..=1_000_000))]
    pub max_snapshot_items: u32,
    /// Most writable branches per tenant (experimental branches, ADR 0015 §5).
    #[arg(long, env = "PERSISTORA_MAX_BRANCHES_PER_TENANT", default_value_t = persistora_storage::DEFAULT_MAX_BRANCHES_PER_TENANT,
          value_parser = clap::value_parser!(u32).range(0..=10_000))]
    pub max_branches_per_tenant: u32,
    /// Most changes (added, overridden, hidden memories) in one branch.
    #[arg(long, env = "PERSISTORA_MAX_BRANCH_CHANGES", default_value_t = persistora_storage::DEFAULT_MAX_BRANCH_CHANGES,
          value_parser = clap::value_parser!(u32).range(1..=100_000))]
    pub max_branch_changes: u32,
    /// Most bytes of branch-local content, metadata, facts and embeddings in one branch.
    #[arg(long, env = "PERSISTORA_MAX_BRANCH_BYTES", default_value_t = persistora_storage::DEFAULT_MAX_BRANCH_BYTES)]
    pub max_branch_bytes: u64,
    #[arg(long, env = "PERSISTORA_AUTO_MIGRATE", default_value_t = true, action = clap::ArgAction::Set)]
    pub auto_migrate: bool,
    #[arg(long, env = "PERSISTORA_AUDIT_READS", default_value_t = true, action = clap::ArgAction::Set)]
    pub audit_reads: bool,
    /// Opt-in: commit audited reads without waiting for the WAL flush
    /// (`synchronous_commit = off` for read transactions only). Reads stay audited; a
    /// PostgreSQL crash may lose the most recent read-audit rows. Writes are unaffected.
    #[arg(long, env = "PERSISTORA_READ_AUDIT_ASYNC_COMMIT", default_value_t = false, action = clap::ArgAction::Set)]
    pub read_audit_async_commit: bool,
    #[arg(
        long,
        env = "PERSISTORA_LOG_FORMAT",
        value_enum,
        default_value = "text"
    )]
    pub log_format: LogFormat,
    /// PEM certificate chain for native TLS (requires the `tls` build feature).
    #[arg(long, env = "PERSISTORA_TLS_CERT")]
    pub tls_cert: Option<std::path::PathBuf>,
    #[arg(long, env = "PERSISTORA_TLS_KEY")]
    pub tls_key: Option<std::path::PathBuf>,
}

fn parse_nets(items: &[String]) -> anyhow::Result<Vec<ipnet::IpNet>> {
    items
        .iter()
        .map(|s| {
            let s = s.trim();
            s.parse::<ipnet::IpNet>()
                .or_else(|_| s.parse::<std::net::IpAddr>().map(ipnet::IpNet::from))
                .map(|n| n.trunc())
                .map_err(|_| {
                    anyhow::anyhow!("PERSISTORA_TRUSTED_PROXIES: {s:?} is not a CIDR or IP")
                })
        })
        .collect()
}

fn non_empty(v: &mut Option<String>) {
    if v.as_deref().is_some_and(|s| s.trim().is_empty()) {
        *v = None;
    }
}

impl ServeArgs {
    /// Treat empty environment variables (common in compose files) as unset.
    pub fn normalize(&mut self) {
        non_empty(&mut self.admin_token);
        non_empty(&mut self.metrics_token);
        non_empty(&mut self.embedding_url);
        non_empty(&mut self.embedding_model);
        non_empty(&mut self.embedding_model_version);
        non_empty(&mut self.embedding_api_key);
        non_empty(&mut self.client_ip_header);
        self.trusted_proxies.retain(|s| !s.trim().is_empty());
    }

    /// `PERSISTORA_TRUSTED_PROXIES` parsed: CIDRs, or single addresses (host networks).
    pub fn trusted_proxy_nets(&self) -> anyhow::Result<Vec<ipnet::IpNet>> {
        parse_nets(&self.trusted_proxies)
    }

    /// `PERSISTORA_OIDC_CONFIG` parsed and validated (inline JSON or `@file`).
    pub fn oidc(&self) -> anyhow::Result<Option<persistora_auth::oidc::OidcConfig>> {
        let Some(raw) = self
            .oidc_config
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return Ok(None);
        };
        let text = match raw.strip_prefix('@') {
            Some(path) => std::fs::read_to_string(path)
                .map_err(|e| anyhow::anyhow!("PERSISTORA_OIDC_CONFIG: cannot read {path}: {e}"))?,
            None => raw.to_owned(),
        };
        Ok(Some(persistora_auth::oidc::OidcConfig::from_json(&text)?))
    }

    pub fn validate(&self) -> anyhow::Result<()> {
        if let Some(t) = &self.admin_token
            && t.len() < 32
        {
            anyhow::bail!("PERSISTORA_ADMIN_TOKEN must be at least 32 characters");
        }
        if let Some(t) = &self.metrics_token
            && t.len() < 16
        {
            anyhow::bail!("PERSISTORA_METRICS_TOKEN must be at least 16 characters");
        }
        if self.embedding_provider == EmbeddingProviderKind::Openai
            && (self.embedding_url.is_none() || self.embedding_model.is_none())
        {
            anyhow::bail!(
                "the openai embedding provider needs PERSISTORA_EMBEDDING_URL and PERSISTORA_EMBEDDING_MODEL"
            );
        }
        if let Some(d) = self.embedding_dim
            && !(1..=4096).contains(&d)
        {
            anyhow::bail!("PERSISTORA_EMBEDDING_DIM must be 1..=4096");
        }
        if let Some(h) = &self.client_ip_header
            && axum::http::HeaderName::from_bytes(h.as_bytes()).is_err()
        {
            anyhow::bail!("PERSISTORA_CLIENT_IP_HEADER is not a valid header name");
        }
        let proxies = self.trusted_proxy_nets()?;
        if self.client_ip_header.is_some() && proxies.is_empty() {
            anyhow::bail!(
                "PERSISTORA_CLIENT_IP_HEADER requires PERSISTORA_TRUSTED_PROXIES (the networks of \
                 the proxies that set it); otherwise clients could spoof their address"
            );
        }
        if let Some(m) = self.metrics_bind
            && m.port() == self.bind.port()
            && (m.ip() == self.bind.ip()
                || m.ip().is_unspecified()
                || self.bind.ip().is_unspecified())
        {
            anyhow::bail!("PERSISTORA_METRICS_BIND must differ from PERSISTORA_BIND");
        }
        if self.tls_cert.is_some() != self.tls_key.is_some() {
            anyhow::bail!("PERSISTORA_TLS_CERT and PERSISTORA_TLS_KEY must be set together");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::parse_nets;

    #[test]
    fn trusted_proxies_accept_cidrs_and_addresses() {
        let n = parse_nets(&[
            "10.0.0.0/8".into(),
            " 192.168.1.7 ".into(),
            "fd00::/8".into(),
        ])
        .unwrap();
        assert_eq!(n.len(), 3);
        assert!(n[1].contains(&"192.168.1.7".parse::<std::net::IpAddr>().unwrap()));
        assert!(!n[1].contains(&"192.168.1.8".parse::<std::net::IpAddr>().unwrap()));
        assert!(parse_nets(&["10.0.0.0/33".into()]).is_err());
        assert!(parse_nets(&["proxy.internal".into()]).is_err());
    }
}
