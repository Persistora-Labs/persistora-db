//! Cognivex DB server library: router construction is exposed so integration tests can
//! run the real application in-process against a real PostgreSQL database.

pub mod config;
pub mod embedding;
pub mod error;
pub mod extract;
pub mod metrics;
pub mod middleware;
pub mod openapi;
pub mod reaper;
pub mod routes;

use cognivex_auth::RateLimiter;
use cognivex_core::validation::Limits;
use cognivex_storage::Store;
use embedding::Embedder;
use metrics::Metrics;
use std::sync::Arc;
use std::time::Duration;

/// Runtime settings that affect request handling.
#[derive(Clone)]
pub struct Settings {
    /// SHA-256 of the admin token (the plaintext is not kept in memory longer than needed).
    pub admin_token_hash: Option<Vec<u8>>,
    pub metrics_token_hash: Option<Vec<u8>>,
    pub working_memory_ttl_secs: Option<i64>,
    pub request_timeout: Duration,
    pub max_body_bytes: usize,
    pub limits: Limits,
}

impl Settings {
    pub fn new(admin_token: Option<&str>, metrics_token: Option<&str>) -> Self {
        Self {
            admin_token_hash: admin_token.map(cognivex_auth::hash_key),
            metrics_token_hash: metrics_token.map(cognivex_auth::hash_key),
            working_memory_ttl_secs: Some(86_400),
            request_timeout: Duration::from_secs(30),
            max_body_bytes: 1024 * 1024,
            limits: Limits::default(),
        }
    }
}

#[derive(Clone)]
pub struct AppState {
    pub store: Store,
    pub limiter: Arc<RateLimiter>,
    pub metrics: Metrics,
    pub embedder: Option<Arc<dyn Embedder>>,
    pub settings: Arc<Settings>,
}

impl AppState {
    pub fn new(
        store: Store,
        embedder: Option<Arc<dyn Embedder>>,
        settings: Settings,
    ) -> anyhow::Result<Self> {
        Ok(Self {
            store,
            limiter: Arc::new(RateLimiter::new()),
            metrics: Metrics::new()?,
            embedder,
            settings: Arc::new(settings),
        })
    }
}

pub use routes::router;
