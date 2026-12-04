//! Hybrid retrieval: keyword (PostgreSQL full-text) + vector (pgvector cosine) +
//! structured filters, fused deterministically by `persistora_core::ranking`.
//!
//! Adaptive vector retrieval (docs/QUERY_ENGINE.md): the vector channel computes exact
//! nearest neighbours when the caller's readable candidate set (embedding space +
//! filters) is small, and uses the HNSW index otherwise, falling back to exact when
//! the index under-fills because filters are selective. Estimates are bounded
//! (`LIMIT threshold + 1`) and cached per replica, so no request runs a full count.

use crate::audit::{self, AuditEvent};
use crate::rows::{MEM_COLS, VER_COLS, memory_from_row, strip_embedding};
use crate::{Ctx, Result, Store, StoreError, with_retry};
use chrono::{DateTime, Utc};
use persistora_core::api::{
    KeywordRanking, RetrievalDiagnostics, RetrievalReason, SearchFilters, SearchHit, VectorPath,
    VectorStrategy,
};
use persistora_core::ranking::{self, Candidate, Fusion, RankParams, RankWeights};
use persistora_core::{Memory, Principal};
use serde_json::json;
use sqlx::{PgConnection, Postgres, QueryBuilder, Row};
use std::collections::{BTreeMap, HashMap};
use std::hash::Hash;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use uuid::Uuid;

/// Dimensions that have a partial HNSW index (see the initial migration).
pub const INDEXED_DIMS: [usize; 4] = [384, 768, 1024, 1536];

/// Default `exact_search_max_rows`: auto uses exact search up to this many readable
/// candidates. Exact distance computation over 10,000 384-d vectors is a few ms of
/// database CPU; recall is 1.0 by construction (docs/BENCHMARKS.md).
pub const DEFAULT_EXACT_SEARCH_MAX_ROWS: u32 = 2_000;
/// After an index under-fill, exact search is used if the filtered set is at most this
/// multiple of `exact_search_max_rows`.
const UNDERFILL_EXACT_FACTOR: u32 = 4;
/// Unfiltered candidate estimates are reused this long (per replica).
const ESTIMATE_TTL: Duration = Duration::from_secs(60);
/// After an under-fill fell back to exact, the same caller/space/filter shape goes exact
/// directly for this long.
const UNDERFILL_TTL: Duration = Duration::from_secs(600);
/// Bound on cached entries per map (oldest-first eviction is not needed: stale entries
/// are dropped, then the map is cleared if still full).
const MAX_CACHE_ENTRIES: usize = 10_000;

/// Readable candidates of one caller in one embedding space, and a digest of the
/// request's selective filters (`None` without any). Admins share one key per tenant.
/// The digest keeps an under-fill seen with one filter set from forcing exact search on
/// other filter sets; a collision only changes which (correct) path is taken.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct SpaceKey {
    tenant: Uuid,
    agent: Option<Uuid>,
    dim: usize,
    model: String,
    version: Option<String>,
    filters: Option<u64>,
}

fn filters_digest(f: &SearchFilters) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    serde_json::to_string(f).unwrap_or_default().hash(&mut h);
    h.finish()
}

/// Per-replica retrieval statistics: bounded candidate estimates and recent under-fills.
/// Losing them (restart, another replica) only costs one extra bounded estimate.
#[derive(Debug, Default)]
pub struct RetrievalState {
    estimates: Mutex<HashMap<SpaceKey, (u32, Instant)>>,
    underfills: Mutex<HashMap<SpaceKey, (u32, Instant)>>,
}

fn cache_get<K: Eq + Hash>(
    m: &Mutex<HashMap<K, (u32, Instant)>>,
    k: &K,
    ttl: Duration,
) -> Option<u32> {
    let map = m.lock().unwrap_or_else(|p| p.into_inner());
    map.get(k)
        .filter(|(_, at)| at.elapsed() < ttl)
        .map(|(v, _)| *v)
}

fn cache_put<K: Eq + Hash>(m: &Mutex<HashMap<K, (u32, Instant)>>, k: K, v: u32, ttl: Duration) {
    let mut map = m.lock().unwrap_or_else(|p| p.into_inner());
    if map.len() >= MAX_CACHE_ENTRIES && !map.contains_key(&k) {
        map.retain(|_, (_, at)| at.elapsed() < ttl);
        if map.len() >= MAX_CACHE_ENTRIES {
            map.clear();
        }
    }
    map.insert(k, (v, Instant::now()));
}

/// Filters that can shrink the candidate set a lot (and so starve a post-filtered index
/// scan). `valid_at`, `min_confidence` and `min_importance` usually keep most rows.
fn has_selective_filters(f: &SearchFilters) -> bool {
    f.memory_types.is_some()
        || f.agent_ids.is_some()
        || f.user_id.is_some()
        || f.source.is_some()
        || f.metadata.is_some()
        || f.entity.is_some()
        || f.attribute.is_some()
        || f.created_after.is_some()
        || f.created_before.is_some()
        || f.occurred_after.is_some()
        || f.occurred_before.is_some()
}

/// Per-candidate (rank, score) in the keyword and vector channels.
type ChannelHits = (Option<(usize, f64)>, Option<(usize, f64)>);

/// A validated, fully-resolved search.
#[derive(Debug, Clone)]
pub struct SearchSpec {
    pub query: Option<String>,
    pub embedding: Option<Vec<f32>>,
    /// Embedding space of `embedding`: vector search only compares against memories with
    /// the same model (always required with an embedding) and dimension, and, when
    /// set, the same model version. Similarity is always cosine.
    pub embedding_model: Option<String>,
    pub embedding_model_version: Option<String>,
    pub limit: u32,
    pub filters: SearchFilters,
    pub as_of: Option<DateTime<Utc>>,
    pub fusion: Fusion,
    pub weights: RankWeights,
    pub half_life_hours: f64,
    pub include_embedding: bool,
    pub vector_strategy: VectorStrategy,
    /// Per-request `hnsw.ef_search` (validated 1..=1000); `None` = server setting.
    pub ef_search: Option<u32>,
    pub keyword_ranking: KeywordRanking,
    /// Search inside this memory snapshot (ADR 0015): the captured versions the caller
    /// may read now, ranked with the capture time as reference time. Excludes `as_of`.
    pub snapshot: Option<Uuid>,
    /// Search inside this writable branch (ADR 0015 §5): the branch's view of its
    /// snapshot (overrides applied, hidden items removed, branch-local memories added),
    /// with the same per-item read rules. Excludes `as_of` and `snapshot`.
    pub branch: Option<Uuid>,
}

#[derive(Debug, Clone)]
pub struct SearchOutcome {
    pub hits: Vec<SearchHit>,
    pub keyword_candidates: u32,
    pub vector_candidates: u32,
    pub filter_candidates: u32,
    pub retrieval: RetrievalDiagnostics,
}

impl SearchSpec {
    pub(crate) fn candidate_k(&self) -> i64 {
        i64::from(self.limit.saturating_mul(4)).clamp(50, 400)
    }

    /// Whether this search reads `memory_versions` (history or a snapshot).
    pub(crate) fn reads_history(&self) -> bool {
        self.as_of.is_some() || self.snapshot.is_some() || self.branch.is_some()
    }
}

/// Appends `WHERE ...` with tenant, liveness, visibility and user filters. The table alias
/// is `m`; `s.as_of` selects `memory_versions` semantics. `now` is the single reference
/// time of the search, so every channel and the final load agree on what has expired.
pub(crate) fn push_filters(
    qb: &mut QueryBuilder<Postgres>,
    p: &Principal,
    s: &SearchSpec,
    now: DateTime<Utc>,
) {
    qb.push(" WHERE m.tenant_id = ").push_bind(p.tenant_id);
    match (s.snapshot, s.as_of) {
        // Membership is part of the branch relation (`push_from`).
        _ if s.branch.is_some() => {}
        (Some(id), _) => {
            // Exactly the captured versions (immutable rows; tenant-closed by FKs).
            qb.push(
                " AND EXISTS (SELECT 1 FROM memory_snapshot_items si                  WHERE si.tenant_id = m.tenant_id AND si.snapshot_id = ",
            )
            .push_bind(id)
            .push(" AND si.memory_id = m.memory_id AND si.version = m.version)");
        }
        (None, Some(t)) => {
            qb.push(" AND m.recorded_at <= ").push_bind(t);
            qb.push(" AND (m.superseded_at IS NULL OR m.superseded_at > ")
                .push_bind(t)
                .push(")");
            qb.push(" AND m.change_kind IN ('create', 'update')");
            qb.push(" AND (m.expires_at IS NULL OR m.expires_at > ")
                .push_bind(t)
                .push(")");
        }
        (None, None) => {
            qb.push(" AND m.deleted_at IS NULL AND (m.expires_at IS NULL OR m.expires_at > ")
                .push_bind(now)
                .push(")");
        }
    }
    if !p.role.is_admin() {
        qb.push(" AND (m.agent_id = ")
            .push_bind(p.agent_id)
            .push(" OR (m.visibility = 'tenant'");
        if s.reads_history() {
            // Historical rows: the version must have been tenant-visible AND the memory
            // must be tenant-visible now (see `Principal::can_read_version`).
            qb.push(
                " AND EXISTS (SELECT 1 FROM memories c WHERE c.id = m.memory_id \
                 AND c.tenant_id = m.tenant_id AND c.visibility = 'tenant')",
            );
        }
        qb.push("))");
    }
    let f = &s.filters;
    if let Some(types) = &f.memory_types {
        let v: Vec<String> = types.iter().map(|t| t.as_str().to_string()).collect();
        qb.push(" AND m.memory_type = ANY(").push_bind(v).push(")");
    }
    if let Some(ids) = &f.agent_ids {
        qb.push(" AND m.agent_id = ANY(")
            .push_bind(ids.clone())
            .push(")");
    }
    if let Some(u) = &f.user_id {
        qb.push(" AND m.user_id = ").push_bind(u.clone());
    }
    if let Some(src) = &f.source {
        qb.push(" AND m.source = ").push_bind(src.clone());
    }
    if let Some(md) = &f.metadata {
        qb.push(" AND m.metadata @> ").push_bind(md.clone());
    }
    if let Some(v) = f.min_importance {
        qb.push(" AND m.importance >= ").push_bind(v);
    }
    if let Some(v) = f.min_confidence {
        qb.push(" AND m.confidence >= ").push_bind(v);
    }
    if let Some(t) = f.created_after {
        qb.push(" AND m.created_at >= ").push_bind(t);
    }
    if let Some(t) = f.created_before {
        qb.push(" AND m.created_at < ").push_bind(t);
    }
    if let Some(t) = f.occurred_after {
        qb.push(" AND m.occurred_at >= ").push_bind(t);
    }
    if let Some(t) = f.occurred_before {
        qb.push(" AND m.occurred_at < ").push_bind(t);
    }
    if let Some(e) = &f.entity {
        qb.push(" AND lower(m.fact_entity) = lower(")
            .push_bind(e.trim().to_string())
            .push(")");
    }
    if let Some(a) = &f.attribute {
        qb.push(" AND lower(m.fact_attribute) = lower(")
            .push_bind(a.trim().to_string())
            .push(")");
    }
    if let Some(t) = f.valid_at {
        qb.push(" AND m.valid_from <= ").push_bind(t);
        qb.push(" AND (m.valid_to IS NULL OR m.valid_to > ")
            .push_bind(t)
            .push(")");
    }
}

fn table(s: &SearchSpec) -> (&'static str, &'static str) {
    if s.reads_history() {
        ("memory_versions m", "m.memory_id")
    } else {
        ("memories m", "m.id")
    }
}

/// Appends the relation searched, aliased `m`: `memories`, `memory_versions`, or a
/// branch's overlay relation (shaped like `memory_versions`).
pub(crate) fn push_from(qb: &mut QueryBuilder<Postgres>, p: &Principal, s: &SearchSpec) {
    match s.branch {
        Some(b) => crate::branches::push_branch_relation(qb, p.tenant_id, b),
        None => {
            qb.push(table(s).0);
        }
    }
}

/// BM25 term-frequency saturation.
pub const BM25_K1: f64 = 1.2;
/// BM25 length normalization.
pub const BM25_B: f64 = 0.75;
/// BM25 counts the caller's readable memories (the IDF's N) up to this many rows: bounded
/// work per query. Above it, IDFs are those of a corpus of this size (rare terms weigh a
/// little less than exact BM25 would give them). Deterministic either way.
pub const BM25_MAX_CORPUS_COUNT: i64 = 100_000;

async fn keyword_channel(
    conn: &mut PgConnection,
    p: &Principal,
    s: &SearchSpec,
    now: DateTime<Utc>,
    q: &str,
) -> Result<Vec<(Uuid, f64)>> {
    if s.keyword_ranking == KeywordRanking::Bm25 {
        return keyword_channel_bm25(conn, p, s, now, q).await;
    }
    let (_, id) = table(s);
    let tsv = if s.reads_history() {
        "to_tsvector('english', m.content)"
    } else {
        "m.search_tsv"
    };
    // Natural-language recall: match ANY query term (OR), rank by coverage/density.
    // `plainto_tsquery` parses no operators from user input and joins lexemes with
    // ' & '; its canonical text form re-parses safely after swapping in ' | '.
    let mut qb = QueryBuilder::<Postgres>::new(format!(
        "SELECT {id} AS id, ts_rank_cd({tsv}, q.q)::float8 AS score FROM "
    ));
    push_from(&mut qb, p, s);
    qb.push(", CAST(replace(CAST(plainto_tsquery('english', ");
    qb.push_bind(q.to_string())
        .push(") AS text), ' & ', ' | ') AS tsquery) AS q(q)");
    push_filters(&mut qb, p, s, now);
    qb.push(format!(
        " AND {tsv} @@ q.q ORDER BY score DESC, {id} LIMIT "
    ))
    .push_bind(s.candidate_k());
    let rows = qb.build().fetch_all(conn).await?;
    rows.iter()
        .map(|r| Ok((r.try_get("id")?, r.try_get("score")?)))
        .collect()
}

/// Okapi BM25 over the caller's readable memories (see [`KeywordRanking::Bm25`]).
///
/// Step 1 parses the query once (OR-ed tsquery text and its lexemes). Step 2 is one
/// statement where both are bound parameters, so the planner sees constants and can
/// use the tenant and GIN indexes (a CTE-held tsquery hid them and cost ~200 ms on
/// LoCoMo). `d` is every readable memory matching ANY query lexeme (the same set
/// `ts_rank_cd` ranks); `tf` unnests their lexemes that occur in the query; the document
/// frequency of a lexeme is then exact over the readable set, because every readable
/// memory containing it matches. `n` counts readable memories (bounded). Unreadable
/// memories never enter `d` or `n`, so they cannot influence any score. Ties: id.
async fn keyword_channel_bm25(
    conn: &mut PgConnection,
    p: &Principal,
    s: &SearchSpec,
    now: DateTime<Utc>,
    q: &str,
) -> Result<Vec<(Uuid, f64)>> {
    let (tsquery, terms): (String, Vec<String>) = sqlx::query_as(
        "SELECT replace(CAST(plainto_tsquery('english', $1) AS text), ' & ', ' | '),                 tsvector_to_array(to_tsvector('english', $1))",
    )
    .bind(q)
    .fetch_one(&mut *conn)
    .await?;
    if terms.is_empty() {
        return Ok(Vec::new()); // only stop words: nothing can match
    }
    // Custom plans: set for the whole search transaction (`Store::search_once`).
    let (_, id) = table(s);
    let tsv = if s.reads_history() {
        "to_tsvector('english', m.content)"
    } else {
        "m.search_tsv"
    };
    let mut qb = QueryBuilder::<Postgres>::new(format!(
        "WITH d AS MATERIALIZED (SELECT {id} AS id, {tsv} AS tsv FROM "
    ));
    push_from(&mut qb, p, s);
    push_filters(&mut qb, p, s, now);
    qb.push(format!(" AND {tsv} @@ CAST("))
        .push_bind(tsquery)
        .push(" AS tsquery)), ");
    qb.push("n AS (SELECT count(*)::float8 AS n FROM (SELECT 1 FROM ");
    push_from(&mut qb, p, s);
    push_filters(&mut qb, p, s, now);
    qb.push(" LIMIT ").push_bind(BM25_MAX_CORPUS_COUNT);
    qb.push(
        ") c),          avgdl AS (SELECT greatest(avg(length(d.tsv)), 1)::float8 AS a FROM d),          tf AS (SELECT d.id, u.lexeme, coalesce(array_length(u.positions, 1), 1)::float8 AS tf,                        length(d.tsv)::float8 AS dl                 FROM d, unnest(d.tsv) AS u(lexeme, positions, weights)                 WHERE u.lexeme = ANY(",
    );
    qb.push_bind(terms).push(
        ")),          df AS (SELECT lexeme, count(*)::float8 AS df FROM tf GROUP BY lexeme)          SELECT tf.id, round(sum(ln(1 + (greatest(n.n, df.df) - df.df + 0.5) / (df.df + 0.5))                 * tf.tf * ",
    );
    qb.push(format!(
        "{k1_1} / (tf.tf + {k1} * (1 - {b} + {b} * tf.dl / avgdl.a)))::numeric, 9)::float8 AS score          FROM tf JOIN df USING (lexeme), n, avgdl          GROUP BY tf.id ORDER BY score DESC, tf.id LIMIT ",
        k1_1 = BM25_K1 + 1.0,
        k1 = BM25_K1,
        b = BM25_B,
    ));
    qb.push_bind(s.candidate_k());
    let rows = qb.build().fetch_all(conn).await?;
    rows.iter()
        .map(|r| Ok((r.try_get("id")?, r.try_get("score")?)))
        .collect()
}

/// Embedding-space predicate: same dimension, model and (when given) model version.
fn push_space(qb: &mut QueryBuilder<Postgres>, s: &SearchSpec, model: &str, dim: usize) {
    qb.push(" AND m.embedding_dim = ").push_bind(dim as i32);
    qb.push(" AND m.embedding_model = ")
        .push_bind(model.to_string());
    if let Some(version) = &s.embedding_model_version {
        qb.push(" AND m.embedding_model_version = ")
            .push_bind(version.clone());
    }
}

/// Readable live candidates of `s` (its filters, its embedding space), counted up to
/// `cap + 1` rows: bounded work, and a result above `cap` means "more than `cap`".
async fn estimate_candidates(
    conn: &mut PgConnection,
    p: &Principal,
    s: &SearchSpec,
    now: DateTime<Utc>,
    model: &str,
    dim: usize,
    cap: u32,
) -> Result<u32> {
    let mut qb = QueryBuilder::<Postgres>::new("SELECT count(*) FROM (SELECT 1 FROM memories m");
    push_filters(&mut qb, p, s, now);
    push_space(&mut qb, s, model, dim);
    qb.push(" LIMIT ").push_bind(i64::from(cap) + 1).push(") e");
    let n: i64 = qb.build_query_scalar().fetch_one(conn).await?;
    Ok(u32::try_from(n).unwrap_or(u32::MAX))
}

/// How one vector query runs.
#[derive(Debug, Clone, Copy)]
enum VectorMode {
    /// Distance to every candidate (the expression matches no index).
    Exact,
    /// HNSW expression index with this `ef_search`.
    Index(u32),
}

async fn vector_query(
    conn: &mut PgConnection,
    p: &Principal,
    s: &SearchSpec,
    now: DateTime<Utc>,
    v: &[f32],
    model: &str,
    mode: VectorMode,
) -> Result<Vec<(Uuid, f64)>> {
    let (_, id) = table(s);
    let dim = v.len();
    // `dim` is a validated integer (1..=max_embedding_dim), never user text. Only the
    // `::vector(dim)` expression matches the partial HNSW indexes; the bare column
    // forces exact distance computation.
    let expr = match mode {
        VectorMode::Index(ef) => {
            // Custom plans (which keep the HNSW plan shown by scripts/explain-plans.sh)
            // are set for the whole search transaction in `Store::search_once`.
            // Transaction-local settings.
            sqlx::query("SELECT set_config('hnsw.iterative_scan', 'relaxed_order', true), set_config('hnsw.ef_search', $1, true)")
                .bind(ef.to_string())
                .execute(&mut *conn)
                .await?;
            format!("(m.embedding::vector({dim}))")
        }
        VectorMode::Exact => "m.embedding".to_string(),
    };
    // `relaxed_order` iterative scans may return index candidates slightly out of
    // distance order, so the candidates are materialized and re-sorted exactly (the
    // pattern pgvector documents; `+ 0` keeps the planner from assuming the inner order).
    // The outer sort is total (distance, id) for deterministic results.
    let mut qb = QueryBuilder::<Postgres>::new(format!(
        "WITH c AS MATERIALIZED (SELECT {id} AS id, ({expr} <=> "
    ));
    qb.push_bind(pgvector::Vector::from(v.to_vec()));
    qb.push(format!("::vector({dim})) AS dist FROM "));
    push_from(&mut qb, p, s);
    push_filters(&mut qb, p, s, now);
    // Never compare vectors from different embedding spaces.
    push_space(&mut qb, s, model, dim);
    // `id` breaks distance ties so exact (non-indexed) scans pick deterministic rows.
    qb.push(" ORDER BY dist, id LIMIT ")
        .push_bind(s.candidate_k())
        .push(") SELECT id, (1 - dist)::float8 AS sim FROM c ORDER BY dist + 0, id");
    let rows = qb.build().fetch_all(conn).await?;
    rows.iter()
        .map(|r| Ok((r.try_get("id")?, r.try_get("sim")?)))
        .collect()
}

/// The vector channel with strategy selection (see the module docs).
async fn vector_channel(
    conn: &mut PgConnection,
    store: &Store,
    p: &Principal,
    s: &SearchSpec,
    now: DateTime<Utc>,
    v: &[f32],
) -> Result<(Vec<(Uuid, f64)>, RetrievalDiagnostics)> {
    let threshold = store.exact_search_max_rows();
    let mut d = RetrievalDiagnostics {
        vector_strategy: s.vector_strategy,
        vector_path: VectorPath::None,
        reason: RetrievalReason::NoVectorQuery,
        estimated_candidates: None,
        exact_threshold: threshold,
        ef_search: None,
    };
    let Some(model) = s.embedding_model.as_deref() else {
        return Ok((Vec::new(), d));
    };
    let dim = v.len();
    let ef = u32::try_from(
        s.candidate_k()
            .max(i64::from(s.ef_search.unwrap_or(store.hnsw_ef_search())))
            .clamp(1, 1000),
    )
    .unwrap_or(1000);
    let exact = VectorMode::Exact;
    let index = VectorMode::Index(ef);

    if s.reads_history() || !INDEXED_DIMS.contains(&dim) {
        d.reason = if s.reads_history() {
            RetrievalReason::History
        } else {
            RetrievalReason::UnindexedDimension
        };
        d.vector_path = VectorPath::Exact;
        return Ok((vector_query(conn, p, s, now, v, model, exact).await?, d));
    }
    match s.vector_strategy {
        VectorStrategy::Exact => {
            d.reason = RetrievalReason::Requested;
            d.vector_path = VectorPath::Exact;
            return Ok((vector_query(conn, p, s, now, v, model, exact).await?, d));
        }
        VectorStrategy::Approximate => {
            d.reason = RetrievalReason::Requested;
            d.vector_path = VectorPath::Approximate;
            d.ef_search = Some(ef);
            return Ok((vector_query(conn, p, s, now, v, model, index).await?, d));
        }
        VectorStrategy::Auto => {}
    }
    if threshold == 0 {
        d.reason = RetrievalReason::ExactDisabled;
        d.vector_path = VectorPath::Approximate;
        d.ef_search = Some(ef);
        return Ok((vector_query(conn, p, s, now, v, model, index).await?, d));
    }

    let filtered = has_selective_filters(&s.filters);
    let key = SpaceKey {
        tenant: p.tenant_id,
        agent: (!p.role.is_admin()).then_some(p.agent_id),
        dim,
        model: model.to_string(),
        version: s.embedding_model_version.clone(),
        filters: filtered.then(|| filters_digest(&s.filters)),
    };
    let state = store.retrieval_state();
    if let Some(n) = cache_get(&state.underfills, &key, UNDERFILL_TTL) {
        d.reason = RetrievalReason::RecentUnderfill;
        d.estimated_candidates = Some(n);
        d.vector_path = VectorPath::Exact;
        return Ok((vector_query(conn, p, s, now, v, model, exact).await?, d));
    }
    // Unfiltered requests share a cached estimate of the caller's readable candidates in
    // this embedding space; filtered ones are estimated with their filters (bounded).
    let est = if filtered {
        estimate_candidates(conn, p, s, now, model, dim, threshold).await?
    } else if let Some(n) = cache_get(&state.estimates, &key, ESTIMATE_TTL) {
        n
    } else {
        let base = SearchSpec {
            filters: SearchFilters::default(),
            ..s.clone()
        };
        let n = estimate_candidates(conn, p, &base, now, model, dim, threshold).await?;
        cache_put(&state.estimates, key.clone(), n, ESTIMATE_TTL);
        n
    };
    d.estimated_candidates = Some(est);
    if est <= threshold {
        d.reason = RetrievalReason::SmallCandidateSet;
        d.vector_path = VectorPath::Exact;
        return Ok((vector_query(conn, p, s, now, v, model, exact).await?, d));
    }

    d.ef_search = Some(ef);
    let rows = vector_query(conn, p, s, now, v, model, index).await?;
    if rows.len() as i64 >= s.candidate_k() {
        d.reason = RetrievalReason::LargeCandidateSet;
        d.vector_path = VectorPath::Approximate;
        return Ok((rows, d));
    }
    // The index scan (iterative, bounded by hnsw.max_scan_tuples) found fewer rows than
    // the channel asks for although more than `threshold` rows are readable in this
    // space: the filters starve it. Exact search, if the filtered set is bounded.
    let cap = threshold.saturating_mul(UNDERFILL_EXACT_FACTOR);
    let filtered_est = estimate_candidates(conn, p, s, now, model, dim, cap).await?;
    d.estimated_candidates = Some(filtered_est);
    if filtered_est <= cap {
        cache_put(&state.underfills, key, filtered_est, UNDERFILL_TTL);
        d.reason = RetrievalReason::Underfilled;
        d.vector_path = VectorPath::ApproximateThenExact;
        d.ef_search = None;
        return Ok((vector_query(conn, p, s, now, v, model, exact).await?, d));
    }
    d.reason = RetrievalReason::UnderfilledLargeCandidateSet;
    d.vector_path = VectorPath::Approximate;
    Ok((rows, d))
}

async fn filter_channel(
    conn: &mut PgConnection,
    p: &Principal,
    s: &SearchSpec,
    now: DateTime<Utc>,
) -> Result<Vec<Uuid>> {
    let (_, id) = table(s);
    let mut qb = QueryBuilder::<Postgres>::new(format!("SELECT {id} AS id FROM "));
    push_from(&mut qb, p, s);
    push_filters(&mut qb, p, s, now);
    qb.push(format!(" ORDER BY m.created_at DESC, {id} LIMIT "))
        .push_bind(s.candidate_k());
    let rows = qb.build().fetch_all(conn).await?;
    rows.iter().map(|r| Ok(r.try_get("id")?)).collect()
}

async fn load(
    conn: &mut PgConnection,
    p: &Principal,
    s: &SearchSpec,
    now: DateTime<Utc>,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, Memory>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let mut qb = if s.reads_history() {
        QueryBuilder::<Postgres>::new(format!("SELECT {VER_COLS} FROM "))
    } else {
        QueryBuilder::<Postgres>::new(format!("SELECT {MEM_COLS} FROM "))
    };
    push_from(&mut qb, p, s);
    push_filters(&mut qb, p, s, now);
    let (_, id) = table(s);
    qb.push(format!(" AND {id} = ANY("))
        .push_bind(ids.to_vec())
        .push(")");
    let rows = qb.build().fetch_all(conn).await?;
    let mut out = HashMap::with_capacity(rows.len());
    for r in &rows {
        let m = memory_from_row(r)?;
        out.insert(m.id, m);
    }
    Ok(out)
}

impl Store {
    /// Hybrid search. All channels and the final row load run in ONE
    /// `REPEATABLE READ` transaction (a single MVCC snapshot) with one reference time,
    /// so a concurrent update, delete or expiry cannot make channels disagree. Retried
    /// up to [`crate::MAX_ATTEMPTS`] times on serialization failures.
    pub async fn search(&self, ctx: &Ctx, s: &SearchSpec) -> Result<SearchOutcome> {
        with_retry(|| self.search_once(ctx, s)).await
    }

    async fn search_once(&self, ctx: &Ctx, s: &SearchSpec) -> Result<SearchOutcome> {
        let p = &ctx.principal;
        // `now()` is the transaction start time: fixed for the whole search.
        //
        // Every statement of the search is planned for its actual parameters. sqlx reuses
        // prepared statements, and after five executions PostgreSQL may switch to a
        // generic plan that knows neither the filter values nor the LIMIT. For the
        // bounded candidate estimate (`LIMIT threshold + 1`) a generic plan assumes the
        // LIMIT stops a sequential scan early; when the filter matches at most
        // `threshold` rows it never does, and the whole table is read (the cause of the
        // filtered `auto` anomaly in docs/benchmarks/SCALE_RESULTS.md; plans captured
        // by benchmarks/scale/diagnose_plans.py). Transaction-local; set in the same
        // round trip as the tenant and `now()`.
        let (mut tx, db_now) = self.begin_read(p, true).await?;
        if s.branch.is_some() && (s.snapshot.is_some() || s.as_of.is_some()) {
            return Err(StoreError::BadRequest {
                code: "invalid_request",
                message: "as_of and snapshot are not supported inside a branch".into(),
            });
        }
        let now = match (s.branch, s.snapshot) {
            // Inside a branch (404 unless the caller may open it and its snapshot now).
            (Some(b), _) => {
                crate::branches::open_branch_checked(&mut tx, p, b).await?;
                db_now
            }
            // Inside a snapshot (404 unless the caller may open it): the capture time is
            // the reference time, so rankings are reproducible.
            (None, Some(id)) => {
                if s.as_of.is_some() {
                    return Err(StoreError::BadRequest {
                        code: "invalid_request",
                        message: "as_of is not supported inside a snapshot".into(),
                    });
                }
                crate::snapshots::open_snapshot(&mut tx, p, id)
                    .await?
                    .created_at
            }
            (None, None) => s.as_of.unwrap_or(db_now),
        };

        let kw = match &s.query {
            Some(q) => keyword_channel(&mut tx, p, s, now, q).await?,
            None => Vec::new(),
        };
        let (vec, retrieval) = match &s.embedding {
            Some(v) => vector_channel(&mut tx, self, p, s, now, v).await?,
            None => (
                Vec::new(),
                RetrievalDiagnostics {
                    vector_strategy: s.vector_strategy,
                    vector_path: VectorPath::None,
                    reason: RetrievalReason::NoVectorQuery,
                    estimated_candidates: None,
                    exact_threshold: self.exact_search_max_rows(),
                    ef_search: None,
                },
            ),
        };
        let filt = if s.query.is_none() && s.embedding.is_none() {
            filter_channel(&mut tx, p, s, now).await?
        } else {
            Vec::new()
        };

        // Union of candidate ids in a deterministic order.
        let mut signals: BTreeMap<Uuid, ChannelHits> = BTreeMap::new();
        for (rank, (id, score)) in kw.iter().enumerate() {
            signals.entry(*id).or_default().0 = Some((rank + 1, *score));
        }
        for (rank, (id, sim)) in vec.iter().enumerate() {
            signals.entry(*id).or_default().1 = Some((rank + 1, *sim));
        }
        for id in &filt {
            signals.entry(*id).or_default();
        }
        let ids: Vec<Uuid> = signals.keys().copied().collect();
        let mut rows = load(&mut tx, p, s, now, &ids).await?;

        let candidates: Vec<Candidate> = signals
            .iter()
            .filter_map(|(id, (k, v))| {
                rows.get(id).map(|m| Candidate {
                    id: *id,
                    created_at: m.created_at,
                    event_time: m.occurred_at.unwrap_or(m.created_at),
                    keyword_raw: k.map(|x| x.1),
                    vector_similarity: v.map(|x| x.1),
                    keyword_rank: k.map(|x| x.0),
                    vector_rank: v.map(|x| x.0),
                    importance: m.importance,
                    confidence: m.confidence,
                })
            })
            .collect();
        let ranked = ranking::rank(
            candidates,
            &RankParams {
                fusion: s.fusion,
                weights: s.weights,
                half_life_hours: s.half_life_hours,
                now,
                has_keyword_query: s.query.is_some(),
                has_vector_query: s.embedding.is_some(),
            },
        );
        let hits: Vec<SearchHit> = ranked
            .into_iter()
            .take(s.limit as usize)
            .filter_map(|r| {
                rows.remove(&r.candidate.id).map(|m| SearchHit {
                    memory: strip_embedding(m, s.include_embedding),
                    score: r.score,
                    breakdown: r.breakdown,
                    segment: None,
                })
            })
            .collect();

        if self.audit_reads() {
            let returned: Vec<Uuid> = hits.iter().map(|h| h.memory.id).collect();
            audit::write(
                &mut tx,
                &AuditEvent::success(ctx, "memory.search", None).with_details(json!({
                    "returned_ids": returned,
                    "keyword": s.query.is_some(),
                    "vector": s.embedding.is_some(),
                    "vector_path": retrieval.vector_path,
                    "as_of": s.as_of,
                    "snapshot_id": s.snapshot,
                    "branch_id": s.branch,
                })),
            )
            .await?;
        }
        tx.commit().await?;
        Ok(SearchOutcome {
            hits,
            keyword_candidates: kw.len() as u32,
            vector_candidates: vec.len() as u32,
            filter_candidates: filt.len() as u32,
            retrieval,
        })
    }
}
