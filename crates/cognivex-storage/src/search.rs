//! Hybrid retrieval: keyword (PostgreSQL full-text) + vector (pgvector cosine) +
//! structured filters, fused deterministically by `cognivex_core::ranking`.

use crate::audit::{self, AuditEvent};
use crate::rows::{MEM_COLS, VER_COLS, memory_from_row, strip_embedding};
use crate::{Ctx, Isolation, Result, Store, with_retry};
use chrono::{DateTime, Utc};
use cognivex_core::api::{SearchFilters, SearchHit};
use cognivex_core::ranking::{self, Candidate, Fusion, RankParams, RankWeights};
use cognivex_core::{Memory, Principal};
use serde_json::json;
use sqlx::{PgConnection, Postgres, QueryBuilder, Row};
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

/// Dimensions that have a partial HNSW index (see the initial migration).
pub const INDEXED_DIMS: [usize; 4] = [384, 768, 1024, 1536];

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
}

#[derive(Debug, Clone)]
pub struct SearchOutcome {
    pub hits: Vec<SearchHit>,
    pub keyword_candidates: u32,
    pub vector_candidates: u32,
    pub filter_candidates: u32,
}

impl SearchSpec {
    fn candidate_k(&self) -> i64 {
        i64::from(self.limit.saturating_mul(4)).clamp(50, 400)
    }
}

/// Appends `WHERE ...` with tenant, liveness, visibility and user filters. The table alias
/// is `m`; `s.as_of` selects `memory_versions` semantics. `now` is the single reference
/// time of the search, so every channel and the final load agree on what has expired.
fn push_filters(
    qb: &mut QueryBuilder<Postgres>,
    p: &Principal,
    s: &SearchSpec,
    now: DateTime<Utc>,
) {
    qb.push(" WHERE m.tenant_id = ").push_bind(p.tenant_id);
    match s.as_of {
        Some(t) => {
            qb.push(" AND m.recorded_at <= ").push_bind(t);
            qb.push(" AND (m.superseded_at IS NULL OR m.superseded_at > ")
                .push_bind(t)
                .push(")");
            qb.push(" AND m.change_kind IN ('create', 'update')");
            qb.push(" AND (m.expires_at IS NULL OR m.expires_at > ")
                .push_bind(t)
                .push(")");
        }
        None => {
            qb.push(" AND m.deleted_at IS NULL AND (m.expires_at IS NULL OR m.expires_at > ")
                .push_bind(now)
                .push(")");
        }
    }
    if !p.role.is_admin() {
        qb.push(" AND (m.agent_id = ")
            .push_bind(p.agent_id)
            .push(" OR (m.visibility = 'tenant'");
        if s.as_of.is_some() {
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
    match s.as_of {
        Some(_) => ("memory_versions m", "m.memory_id"),
        None => ("memories m", "m.id"),
    }
}

async fn keyword_channel(
    conn: &mut PgConnection,
    p: &Principal,
    s: &SearchSpec,
    now: DateTime<Utc>,
    q: &str,
) -> Result<Vec<(Uuid, f64)>> {
    let (tbl, id) = table(s);
    let tsv = if s.as_of.is_some() {
        "to_tsvector('english', m.content)"
    } else {
        "m.search_tsv"
    };
    // Natural-language recall: match ANY query term (OR), rank by coverage/density.
    // `plainto_tsquery` parses no operators from user input and joins lexemes with
    // ' & '; its canonical text form re-parses safely after swapping in ' | '.
    let mut qb = QueryBuilder::<Postgres>::new(format!(
        "SELECT {id} AS id, ts_rank_cd({tsv}, q.q)::float8 AS score FROM {tbl}, \
         CAST(replace(CAST(plainto_tsquery('english', "
    ));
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

async fn vector_channel(
    conn: &mut PgConnection,
    p: &Principal,
    s: &SearchSpec,
    now: DateTime<Utc>,
    v: &[f32],
    ef_search: u32,
) -> Result<Vec<(Uuid, f64)>> {
    let (tbl, id) = table(s);
    let dim = v.len();
    // `dim` is a validated integer (1..=max_embedding_dim), never user text.
    let expr = if s.as_of.is_none() && INDEXED_DIMS.contains(&dim) {
        format!("(m.embedding::vector({dim}))")
    } else {
        "m.embedding".to_string()
    };
    // sqlx reuses prepared statements; after five executions PostgreSQL may switch to a
    // generic plan that knows neither the query vector nor the LIMIT and can fall back
    // to a sequential scan (exact, but O(rows) per query). Custom plans keep the plan
    // shown by scripts/explain-plans.sh (HNSW). Transaction-local, like the others.
    sqlx::query("SELECT set_config('hnsw.iterative_scan', 'relaxed_order', true), set_config('hnsw.ef_search', $1, true), set_config('plan_cache_mode', 'force_custom_plan', true)")
        .bind(s.candidate_k().max(i64::from(ef_search)).clamp(1, 1000).to_string())
        .execute(&mut *conn)
        .await?;
    // `relaxed_order` iterative scans may return index candidates slightly out of
    // distance order, so the candidates are materialized and re-sorted exactly (the
    // pattern pgvector documents; `+ 0` keeps the planner from assuming the inner order).
    // The outer sort is total (distance, id) for deterministic results.
    let mut qb = QueryBuilder::<Postgres>::new(format!(
        "WITH c AS MATERIALIZED (SELECT {id} AS id, ({expr} <=> "
    ));
    qb.push_bind(pgvector::Vector::from(v.to_vec()));
    qb.push(format!("::vector({dim})) AS dist FROM {tbl}"));
    push_filters(&mut qb, p, s, now);
    qb.push(" AND m.embedding_dim = ").push_bind(dim as i32);
    // Never compare vectors from different embedding spaces.
    match &s.embedding_model {
        Some(model) => {
            qb.push(" AND m.embedding_model = ")
                .push_bind(model.clone());
        }
        None => return Ok(Vec::new()),
    }
    if let Some(version) = &s.embedding_model_version {
        qb.push(" AND m.embedding_model_version = ")
            .push_bind(version.clone());
    }
    // `id` breaks distance ties so exact (non-indexed) scans pick deterministic rows.
    qb.push(" ORDER BY dist, id LIMIT ")
        .push_bind(s.candidate_k())
        .push(") SELECT id, (1 - dist)::float8 AS sim FROM c ORDER BY dist + 0, id");
    let rows = qb.build().fetch_all(conn).await?;
    rows.iter()
        .map(|r| Ok((r.try_get("id")?, r.try_get("sim")?)))
        .collect()
}

async fn filter_channel(
    conn: &mut PgConnection,
    p: &Principal,
    s: &SearchSpec,
    now: DateTime<Utc>,
) -> Result<Vec<Uuid>> {
    let (tbl, id) = table(s);
    let mut qb = QueryBuilder::<Postgres>::new(format!("SELECT {id} AS id FROM {tbl}"));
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
    let mut qb = match s.as_of {
        Some(_) => {
            QueryBuilder::<Postgres>::new(format!("SELECT {VER_COLS} FROM memory_versions m"))
        }
        None => QueryBuilder::<Postgres>::new(format!("SELECT {MEM_COLS} FROM memories m")),
    };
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
        let mut tx = self.begin_scoped_with(p, Isolation::RepeatableRead).await?;
        // `now()` is the transaction start time: fixed for the whole search.
        let now: DateTime<Utc> = match s.as_of {
            Some(t) => t,
            None => {
                sqlx::query_scalar("SELECT now()")
                    .fetch_one(&mut *tx)
                    .await?
            }
        };

        let kw = match &s.query {
            Some(q) => keyword_channel(&mut tx, p, s, now, q).await?,
            None => Vec::new(),
        };
        let vec = match &s.embedding {
            Some(v) => vector_channel(&mut tx, p, s, now, v, self.hnsw_ef_search()).await?,
            None => Vec::new(),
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
                    "as_of": s.as_of,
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
        })
    }
}
