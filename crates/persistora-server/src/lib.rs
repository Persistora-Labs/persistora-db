//! Persistora DB server library: router construction is exposed so integration tests can
//! run the real application in-process against a real PostgreSQL database.

pub mod config;
pub mod embedding;
pub mod error;
pub mod extract;
pub mod metrics;
pub mod middleware;
pub mod oidc;
pub mod openapi;
pub mod reaper;
pub mod routes;

use embedding::Embedder;
use metrics::Metrics;
use persistora_auth::{PreAuthLimiter, RateLimiter};
use persistora_core::validation::Limits;
use persistora_storage::Store;
use std::sync::Arc;
use std::time::Duration;

/// Git commit the binary was built from (`PERSISTORA_GIT_COMMIT` at build time, see
/// build.rs), or "unknown".
pub const GIT_COMMIT: &str = env!("PERSISTORA_BUILD_COMMIT");

/// Runtime settings that affect request handling.
#[derive(Clone)]
pub struct Settings {
    /// SHA-256 of the admin token (the plaintext is not kept in memory longer than needed).
    pub admin_token_hash: Option<Vec<u8>>,
    pub metrics_token_hash: Option<Vec<u8>>,
    pub working_memory_ttl_secs: Option<i64>,
    pub request_timeout: Duration,
    pub max_body_bytes: usize,
    /// Most items in one batch create (clamped to 1..=1000).
    pub max_batch_items: usize,
    /// Body limit of the batch create route only.
    pub max_batch_body_bytes: usize,
    /// Snapshot quotas (per tenant; items per snapshot).
    pub snapshot_quotas: persistora_storage::SnapshotQuotas,
    /// Branch quotas (per tenant; changes and bytes per branch).
    pub branch_quotas: persistora_storage::BranchQuotas,
    pub limits: Limits,
    /// Failed authentication attempts allowed per client IP per minute before the
    /// client is rejected without a credential lookup (0 = disabled). Per replica.
    pub auth_failures_per_minute: u32,
    /// Header set by a trusted reverse proxy carrying the client IP (e.g.
    /// `x-forwarded-for` or `x-real-ip`). `None` = TCP peer. Honored only for
    /// requests whose TCP peer is in `trusted_proxies`.
    pub client_ip_header: Option<axum::http::HeaderName>,
    /// Networks of the reverse proxies allowed to set `client_ip_header`.
    pub trusted_proxies: Vec<ipnet::IpNet>,
    /// Serve `/metrics` on the main listener. False when a separate metrics listener
    /// is configured, so the API port (and any Ingress) never exposes metrics.
    pub metrics_on_main_listener: bool,
    /// How often an open event stream polls for new events when idle.
    pub events_poll_interval: Duration,
    /// Longest life of one event stream; clients reconnect with `Last-Event-ID`.
    pub events_max_stream: Duration,
    /// Event streams open at once on this replica (per replica, not global).
    pub events_max_streams: usize,
    /// Delete change-feed events older than this (`None` = keep forever).
    pub event_retention: Option<Duration>,
    /// Accept OIDC bearer JWTs (`PERSISTORA_OIDC_CONFIG`). `None`: API keys only.
    pub oidc: Option<std::sync::Arc<oidc::Oidc>>,
}

impl Settings {
    pub fn new(admin_token: Option<&str>, metrics_token: Option<&str>) -> Self {
        Self {
            admin_token_hash: admin_token.map(persistora_auth::hash_key),
            metrics_token_hash: metrics_token.map(persistora_auth::hash_key),
            working_memory_ttl_secs: Some(86_400),
            request_timeout: Duration::from_secs(30),
            max_body_bytes: 1024 * 1024,
            max_batch_items: 500,
            snapshot_quotas: persistora_storage::SnapshotQuotas::default(),
            branch_quotas: persistora_storage::BranchQuotas::default(),
            max_batch_body_bytes: 16 * 1024 * 1024,
            limits: Limits::default(),
            auth_failures_per_minute: 0,
            client_ip_header: None,
            trusted_proxies: Vec::new(),
            metrics_on_main_listener: true,
            events_poll_interval: Duration::from_secs(1),
            events_max_stream: Duration::from_secs(300),
            events_max_streams: 100,
            event_retention: Some(Duration::from_secs(7 * 24 * 3600)),
            oidc: None,
        }
    }
}

#[derive(Clone)]
pub struct AppState {
    pub store: Store,
    pub limiter: Arc<RateLimiter>,
    pub preauth: Arc<PreAuthLimiter>,
    pub metrics: Metrics,
    pub embedder: Option<Arc<dyn Embedder>>,
    pub settings: Arc<Settings>,
    /// Set when shutdown begins: readiness then fails so load balancers stop routing
    /// new requests here while in-flight requests drain.
    pub draining: Arc<std::sync::atomic::AtomicBool>,
    /// Permits for open event streams (`Settings::events_max_streams`).
    pub event_streams: Arc<tokio::sync::Semaphore>,
}

impl AppState {
    pub fn new(
        mut store: Store,
        embedder: Option<Arc<dyn Embedder>>,
        settings: Settings,
    ) -> anyhow::Result<Self> {
        let metrics = Metrics::new()?;
        let acquire = metrics.db_acquire_duration.clone();
        store.set_acquire_observer(Arc::new(move |d| acquire.observe(d.as_secs_f64())));
        metrics.db_pool_max.set(i64::from(store.max_connections()));
        Ok(Self {
            store,
            limiter: Arc::new(RateLimiter::new()),
            preauth: Arc::new(PreAuthLimiter::new(settings.auth_failures_per_minute)),
            metrics,
            embedder,
            event_streams: Arc::new(tokio::sync::Semaphore::new(settings.events_max_streams)),
            settings: Arc::new(settings),
            draining: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        })
    }
}

pub use routes::{metrics_router, router};
