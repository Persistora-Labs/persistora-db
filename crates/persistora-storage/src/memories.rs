use crate::audit::{self, AuditEvent};
use crate::rows::{
    CLOSE_CURRENT_VERSION_SQL, MEM_COLS, SNAPSHOT_SQL, VER_COLS, memory_from_row, strip_embedding,
    version_from_row,
};
use crate::segments::{SegmentEmbeddings, insert_segments, replace_segments, segment_rows};
use crate::{Ctx, Isolation, Result, Store, StoreError, with_retry};
use chrono::{DateTime, Duration, Utc};
use persistora_core::api::{
    CreateMemoryRequest, DeleteMemoryResponse, UpdateMemoryRequest, WriteStatus,
};
use persistora_core::validation::content_hash;
use persistora_core::{ChangeKind, Memory, MemoryType, MemoryVersion, Principal, Visibility};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

/// A validated create request, with server-side defaults resolved.
#[derive(Debug, Clone)]
pub struct NewMemory {
    pub req: CreateMemoryRequest,
    /// Hash of the client's original request (for idempotency-key reuse detection).
    pub request_hash: Vec<u8>,
    /// TTL applied when the request has no expiry and the memory type is `working`.
    pub default_working_ttl_seconds: Option<i64>,
    /// Embeddings of the segments of `req.segmentation` (server provider), if any.
    pub segment_embeddings: Option<SegmentEmbeddings>,
}

/// A validated patch. Embedding staleness has already been resolved by the caller.
pub type MemoryPatch = UpdateMemoryRequest;

pub(crate) fn empty_object() -> Value {
    Value::Object(Default::default())
}

/// Current visibility of a memory in the caller's tenant (`None` if it no longer exists,
/// e.g. purged). Soft-deleted memories still have a current row.
async fn current_visibility(
    conn: &mut PgConnection,
    p: &Principal,
    id: Uuid,
) -> Result<Option<Visibility>> {
    let v: Option<String> =
        sqlx::query_scalar("SELECT visibility FROM memories WHERE id = $1 AND tenant_id = $2")
            .bind(id)
            .bind(p.tenant_id)
            .fetch_optional(conn)
            .await?;
    v.map(|s| s.parse().map_err(|_| StoreError::NotFound))
        .transpose()
}

pub(crate) async fn db_now(
    conn: &mut PgConnection,
    at_least: Option<DateTime<Utc>>,
) -> Result<DateTime<Utc>> {
    // Transaction-time timestamps must be monotonic per memory even if the wall clock
    // steps backwards, so never go below the previous version's timestamp.
    let ts: DateTime<Utc> = sqlx::query_scalar("SELECT GREATEST(clock_timestamp(), $1)")
        .bind(at_least)
        .fetch_one(conn)
        .await?;
    Ok(ts)
}

pub(crate) async fn lock_key(conn: &mut PgConnection, key: &str) -> Result<()> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(key)
        .execute(conn)
        .await?;
    Ok(())
}

/// Closes the current version of memory `id` of tenant `tenant_id` and records the
/// `memories` row as its next version. Both statements filter by tenant explicitly
/// (AGENTS.md invariant 2), although every caller has already loaded the memory under
/// the same tenant in this transaction.
pub(crate) async fn snapshot(
    conn: &mut PgConnection,
    id: Uuid,
    tenant_id: Uuid,
    kind: ChangeKind,
    by: Option<Uuid>,
    reason: Option<&str>,
    ts: DateTime<Utc>,
) -> Result<()> {
    sqlx::query(CLOSE_CURRENT_VERSION_SQL)
        .bind(ts)
        .bind(id)
        .bind(tenant_id)
        .execute(&mut *conn)
        .await?;
    sqlx::query(SNAPSHOT_SQL)
        .bind(kind.as_str())
        .bind(by)
        .bind(reason)
        .bind(ts)
        .bind(id)
        .bind(tenant_id)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// A superseded memory must stay ended no later than its successor became valid;
/// otherwise an edit could silently make two contradictory facts current again.
/// (Supersession is undone only by a new, explicit statement, not by an edit.)
pub(crate) async fn check_superseded_validity(
    conn: &mut PgConnection,
    tenant_id: Uuid,
    id: Uuid,
    new_from: DateTime<Utc>,
    new_to: Option<DateTime<Utc>>,
) -> Result<()> {
    let successor_from: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT s.valid_from FROM memory_relations r JOIN memories s          ON s.tenant_id = r.tenant_id AND s.id = r.source_id          WHERE r.tenant_id = $1 AND r.target_id = $2 AND r.relation_type = 'supersedes'",
    )
    .bind(tenant_id)
    .bind(id)
    .fetch_optional(conn)
    .await?;
    if let Some(succ) = successor_from
        && (new_to.is_none_or(|t| t > succ) || new_from >= succ)
    {
        return Err(StoreError::Conflict {
            code: "superseded_validity",
            message: format!(
                "this memory is superseded; its validity must end no later than                  {} (when its successor became valid)",
                succ.to_rfc3339()
            ),
        });
    }
    Ok(())
}

async fn find_by_idempotency_key(
    conn: &mut PgConnection,
    p: &Principal,
    key: &str,
) -> Result<Option<(Memory, Option<Vec<u8>>)>> {
    let row = sqlx::query(sql!(
        "SELECT {MEM_COLS}, m.request_hash FROM memories m \
         WHERE m.tenant_id = $1 AND m.agent_id = $2 AND m.idempotency_key = $3"
    ))
    .bind(p.tenant_id)
    .bind(p.agent_id)
    .bind(key)
    .fetch_optional(conn)
    .await?;
    match row {
        None => Ok(None),
        Some(r) => Ok(Some((memory_from_row(&r)?, r.try_get("request_hash")?))),
    }
}

fn replay_or_conflict(
    found: (Memory, Option<Vec<u8>>),
    request_hash: &[u8],
) -> Result<(WriteStatus, Memory)> {
    let (memory, stored) = found;
    if stored.as_deref() != Some(request_hash) {
        return Err(StoreError::Conflict {
            code: "idempotency_conflict",
            message: "idempotency key was already used with a different request body".into(),
        });
    }
    if memory.deleted_at.is_some() {
        return Err(StoreError::Conflict {
            code: "idempotency_conflict",
            message: "idempotency key refers to a memory that has since been deleted".into(),
        });
    }
    Ok((WriteStatus::IdempotentReplay, memory))
}

impl Store {
    pub async fn create_memory(&self, ctx: &Ctx, new: NewMemory) -> Result<(WriteStatus, Memory)> {
        let p = &ctx.principal;
        if !p.role.can_write() {
            return Err(StoreError::Forbidden(
                "the reader role cannot create memories".into(),
            ));
        }
        let r = &new.req;
        let mut tx = self.begin_scoped(p).await?;

        // 1. Exactly-once by idempotency key (serialized per key).
        if let Some(k) = &r.idempotency_key {
            lock_key(&mut tx, &format!("idem:{}:{}:{k}", p.tenant_id, p.agent_id)).await?;
            if let Some(found) = find_by_idempotency_key(&mut tx, p, k).await? {
                let out = replay_or_conflict(found, &new.request_hash)?;
                tx.commit().await?;
                return Ok((out.0, strip_embedding(out.1, false)));
            }
        }

        // 2. Deduplication of identical live content (serialized per content hash).
        let hash = content_hash(r.memory_type, &r.content);
        let dedup = r.deduplicate.unwrap_or(true);
        if dedup {
            lock_key(
                &mut tx,
                &format!(
                    "dedup:{}:{}:{}",
                    p.tenant_id,
                    p.agent_id,
                    hex::encode(&hash)
                ),
            )
            .await?;
            let existing = sqlx::query(sql!(
                "SELECT {MEM_COLS} FROM memories m WHERE m.tenant_id = $1 AND m.agent_id = $2 \
                 AND m.memory_type = $3 AND m.content_hash = $4 AND m.deleted_at IS NULL \
                 AND (m.expires_at IS NULL OR m.expires_at > clock_timestamp()) \
                 ORDER BY m.created_at LIMIT 1"
            ))
            .bind(p.tenant_id)
            .bind(p.agent_id)
            .bind(r.memory_type.as_str())
            .bind(&hash)
            .fetch_optional(&mut *tx)
            .await?;
            if let Some(row) = existing {
                let m = memory_from_row(&row)?;
                audit::write(
                    &mut tx,
                    &AuditEvent::success(ctx, "memory.create", Some(m.id))
                        .with_details(json!({ "status": "deduplicated" })),
                )
                .await?;
                tx.commit().await?;
                return Ok((WriteStatus::Deduplicated, strip_embedding(m, false)));
            }
        }

        // 3. Insert.
        let ts = db_now(&mut tx, None).await?;
        let expires_at = match (r.expires_at, r.ttl_seconds) {
            (Some(e), _) => Some(e),
            (None, Some(ttl)) => Some(ts + Duration::seconds(ttl)),
            (None, None) if r.memory_type == MemoryType::Working => new
                .default_working_ttl_seconds
                .map(|t| ts + Duration::seconds(t)),
            _ => None,
        };
        let embedding = r.embedding.clone().map(pgvector::Vector::from);
        let dim = r.embedding.as_ref().map(|e| e.len() as i32);
        let id = Uuid::now_v7();
        let fact = r.fact.as_ref().map(persistora_core::Fact::canonical);
        let row = sqlx::query(sql!(
            "INSERT INTO memories AS m (id, tenant_id, agent_id, user_id, memory_type, content, \
             metadata, embedding, embedding_dim, embedding_model, embedding_model_version, source, \
             provenance, confidence, importance, visibility, occurred_at, valid_from, valid_to, \
             expires_at, content_hash, idempotency_key, request_hash, version, created_at, \
             updated_at, fact_entity, fact_attribute, fact_value) VALUES ($1, $2, $3, $4, $5, \
             $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21, $22, \
             $23, 1, $24, $24, $25, $26, $27) \
             ON CONFLICT (tenant_id, agent_id, idempotency_key) \
             WHERE idempotency_key IS NOT NULL DO NOTHING RETURNING {MEM_COLS}"
        ))
        .bind(id)
        .bind(p.tenant_id)
        .bind(p.agent_id)
        .bind(&r.user_id)
        .bind(r.memory_type.as_str())
        .bind(&r.content)
        .bind(r.metadata.clone().unwrap_or_else(empty_object))
        .bind(embedding)
        .bind(dim)
        .bind(&r.embedding_model)
        .bind(&r.embedding_model_version)
        .bind(&r.source)
        .bind(r.provenance.clone().unwrap_or_else(empty_object))
        .bind(r.confidence.unwrap_or(1.0))
        .bind(r.importance.unwrap_or(0.5))
        .bind(r.visibility.unwrap_or_default().as_str())
        .bind(r.occurred_at)
        .bind(r.valid_from.unwrap_or(ts))
        .bind(r.valid_to)
        .bind(expires_at)
        .bind(&hash)
        .bind(&r.idempotency_key)
        .bind(r.idempotency_key.as_ref().map(|_| new.request_hash.clone()))
        .bind(ts)
        .bind(fact.as_ref().map(|f| f.entity.clone()))
        .bind(fact.as_ref().map(|f| f.attribute.clone()))
        .bind(fact.as_ref().map(|f| f.value.clone()))
        .fetch_optional(&mut *tx)
        .await?;

        let Some(row) = row else {
            // Lost a race on the idempotency key (only possible without the advisory lock).
            let key = r.idempotency_key.as_deref().unwrap_or_default();
            let found = find_by_idempotency_key(&mut tx, p, key)
                .await?
                .ok_or(StoreError::NotFound)?;
            let out = replay_or_conflict(found, &new.request_hash)?;
            tx.commit().await?;
            return Ok(out);
        };
        let memory = memory_from_row(&row)?;
        snapshot(
            &mut tx,
            id,
            p.tenant_id,
            ChangeKind::Create,
            Some(p.agent_id),
            None,
            ts,
        )
        .await?;
        let segments = match &r.segmentation {
            Some(cfg) => {
                let rows = segment_rows(id, &r.content, cfg, new.segment_embeddings.as_ref());
                insert_segments(&mut tx, p.tenant_id, &rows, ts).await?;
                Some(rows.len())
            }
            None => None,
        };
        audit::write(
            &mut tx,
            &AuditEvent::success(ctx, "memory.create", Some(id)).with_details(json!({
                "status": "created",
                "memory_type": r.memory_type.as_str(),
                "has_embedding": r.embedding.is_some(),
                "has_fact": fact.is_some(),
                "segments": segments,
            })),
        )
        .await?;
        tx.commit().await?;
        Ok((WriteStatus::Created, strip_embedding(memory, false)))
    }

    /// Current state, or the state recorded at `as_of` (transaction time).
    pub async fn get_memory(
        &self,
        ctx: &Ctx,
        id: Uuid,
        as_of: Option<DateTime<Utc>>,
        include_embedding: bool,
    ) -> Result<Memory> {
        with_retry(|| self.get_memory_once(ctx, id, as_of, include_embedding)).await
    }

    async fn get_memory_once(
        &self,
        ctx: &Ctx,
        id: Uuid,
        as_of: Option<DateTime<Utc>>,
        include_embedding: bool,
    ) -> Result<Memory> {
        let p = &ctx.principal;
        // One snapshot for the version row and the current-visibility check.
        let mut tx = self.begin_scoped_with(p, Isolation::RepeatableRead).await?;
        let memory = match as_of {
            None => {
                let row = sqlx::query(sql!(
                    "SELECT {MEM_COLS} FROM memories m WHERE m.id = $1 AND m.tenant_id = $2 \
                     AND m.deleted_at IS NULL \
                     AND (m.expires_at IS NULL OR m.expires_at > clock_timestamp())"
                ))
                .bind(id)
                .bind(p.tenant_id)
                .fetch_optional(&mut *tx)
                .await?
                .ok_or(StoreError::NotFound)?;
                memory_from_row(&row)?
            }
            Some(t) => {
                let row = sqlx::query(sql!(
                    "SELECT {VER_COLS} FROM memory_versions m WHERE m.memory_id = $1 \
                     AND m.tenant_id = $2 AND m.recorded_at <= $3 \
                     AND (m.superseded_at IS NULL OR m.superseded_at > $3)"
                ))
                .bind(id)
                .bind(p.tenant_id)
                .bind(t)
                .fetch_optional(&mut *tx)
                .await?
                .ok_or(StoreError::NotFound)?;
                let v = version_from_row(&row)?;
                let expired = v.memory.expires_at.is_some_and(|e| e <= t);
                if !v.change_kind.is_live() || expired {
                    return Err(StoreError::NotFound);
                }
                // Historical reads also honour the memory's CURRENT visibility, so
                // making a memory private revokes peers' access to its past versions.
                let current = current_visibility(&mut tx, p, id).await?;
                if !p.can_read_version(v.memory.agent_id, v.memory.visibility, current) {
                    return Err(StoreError::NotFound);
                }
                v.memory
            }
        };
        // Do not reveal existence of memories the caller cannot read.
        if !p.can_read(memory.agent_id, memory.visibility) {
            return Err(StoreError::NotFound);
        }
        if self.audit_reads() {
            audit::write(
                &mut tx,
                &AuditEvent::success(ctx, "memory.read", Some(id))
                    .with_details(json!({ "as_of": as_of })),
            )
            .await?;
        }
        tx.commit().await?;
        Ok(strip_embedding(memory, include_embedding))
    }

    pub async fn update_memory(&self, ctx: &Ctx, id: Uuid, patch: &MemoryPatch) -> Result<Memory> {
        self.update_memory_with_segments(ctx, id, patch, None).await
    }

    /// [`Store::update_memory`]; when the content changes, a segmented memory's segments
    /// are re-cut from the new content in the same transaction, with `segment_embeddings`
    /// if they match the new segmentation (otherwise without embeddings).
    pub async fn update_memory_with_segments(
        &self,
        ctx: &Ctx,
        id: Uuid,
        patch: &MemoryPatch,
        segment_embeddings: Option<&SegmentEmbeddings>,
    ) -> Result<Memory> {
        let p = &ctx.principal;
        let mut tx = self.begin_scoped(p).await?;
        let row = sqlx::query(sql!(
            "SELECT {MEM_COLS} FROM memories m WHERE m.id = $1 AND m.tenant_id = $2 \
             AND m.deleted_at IS NULL FOR UPDATE"
        ))
        .bind(id)
        .bind(p.tenant_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(StoreError::NotFound)?;
        let cur = memory_from_row(&row)?;
        if !p.can_read(cur.agent_id, cur.visibility) {
            return Err(StoreError::NotFound);
        }
        if !p.can_modify(cur.agent_id) {
            return Err(StoreError::Forbidden(
                "only the owning agent or an admin may modify this memory".into(),
            ));
        }
        if let Some(v) = patch.expected_version
            && v != cur.version
        {
            return Err(StoreError::Conflict {
                code: "version_conflict",
                message: format!(
                    "expected version {v} but current version is {}",
                    cur.version
                ),
            });
        }

        // A superseded memory must stay ended no later than its successor became valid;
        // otherwise a PATCH could silently make two contradictory facts current again.
        // (Supersession is undone only by a new, explicit statement, not by an edit.)
        if patch.valid_to.is_some() || patch.valid_from.is_some() {
            check_superseded_validity(
                &mut tx,
                p.tenant_id,
                id,
                patch.valid_from.unwrap_or(cur.valid_from),
                patch.valid_to.unwrap_or(cur.valid_to),
            )
            .await?;
        }

        let content = patch.content.clone().unwrap_or_else(|| cur.content.clone());
        let content_changed = content != cur.content;
        let (embedding, embedding_model, embedding_model_version) = match &patch.embedding {
            // Never keep an embedding that no longer describes the content.
            None if content_changed => (None, None, None),
            None => (
                cur.embedding.clone(),
                cur.embedding_model.clone(),
                cur.embedding_model_version.clone(),
            ),
            Some(None) => (None, None, None),
            Some(Some(v)) => (
                Some(v.clone()),
                patch.embedding_model.clone(),
                patch.embedding_model_version.clone(),
            ),
        };
        let dim = embedding.as_ref().map(|e| e.len() as i32);
        let ts = db_now(&mut tx, Some(cur.updated_at)).await?;
        let hash = content_hash(cur.memory_type, &content);
        let visibility: Visibility = patch.visibility.unwrap_or(cur.visibility);
        let fact = match &patch.fact {
            None => cur.fact.clone(),
            Some(f) => f.as_ref().map(persistora_core::Fact::canonical),
        };

        let row = sqlx::query(sql!(
            "UPDATE memories AS m SET content = $3, metadata = $4, embedding = $5, \
             embedding_dim = $6, embedding_model = $7, embedding_model_version = $8, source = $9, \
             provenance = $10, confidence = $11, importance = $12, visibility = $13, \
             occurred_at = $14, valid_from = $15, valid_to = $16, expires_at = $17, \
             content_hash = $18, version = m.version + 1, updated_at = $19, \
             fact_entity = $20, fact_attribute = $21, fact_value = $22 \
             WHERE m.id = $1 AND m.tenant_id = $2 RETURNING {MEM_COLS}"
        ))
        .bind(id)
        .bind(p.tenant_id)
        .bind(&content)
        .bind(
            patch
                .metadata
                .clone()
                .unwrap_or_else(|| cur.metadata.clone()),
        )
        .bind(embedding.map(pgvector::Vector::from))
        .bind(dim)
        .bind(embedding_model)
        .bind(embedding_model_version)
        .bind(patch.source.clone().unwrap_or_else(|| cur.source.clone()))
        .bind(
            patch
                .provenance
                .clone()
                .unwrap_or_else(|| cur.provenance.clone()),
        )
        .bind(patch.confidence.unwrap_or(cur.confidence))
        .bind(patch.importance.unwrap_or(cur.importance))
        .bind(visibility.as_str())
        .bind(patch.occurred_at.unwrap_or(cur.occurred_at))
        .bind(patch.valid_from.unwrap_or(cur.valid_from))
        .bind(patch.valid_to.unwrap_or(cur.valid_to))
        .bind(patch.expires_at.unwrap_or(cur.expires_at))
        .bind(&hash)
        .bind(ts)
        .bind(fact.as_ref().map(|f| f.entity.clone()))
        .bind(fact.as_ref().map(|f| f.attribute.clone()))
        .bind(fact.as_ref().map(|f| f.value.clone()))
        .fetch_one(&mut *tx)
        .await?;
        let updated = memory_from_row(&row)?;
        snapshot(
            &mut tx,
            id,
            p.tenant_id,
            ChangeKind::Update,
            Some(p.agent_id),
            patch.change_reason.as_deref(),
            ts,
        )
        .await?;
        let segments = if content_changed {
            replace_segments(&mut tx, p.tenant_id, id, &content, segment_embeddings, ts).await?
        } else {
            None
        };
        audit::write(
            &mut tx,
            &AuditEvent::success(ctx, "memory.update", Some(id)).with_details(json!({
                "version": updated.version,
                "content_changed": patch.content.is_some(),
                "segments": segments,
            })),
        )
        .await?;
        tx.commit().await?;
        Ok(strip_embedding(updated, false))
    }

    pub async fn delete_memory(
        &self,
        ctx: &Ctx,
        id: Uuid,
        purge: bool,
    ) -> Result<DeleteMemoryResponse> {
        let p = &ctx.principal;
        if purge && !p.role.is_admin() {
            return Err(StoreError::Forbidden(
                "purge requires the admin role".into(),
            ));
        }
        let mut tx = self.begin_scoped(p).await?;
        let deleted_filter = if purge {
            ""
        } else {
            "AND m.deleted_at IS NULL"
        };
        let row = sqlx::query(sql!(
            "SELECT {MEM_COLS} FROM memories m WHERE m.id = $1 AND m.tenant_id = $2 \
             {deleted_filter} FOR UPDATE"
        ))
        .bind(id)
        .bind(p.tenant_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(StoreError::NotFound)?;
        let cur = memory_from_row(&row)?;
        if !p.can_read(cur.agent_id, cur.visibility) {
            return Err(StoreError::NotFound);
        }
        if !p.can_modify(cur.agent_id) {
            return Err(StoreError::Forbidden(
                "only the owning agent or an admin may delete this memory".into(),
            ));
        }

        let resp = if purge {
            sqlx::query("DELETE FROM memory_versions WHERE memory_id = $1 AND tenant_id = $2")
                .bind(id)
                .bind(p.tenant_id)
                .execute(&mut *tx)
                .await?;
            sqlx::query("DELETE FROM memories WHERE id = $1 AND tenant_id = $2")
                .bind(id)
                .bind(p.tenant_id)
                .execute(&mut *tx)
                .await?;
            audit::write(&mut tx, &AuditEvent::success(ctx, "memory.purge", Some(id))).await?;
            DeleteMemoryResponse {
                id,
                purged: true,
                version: None,
            }
        } else {
            let ts = db_now(&mut tx, Some(cur.updated_at)).await?;
            let version: i32 = sqlx::query_scalar(
                "UPDATE memories SET deleted_at = $3, updated_at = $3, version = version + 1 \
                 WHERE id = $1 AND tenant_id = $2 RETURNING version",
            )
            .bind(id)
            .bind(p.tenant_id)
            .bind(ts)
            .fetch_one(&mut *tx)
            .await?;
            snapshot(
                &mut tx,
                id,
                p.tenant_id,
                ChangeKind::Delete,
                Some(p.agent_id),
                None,
                ts,
            )
            .await?;
            audit::write(
                &mut tx,
                &AuditEvent::success(ctx, "memory.delete", Some(id)),
            )
            .await?;
            DeleteMemoryResponse {
                id,
                purged: false,
                version: Some(version),
            }
        };
        tx.commit().await?;
        Ok(resp)
    }

    /// Version history with cursor pagination (ascending version order).
    pub async fn list_versions(
        &self,
        ctx: &Ctx,
        id: Uuid,
        limit: u32,
        after_version: Option<i32>,
    ) -> Result<(Vec<MemoryVersion>, Option<i32>)> {
        with_retry(|| self.list_versions_once(ctx, id, limit, after_version)).await
    }

    async fn list_versions_once(
        &self,
        ctx: &Ctx,
        id: Uuid,
        limit: u32,
        after_version: Option<i32>,
    ) -> Result<(Vec<MemoryVersion>, Option<i32>)> {
        let p = &ctx.principal;
        // One snapshot for the authorization check and the version rows.
        let mut tx = self.begin_scoped_with(p, Isolation::RepeatableRead).await?;
        let owner = sqlx::query(
            "SELECT agent_id, visibility FROM memories WHERE id = $1 AND tenant_id = $2",
        )
        .bind(id)
        .bind(p.tenant_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(StoreError::NotFound)?;
        let agent_id: Uuid = owner.try_get("agent_id")?;
        let vis: String = owner.try_get("visibility")?;
        let vis: Visibility = vis.parse().map_err(|_| StoreError::NotFound)?;
        if !p.can_read(agent_id, vis) {
            return Err(StoreError::NotFound);
        }
        // Peers (not owner, not admin) see only versions that were tenant-visible when
        // recorded; versions recorded while private are never disclosed retroactively.
        // (Current visibility is `tenant` here, or `can_read` above would have failed.)
        let all_versions = p.role.is_admin() || agent_id == p.agent_id;
        let limit = limit.clamp(1, 100);
        let rows = sqlx::query(sql!(
            "SELECT {VER_COLS} FROM memory_versions m WHERE m.memory_id = $1 AND m.tenant_id = $2 \
             AND m.version > $3 AND ($5 OR m.visibility = 'tenant') ORDER BY m.version LIMIT $4"
        ))
        .bind(id)
        .bind(p.tenant_id)
        .bind(after_version.unwrap_or(0))
        .bind(i64::from(limit) + 1)
        .bind(all_versions)
        .fetch_all(&mut *tx)
        .await?;
        let mut versions = rows
            .iter()
            .map(version_from_row)
            .collect::<Result<Vec<_>>>()?;
        let next = if versions.len() > limit as usize {
            versions.truncate(limit as usize);
            versions.last().map(|v| v.version)
        } else {
            None
        };
        for v in &mut versions {
            v.memory.embedding = None;
        }
        if self.audit_reads() {
            audit::write(
                &mut tx,
                &AuditEvent::success(ctx, "memory.versions", Some(id))
                    .with_details(json!({ "count": versions.len() })),
            )
            .await?;
        }
        tx.commit().await?;
        Ok((versions, next))
    }

    /// Tombstone memories whose `expires_at` has passed, up to `batch` in total.
    /// Returns the number expired. Runs tenant by tenant inside tenant-scoped
    /// transactions, so row-level security applies to the reaper as well.
    pub async fn expire_due(&self, batch: i64) -> Result<u64> {
        let tenants: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM tenants ORDER BY id")
            .fetch_all(&self.pool)
            .await?;
        let mut total = 0u64;
        for tenant_id in tenants {
            let remaining = batch - total as i64;
            if remaining <= 0 {
                break;
            }
            total += self.expire_due_for_tenant(tenant_id, remaining).await?;
        }
        Ok(total)
    }

    async fn expire_due_for_tenant(&self, tenant_id: Uuid, batch: i64) -> Result<u64> {
        let mut tx = self.begin_tenant_maintenance(tenant_id).await?;
        let rows = sqlx::query(
            "SELECT id, tenant_id, updated_at FROM memories WHERE tenant_id = $2 \
             AND deleted_at IS NULL AND expires_at <= clock_timestamp() \
             ORDER BY expires_at LIMIT $1 FOR UPDATE SKIP LOCKED",
        )
        .bind(batch)
        .bind(tenant_id)
        .fetch_all(&mut *tx)
        .await?;
        let mut n = 0u64;
        for r in &rows {
            let id: Uuid = r.try_get("id")?;
            let tenant_id: Uuid = r.try_get("tenant_id")?;
            let prev: DateTime<Utc> = r.try_get("updated_at")?;
            let ts = db_now(&mut tx, Some(prev)).await?;
            sqlx::query(
                "UPDATE memories SET deleted_at = $2, updated_at = $2, version = version + 1 \
                 WHERE id = $1 AND tenant_id = $3",
            )
            .bind(id)
            .bind(ts)
            .bind(tenant_id)
            .execute(&mut *tx)
            .await?;
            snapshot(
                &mut tx,
                id,
                tenant_id,
                ChangeKind::Expire,
                None,
                Some("expired"),
                ts,
            )
            .await?;
            audit::write(
                &mut tx,
                &AuditEvent {
                    tenant_id: Some(tenant_id),
                    agent_id: None,
                    action: "memory.expire",
                    resource_type: Some("memory"),
                    resource_id: Some(id),
                    outcome: "success",
                    request_id: None,
                    details: empty_object(),
                },
            )
            .await?;
            n += 1;
        }
        tx.commit().await?;
        Ok(n)
    }
}
