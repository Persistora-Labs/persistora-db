//! Test harness: runs the real Persistora router in-process on an ephemeral port against
//! a real PostgreSQL + pgvector database given by `PERSISTORA_TEST_DATABASE_URL`.
//!
//! The URL must use a NON-superuser role, otherwise row-level security is bypassed and
//! the RLS tests are meaningless (the harness checks this).
//!
//! Database tests are `#[ignore]`d by default so `cargo test` works without a database;
//! run them with `cargo test -p persistora-tests -- --include-ignored`.

use persistora_client::Client;
use persistora_core::api::CreateTenantRequest;
use persistora_server::embedding::{Embedder, HashEmbedder};
use persistora_server::{AppState, Settings, router};
use persistora_storage::{Store, StoreConfig};
use std::sync::Arc;
use uuid::Uuid;

pub const ADMIN_TOKEN: &str = "test-admin-token-0123456789abcdef0123456789";
pub const DB_IGNORE: &str = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)";

pub struct TestServer {
    pub base: String,
    pub store: Store,
    pub state: AppState,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub fn database_url() -> String {
    persistora_core::compat::env_var("PERSISTORA_TEST_DATABASE_URL")
        .expect("PERSISTORA_TEST_DATABASE_URL must be set for database tests")
}

/// Optional owner-role URL for migrations (`PERSISTORA_TEST_MIGRATION_DATABASE_URL`).
/// When set, tests run like production: migrations as the owner, traffic as the
/// DML-only runtime role in `PERSISTORA_TEST_DATABASE_URL`.
pub fn migration_url() -> Option<String> {
    persistora_core::compat::env_var("PERSISTORA_TEST_MIGRATION_DATABASE_URL")
        .ok()
        .filter(|s| !s.is_empty())
}

pub async fn connect_store() -> Store {
    if let Some(url) = migration_url() {
        let owner = Store::connect(&url, StoreConfig::default())
            .await
            .expect("connect as migration role");
        owner.migrate().await.expect("migrate as owner");
        owner.pool().close().await;
    }
    let store = Store::connect(
        &database_url(),
        StoreConfig {
            max_connections: 10,
            ..StoreConfig::default()
        },
    )
    .await
    .expect("connect to test database");
    if migration_url().is_none() {
        store.migrate().await.expect("migrate");
    }
    assert!(
        !store.role_bypasses_rls().await.expect("role check"),
        "PERSISTORA_TEST_DATABASE_URL must use a NOSUPERUSER NOBYPASSRLS role (else RLS is bypassed)"
    );
    store
}

pub struct Options {
    pub embedder: Option<Arc<dyn Embedder>>,
    pub max_body_bytes: usize,
    /// Pre-auth failure budget per client IP per minute (0 = disabled).
    pub auth_failures_per_minute: u32,
    pub client_ip_header: Option<&'static str>,
    /// CIDRs allowed to set `client_ip_header` (the test client connects from loopback).
    pub trusted_proxies: &'static [&'static str],
    pub metrics_on_main_listener: bool,
    /// Use this store instead of a fresh one (e.g. a pool with a tagged
    /// `application_name` or a single connection).
    pub store: Option<Store>,
    /// Snapshot quotas (default: the server defaults).
    pub snapshot_quotas: Option<persistora_storage::SnapshotQuotas>,
    /// Branch quotas (default: the server defaults).
    pub branch_quotas: Option<persistora_storage::BranchQuotas>,
    /// Accept OIDC JWT access tokens (default: API keys only).
    pub oidc: Option<persistora_auth::oidc::OidcConfig>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            embedder: Some(Arc::new(HashEmbedder::new(384))),
            max_body_bytes: 1024 * 1024,
            auth_failures_per_minute: 0,
            client_ip_header: None,
            trusted_proxies: &[],
            metrics_on_main_listener: true,
            store: None,
            snapshot_quotas: None,
            branch_quotas: None,
            oidc: None,
        }
    }
}

/// A runtime-role store with `config` (after migrating like [`connect_store`]), e.g. a
/// small adaptive-retrieval threshold.
pub async fn store_with(config: StoreConfig) -> Store {
    let _ = connect_store().await;
    let store = Store::connect(&database_url(), config)
        .await
        .expect("connect to test database");
    assert!(!store.role_bypasses_rls().await.expect("role check"));
    store
}

/// A runtime-role store whose connections carry `application_name` (so a test can
/// find, or terminate, exactly its own backends) and at most `max` connections.
pub async fn tagged_store(application_name: &str, max: u32) -> Store {
    // Run migrations first (as the owner role when configured).
    let _ = connect_store().await;
    let opts: sqlx::postgres::PgConnectOptions = database_url()
        .parse::<sqlx::postgres::PgConnectOptions>()
        .expect("database url")
        .application_name(application_name);
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(max)
        .connect_with(opts)
        .await
        .expect("connect tagged pool");
    Store::from_pool(
        pool,
        StoreConfig {
            max_connections: max,
            ..StoreConfig::default()
        },
    )
}

pub async fn start() -> TestServer {
    start_with(Options::default()).await
}

pub async fn start_with(opts: Options) -> TestServer {
    let store = match opts.store {
        Some(s) => s,
        None => connect_store().await,
    };
    let mut settings = Settings::new(Some(ADMIN_TOKEN), None);
    settings.max_body_bytes = opts.max_body_bytes;
    settings.auth_failures_per_minute = opts.auth_failures_per_minute;
    settings.client_ip_header = opts
        .client_ip_header
        .map(axum::http::HeaderName::from_static);
    settings.trusted_proxies = opts
        .trusted_proxies
        .iter()
        .map(|n| n.parse().expect("trusted proxy CIDR"))
        .collect();
    settings.metrics_on_main_listener = opts.metrics_on_main_listener;
    if let Some(q) = opts.snapshot_quotas {
        settings.snapshot_quotas = q;
    }
    if let Some(q) = opts.branch_quotas {
        settings.branch_quotas = q;
    }
    if let Some(cfg) = opts.oidc {
        settings.oidc = Some(Arc::new(
            persistora_server::oidc::Oidc::new(cfg).expect("OIDC configuration"),
        ));
    }
    let state = AppState::new(store.clone(), opts.embedder, settings).expect("state");
    let app = router(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    let task = tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await;
    });
    TestServer {
        base: format!("http://{addr}"),
        store,
        state,
        task,
    }
}

pub fn unique(prefix: &str) -> String {
    format!("{prefix}-{}", Uuid::new_v4().simple())
}

/// A fresh tenant: returns a client authenticated as its admin agent.
pub async fn new_tenant(ts: &TestServer) -> Client {
    new_tenant_with_key(ts).await.0
}

/// A fresh tenant: returns the admin client and its plaintext API key.
pub async fn new_tenant_with_key(ts: &TestServer) -> (Client, String) {
    let admin = Client::new(&ts.base)
        .expect("client")
        .with_admin_token(ADMIN_TOKEN);
    let t = admin
        .create_tenant(&CreateTenantRequest {
            name: unique("tenant"),
            admin_agent_name: None,
        })
        .await
        .expect("create tenant");
    (
        Client::new(&ts.base)
            .expect("client")
            .with_api_key(t.api_key.clone()),
        t.api_key,
    )
}

/// Create an agent with `role` in the admin client's tenant.
pub async fn new_agent(
    ts: &TestServer,
    admin: &Client,
    role: persistora_core::Role,
    rate: Option<u32>,
) -> Client {
    let r = admin
        .create_agent(&persistora_core::api::CreateAgentRequest {
            name: unique("agent"),
            role,
            rate_limit_per_minute: rate,
            query_timeout_ms: None,
        })
        .await
        .expect("create agent");
    Client::new(&ts.base)
        .expect("client")
        .with_api_key(r.api_key)
}
