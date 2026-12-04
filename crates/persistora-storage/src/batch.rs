//! Batch creation (`POST /v1/memories/batch`).
//!
//! Every item keeps the semantics of [`Store::create_memory`]: exactly-once by
//! `idempotency_key`, deduplication of identical live content, one `memory_versions`
//! row and one `audit_events` row per created memory (AGENTS.md invariant 4). What
//! changes is the shape of the work: one transaction and a fixed number of set-based
//! statements per batch instead of 5–8 statements and a commit per item.
//!
//! 1. Advisory locks for every idempotency key and deduplication hash of the batch, the
//!    same lock keys as single creates, acquired in one statement in lock-id order (so
//!    two batches cannot deadlock each other; a deadlock with a concurrent single create
//!    is detected by PostgreSQL and retried by [`with_retry`]).
//! 2. One lookup of existing idempotency keys; one lookup of live duplicates.
//! 3. One multi-row `INSERT`, one `INSERT ... SELECT` of the version rows, one multi-row
//!    audit `INSERT`.
//!
//! All rows of a batch share one transaction timestamp (`created_at`, `recorded_at`);
//! ids are UUIDv7 in item order, so ranking ties (created_at desc, id asc) stay total.

use crate::audit::{self, AuditEvent};
use crate::memories::{NewMemory, db_now, empty_object};
use crate::rows::SNAPSHOT_MANY_SQL;
use crate::segments::{SegmentRow, insert_segments, segment_rows};
use crate::{Ctx, Result, Store, StoreError, with_retry};
use chrono::{DateTime, Duration, Utc};
use persistora_core::api::WriteStatus;
use persistora_core::validation::content_hash;
use persistora_core::{ChangeKind, MemoryType};
use serde_json::json;
use sqlx::{Postgres, QueryBuilder, Row};
use std::collections::HashMap;
use uuid::Uuid;

/// Outcome of one batch item, in request order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BatchOutcome {
    Written {
        status: WriteStatus,
        id: Uuid,
    },
    /// The item itself failed (e.g. `idempotency_conflict`).
    Failed {
        code: &'static str,
        message: String,
    },
    /// Valid, but not written because an atomic batch was rejected.
    NotWritten,
}

#[derive(Debug, Clone)]
pub struct BatchWrite {
    /// False when an atomic batch was rolled back (nothing written).
    pub committed: bool,
    pub outcomes: Vec<BatchOutcome>,
}

const INSERT_COLS: &str = "INSERT INTO memories AS m (id, tenant_id, agent_id, user_id, \
    memory_type, content, metadata, embedding, embedding_dim, embedding_model, \
    embedding_model_version, source, provenance, confidence, importance, visibility, \
    occurred_at, valid_from, valid_to, expires_at, content_hash, idempotency_key, request_hash, \
    version, created_at, updated_at, fact_entity, fact_attribute, fact_value) ";

fn expiry(n: &NewMemory, ts: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let r = &n.req;
    match (r.expires_at, r.ttl_seconds) {
        (Some(e), _) => Some(e),
        (None, Some(ttl)) => Some(ts + Duration::seconds(ttl)),
        (None, None) if r.memory_type == MemoryType::Working => n
            .default_working_ttl_seconds
            .map(|t| ts + Duration::seconds(t)),
        _ => None,
    }
}

impl Store {
    /// Creates `items` (already validated) in one transaction. With `atomic`, an item
    /// that fails (idempotency conflict) rolls the whole batch back and the result has
    /// `committed: false`; without it, the other items are written. A database error
    /// always fails the whole batch.
    pub async fn create_memories_batch(
        &self,
        ctx: &Ctx,
        items: &[NewMemory],
        atomic: bool,
    ) -> Result<BatchWrite> {
        if !ctx.principal.role.can_write() {
            return Err(StoreError::Forbidden(
                "the reader role cannot create memories".into(),
            ));
        }
        if items.is_empty() {
            return Ok(BatchWrite {
                committed: true,
                outcomes: Vec::new(),
            });
        }
        with_retry(|| self.batch_once(ctx, items, atomic)).await
    }

    async fn batch_once(&self, ctx: &Ctx, items: &[NewMemory], atomic: bool) -> Result<BatchWrite> {
        let p = &ctx.principal;
        let mut tx = self.begin_scoped(p).await?;
        let hashes: Vec<Vec<u8>> = items
            .iter()
            .map(|n| content_hash(n.req.memory_type, &n.req.content))
            .collect();
        let dedup = |n: &NewMemory| n.req.deduplicate.unwrap_or(true);

        // 1. Locks (the lock keys of `create_memory`), in lock-id order.
        let mut lock_keys: Vec<String> = Vec::new();
        for (n, h) in items.iter().zip(&hashes) {
            if let Some(k) = &n.req.idempotency_key {
                lock_keys.push(format!("idem:{}:{}:{k}", p.tenant_id, p.agent_id));
            }
            if dedup(n) {
                lock_keys.push(format!(
                    "dedup:{}:{}:{}",
                    p.tenant_id,
                    p.agent_id,
                    hex::encode(h)
                ));
            }
        }
        if !lock_keys.is_empty() {
            sqlx::query(
                "SELECT count(pg_advisory_xact_lock(l.h)) FROM (SELECT DISTINCT \
                 hashtextextended(k, 0) AS h FROM unnest($1::text[]) AS u(k) ORDER BY 1) l",
            )
            .bind(&lock_keys)
            .execute(&mut *tx)
            .await?;
        }

        let mut outcomes: Vec<Option<BatchOutcome>> = vec![None; items.len()];

        // 2. Exactly-once by idempotency key.
        let keys: Vec<String> = items
            .iter()
            .filter_map(|n| n.req.idempotency_key.clone())
            .collect();
        if !keys.is_empty() {
            let rows = sqlx::query(
                "SELECT m.idempotency_key, m.id, m.request_hash, m.deleted_at IS NOT NULL AS deleted \
                 FROM memories m WHERE m.tenant_id = $1 AND m.agent_id = $2 \
                 AND m.idempotency_key = ANY($3)",
            )
            .bind(p.tenant_id)
            .bind(p.agent_id)
            .bind(&keys)
            .fetch_all(&mut *tx)
            .await?;
            let mut found: HashMap<String, (Uuid, Option<Vec<u8>>, bool)> = HashMap::new();
            for r in &rows {
                found.insert(
                    r.try_get("idempotency_key")?,
                    (
                        r.try_get("id")?,
                        r.try_get("request_hash")?,
                        r.try_get("deleted")?,
                    ),
                );
            }
            for (i, n) in items.iter().enumerate() {
                let Some((id, stored, deleted)) =
                    n.req.idempotency_key.as_ref().and_then(|k| found.get(k))
                else {
                    continue;
                };
                outcomes[i] = Some(if stored.as_deref() != Some(n.request_hash.as_slice()) {
                    BatchOutcome::Failed {
                        code: "idempotency_conflict",
                        message: "idempotency key was already used with a different request body"
                            .into(),
                    }
                } else if *deleted {
                    BatchOutcome::Failed {
                        code: "idempotency_conflict",
                        message: "idempotency key refers to a memory that has since been deleted"
                            .into(),
                    }
                } else {
                    BatchOutcome::Written {
                        status: WriteStatus::IdempotentReplay,
                        id: *id,
                    }
                });
            }
        }
        let failed = outcomes
            .iter()
            .any(|o| matches!(o, Some(BatchOutcome::Failed { .. })));
        if atomic && failed {
            tx.rollback().await?;
            return Ok(BatchWrite {
                committed: false,
                outcomes: outcomes
                    .into_iter()
                    .map(|o| match o {
                        Some(f @ BatchOutcome::Failed { .. }) => f,
                        _ => BatchOutcome::NotWritten,
                    })
                    .collect(),
            });
        }

        // 3. Live duplicates already stored (earliest first, as in `create_memory`).
        let wanted: Vec<usize> = (0..items.len())
            .filter(|&i| outcomes[i].is_none() && dedup(&items[i]))
            .collect();
        let mut existing: HashMap<(MemoryType, Vec<u8>), Uuid> = HashMap::new();
        if !wanted.is_empty() {
            let types: Vec<&str> = wanted
                .iter()
                .map(|&i| items[i].req.memory_type.as_str())
                .collect();
            let hs: Vec<&[u8]> = wanted.iter().map(|&i| hashes[i].as_slice()).collect();
            let rows = sqlx::query(
                "SELECT DISTINCT ON (m.memory_type, m.content_hash) m.memory_type, \
                 m.content_hash, m.id FROM memories m WHERE m.tenant_id = $1 AND m.agent_id = $2 \
                 AND m.deleted_at IS NULL \
                 AND (m.expires_at IS NULL OR m.expires_at > clock_timestamp()) \
                 AND (m.memory_type, m.content_hash) IN \
                   (SELECT * FROM unnest($3::text[], $4::bytea[])) \
                 ORDER BY m.memory_type, m.content_hash, m.created_at, m.id",
            )
            .bind(p.tenant_id)
            .bind(p.agent_id)
            .bind(&types)
            .bind(&hs)
            .fetch_all(&mut *tx)
            .await?;
            for r in &rows {
                let t: String = r.try_get("memory_type")?;
                let t: MemoryType = t
                    .parse()
                    .map_err(|e: String| StoreError::Database(sqlx::Error::Decode(e.into())))?;
                existing.insert((t, r.try_get("content_hash")?), r.try_get("id")?);
            }
        }

        // 4. Decide per item: deduplicated (to a stored or an earlier batch item) or new.
        let ts = db_now(&mut tx, None).await?;
        let mut in_batch: HashMap<(MemoryType, Vec<u8>), Uuid> = HashMap::new();
        let mut to_insert: Vec<(usize, Uuid, Option<DateTime<Utc>>)> = Vec::new();
        let mut events: Vec<AuditEvent> = Vec::new();
        let mut segments: Vec<SegmentRow> = Vec::new();
        for (i, n) in items.iter().enumerate() {
            if outcomes[i].is_some() {
                continue;
            }
            let key = (n.req.memory_type, hashes[i].clone());
            if dedup(n)
                && let Some(id) = existing.get(&key).or_else(|| in_batch.get(&key))
            {
                outcomes[i] = Some(BatchOutcome::Written {
                    status: WriteStatus::Deduplicated,
                    id: *id,
                });
                events.push(
                    AuditEvent::success(ctx, "memory.create", Some(*id))
                        .with_details(json!({ "status": "deduplicated", "batch": true })),
                );
                continue;
            }
            let id = Uuid::now_v7();
            let expires_at = expiry(n, ts);
            if expires_at.is_none_or(|e| e > ts) {
                in_batch.entry(key).or_insert(id);
            }
            outcomes[i] = Some(BatchOutcome::Written {
                status: WriteStatus::Created,
                id,
            });
            to_insert.push((i, id, expires_at));
            let segment_count = n.req.segmentation.as_ref().map(|cfg| {
                let rows = segment_rows(id, &n.req.content, cfg, n.segment_embeddings.as_ref());
                let k = rows.len();
                segments.extend(rows);
                k
            });
            events.push(
                AuditEvent::success(ctx, "memory.create", Some(id)).with_details(json!({
                    "status": "created",
                    "memory_type": n.req.memory_type.as_str(),
                    "has_embedding": n.req.embedding.is_some(),
                    "has_fact": n.req.fact.is_some(),
                    "segments": segment_count,
                    "batch": true,
                })),
            );
        }

        // 5. One multi-row insert, the version rows, the audit rows.
        if !to_insert.is_empty() {
            let mut qb = QueryBuilder::<Postgres>::new(INSERT_COLS);
            qb.push_values(&to_insert, |mut b, (i, id, expires_at)| {
                let n = &items[*i];
                let r = &n.req;
                let fact = r.fact.as_ref().map(persistora_core::Fact::canonical);
                b.push_bind(*id)
                    .push_bind(p.tenant_id)
                    .push_bind(p.agent_id)
                    .push_bind(r.user_id.clone())
                    .push_bind(r.memory_type.as_str())
                    .push_bind(r.content.clone())
                    .push_bind(r.metadata.clone().unwrap_or_else(empty_object))
                    .push_bind(r.embedding.clone().map(pgvector::Vector::from))
                    .push_bind(r.embedding.as_ref().map(|e| e.len() as i32))
                    .push_bind(r.embedding_model.clone())
                    .push_bind(r.embedding_model_version.clone())
                    .push_bind(r.source.clone())
                    .push_bind(r.provenance.clone().unwrap_or_else(empty_object))
                    .push_bind(r.confidence.unwrap_or(1.0))
                    .push_bind(r.importance.unwrap_or(0.5))
                    .push_bind(r.visibility.unwrap_or_default().as_str())
                    .push_bind(r.occurred_at)
                    .push_bind(r.valid_from.unwrap_or(ts))
                    .push_bind(r.valid_to)
                    .push_bind(*expires_at)
                    .push_bind(hashes[*i].clone())
                    .push_bind(r.idempotency_key.clone())
                    .push_bind(r.idempotency_key.as_ref().map(|_| n.request_hash.clone()))
                    .push("1")
                    .push_bind(ts)
                    .push_bind(ts)
                    .push_bind(fact.as_ref().map(|f| f.entity.clone()))
                    .push_bind(fact.as_ref().map(|f| f.attribute.clone()))
                    .push_bind(fact.as_ref().map(|f| f.value.clone()));
            });
            qb.push(
                " ON CONFLICT (tenant_id, agent_id, idempotency_key) \
                 WHERE idempotency_key IS NOT NULL DO NOTHING RETURNING m.id",
            );
            let inserted = qb.build().persistent(false).fetch_all(&mut *tx).await?;
            if inserted.len() != to_insert.len() {
                // Only possible if an idempotency key was inserted concurrently despite the
                // advisory lock; retry the whole batch from scratch.
                return Err(StoreError::Retryable);
            }
            let ids: Vec<Uuid> = to_insert.iter().map(|(_, id, _)| *id).collect();
            sqlx::query(SNAPSHOT_MANY_SQL)
                .bind(ChangeKind::Create.as_str())
                .bind(Some(p.agent_id))
                .bind(None::<&str>)
                .bind(ts)
                .bind(&ids)
                .bind(p.tenant_id)
                .execute(&mut *tx)
                .await?;
            insert_segments(&mut tx, p.tenant_id, &segments, ts).await?;
        }
        audit::write_many(&mut tx, &events).await?;
        tx.commit().await?;
        Ok(BatchWrite {
            committed: true,
            outcomes: outcomes
                .into_iter()
                .map(|o| o.unwrap_or(BatchOutcome::NotWritten))
                .collect(),
        })
    }
}
