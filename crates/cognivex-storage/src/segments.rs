//! Memory segments: storage, inspection and segment-granularity retrieval.
//!
//! Segments are derived rows (`memory_segments`, migration 20261206000001) cut by the
//! pure, deterministic `cognivex_core::segmentation::segment`. They carry no
//! authorization state: every read joins the parent memory with [`SEG_JOIN`] and applies
//! the parent's filters ([`push_filters`]: tenant, liveness, expiry, visibility, request
//! filters, validity), and only segments cut from the parent's CURRENT content are used
//! (`parent_content_sha256 = m.content_sha256`, the digest a trigger maintains for every
//! writer, including binaries that predate segments). Writes happen in the transaction
//! that writes the parent (create, batch create, content update), so a memory and its
//! segments never disagree after commit.

use crate::audit::{self, AuditEvent};
use crate::rows::{MEM_COLS, memory_from_row, strip_embedding};
use crate::search::{SearchOutcome, SearchSpec, push_filters};
use crate::{Ctx, Isolation, Result, Store, StoreError, with_retry};
use chrono::{DateTime, Utc};
use cognivex_core::api::{
    ListSegmentsResponse, MemorySegment, RetrievalDiagnostics, RetrievalReason, SearchHit,
    SegmentMatch, VectorPath, VectorStrategy,
};
use cognivex_core::ranking::{self, Candidate, RankParams};
use cognivex_core::segmentation::{
    SegmentationConfig, SegmentationStrategy, content_sha256, segment,
};
use cognivex_core::{Memory, Principal};
use serde_json::json;
use sqlx::{PgConnection, Postgres, QueryBuilder, Row};
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

/// Embeddings of a memory's segments, in segment order (`None` for a segment without
/// embeddable tokens), all from one model.
#[derive(Debug, Clone, PartialEq)]
pub struct SegmentEmbeddings {
    pub model: String,
    pub model_version: Option<String>,
    pub vectors: Vec<Option<Vec<f32>>>,
}

/// Joins segments (`s`) to their parent (`m`) on the parent's current content.
pub(crate) const SEG_JOIN: &str = "memory_segments s JOIN memories m ON m.tenant_id = s.tenant_id \
     AND m.id = s.memory_id AND m.content_sha256 = s.parent_content_sha256";

/// Rows per segment `INSERT` (17 bound parameters each; PostgreSQL allows 65,535).
const INSERT_CHUNK: usize = 1000;

/// One segment row to insert.
#[derive(Debug, Clone)]
pub(crate) struct SegmentRow {
    memory_id: Uuid,
    digest: Vec<u8>,
    seq: i32,
    start: i32,
    end: i32,
    content: String,
    approx_tokens: i32,
    cfg: SegmentationConfig,
    embedding: Option<Vec<f32>>,
    model: Option<String>,
    model_version: Option<String>,
}

/// The rows for `content` cut with `cfg`. Embeddings are used only if they match the
/// segmentation exactly (one entry per segment); otherwise segments are stored without
/// embeddings (still keyword-retrievable).
pub(crate) fn segment_rows(
    memory_id: Uuid,
    content: &str,
    cfg: &SegmentationConfig,
    emb: Option<&SegmentEmbeddings>,
) -> Vec<SegmentRow> {
    let segs = segment(content, cfg);
    let emb = emb.filter(|e| e.vectors.len() == segs.len());
    let digest = content_sha256(content);
    segs.into_iter()
        .enumerate()
        .map(|(i, s)| {
            let vector = emb.and_then(|e| e.vectors[i].clone());
            SegmentRow {
                memory_id,
                digest: digest.clone(),
                seq: s.seq as i32,
                start: s.start as i32,
                end: s.end as i32,
                content: s.text,
                approx_tokens: s.approx_tokens as i32,
                cfg: *cfg,
                model: vector.as_ref().and(emb).map(|e| e.model.clone()),
                model_version: vector
                    .as_ref()
                    .and(emb)
                    .and_then(|e| e.model_version.clone()),
                embedding: vector,
            }
        })
        .collect()
}

/// Inserts segment rows of the caller's tenant (inside the parent's transaction).
pub(crate) async fn insert_segments(
    conn: &mut PgConnection,
    tenant_id: Uuid,
    rows: &[SegmentRow],
    ts: DateTime<Utc>,
) -> Result<()> {
    for chunk in rows.chunks(INSERT_CHUNK) {
        let mut qb = QueryBuilder::<Postgres>::new(
            "INSERT INTO memory_segments (id, tenant_id, memory_id, parent_content_sha256, seq, \
             start_char, end_char, content, approx_tokens, strategy, max_tokens, \
             overlap_tokens, embedding, embedding_dim, embedding_model, \
             embedding_model_version, created_at) ",
        );
        qb.push_values(chunk, |mut b, r| {
            b.push_bind(Uuid::now_v7())
                .push_bind(tenant_id)
                .push_bind(r.memory_id)
                .push_bind(r.digest.clone())
                .push_bind(r.seq)
                .push_bind(r.start)
                .push_bind(r.end)
                .push_bind(r.content.clone())
                .push_bind(r.approx_tokens)
                .push_bind(r.cfg.strategy.as_str())
                .push_bind(r.cfg.max() as i32)
                .push_bind(r.cfg.overlap() as i32)
                .push_bind(r.embedding.clone().map(pgvector::Vector::from))
                .push_bind(r.embedding.as_ref().map(|e| e.len() as i32))
                .push_bind(r.model.clone())
                .push_bind(r.model_version.clone())
                .push_bind(ts);
        });
        qb.build().persistent(false).execute(&mut *conn).await?;
    }
    Ok(())
}

fn config_from_row(r: &sqlx::postgres::PgRow) -> Result<SegmentationConfig> {
    let strategy: String = r.try_get("strategy")?;
    let strategy: SegmentationStrategy = strategy
        .parse()
        .map_err(|e: String| StoreError::Database(sqlx::Error::Decode(e.into())))?;
    let max: i32 = r.try_get("max_tokens")?;
    let overlap: i32 = r.try_get("overlap_tokens")?;
    Ok(SegmentationConfig {
        strategy,
        max_tokens: Some(max as u32),
        overlap_tokens: Some(overlap as u32),
    })
}

/// The segmentation a memory was stored with (from any of its segment rows, current or
/// stale), or `None` for an unsegmented memory.
pub(crate) async fn stored_config(
    conn: &mut PgConnection,
    tenant_id: Uuid,
    memory_id: Uuid,
) -> Result<Option<SegmentationConfig>> {
    let row = sqlx::query(
        "SELECT strategy, max_tokens, overlap_tokens FROM memory_segments \
         WHERE tenant_id = $1 AND memory_id = $2 ORDER BY created_at DESC, id LIMIT 1",
    )
    .bind(tenant_id)
    .bind(memory_id)
    .fetch_optional(&mut *conn)
    .await?;
    row.as_ref().map(config_from_row).transpose()
}

/// After a content change: drops every segment of the memory and cuts the new content
/// with the stored segmentation. Returns the new segment count (`None`: unsegmented).
pub(crate) async fn replace_segments(
    conn: &mut PgConnection,
    tenant_id: Uuid,
    memory_id: Uuid,
    content: &str,
    emb: Option<&SegmentEmbeddings>,
    ts: DateTime<Utc>,
) -> Result<Option<usize>> {
    let Some(cfg) = stored_config(conn, tenant_id, memory_id).await? else {
        return Ok(None);
    };
    sqlx::query("DELETE FROM memory_segments WHERE tenant_id = $1 AND memory_id = $2")
        .bind(tenant_id)
        .bind(memory_id)
        .execute(&mut *conn)
        .await?;
    let rows = segment_rows(memory_id, content, &cfg, emb);
    insert_segments(conn, tenant_id, &rows, ts).await?;
    Ok(Some(rows.len()))
}

fn match_from_row(r: &sqlx::postgres::PgRow) -> Result<SegmentMatch> {
    Ok(SegmentMatch {
        id: r.try_get("seg_id")?,
        seq: r.try_get::<i32, _>("seg_seq")? as u32,
        start_char: r.try_get::<i32, _>("seg_start")? as u32,
        end_char: r.try_get::<i32, _>("seg_end")? as u32,
        content: r.try_get("seg_content")?,
        approx_tokens: r.try_get::<i32, _>("seg_tokens")? as u32,
    })
}

const SEG_COLS: &str = "s.id AS seg_id, s.seq AS seg_seq, s.start_char AS seg_start, \
     s.end_char AS seg_end, s.content AS seg_content, s.approx_tokens AS seg_tokens";

/// How one segment vector query runs.
#[derive(Debug, Clone, Copy)]
enum Mode {
    Exact,
    Index(u32),
}

fn push_space(qb: &mut QueryBuilder<Postgres>, s: &SearchSpec, model: &str, dim: usize) {
    qb.push(" AND s.embedding_dim = ").push_bind(dim as i32);
    qb.push(" AND s.embedding_model = ")
        .push_bind(model.to_string());
    if let Some(v) = &s.embedding_model_version {
        qb.push(" AND s.embedding_model_version = ")
            .push_bind(v.clone());
    }
}

async fn keyword(
    conn: &mut PgConnection,
    p: &Principal,
    s: &SearchSpec,
    now: DateTime<Utc>,
    q: &str,
) -> Result<Vec<(Uuid, f64)>> {
    let mut qb = QueryBuilder::<Postgres>::new(format!(
        "SELECT s.id AS id, ts_rank_cd(s.search_tsv, q.q)::float8 AS score FROM {SEG_JOIN}, \
         CAST(replace(CAST(plainto_tsquery('english', "
    ));
    qb.push_bind(q.to_string())
        .push(") AS text), ' & ', ' | ') AS tsquery) AS q(q)");
    push_filters(&mut qb, p, s, now);
    qb.push(" AND s.tenant_id = ").push_bind(p.tenant_id);
    qb.push(" AND s.search_tsv @@ q.q ORDER BY score DESC, s.id LIMIT ")
        .push_bind(s.candidate_k());
    let rows = qb.build().fetch_all(conn).await?;
    rows.iter()
        .map(|r| Ok((r.try_get("id")?, r.try_get("score")?)))
        .collect()
}

async fn estimate(
    conn: &mut PgConnection,
    p: &Principal,
    s: &SearchSpec,
    now: DateTime<Utc>,
    model: &str,
    dim: usize,
    cap: u32,
) -> Result<u32> {
    let mut qb =
        QueryBuilder::<Postgres>::new(format!("SELECT count(*) FROM (SELECT 1 FROM {SEG_JOIN}"));
    push_filters(&mut qb, p, s, now);
    qb.push(" AND s.tenant_id = ").push_bind(p.tenant_id);
    push_space(&mut qb, s, model, dim);
    qb.push(" LIMIT ").push_bind(i64::from(cap) + 1).push(") e");
    let n: i64 = qb.build_query_scalar().fetch_one(conn).await?;
    Ok(u32::try_from(n).unwrap_or(u32::MAX))
}

async fn vector(
    conn: &mut PgConnection,
    p: &Principal,
    s: &SearchSpec,
    now: DateTime<Utc>,
    v: &[f32],
    model: &str,
    mode: Mode,
) -> Result<Vec<(Uuid, f64)>> {
    let dim = v.len();
    let expr = match mode {
        Mode::Index(ef) => {
            sqlx::query(
                "SELECT set_config('hnsw.iterative_scan', 'relaxed_order', true), \
                 set_config('hnsw.ef_search', $1, true)",
            )
            .bind(ef.to_string())
            .execute(&mut *conn)
            .await?;
            format!("(s.embedding::vector({dim}))")
        }
        Mode::Exact => "s.embedding".to_string(),
    };
    let mut qb = QueryBuilder::<Postgres>::new(format!(
        "WITH c AS MATERIALIZED (SELECT s.id AS id, ({expr} <=> "
    ));
    qb.push_bind(pgvector::Vector::from(v.to_vec()));
    qb.push(format!("::vector({dim})) AS dist FROM {SEG_JOIN}"));
    push_filters(&mut qb, p, s, now);
    qb.push(" AND s.tenant_id = ").push_bind(p.tenant_id);
    push_space(&mut qb, s, model, dim);
    qb.push(" ORDER BY dist, id LIMIT ")
        .push_bind(s.candidate_k())
        .push(") SELECT id, (1 - dist)::float8 AS sim FROM c ORDER BY dist + 0, id");
    let rows = qb.build().fetch_all(conn).await?;
    rows.iter()
        .map(|r| Ok((r.try_get("id")?, r.try_get("sim")?)))
        .collect()
}

/// The segment vector channel: the memory channel's strategy rules without its
/// per-replica caches (every decision is a fresh bounded estimate of the caller's own
/// readable segments).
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
    let path = |d: &mut RetrievalDiagnostics, p: VectorPath, r: RetrievalReason| {
        d.vector_path = p;
        d.reason = r;
    };
    if !crate::search::INDEXED_DIMS.contains(&dim) {
        path(
            &mut d,
            VectorPath::Exact,
            RetrievalReason::UnindexedDimension,
        );
        return Ok((vector(conn, p, s, now, v, model, Mode::Exact).await?, d));
    }
    match s.vector_strategy {
        VectorStrategy::Exact => {
            path(&mut d, VectorPath::Exact, RetrievalReason::Requested);
            return Ok((vector(conn, p, s, now, v, model, Mode::Exact).await?, d));
        }
        VectorStrategy::Approximate => {
            path(&mut d, VectorPath::Approximate, RetrievalReason::Requested);
            d.ef_search = Some(ef);
            return Ok((vector(conn, p, s, now, v, model, Mode::Index(ef)).await?, d));
        }
        VectorStrategy::Auto => {}
    }
    if threshold == 0 {
        path(
            &mut d,
            VectorPath::Approximate,
            RetrievalReason::ExactDisabled,
        );
        d.ef_search = Some(ef);
        return Ok((vector(conn, p, s, now, v, model, Mode::Index(ef)).await?, d));
    }
    let est = estimate(conn, p, s, now, model, dim, threshold).await?;
    d.estimated_candidates = Some(est);
    if est <= threshold {
        path(
            &mut d,
            VectorPath::Exact,
            RetrievalReason::SmallCandidateSet,
        );
        return Ok((vector(conn, p, s, now, v, model, Mode::Exact).await?, d));
    }
    d.ef_search = Some(ef);
    let rows = vector(conn, p, s, now, v, model, Mode::Index(ef)).await?;
    if rows.len() as i64 >= s.candidate_k() {
        path(
            &mut d,
            VectorPath::Approximate,
            RetrievalReason::LargeCandidateSet,
        );
        return Ok((rows, d));
    }
    let cap = threshold.saturating_mul(4);
    let filtered = estimate(conn, p, s, now, model, dim, cap).await?;
    d.estimated_candidates = Some(filtered);
    if filtered <= cap {
        path(
            &mut d,
            VectorPath::ApproximateThenExact,
            RetrievalReason::Underfilled,
        );
        d.ef_search = None;
        return Ok((vector(conn, p, s, now, v, model, Mode::Exact).await?, d));
    }
    path(
        &mut d,
        VectorPath::Approximate,
        RetrievalReason::UnderfilledLargeCandidateSet,
    );
    Ok((rows, d))
}

impl Store {
    /// Segment-granularity hybrid search (`granularity: segment`): keyword and vector
    /// channels over segments of readable parents, fused by the same deterministic
    /// ranking, with the parent's importance, confidence and times. One `REPEATABLE
    /// READ` snapshot and one reference time, as [`Store::search`]. `s.as_of` must be
    /// `None` (validated).
    pub async fn search_segments(&self, ctx: &Ctx, s: &SearchSpec) -> Result<SearchOutcome> {
        if s.as_of.is_some() {
            return Err(StoreError::Invalid(
                "as_of is not supported with granularity=segment".into(),
            ));
        }
        with_retry(|| self.search_segments_once(ctx, s)).await
    }

    async fn search_segments_once(&self, ctx: &Ctx, s: &SearchSpec) -> Result<SearchOutcome> {
        let p = &ctx.principal;
        let mut tx = self.begin_scoped_with(p, Isolation::RepeatableRead).await?;
        // Custom plans for every statement of this search (see `Store::search`).
        let now: DateTime<Utc> = sqlx::query_scalar(
            "SELECT now() FROM set_config('plan_cache_mode', 'force_custom_plan', true)",
        )
        .fetch_one(&mut *tx)
        .await?;
        let kw = match &s.query {
            Some(q) => keyword(&mut tx, p, s, now, q).await?,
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
        type Hits = (Option<(usize, f64)>, Option<(usize, f64)>);
        let mut signals: BTreeMap<Uuid, Hits> = BTreeMap::new();
        for (rank, (id, score)) in kw.iter().enumerate() {
            signals.entry(*id).or_default().0 = Some((rank + 1, *score));
        }
        for (rank, (id, sim)) in vec.iter().enumerate() {
            signals.entry(*id).or_default().1 = Some((rank + 1, *sim));
        }
        let ids: Vec<Uuid> = signals.keys().copied().collect();

        // Segments with their parents, re-checked against the same filters and snapshot.
        let mut rows: HashMap<Uuid, (SegmentMatch, Memory)> = HashMap::new();
        if !ids.is_empty() {
            let mut qb = QueryBuilder::<Postgres>::new(format!(
                "SELECT {SEG_COLS}, {MEM_COLS} FROM {SEG_JOIN}"
            ));
            push_filters(&mut qb, p, s, now);
            qb.push(" AND s.tenant_id = ").push_bind(p.tenant_id);
            qb.push(" AND s.id = ANY(").push_bind(ids).push(")");
            for r in qb.build().fetch_all(&mut *tx).await? {
                let seg = match_from_row(&r)?;
                let m = memory_from_row(&r)?;
                rows.insert(seg.id, (seg, m));
            }
        }
        let candidates: Vec<Candidate> = signals
            .iter()
            .filter_map(|(id, (k, v))| {
                rows.get(id).map(|(_, m)| Candidate {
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
                rows.remove(&r.candidate.id).map(|(seg, m)| SearchHit {
                    memory: strip_embedding(m, s.include_embedding),
                    score: r.score,
                    breakdown: r.breakdown,
                    segment: Some(seg),
                })
            })
            .collect();
        if self.audit_reads() {
            let mut parents: Vec<Uuid> = hits.iter().map(|h| h.memory.id).collect();
            parents.sort_unstable();
            parents.dedup();
            let segments: Vec<Uuid> = hits
                .iter()
                .filter_map(|h| h.segment.as_ref().map(|g| g.id))
                .collect();
            audit::write(
                &mut tx,
                &AuditEvent::success(ctx, "memory.search", None).with_details(json!({
                    "returned_ids": parents,
                    "returned_segment_ids": segments,
                    "granularity": "segment",
                    "keyword": s.query.is_some(),
                    "vector": s.embedding.is_some(),
                    "vector_path": retrieval.vector_path,
                })),
            )
            .await?;
        }
        tx.commit().await?;
        Ok(SearchOutcome {
            hits,
            keyword_candidates: kw.len() as u32,
            vector_candidates: vec.len() as u32,
            filter_candidates: 0,
            retrieval,
        })
    }

    /// The current segments of a live memory the caller can read (404 otherwise).
    pub async fn list_segments(&self, ctx: &Ctx, id: Uuid) -> Result<ListSegmentsResponse> {
        with_retry(|| self.list_segments_once(ctx, id)).await
    }

    async fn list_segments_once(&self, ctx: &Ctx, id: Uuid) -> Result<ListSegmentsResponse> {
        let p = &ctx.principal;
        let mut tx = self.begin_scoped_with(p, Isolation::RepeatableRead).await?;
        let parent = sqlx::query(
            "SELECT m.agent_id, m.visibility, m.content_sha256 FROM memories m \
             WHERE m.id = $1 AND m.tenant_id = $2 AND m.deleted_at IS NULL \
             AND (m.expires_at IS NULL OR m.expires_at > now())",
        )
        .bind(id)
        .bind(p.tenant_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(StoreError::NotFound)?;
        let agent: Uuid = parent.try_get("agent_id")?;
        let vis: String = parent.try_get("visibility")?;
        let vis = vis.parse().map_err(|_| StoreError::NotFound)?;
        if !p.can_read(agent, vis) {
            return Err(StoreError::NotFound);
        }
        let digest: Option<Vec<u8>> = parent.try_get("content_sha256")?;
        let segmentation = stored_config(&mut tx, p.tenant_id, id).await?;
        let rows = sqlx::query(
            "SELECT s.id, s.seq, s.start_char, s.end_char, s.content, s.approx_tokens, \
             s.embedding_model, s.embedding_model_version, s.embedding_dim \
             FROM memory_segments s WHERE s.tenant_id = $1 AND s.memory_id = $2 \
             AND s.parent_content_sha256 = $3 ORDER BY s.seq",
        )
        .bind(p.tenant_id)
        .bind(id)
        .bind(digest)
        .fetch_all(&mut *tx)
        .await?;
        let segments = rows
            .iter()
            .map(|r| {
                Ok(MemorySegment {
                    id: r.try_get("id")?,
                    seq: r.try_get::<i32, _>("seq")? as u32,
                    start_char: r.try_get::<i32, _>("start_char")? as u32,
                    end_char: r.try_get::<i32, _>("end_char")? as u32,
                    content: r.try_get("content")?,
                    approx_tokens: r.try_get::<i32, _>("approx_tokens")? as u32,
                    embedding_model: r.try_get("embedding_model")?,
                    embedding_model_version: r.try_get("embedding_model_version")?,
                    embedding_dim: r
                        .try_get::<Option<i32>, _>("embedding_dim")?
                        .map(|d| d as u32),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        if self.audit_reads() {
            audit::write(
                &mut tx,
                &AuditEvent::success(ctx, "memory.read", Some(id))
                    .with_details(json!({ "segments": segments.len() })),
            )
            .await?;
        }
        tx.commit().await?;
        Ok(ListSegmentsResponse {
            memory_id: id,
            current: segmentation.is_none() || !segments.is_empty(),
            segmentation,
            segments,
        })
    }

    /// The segmentation a readable memory was stored with (for re-embedding segments
    /// before a content update). `None` for unsegmented or unreadable memories.
    pub async fn segmentation_config(
        &self,
        ctx: &Ctx,
        id: Uuid,
    ) -> Result<Option<SegmentationConfig>> {
        let p = &ctx.principal;
        let mut tx = self.begin_scoped(p).await?;
        let parent = sqlx::query(
            "SELECT m.agent_id, m.visibility FROM memories m \
             WHERE m.id = $1 AND m.tenant_id = $2 AND m.deleted_at IS NULL",
        )
        .bind(id)
        .bind(p.tenant_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(parent) = parent else {
            return Ok(None);
        };
        let agent: Uuid = parent.try_get("agent_id")?;
        let vis: String = parent.try_get("visibility")?;
        let readable = vis.parse().is_ok_and(|v| p.can_read(agent, v));
        let cfg = if readable {
            stored_config(&mut tx, p.tenant_id, id).await?
        } else {
            None
        };
        tx.commit().await?;
        Ok(cfg)
    }
}
