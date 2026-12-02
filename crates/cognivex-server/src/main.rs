use anyhow::Context;
use clap::{Parser, Subcommand};
use cognivex_auth::ApiKey;
use cognivex_core::validation::validate_name;
use cognivex_server::config::{DbArgs, EmbeddingProviderKind, LogFormat, ServeArgs};
use cognivex_server::embedding::{Embedder, HashEmbedder, OpenAiCompatibleEmbedder};
use cognivex_server::{AppState, Settings, reaper, router};
use cognivex_storage::{Store, StoreConfig};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(name = "cognivex-server", version, about = "Cognivex DB server")]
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
}

fn init_tracing(format: LogFormat) {
    let filter = EnvFilter::try_from_env("COGNIVEX_LOG").unwrap_or_else(|_| EnvFilter::new("info"));
    let builder = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false);
    match format {
        LogFormat::Json => builder.json().init(),
        LogFormat::Text => builder.init(),
    }
}

async fn connect(db: &DbArgs, audit_reads: bool) -> anyhow::Result<Store> {
    Store::connect(
        &db.database_url,
        StoreConfig {
            max_connections: db.db_max_connections,
            audit_reads,
            ..StoreConfig::default()
        },
    )
    .await
    .context("connecting to PostgreSQL")
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Openapi => {
            println!(
                "{}",
                serde_json::to_string_pretty(&cognivex_server::openapi::spec())?
            );
            Ok(())
        }
        Cmd::Migrate(db) => {
            init_tracing(LogFormat::Text);
            connect(&db, true).await?.migrate().await?;
            tracing::info!("migrations applied");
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
        Cmd::Serve(args) => serve(*args).await,
    }
}

async fn serve(mut args: ServeArgs) -> anyhow::Result<()> {
    init_tracing(args.log_format);
    args.normalize();
    args.validate()?;
    let store = connect(&args.db, args.audit_reads).await?;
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
    // create objects, and should not need to once an owner role has migrated.
    if args.auto_migrate && !store.ready().await.unwrap_or(false) {
        store.migrate().await.context(
            "applying migrations (with a DML-only runtime role, run \
             `cognivex-server migrate` as the owner role instead)",
        )?;
    }
    if store.role_owns_schema().await.unwrap_or(false) {
        tracing::warn!(
            "the runtime database role owns the Cognivex tables and could ALTER them or \
             disable row-level security; for production, migrate as an owner role and \
             serve as a DML-only role (deploy/sql/roles.sql)"
        );
    }

    let embedder: Option<Arc<dyn Embedder>> = match args.embedding_provider {
        EmbeddingProviderKind::None => None,
        EmbeddingProviderKind::Hash => Some(Arc::new(HashEmbedder::new(args.embedding_dim))),
        EmbeddingProviderKind::Openai => Some(Arc::new(OpenAiCompatibleEmbedder::new(
            args.embedding_url.as_deref().unwrap_or_default(),
            args.embedding_model.clone().unwrap_or_default(),
            args.embedding_api_key.clone(),
        )?)),
    };
    if args.admin_token.is_none() {
        tracing::info!("COGNIVEX_ADMIN_TOKEN not set: admin API disabled");
    }

    let mut settings = Settings::new(args.admin_token.as_deref(), args.metrics_token.as_deref());
    settings.working_memory_ttl_secs =
        (args.working_memory_ttl_secs > 0).then_some(args.working_memory_ttl_secs);
    settings.request_timeout = Duration::from_millis(args.request_timeout_ms);
    settings.max_body_bytes = args.max_body_bytes;
    let state = AppState::new(store, embedder, settings)?;

    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let reaper_handle = tokio::spawn(reaper::run(
        state.clone(),
        Duration::from_secs(args.reaper_interval_secs.max(1)),
        shutdown_rx,
    ));

    let app = router(state);
    tracing::info!(
        bind = %args.bind,
        version = env!("CARGO_PKG_VERSION"),
        embedding_provider = ?args.embedding_provider,
        "cognivex-server starting"
    );

    match (&args.tls_cert, &args.tls_key) {
        (Some(cert), Some(key)) => serve_tls(app, args.bind, cert, key).await?,
        _ => {
            let listener = tokio::net::TcpListener::bind(args.bind).await?;
            axum::serve(listener, app)
                .with_graceful_shutdown(shutdown_signal())
                .await?;
        }
    }
    let _ = shutdown_tx.send(true);
    let _ = reaper_handle.await;
    tracing::info!("shut down cleanly");
    Ok(())
}

#[cfg(feature = "tls")]
async fn serve_tls(
    app: axum::Router,
    bind: std::net::SocketAddr,
    cert: &std::path::Path,
    key: &std::path::Path,
) -> anyhow::Result<()> {
    let config = axum_server::tls_rustls::RustlsConfig::from_pem_file(cert, key).await?;
    let handle = axum_server::Handle::new();
    let h = handle.clone();
    tokio::spawn(async move {
        shutdown_signal().await;
        h.graceful_shutdown(Some(Duration::from_secs(10)));
    });
    axum_server::bind_rustls(bind, config)
        .handle(handle)
        .serve(app.into_make_service())
        .await?;
    Ok(())
}

#[cfg(not(feature = "tls"))]
async fn serve_tls(
    _app: axum::Router,
    _bind: std::net::SocketAddr,
    _cert: &std::path::Path,
    _key: &std::path::Path,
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
