//! PostgreSQL + pgvector persistence for Cognivex DB.
//!
//! Invariants enforced here:
//! - Every tenant-scoped statement runs inside a transaction that has set
//!   `cognivex.tenant_id` (row-level security) **and** filters by `tenant_id` explicitly.
//! - Every statement runs under the agent's `statement_timeout`.
//! - All values are bound parameters. The only interpolated SQL fragments are
//!   compile-time constants and validated integers (vector dimensions).
//! - Every mutation of a memory writes a new immutable row to `memory_versions` and an
//!   audit event in the same transaction.

/// Builds a SQL string from **compile-time constant fragments only** (column lists,
/// table names, validated integers). User values must always be bound parameters.
macro_rules! sql {
    ($($t:tt)*) => { sqlx::AssertSqlSafe(format!($($t)*)) };
}

mod audit;
mod identity;
mod memories;
mod rows;
mod search;

pub use audit::AuditEvent;
pub use identity::NewAgent;
pub use memories::{MemoryPatch, NewMemory};
pub use search::{SearchOutcome, SearchSpec};

use cognivex_core::Principal;
use sqlx::postgres::{PgPool, PgPoolOptions};
use sqlx::{Postgres, Transaction};
use std::time::Duration;
use thiserror::Error;
use uuid::Uuid;

pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("../../migrations");

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("not found")]
    NotFound,
    #[error("forbidden: {0}")]
    Forbidden(String),
    #[error("{message}")]
    Conflict { code: &'static str, message: String },
    #[error("invalid: {0}")]
    Invalid(String),
    #[error("query exceeded its time budget")]
    Timeout,
    #[error("database unavailable")]
    Unavailable,
    #[error("database error: {0}")]
    Database(sqlx::Error),
    #[error("migration error: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
}

impl From<sqlx::Error> for StoreError {
    fn from(e: sqlx::Error) -> Self {
        match &e {
            sqlx::Error::RowNotFound => StoreError::NotFound,
            sqlx::Error::PoolTimedOut | sqlx::Error::PoolClosed | sqlx::Error::Io(_) => {
                StoreError::Unavailable
            }
            sqlx::Error::Database(db) => match db.code().as_deref() {
                // query_canceled (statement_timeout)
                Some("57014") => StoreError::Timeout,
                Some("23505") => StoreError::Conflict {
                    code: "conflict",
                    message: "a resource with the same unique key already exists".into(),
                },
                // check_violation / invalid_text_representation / data_exception class
                Some("23514") | Some("22P02") | Some("22000") | Some("22023") => {
                    StoreError::Invalid("value violates a database constraint".into())
                }
                _ => StoreError::Database(e),
            },
            _ => StoreError::Database(e),
        }
    }
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// Per-request context passed to storage operations.
#[derive(Debug, Clone)]
pub struct Ctx {
    pub principal: Principal,
    pub request_id: Option<String>,
}

#[derive(Debug, Clone)]
pub struct StoreConfig {
    pub max_connections: u32,
    pub acquire_timeout: Duration,
    /// Upper bound for any agent's statement timeout.
    pub max_statement_timeout_ms: u32,
    /// Also audit reads (get/search/list), not only writes.
    pub audit_reads: bool,
}

impl Default for StoreConfig {
    fn default() -> Self {
        Self {
            max_connections: 20,
            acquire_timeout: Duration::from_secs(5),
            max_statement_timeout_ms: 30_000,
            audit_reads: true,
        }
    }
}

#[derive(Clone)]
pub struct Store {
    pool: PgPool,
    cfg: StoreConfig,
}

impl Store {
    pub async fn connect(url: &str, cfg: StoreConfig) -> Result<Self> {
        let pool = PgPoolOptions::new()
            .max_connections(cfg.max_connections)
            .acquire_timeout(cfg.acquire_timeout)
            .connect(url)
            .await?;
        Ok(Self { pool, cfg })
    }

    pub fn from_pool(pool: PgPool, cfg: StoreConfig) -> Self {
        Self { pool, cfg }
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    pub async fn migrate(&self) -> Result<()> {
        MIGRATOR.run(&self.pool).await?;
        Ok(())
    }

    /// Whether the connected role bypasses row-level security (superuser or
    /// BYPASSRLS). Tenant isolation's RLS layer is void for such roles, so the server
    /// refuses to serve with one (AGENTS.md invariant 8).
    pub async fn role_bypasses_rls(&self) -> Result<bool> {
        Ok(sqlx::query_scalar(
            "SELECT rolsuper OR rolbypassrls FROM pg_roles WHERE rolname = current_user",
        )
        .fetch_one(&self.pool)
        .await?)
    }

    /// Readiness: the database answers and all embedded migrations are applied.
    pub async fn ready(&self) -> Result<bool> {
        let applied: i64 =
            sqlx::query_scalar("SELECT count(*) FROM _sqlx_migrations WHERE success")
                .fetch_one(&self.pool)
                .await?;
        Ok(applied as usize >= MIGRATOR.iter().count())
    }

    pub fn pool_stats(&self) -> (u32, usize) {
        (self.pool.size(), self.pool.num_idle())
    }

    /// Begin a transaction scoped to the principal's tenant (RLS) and time budget.
    async fn begin_scoped(&self, p: &Principal) -> Result<Transaction<'static, Postgres>> {
        let mut tx = self.pool.begin().await?;
        let timeout = p
            .query_timeout_ms
            .min(self.cfg.max_statement_timeout_ms)
            .max(10);
        sqlx::query(
            "SELECT set_config('cognivex.tenant_id', $1, true), \
                    set_config('statement_timeout', $2, true)",
        )
        .bind(p.tenant_id.to_string())
        .bind(format!("{timeout}ms"))
        .execute(&mut *tx)
        .await?;
        Ok(tx)
    }

    /// Begin a maintenance transaction scoped to ONE tenant (RLS applies). There is no
    /// RLS bypass: background jobs iterate tenants instead (see `expire_due`).
    async fn begin_tenant_maintenance(
        &self,
        tenant_id: Uuid,
    ) -> Result<Transaction<'static, Postgres>> {
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "SELECT set_config('cognivex.tenant_id', $1, true), \
                    set_config('statement_timeout', $2, true)",
        )
        .bind(tenant_id.to_string())
        .bind(format!("{}ms", self.cfg.max_statement_timeout_ms))
        .execute(&mut *tx)
        .await?;
        Ok(tx)
    }

    /// Whether the connected role owns the `memories` table. An owner can ALTER the
    /// table or its policies (e.g. disable RLS), so production should run migrations as
    /// a separate owner role and serve as a DML-only runtime role.
    pub async fn role_owns_schema(&self) -> Result<bool> {
        Ok(sqlx::query_scalar(
            "SELECT COALESCE((SELECT pg_has_role(current_user, c.relowner, 'USAGE') \
             FROM pg_class c WHERE c.oid = to_regclass('memories')), false)",
        )
        .fetch_one(&self.pool)
        .await?)
    }
}
