use anyhow::Context;
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use persistora_auth::ApiKey;
use persistora_core::validation::validate_name;
use persistora_server::config::{DbArgs, EmbeddingProviderKind, LogFormat, ServeArgs};
use persistora_server::embedding::{Embedder, HashEmbedder, OpenAiCompatibleEmbedder};
use persistora_server::{AppState, Settings, metrics_router, reaper, router};
use persistora_storage::{Store, StoreConfig};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::watch;
use tracing_subscriber::EnvFilter;

const LONG_VERSION: &str = concat!(
    env!("CARGO_PKG_VERSION"),
    " (commit ",
    env!("PERSISTORA_BUILD_COMMIT"),
    ")"
);

#[derive(Parser)]
#[command(
    name = "persistora-server",
    version,
    long_version = LONG_VERSION,
    about = "Persistora DB server"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Run the HTTP API server.
    Serve(Box<ServeArgs>),
    /// Apply database migrations and exit.
    Migrate(DbArgs),
    /// Create a tenant and its admin agent directly in the database; prints the API key once.
    CreateTenant {
        #[command(flatten)]
        db: DbArgs,
        #[arg(long)]
        name: String,
        #[arg(long, default_value = "admin")]
        admin_name: String,
    },
    /// Print the OpenAPI document as JSON.
    Openapi,
    /// Report migration state and the pgvector check as JSON; exit 0 when the schema
    /// is ready for this binary and pgvector is supported (>= 0.8.0), 1 otherwise.
    /// With --wait-secs, poll until ready or the deadline.
    /// Read-only: works with the DML-only runtime role (Kubernetes init container).
    SchemaStatus {
        #[command(flatten)]
        db: DbArgs,
        #[arg(long, default_value_t = 0)]
        wait_secs: u64,
    },
    /// Delete audit events older than N days (OWNER role only; see docs/operations).
    PruneAudit {
        #[command(flatten)]
        db: DbArgs,
        #[arg(long)]
        older_than_days: u32,
        #[arg(long, default_value_t = 10_000)]
        batch: i64,
    },
}

fn init_tracing(format: LogFormat) {
    let filter =
        EnvFilter::try_from_env("PERSISTORA_LOG").unwrap_or_else(|_| EnvFilter::new("info"));
    let builder = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false);
    match format {
        LogFormat::Json => builder.json().init(),
        LogFormat::Text => builder.init(),
    }
}

async fn connect(db: &DbArgs, audit_reads: bool) -> anyhow::Result<Store> {
    connect_with(db, audit_reads, false).await
}

async fn connect_with(
    db: &DbArgs,
    audit_reads: bool,
    read_audit_async_commit: bool,
) -> anyhow::Result<Store> {
    let cfg = StoreConfig {
        max_connections: db.db_max_connections,
        acquire_timeout: Duration::from_millis(db.db_acquire_timeout_ms.max(100)),
        audit_reads,
        read_audit_async_commit,
        hnsw_ef_search: db.hnsw_ef_search,
        exact_search_max_rows: db.exact_search_max_rows,
        ..StoreConfig::default()
    };
    let deadline = Instant::now() + Duration::from_secs(db.db_connect_retry_secs);
    let mut delay = Duration::from_millis(250);
    loop {
        match Store::connect(&db.database_url, cfg.clone()).await {
            Ok(s) => return Ok(s),
            Err(e) if Instant::now() < deadline => {
                // The error never contains the password (sqlx redacts URLs).
                tracing::warn!(error = %e, "database not reachable yet; retrying");
                tokio::time::sleep(delay).await;
                delay = (delay * 2).min(Duration::from_secs(5));
            }
            Err(e) => return Err(anyhow::Error::new(e).context("connecting to PostgreSQL")),
        }
    }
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
async fn main() -> anyhow::Result<()> {
    let cli = parse_cli();
    match cli.cmd {
        Cmd::Openapi => {
            println!(
                "{}",
                serde_json::to_string_pretty(&persistora_server::openapi::spec())?
            );
            Ok(())
        }
        Cmd::Migrate(db) => {
            init_tracing(LogFormat::Text);
            let store = connect(&db, true).await?;
            store.migrate().await?;
            tracing::info!("migrations applied");
            // Migrations succeed on an older pgvector, but the server will not be ready.
            log_pgvector_status(&store).await;
            Ok(())
        }
        Cmd::CreateTenant {
            db,
            name,
            admin_name,
        } => {
            init_tracing(LogFormat::Text);
            validate_name("name", &name)?;
            validate_name("admin_name", &admin_name)?;
            let store = connect(&db, true).await?;
            store.migrate().await?;
            let key = ApiKey::generate()?;
            let (tenant_id, agent) = store.create_tenant(&name, &admin_name, &key, None).await?;
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "tenant_id": tenant_id,
                    "admin_agent": agent,
                    "api_key": key.plaintext,
                }))?
            );
            Ok(())
        }
        Cmd::SchemaStatus { db, wait_secs } => {
            init_tracing(LogFormat::Text);
            let deadline = Instant::now() + Duration::from_secs(wait_secs);
            let store = connect(&db, false).await?;
            loop {
                let status = store.schema_status().await;
                let pgvector = store.pgvector_status().await;
                let ready = matches!(&status, Ok(s) if s.is_ready())
                    && matches!(&pgvector, Ok(p) if p.is_supported());
                if ready || Instant::now() >= deadline {
                    let mut body = match &status {
                        Ok(s) => serde_json::json!({
                            "ready": ready,
                            "missing": s.missing,
                            "failed": s.failed,
                            "newer": s.newer,
                            "incompatible": s.incompatible,
                            "modified": s.modified,
                        }),
                        Err(e) => serde_json::json!({ "ready": false, "error": e.to_string() }),
                    };
                    body["pgvector"] = pgvector_json(&pgvector);
                    println!("{body}");
                    std::process::exit(if ready { 0 } else { 1 });
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
        Cmd::PruneAudit {
            db,
            older_than_days,
            batch,
        } => {
            init_tracing(LogFormat::Text);
            anyhow::ensure!(older_than_days >= 1, "--older-than-days must be >= 1");
            anyhow::ensure!(
                (1..=1_000_000).contains(&batch),
                "--batch must be 1..=1000000"
            );
            let store = connect(&db, true).await?;
            let before = chrono::Utc::now() - chrono::Duration::days(i64::from(older_than_days));
            let n = store
                .prune_audit(before, batch)
                .await
                .context("pruning audit events (requires the table-owner role)")?;
            println!("{}", serde_json::json!({ "deleted": n, "before": before }));
            Ok(())
        }
        Cmd::Serve(args) => serve(*args).await,
    }
}

/// The `pgvector` object of the `schema-status` JSON.
fn pgvector_json(
    status: &Result<persistora_storage::PgvectorStatus, persistora_storage::StoreError>,
) -> serde_json::Value {
    let minimum = persistora_storage::MIN_PGVECTOR_VERSION.to_string();
    match status {
        Ok(p) => serde_json::json!({
            "status": p.code(),
            "version": p.version().map(|v| v.to_string()),
            "minimum": minimum,
            "remedy": p.remedy(),
        }),
        Err(e) => serde_json::json!({
            "status": "error",
            "minimum": minimum,
            "error": e.to_string(),
        }),
    }
}

/// Log the pgvector check with what to do about it (versions only, no connection
/// details). Startup continues: `/ready` stays 503 until pgvector is supported.
async fn log_pgvector_status(store: &Store) {
    match store.pgvector_status().await {
        Ok(p) => match (p.version(), p.remedy()) {
            (_, Some(remedy)) => tracing::error!(
                pgvector = p.code(),
                "{remedy}; /ready returns 503 until this is fixed"
            ),
            (Some(v), None) => tracing::info!(pgvector_version = %v, "pgvector supported"),
            (None, None) => {}
        },
        Err(e) => tracing::warn!(error = %e, "could not check the pgvector extension version"),
    }
}

async fn serve(mut args: ServeArgs) -> anyhow::Result<()> {
    init_tracing(args.log_format);
    args.normalize();
    args.validate()?;
    let store = connect_with(&args.db, args.audit_reads, args.read_audit_async_commit).await?;
    if args.audit_reads && args.read_audit_async_commit {
        tracing::warn!(
            "PERSISTORA_READ_AUDIT_ASYNC_COMMIT=true: reads stay audited, but their audit rows              are committed without waiting for the WAL flush; a PostgreSQL crash may lose the              most recent read-audit rows (writes are unaffected)"
        );
    }
    if store
        .role_bypasses_rls()
        .await
        .context("checking database role")?
    {
        anyhow::bail!(
            "refusing to start: the database role is a superuser or has BYPASSRLS, which \
             disables row-level tenant isolation; connect as a NOSUPERUSER NOBYPASSRLS role"
        );
    }
    // Only migrate when something is pending: a least-privilege runtime role cannot
    // create objects, and should not need to once an owner role has migrated. (Schema
    // state only: migrations cannot fix an unsupported pgvector.)
    let schema_ready = matches!(store.schema_status().await, Ok(s) if s.is_ready());
    if args.auto_migrate && !schema_ready {
        store.migrate().await.context(
            "applying migrations (with a DML-only runtime role, run \
             `persistora-server migrate` as the owner role instead)",
        )?;
    }
    log_pgvector_status(&store).await;
    if store.role_owns_schema().await.unwrap_or(false) {
        tracing::warn!(
            "the runtime database role owns the Persistora tables and could ALTER them or \
             disable row-level security; for production, migrate as an owner role and \
             serve as a DML-only role (deploy/sql/roles.sql)"
        );
    }

    let embedder: Option<Arc<dyn Embedder>> = match args.embedding_provider {
        EmbeddingProviderKind::None => None,
        EmbeddingProviderKind::Hash => {
            tracing::warn!(
                "embedding provider `hash` produces deterministic LEXICAL feature-hashing \
                 vectors for development and testing; it is not a semantic embedding model"
            );
            Some(Arc::new(HashEmbedder::new(
                args.embedding_dim.unwrap_or(384),
            )))
        }
        EmbeddingProviderKind::Openai => Some(Arc::new(
            OpenAiCompatibleEmbedder::new(
                args.embedding_url.as_deref().unwrap_or_default(),
                args.embedding_model.clone().unwrap_or_default(),
                args.embedding_api_key.clone(),
            )?
            .with_model_version(args.embedding_model_version.clone())
            .with_expected_dim(args.embedding_dim),
        )),
    };
    if args.admin_token.is_none() {
        tracing::info!("PERSISTORA_ADMIN_TOKEN not set: admin API disabled");
    }

    let mut settings = Settings::new(args.admin_token.as_deref(), args.metrics_token.as_deref());
    settings.working_memory_ttl_secs =
        (args.working_memory_ttl_secs > 0).then_some(args.working_memory_ttl_secs);
    settings.request_timeout = Duration::from_millis(args.request_timeout_ms);
    settings.max_body_bytes = args.max_body_bytes;
    settings.max_batch_items = args.max_batch_items as usize;
    settings.snapshot_quotas = persistora_storage::SnapshotQuotas {
        max_per_tenant: args.max_snapshots_per_tenant,
        max_items: args.max_snapshot_items,
    };
    settings.branch_quotas = persistora_storage::BranchQuotas {
        max_per_tenant: args.max_branches_per_tenant,
        max_changes: args.max_branch_changes,
        max_bytes: args.max_branch_bytes,
    };
    settings.max_batch_body_bytes = args.max_batch_body_bytes;
    settings.auth_failures_per_minute = args.auth_failures_per_minute;
    settings.client_ip_header = args
        .client_ip_header
        .as_deref()
        .map(|h| axum::http::HeaderName::from_bytes(h.to_ascii_lowercase().as_bytes()))
        .transpose()?;
    settings.trusted_proxies = args.trusted_proxy_nets()?;
    if settings.trusted_proxies.iter().any(|n| n.prefix_len() == 0) {
        tracing::warn!(
            "PERSISTORA_TRUSTED_PROXIES contains a /0 network: any client can set {:?}",
            args.client_ip_header
        );
    }
    if let Some(cfg) = args.oidc()? {
        tracing::info!(
            issuers = ?cfg.issuers.iter().map(|i| i.issuer.as_str()).collect::<Vec<_>>(),
            "OIDC bearer tokens enabled (identities must be bound to agents by an admin)"
        );
        settings.oidc = Some(std::sync::Arc::new(persistora_server::oidc::Oidc::new(
            cfg,
        )?));
    }
    settings.metrics_on_main_listener = args.metrics_bind.is_none();
    settings.events_poll_interval = Duration::from_millis(args.events_poll_ms);
    settings.events_max_stream = Duration::from_secs(args.events_max_stream_secs);
    settings.events_max_streams = args.events_max_streams as usize;
    settings.event_retention = (args.event_retention_hours > 0)
        .then(|| Duration::from_secs(args.event_retention_hours.saturating_mul(3600)));
    let state = AppState::new(store, embedder, settings)?;

    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let reaper_handle = tokio::spawn(reaper::run(
        state.clone(),
        Duration::from_secs(args.reaper_interval_secs.max(1)),
        shutdown_rx,
    ));

    let metrics_handle = match args.metrics_bind {
        Some(addr) => {
            let listener = tokio::net::TcpListener::bind(addr)
                .await
                .context("binding PERSISTORA_METRICS_BIND")?;
            let app = metrics_router(state.clone());
            let mut rx = shutdown_tx.subscribe();
            tracing::info!(bind = %addr, "metrics listener starting");
            Some(tokio::spawn(async move {
                let _ = axum::serve(listener, app)
                    .with_graceful_shutdown(async move {
                        let _ = rx.changed().await;
                    })
                    .await;
            }))
        }
        None => None,
    };

    let draining = state.draining.clone();
    let delay = Duration::from_secs(args.shutdown_delay_secs);
    let shutdown = async move {
        shutdown_signal().await;
        draining.store(true, std::sync::atomic::Ordering::Relaxed);
        if !delay.is_zero() {
            tracing::info!(
                delay_secs = delay.as_secs(),
                "readiness failing; delaying drain"
            );
            tokio::time::sleep(delay).await;
        }
        tracing::info!("draining in-flight requests");
    };
    let app = router(state);
    tracing::info!(
        bind = %args.bind,
        version = env!("CARGO_PKG_VERSION"),
        commit = persistora_server::GIT_COMMIT,
        embedding_provider = ?args.embedding_provider,
        "persistora-server starting"
    );

    match (&args.tls_cert, &args.tls_key) {
        (Some(cert), Some(key)) => serve_tls(app, args.bind, cert, key, shutdown).await?,
        _ => {
            let listener = tokio::net::TcpListener::bind(args.bind).await?;
            axum::serve(
                listener,
                app.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .with_graceful_shutdown(shutdown)
            .await?;
        }
    }
    let _ = shutdown_tx.send(true);
    let _ = reaper_handle.await;
    if let Some(h) = metrics_handle {
        let _ = h.await;
    }
    tracing::info!("shut down cleanly");
    Ok(())
}

#[cfg(feature = "tls")]
async fn serve_tls(
    app: axum::Router,
    bind: std::net::SocketAddr,
    cert: &std::path::Path,
    key: &std::path::Path,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> anyhow::Result<()> {
    let config = axum_server::tls_rustls::RustlsConfig::from_pem_file(cert, key).await?;
    let handle = axum_server::Handle::new();
    let h = handle.clone();
    tokio::spawn(async move {
        shutdown.await;
        h.graceful_shutdown(Some(Duration::from_secs(10)));
    });
    axum_server::bind_rustls(bind, config)
        .handle(handle)
        .serve(app.into_make_service_with_connect_info::<SocketAddr>())
        .await?;
    Ok(())
}

#[cfg(not(feature = "tls"))]
async fn serve_tls(
    _app: axum::Router,
    _bind: std::net::SocketAddr,
    _cert: &std::path::Path,
    _key: &std::path::Path,
    _shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> anyhow::Result<()> {
    anyhow::bail!(
        "this binary was built without the `tls` feature; terminate TLS at a proxy or rebuild with --features tls"
    )
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = term => {},
    }
    tracing::info!("shutdown signal received");
}
