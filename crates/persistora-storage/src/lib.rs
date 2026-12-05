//! PostgreSQL + pgvector persistence for Persistora DB.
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
mod batch;
mod branches;
mod events;
mod identity;
mod insights;
mod intelligence;
mod lifecycle;
mod memories;
mod pgvector_compat;
mod query;
mod rows;
mod search;
mod segments;
mod snapshots;
#[cfg(test)]
mod tenant_filter_guard;

pub use audit::AuditEvent;
pub use batch::{BatchOutcome, BatchWrite};
pub use branches::{
    BranchQuotas, DEFAULT_MAX_BRANCH_BYTES, DEFAULT_MAX_BRANCH_CHANGES,
    DEFAULT_MAX_BRANCHES_PER_TENANT,
};
pub use events::EventPage;
pub use identity::{IdentityMatch, NewAgent};
pub use intelligence::{
    ConflictOutcome, ConflictSubject, ConsolidationOutcome, GraphOutcome, SupersedeOutcome,
};
pub use lifecycle::LifecyclePreview;
pub use memories::{MemoryPatch, NewMemory};
pub use pgvector_compat::{MIN_PGVECTOR_VERSION, PgvectorStatus, PgvectorVersion};
pub use query::QueryOutcome;
pub use search::{DEFAULT_EXACT_SEARCH_MAX_ROWS, SearchOutcome, SearchSpec};
pub use segments::SegmentEmbeddings;
pub use snapshots::{DEFAULT_MAX_SNAPSHOT_ITEMS, DEFAULT_MAX_SNAPSHOTS_PER_TENANT, SnapshotQuotas};

use persistora_core::Principal;
use sqlx::postgres::{PgPool, PgPoolOptions};
use sqlx::{Postgres, Transaction};
use std::sync::Arc;
use std::time::{Duration, Instant};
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
    /// A well-formed request the server refuses to run (400 with this code).
    #[error("{message}")]
    BadRequest { code: &'static str, message: String },
    /// The requested position no longer exists (e.g. removed by retention).
    #[error("{message}")]
    Gone { code: &'static str, message: String },
    #[error("query exceeded its time budget")]
    Timeout,
    #[error("database unavailable")]
    Unavailable,
    /// Establishing the pool failed. Keeps sqlx's cause (refused connection, TLS
    /// certificate or host name rejected, pg_hba refusal, bad password) for the
    /// operator; sqlx never includes the password in it.
    #[error("cannot connect to PostgreSQL: {0}")]
    Connect(#[source] sqlx::Error),
    /// Serialization failure or deadlock; the operation may be retried.
    #[error("transaction conflict; retry")]
    Retryable,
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
                // serialization_failure / deadlock_detected
                Some("40001") | Some("40P01") => StoreError::Retryable,
                // admin_shutdown / crash_shutdown / cannot_connect_now (the backend was
                // terminated, e.g. failover or pg_terminate_backend) and class 08
                // connection_exception: the database went away mid-request. Transient,
                // so 503 like an I/O error, not 500 (the transaction rolled back).
                Some("57P01") | Some("57P02") | Some("57P03") => StoreError::Unavailable,
                Some(c) if c.starts_with("08") => StoreError::Unavailable,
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

/// Attempts (including the first) for operations retried on serialization failures or
/// deadlocks. Backoff is deterministic (no jitter): 10 ms, then 20 ms.
pub const MAX_ATTEMPTS: u32 = 3;

/// Runs `op` up to [`MAX_ATTEMPTS`] times while it fails with [`StoreError::Retryable`].
/// `op` must run a whole transaction per call so that a retry starts from scratch.
pub(crate) async fn with_retry<T, F, Fut>(mut op: F) -> Result<T>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T>>,
{
    let mut attempt = 1;
    loop {
        match op().await {
            Err(StoreError::Retryable) if attempt < MAX_ATTEMPTS => {
                tracing::debug!(attempt, "retrying after serialization failure");
                tokio::time::sleep(Duration::from_millis(10 * u64::from(attempt))).await;
                attempt += 1;
            }
            other => return other,
        }
    }
}

/// Transaction isolation for tenant-scoped transactions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Isolation {
    /// PostgreSQL default. Each statement sees its own snapshot; writes use row locks.
    ReadCommitted,
    /// One snapshot for the whole transaction. Used by multi-statement reads (search,
    /// historical reads, version listing) so every statement sees the same data. Only
    /// for read transactions: they are begun by [`Store::begin_read`], whose options
    /// (e.g. `read_audit_async_commit`) assume the only write is the audit row.
    RepeatableRead,
}

/// Migration state of the connected database relative to this binary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaStatus {
    /// Migrations embedded in this binary that are not applied.
    pub missing: Vec<i64>,
    /// Migrations recorded as failed (`success = false`): manual repair needed.
    pub failed: Vec<i64>,
    /// Applied migrations newer than this binary knows (rolling upgrade in progress).
    /// Tolerated because migrations are additive (expand/contract), unless marked
    /// breaking (see `incompatible`).
    pub newer: Vec<i64>,
    /// Newer applied migrations whose description contains `breaking` (file name
    /// `NNN_breaking_...sql`): an explicit declaration that binaries predating them
    /// cannot run against the schema. Such binaries report not ready.
    pub incompatible: Vec<i64>,
    /// Applied migrations whose checksum differs from the one embedded in this binary:
    /// the migration file was edited after it was applied. Manual repair needed.
    pub modified: Vec<i64>,
}

impl SchemaStatus {
    pub fn is_ready(&self) -> bool {
        self.missing.is_empty()
            && self.failed.is_empty()
            && self.incompatible.is_empty()
            && self.modified.is_empty()
    }
}

/// Classify applied migrations `(version, success, checksum, description)` against
/// the migrations this binary embeds `(version, checksum)`.
fn classify_schema(
    applied_rows: &[(i64, bool, Vec<u8>, String)],
    expected: &[(i64, &[u8])],
) -> SchemaStatus {
    let applied: std::collections::BTreeMap<i64, &[u8]> = applied_rows
        .iter()
        .filter(|r| r.1)
        .map(|r| (r.0, r.2.as_slice()))
        .collect();
    let failed = applied_rows.iter().filter(|r| !r.1).map(|r| r.0).collect();
    let missing = expected
        .iter()
        .filter(|(v, _)| !applied.contains_key(v))
        .map(|(v, _)| *v)
        .collect();
    let modified = expected
        .iter()
        .filter(|(v, c)| applied.get(v).is_some_and(|a| a != c))
        .map(|(v, _)| *v)
        .collect();
    let newest_known = expected.iter().map(|(v, _)| *v).max().unwrap_or_default();
    let newer_rows: Vec<_> = applied_rows
        .iter()
        .filter(|r| r.1 && r.0 > newest_known)
        .collect();
    SchemaStatus {
        missing,
        failed,
        newer: newer_rows.iter().map(|r| r.0).collect(),
        incompatible: newer_rows
            .iter()
            .filter(|r| r.3.to_ascii_lowercase().contains("breaking"))
            .map(|r| r.0)
            .collect(),
        modified,
    }
}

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
    /// HNSW candidate list size for vector search (`hnsw.ef_search`, pgvector range
    /// 1..=1000). The effective value is `max(this, candidate_k)`. Higher = better recall,
    /// more CPU per query.
    pub hnsw_ef_search: u32,
    /// Auto vector retrieval computes exact nearest neighbours when the caller's
    /// readable candidates (embedding space + filters) are at most this many; 0 = never
    /// choose exact automatically (`vector_strategy: exact` still works).
    pub exact_search_max_rows: u32,
    /// Opt-in: commit read transactions (whose only write is their audit row) without
    /// waiting for the WAL flush (`synchronous_commit = off`, transaction-local). Reads
    /// stay audited and each audit row stays atomic with its read; a PostgreSQL crash may
    /// lose the most recent read-audit rows (up to about three `wal_writer_delay`s).
    /// Writes and their audit rows are never affected. Default `false`.
    pub read_audit_async_commit: bool,
}

/// Default `hnsw.ef_search`. pgvector's own default is 40; at 50 candidates the CI
/// benchmark (2,000 random 384-d vectors) measured mean recall@10 of 0.81, so the
/// default trades some CPU for recall. Tune per workload (docs/BENCHMARKS.md).
pub const DEFAULT_HNSW_EF_SEARCH: u32 = 100;

impl Default for StoreConfig {
    fn default() -> Self {
        Self {
            max_connections: 20,
            acquire_timeout: Duration::from_secs(5),
            max_statement_timeout_ms: 30_000,
            audit_reads: true,
            hnsw_ef_search: DEFAULT_HNSW_EF_SEARCH,
            exact_search_max_rows: search::DEFAULT_EXACT_SEARCH_MAX_ROWS,
            read_audit_async_commit: false,
        }
    }
}

/// Callback receiving the time spent obtaining a connection and starting a transaction
/// (pool wait); used for metrics without coupling storage to a metrics library.
pub type AcquireObserver = Arc<dyn Fn(Duration) + Send + Sync>;

#[derive(Clone)]
pub struct Store {
    pool: PgPool,
    cfg: StoreConfig,
    acquire_observer: Option<AcquireObserver>,
    retrieval: Arc<search::RetrievalState>,
}

impl Store {
    pub async fn connect(url: &str, cfg: StoreConfig) -> Result<Self> {
        let pool = PgPoolOptions::new()
            .max_connections(cfg.max_connections)
            .acquire_timeout(cfg.acquire_timeout)
            .connect(url)
            .await
            .map_err(StoreError::Connect)?;
        Ok(Self::from_pool(pool, cfg))
    }

    pub fn from_pool(pool: PgPool, cfg: StoreConfig) -> Self {
        Self {
            pool,
            cfg,
            acquire_observer: None,
            retrieval: Arc::default(),
        }
    }

    /// Report pool wait time (connection acquisition + BEGIN) to `observer`.
    pub fn set_acquire_observer(&mut self, observer: AcquireObserver) {
        self.acquire_observer = Some(observer);
    }

    pub fn max_connections(&self) -> u32 {
        self.cfg.max_connections
    }

    /// Configured `hnsw.ef_search` floor for vector search.
    pub fn hnsw_ef_search(&self) -> u32 {
        self.cfg.hnsw_ef_search
    }

    /// Auto retrieval's exact-search threshold (readable candidates).
    pub fn exact_search_max_rows(&self) -> u32 {
        self.cfg.exact_search_max_rows
    }

    pub(crate) fn retrieval_state(&self) -> &search::RetrievalState {
        &self.retrieval
    }

    async fn begin_tx(&self) -> Result<Transaction<'static, Postgres>> {
        let started = Instant::now();
        let tx = self.pool.begin().await;
        if let Some(obs) = &self.acquire_observer {
            obs(started.elapsed());
        }
        Ok(tx?)
    }

    /// Like [`Self::begin_tx`], with the isolation level in the `BEGIN` statement itself
    /// (one round trip instead of `BEGIN` + `SET TRANSACTION`).
    async fn begin_snapshot_tx(&self) -> Result<Transaction<'static, Postgres>> {
        let started = Instant::now();
        let tx = self
            .pool
            .begin_with("BEGIN ISOLATION LEVEL REPEATABLE READ")
            .await;
        if let Some(obs) = &self.acquire_observer {
            obs(started.elapsed());
        }
        Ok(tx?)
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

    /// Readiness: the database answers, every migration embedded in this binary is
    /// applied successfully, no migration is marked failed, and the pgvector extension
    /// is supported ([`Store::pgvector_status`]). A database with MORE migrations (a
    /// newer release during a rolling upgrade) is still ready: schema changes are
    /// expand-then-contract, so older binaries keep working.
    pub async fn ready(&self) -> Result<bool> {
        Ok(self.schema_status().await?.is_ready() && self.pgvector_status().await?.is_supported())
    }

    /// The installed pgvector against [`MIN_PGVECTOR_VERSION`]: `extversion` parsed
    /// numerically and, for a supported version, whether the loaded library defines
    /// `hnsw.iterative_scan` (which HNSW search sets). Not tenant-scoped: it reads only
    /// catalogs, with bound values.
    pub async fn pgvector_status(&self) -> Result<PgvectorStatus> {
        let mut conn = self.pool.acquire().await?;
        let extversion: Option<String> =
            sqlx::query_scalar("SELECT extversion FROM pg_extension WHERE extname = $1")
                .bind(pgvector_compat::EXTENSION_NAME)
                .fetch_optional(&mut *conn)
                .await?;
        let status = pgvector_compat::classify_version(extversion.as_deref());
        if !status.is_supported() {
            return Ok(status);
        }
        // Parsing a `vector` literal calls the type's input function, which loads the
        // extension's library (and so registers its settings) in this session.
        // `pg_settings` lists only settings a loaded library defined, not placeholders.
        sqlx::query("SELECT '[1]'::vector")
            .execute(&mut *conn)
            .await?;
        let defined: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_settings WHERE name = $1)")
                .bind(pgvector_compat::ITERATIVE_SCAN_SETTING)
                .fetch_one(&mut *conn)
                .await?;
        Ok(pgvector_compat::with_setting_check(status, defined))
    }

    /// Detailed schema state for readiness and the `schema-status` command.
    pub async fn schema_status(&self) -> Result<SchemaStatus> {
        let rows: Vec<(i64, bool, Vec<u8>, String)> = sqlx::query_as(
            "SELECT version, success, checksum, description FROM _sqlx_migrations              ORDER BY version",
        )
        .fetch_all(&self.pool)
        .await?;
        let expected: Vec<(i64, &[u8])> = MIGRATOR
            .iter()
            .filter(|m| m.migration_type.is_up_migration())
            .map(|m| (m.version, m.checksum.as_ref()))
            .collect();
        Ok(classify_schema(&rows, &expected))
    }

    /// Owner-role maintenance: delete audit events older than `before`, in batches.
    /// The append-only trigger is disabled only inside each short transaction (this
    /// needs table ownership, so the DML-only runtime role cannot do it). Records an
    /// `audit.prune` event. Returns the number of events deleted.
    pub async fn prune_audit(
        &self,
        before: chrono::DateTime<chrono::Utc>,
        batch: i64,
    ) -> Result<u64> {
        let mut total = 0u64;
        loop {
            let mut tx = self.begin_tx().await?;
            sqlx::query("ALTER TABLE audit_events DISABLE TRIGGER audit_events_no_update_delete")
                .execute(&mut *tx)
                .await?;
            let n = sqlx::query(
                "DELETE FROM audit_events WHERE id IN (SELECT id FROM audit_events \
                 WHERE created_at < $1 ORDER BY id LIMIT $2)",
            )
            .bind(before)
            .bind(batch)
            .execute(&mut *tx)
            .await?
            .rows_affected();
            sqlx::query("ALTER TABLE audit_events ENABLE TRIGGER audit_events_no_update_delete")
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            total += n;
            if n < batch as u64 {
                break;
            }
        }
        self.audit(&AuditEvent {
            tenant_id: None,
            agent_id: None,
            action: "audit.prune",
            resource_type: Some("audit_events"),
            resource_id: None,
            outcome: "success",
            request_id: None,
            details: serde_json::json!({ "deleted": total, "before": before }),
        })
        .await?;
        Ok(total)
    }

    pub fn pool_stats(&self) -> (u32, usize) {
        (self.pool.size(), self.pool.num_idle())
    }

    /// Begin a transaction scoped to the principal's tenant (RLS) and time budget.
    async fn begin_scoped(&self, p: &Principal) -> Result<Transaction<'static, Postgres>> {
        self.begin_scoped_with(p, Isolation::ReadCommitted).await
    }

    /// Like [`Self::begin_scoped`] with an explicit isolation level. The isolation level
    /// is set before any other statement, as PostgreSQL requires.
    pub(crate) async fn begin_scoped_with(
        &self,
        p: &Principal,
        isolation: Isolation,
    ) -> Result<Transaction<'static, Postgres>> {
        if isolation == Isolation::RepeatableRead {
            return Ok(self.begin_read(p, false).await?.0);
        }
        let mut tx = self.begin_tx().await?;
        let timeout = self.statement_timeout_ms(p);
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

    fn statement_timeout_ms(&self, p: &Principal) -> u32 {
        p.query_timeout_ms
            .min(self.cfg.max_statement_timeout_ms)
            .max(10)
    }

    /// Begin a tenant-scoped **read** transaction: one `REPEATABLE READ` snapshot (AGENTS.md
    /// invariant 12) and its reference time `now()`, in two round trips (`BEGIN ISOLATION
    /// LEVEL REPEATABLE READ`, then one statement that sets the tenant, the time budget
    /// and the options below and returns `now()`).
    ///
    /// Read transactions write nothing but their audit row. `custom_plans` plans every
    /// statement for its actual parameters (`plan_cache_mode = force_custom_plan`; see
    /// `Store::search_once`). With [`StoreConfig::read_audit_async_commit`] the commit
    /// does not wait for the WAL flush (`synchronous_commit = off`, transaction-local):
    /// the audit row is still written atomically with the read, but a PostgreSQL crash
    /// may lose the last read-audit rows (docs/OPERATIONS.md). Mutations never use this.
    pub(crate) async fn begin_read(
        &self,
        p: &Principal,
        custom_plans: bool,
    ) -> Result<(
        Transaction<'static, Postgres>,
        chrono::DateTime<chrono::Utc>,
    )> {
        let mut tx = self.begin_snapshot_tx().await?;
        let row = sqlx::query(
            "SELECT now(), \
                    set_config('cognivex.tenant_id', $1, true), \
                    set_config('statement_timeout', $2, true), \
                    set_config('plan_cache_mode', \
                               COALESCE($3, current_setting('plan_cache_mode')), true), \
                    set_config('synchronous_commit', \
                               COALESCE($4, current_setting('synchronous_commit')), true)",
        )
        .bind(p.tenant_id.to_string())
        .bind(format!("{}ms", self.statement_timeout_ms(p)))
        .bind(custom_plans.then_some("force_custom_plan"))
        .bind((self.cfg.read_audit_async_commit && self.cfg.audit_reads).then_some("off"))
        .fetch_one(&mut *tx)
        .await?;
        let now = sqlx::Row::try_get(&row, 0)?;
        Ok((tx, now))
    }

    /// Settings a tenant-scoped transaction actually runs with, for tests:
    /// `(transaction_isolation, synchronous_commit, plan_cache_mode, cognivex.tenant_id)`
    /// of a read transaction (`read = true`, as begun by search, get and versions) or of a
    /// write transaction. Read-only; nothing is written.
    #[doc(hidden)]
    pub async fn transaction_settings(
        &self,
        p: &Principal,
        read: bool,
    ) -> Result<(String, String, String, String)> {
        let mut tx = if read {
            self.begin_read(p, false).await?.0
        } else {
            self.begin_scoped(p).await?
        };
        let row = sqlx::query_as(
            "SELECT current_setting('transaction_isolation'),                     current_setting('synchronous_commit'),                     current_setting('plan_cache_mode'),                     current_setting('cognivex.tenant_id')",
        )
        .fetch_one(&mut *tx)
        .await?;
        tx.rollback().await?;
        Ok(row)
    }

    /// Begin a maintenance transaction scoped to ONE tenant (RLS applies). There is no
    /// RLS bypass: background jobs iterate tenants instead (see `expire_due`).
    async fn begin_tenant_maintenance(
        &self,
        tenant_id: Uuid,
    ) -> Result<Transaction<'static, Postgres>> {
        let mut tx = self.begin_tx().await?;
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

#[cfg(test)]
mod connect_tests {
    use super::{Store, StoreConfig, StoreError};
    use std::time::Duration;

    #[tokio::test]
    async fn connect_failure_keeps_the_cause_and_never_the_password() {
        let cfg = StoreConfig {
            acquire_timeout: Duration::from_millis(300),
            ..StoreConfig::default()
        };
        // Port 1 on loopback: nothing listens there.
        let err = Store::connect("postgres://app:s3cret-pw@127.0.0.1:1/cognivex", cfg)
            .await
            .err()
            .expect("connecting to a closed port must fail");
        assert!(matches!(err, StoreError::Connect(_)), "{err:?}");
        let shown = format!("{err} / {err:?}");
        assert!(
            shown.starts_with("cannot connect to PostgreSQL: "),
            "{shown}"
        );
        assert!(!shown.contains("s3cret-pw"), "password leaked: {shown}");
    }
}

#[cfg(test)]
mod schema_tests {
    use super::classify_schema;

    fn row(v: i64, ok: bool, c: &[u8], d: &str) -> (i64, bool, Vec<u8>, String) {
        (v, ok, c.to_vec(), d.to_string())
    }

    #[test]
    fn exact_schema_is_ready() {
        let s = classify_schema(
            &[row(1, true, b"a", "init"), row(2, true, b"b", "x")],
            &[(1, b"a"), (2, b"b")],
        );
        assert!(s.is_ready(), "{s:?}");
    }

    #[test]
    fn missing_failed_and_edited_migrations_are_not_ready() {
        let expected: &[(i64, &[u8])] = &[(1, b"a"), (2, b"b")];
        assert_eq!(
            classify_schema(&[row(1, true, b"a", "init")], expected).missing,
            vec![2]
        );
        let s = classify_schema(
            &[row(1, true, b"a", "init"), row(2, false, b"b", "x")],
            expected,
        );
        assert_eq!((s.failed.clone(), s.missing.clone()), (vec![2], vec![2]));
        let s = classify_schema(
            &[row(1, true, b"EDITED", "init"), row(2, true, b"b", "x")],
            expected,
        );
        assert_eq!(s.modified, vec![1]);
        assert!(!s.is_ready());
    }

    #[test]
    fn newer_additive_migrations_are_tolerated_breaking_ones_are_not() {
        let expected: &[(i64, &[u8])] = &[(1, b"a")];
        let s = classify_schema(
            &[row(1, true, b"a", "init"), row(2, true, b"z", "add column")],
            expected,
        );
        assert_eq!(s.newer, vec![2]);
        assert!(s.is_ready());
        let s = classify_schema(
            &[
                row(1, true, b"a", "init"),
                row(3, true, b"z", "breaking drop column"),
            ],
            expected,
        );
        assert_eq!(s.incompatible, vec![3]);
        assert!(!s.is_ready());
    }
}
