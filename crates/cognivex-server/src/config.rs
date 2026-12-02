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
    #[arg(long, env = "COGNIVEX_DATABASE_URL", hide_env_values = true)]
    pub database_url: String,
    #[arg(long, env = "COGNIVEX_DB_MAX_CONNECTIONS", default_value_t = 20)]
    pub db_max_connections: u32,
}

#[derive(Clone, Args)]
pub struct ServeArgs {
    #[command(flatten)]
    pub db: DbArgs,
    /// Listen address. Defaults to loopback; set 0.0.0.0:8080 explicitly to expose it.
    #[arg(long, env = "COGNIVEX_BIND", default_value = "127.0.0.1:8080")]
    pub bind: SocketAddr,
    /// Operator token enabling `POST /v1/admin/tenants`. Disabled when unset. Min 32 chars.
    #[arg(long, env = "COGNIVEX_ADMIN_TOKEN", hide_env_values = true)]
    pub admin_token: Option<String>,
    /// If set, `/metrics` requires `Authorization: Bearer <token>`.
    #[arg(long, env = "COGNIVEX_METRICS_TOKEN", hide_env_values = true)]
    pub metrics_token: Option<String>,
    #[arg(
        long,
        env = "COGNIVEX_EMBEDDING_PROVIDER",
        value_enum,
        default_value = "none"
    )]
    pub embedding_provider: EmbeddingProviderKind,
    /// Output dimension of the `hash` provider.
    #[arg(long, env = "COGNIVEX_EMBEDDING_DIM", default_value_t = 384)]
    pub embedding_dim: usize,
    /// Base URL of an OpenAI-compatible API, e.g. http://localhost:11434/v1 for Ollama.
    #[arg(long, env = "COGNIVEX_EMBEDDING_URL")]
    pub embedding_url: Option<String>,
    #[arg(long, env = "COGNIVEX_EMBEDDING_MODEL")]
    pub embedding_model: Option<String>,
    #[arg(long, env = "COGNIVEX_EMBEDDING_API_KEY", hide_env_values = true)]
    pub embedding_api_key: Option<String>,
    /// Default TTL for `working` memories created without an explicit expiry (0 = none).
    #[arg(
        long,
        env = "COGNIVEX_WORKING_MEMORY_TTL_SECS",
        default_value_t = 86_400
    )]
    pub working_memory_ttl_secs: i64,
    #[arg(long, env = "COGNIVEX_REAPER_INTERVAL_SECS", default_value_t = 30)]
    pub reaper_interval_secs: u64,
    #[arg(long, env = "COGNIVEX_REQUEST_TIMEOUT_MS", default_value_t = 30_000)]
    pub request_timeout_ms: u64,
    #[arg(long, env = "COGNIVEX_MAX_BODY_BYTES", default_value_t = 1024 * 1024)]
    pub max_body_bytes: usize,
    #[arg(long, env = "COGNIVEX_AUTO_MIGRATE", default_value_t = true, action = clap::ArgAction::Set)]
    pub auto_migrate: bool,
    #[arg(long, env = "COGNIVEX_AUDIT_READS", default_value_t = true, action = clap::ArgAction::Set)]
    pub audit_reads: bool,
    #[arg(long, env = "COGNIVEX_LOG_FORMAT", value_enum, default_value = "text")]
    pub log_format: LogFormat,
    /// PEM certificate chain for native TLS (requires the `tls` build feature).
    #[arg(long, env = "COGNIVEX_TLS_CERT")]
    pub tls_cert: Option<std::path::PathBuf>,
    #[arg(long, env = "COGNIVEX_TLS_KEY")]
    pub tls_key: Option<std::path::PathBuf>,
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
        non_empty(&mut self.embedding_api_key);
    }

    pub fn validate(&self) -> anyhow::Result<()> {
        if let Some(t) = &self.admin_token
            && t.len() < 32
        {
            anyhow::bail!("COGNIVEX_ADMIN_TOKEN must be at least 32 characters");
        }
        if let Some(t) = &self.metrics_token
            && t.len() < 16
        {
            anyhow::bail!("COGNIVEX_METRICS_TOKEN must be at least 16 characters");
        }
        if self.embedding_provider == EmbeddingProviderKind::Openai
            && (self.embedding_url.is_none() || self.embedding_model.is_none())
        {
            anyhow::bail!(
                "the openai embedding provider needs COGNIVEX_EMBEDDING_URL and COGNIVEX_EMBEDDING_MODEL"
            );
        }
        if !(1..=4096).contains(&self.embedding_dim) {
            anyhow::bail!("COGNIVEX_EMBEDDING_DIM must be 1..=4096");
        }
        if self.tls_cert.is_some() != self.tls_key.is_some() {
            anyhow::bail!("COGNIVEX_TLS_CERT and COGNIVEX_TLS_KEY must be set together");
        }
        Ok(())
    }
}
