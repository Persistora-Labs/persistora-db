//! Read-only listings and statistics for operators and Persistora Studio:
//! `GET /v1/memories`, `GET /v1/stats` and `GET /v1/audit`.
//!
//! Authorization rules:
//! - memories are filtered by the same predicate as every other read (admin: tenant;
//!   others: own + tenant-visible), inside SQL, so unreadable rows are never counted;
//! - counts that involve two memories (relationships, supersession) require **both**
//!   to be live and readable, so a count never reveals an unreadable memory;
//! - version counts follow `Principal::can_read_version`;
//! - agent counts are admin-only; audit rows are the tenant's for admins and the
//!   caller's own otherwise (`audit_events` has no RLS: tenant pre-auth rows have a
//!   NULL tenant, so the explicit `tenant_id` filter is what scopes it).
//!
//! Each call runs in one `REPEATABLE READ` snapshot with one bound `now`.

use crate::audit::{self, AuditEvent};
use crate::memories::db_now;
use crate::rows::memory_from_row;
use crate::{Ctx, Isolation, Result, Store, StoreError, with_retry};
use chrono::{DateTime, Duration, Utc};
use persistora_core::api::{
    AgentCounts, AuditCounts, AuditOutcome, AuditRecord, ListAuditParams, MemoryStats,
    MemoryTypeCounts, ReadScope, RelationCounts, StatsResponse,
};
use persistora_core::validation::MemoryListQuery;
use persistora_core::{Memory, Principal};
use serde_json::json;
use sqlx::{Postgres, QueryBuilder, Row};

/// `memories` columns (alias `m`) without the embedding, for listings.
const MEM_COLS_NO_EMBEDDING: &str = "m.id, m.tenant_id, m.agent_id, m.user_id, m.memory_type, \
    m.content, m.metadata, NULL::vector AS embedding, m.embedding_dim, m.embedding_model, \
    m.embedding_model_version, m.source, m.provenance, m.confidence, m.importance, \
    m.visibility, m.occurred_at, m.valid_from, m.valid_to, m.expires_at, m.version, \
    m.created_at, m.updated_at, m.deleted_at, m.fact_entity, m.fact_attribute, m.fact_value";

/// Live (alias given) at bound `$now` and readable by the principal. Binds, in order:
/// `now`, `is_admin`, `agent_id`.
pub(crate) fn push_live_readable(
    qb: &mut QueryBuilder<Postgres>,
    alias: &str,
    p: &Principal,
    now: DateTime<Utc>,
) {
    // `alias` is a compile-time constant at every call site ("m", "s", "t").
    qb.push(format!(
        " AND {alias}.deleted_at IS NULL AND ({alias}.expires_at IS NULL OR {alias}.expires_at > "
    ))
    .push_bind(now)
    .push(") AND (")
    .push_bind(p.role.is_admin())
    .push(format!(" OR {alias}.agent_id = "))
    .push_bind(p.agent_id)
    .push(format!(" OR {alias}.visibility = 'tenant')"));
}

fn scope_of(p: &Principal) -> ReadScope {
    if p.role.is_admin() {
        ReadScope::Tenant
    } else {
        ReadScope::Readable
    }
}

impl Store {
    /// The caller's readable, live memories, newest first, keyset-paginated on
    /// (`created_at`, `id`). Returns the page and the last row's key when more remain.
    pub async fn list_memories(
        &self,
        ctx: &Ctx,
        q: &MemoryListQuery,
    ) -> Result<(Vec<Memory>, Option<(DateTime<Utc>, uuid::Uuid)>)> {
        with_retry(|| self.list_memories_once(ctx, q)).await
    }

    async fn list_memories_once(
        &self,
        ctx: &Ctx,
        q: &MemoryListQuery,
    ) -> Result<(Vec<Memory>, Option<(DateTime<Utc>, uuid::Uuid)>)> {
        let p = &ctx.principal;
        let mut tx = self.begin_scoped_with(p, Isolation::RepeatableRead).await?;
        let now = db_now(&mut tx, None).await?;
        let mut qb = QueryBuilder::<Postgres>::new(format!(
            "SELECT {MEM_COLS_NO_EMBEDDING} FROM memories m WHERE m.tenant_id = "
        ));
        qb.push_bind(p.tenant_id);
        push_live_readable(&mut qb, "m", p, now);
        if let Some((at, id)) = q.after {
            qb.push(" AND (m.created_at, m.id) < (")
                .push_bind(at)
                .push(", ")
                .push_bind(id)
                .push(")");
        }
        if let Some(t) = q.memory_type {
            qb.push(" AND m.memory_type = ").push_bind(t.as_str());
        }
        if let Some(owner) = q.owner {
            qb.push(" AND m.agent_id = ").push_bind(owner);
        }
        match q.has_fact {
            Some(true) => {
                qb.push(" AND m.fact_entity IS NOT NULL");
            }
            Some(false) => {
                qb.push(" AND m.fact_entity IS NULL");
            }
            None => {}
        }
        // Case-insensitive and trimmed, like search and conflict detection (one fact key
        // everywhere), which also lets the filter use `memories_fact_key`.
        if let Some(e) = &q.fact_entity {
            qb.push(" AND lower(m.fact_entity) = lower(")
                .push_bind(e.trim().to_string())
                .push(")");
        }
        if let Some(a) = &q.fact_attribute {
            qb.push(" AND lower(m.fact_attribute) = lower(")
                .push_bind(a.trim().to_string())
                .push(")");
        }
        qb.push(" ORDER BY m.created_at DESC, m.id DESC LIMIT ")
            .push_bind(i64::from(q.limit) + 1);
        let rows = qb.build().fetch_all(&mut *tx).await?;
        let mut memories = rows
            .iter()
            .map(memory_from_row)
            .collect::<Result<Vec<_>>>()?;
        let next = if memories.len() > q.limit as usize {
            memories.truncate(q.limit as usize);
            memories.last().map(|m| (m.created_at, m.id))
        } else {
            None
        };
        if self.audit_reads() {
            audit::write(
                &mut tx,
                &AuditEvent::success(ctx, "memory.list", None)
                    .with_details(json!({ "count": memories.len() })),
            )
            .await?;
        }
        tx.commit().await?;
        Ok((memories, next))
    }

    /// Authorization-aware counts in one snapshot. See the module docs.
    pub async fn stats(&self, ctx: &Ctx) -> Result<StatsResponse> {
        with_retry(|| self.stats_once(ctx)).await
    }

    async fn stats_once(&self, ctx: &Ctx) -> Result<StatsResponse> {
        let p = &ctx.principal;
        let mut tx = self.begin_scoped_with(p, Isolation::RepeatableRead).await?;
        let now = db_now(&mut tx, None).await?;

        // Memories. `superseded` requires a live, readable successor.
        let mut qb = QueryBuilder::<Postgres>::new(
            "SELECT count(*) AS live, \
             count(*) FILTER (WHERE m.memory_type = 'episodic') AS episodic, \
             count(*) FILTER (WHERE m.memory_type = 'semantic') AS semantic, \
             count(*) FILTER (WHERE m.memory_type = 'procedural') AS procedural, \
             count(*) FILTER (WHERE m.memory_type = 'working') AS working, \
             count(*) FILTER (WHERE m.visibility = 'private') AS private, \
             count(*) FILTER (WHERE m.visibility = 'tenant') AS tenant_visible, \
             count(*) FILTER (WHERE m.fact_entity IS NOT NULL) AS with_fact, \
             count(*) FILTER (WHERE m.embedding IS NOT NULL) AS with_embedding, \
             count(*) FILTER (WHERE m.valid_to IS NOT NULL AND m.valid_to <= ",
        );
        qb.push_bind(now)
            .push(") AS no_longer_valid, count(*) FILTER (WHERE m.expires_at IS NOT NULL AND m.expires_at <= ")
            .push_bind(now + Duration::hours(24))
            .push(
                ") AS expiring_24h, count(*) FILTER (WHERE EXISTS (SELECT 1 FROM memory_relations r \
                 JOIN memories s ON s.tenant_id = r.tenant_id AND s.id = r.source_id \
                 WHERE r.tenant_id = m.tenant_id AND r.target_id = m.id \
                 AND r.relation_type = 'supersedes'",
            );
        push_live_readable(&mut qb, "s", p, now);
        qb.push(")) AS superseded FROM memories m WHERE m.tenant_id = ")
            .push_bind(p.tenant_id);
        push_live_readable(&mut qb, "m", p, now);
        let r = qb.build().fetch_one(&mut *tx).await?;
        let memories = MemoryStats {
            live: r.try_get("live")?,
            by_type: MemoryTypeCounts {
                episodic: r.try_get("episodic")?,
                semantic: r.try_get("semantic")?,
                procedural: r.try_get("procedural")?,
                working: r.try_get("working")?,
            },
            private: r.try_get("private")?,
            tenant_visible: r.try_get("tenant_visible")?,
            with_fact: r.try_get("with_fact")?,
            with_embedding: r.try_get("with_embedding")?,
            superseded: r.try_get("superseded")?,
            no_longer_valid: r.try_get("no_longer_valid")?,
            expiring_24h: r.try_get("expiring_24h")?,
        };

        // Versions of live, readable memories that the caller may read
        // (`Principal::can_read_version`: admin/owner all; peers only versions that were
        // tenant-visible when recorded, and the memory must be tenant-visible now).
        let versions: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM memory_versions v \
             JOIN memories m ON m.tenant_id = v.tenant_id AND m.id = v.memory_id \
             WHERE v.tenant_id = $1 AND m.deleted_at IS NULL \
             AND (m.expires_at IS NULL OR m.expires_at > $2) \
             AND ($3 OR m.agent_id = $4 OR (m.visibility = 'tenant' AND v.visibility = 'tenant'))",
        )
        .bind(p.tenant_id)
        .bind(now)
        .bind(p.role.is_admin())
        .bind(p.agent_id)
        .fetch_one(&mut *tx)
        .await?;

        // Relationships whose both endpoints are live and readable.
        let mut qb = QueryBuilder::<Postgres>::new(
            "SELECT r.relation_type, count(*) AS n FROM memory_relations r \
             JOIN memories s ON s.tenant_id = r.tenant_id AND s.id = r.source_id \
             JOIN memories t ON t.tenant_id = r.tenant_id AND t.id = r.target_id \
             WHERE r.tenant_id = ",
        );
        qb.push_bind(p.tenant_id);
        push_live_readable(&mut qb, "s", p, now);
        push_live_readable(&mut qb, "t", p, now);
        qb.push(" GROUP BY r.relation_type");
        let mut relations = RelationCounts::default();
        for row in qb.build().fetch_all(&mut *tx).await? {
            let t: String = row.try_get("relation_type")?;
            let n: i64 = row.try_get("n")?;
            match t.as_str() {
                "supersedes" => relations.supersedes = n,
                "derived_from" => relations.derived_from = n,
                "duplicate_of" => relations.duplicate_of = n,
                "contradicts" => relations.contradicts = n,
                "supports" => relations.supports = n,
                "related_to" => relations.related_to = n,
                _ => {}
            }
        }

        let agents = if p.role.is_admin() {
            let r = sqlx::query(
                "SELECT count(*) AS total, \
                 count(*) FILTER (WHERE role = 'admin') AS admins, \
                 count(*) FILTER (WHERE role = 'writer') AS writers, \
                 count(*) FILTER (WHERE role = 'reader') AS readers, \
                 count(*) FILTER (WHERE disabled) AS disabled \
                 FROM agents WHERE tenant_id = $1",
            )
            .bind(p.tenant_id)
            .fetch_one(&mut *tx)
            .await?;
            Some(AgentCounts {
                total: r.try_get("total")?,
                admins: r.try_get("admins")?,
                writers: r.try_get("writers")?,
                readers: r.try_get("readers")?,
                disabled: r.try_get("disabled")?,
            })
        } else {
            None
        };

        let r = sqlx::query(
            "SELECT count(*) FILTER (WHERE outcome = 'success') AS success, \
             count(*) FILTER (WHERE outcome = 'denied') AS denied, \
             count(*) FILTER (WHERE outcome = 'error') AS error \
             FROM audit_events WHERE tenant_id = $1 AND created_at > $2 \
             AND ($3 OR agent_id = $4)",
        )
        .bind(p.tenant_id)
        .bind(now - Duration::hours(24))
        .bind(p.role.is_admin())
        .bind(p.agent_id)
        .fetch_one(&mut *tx)
        .await?;
        let audit_24h = AuditCounts {
            scope: if p.role.is_admin() {
                ReadScope::Tenant
            } else {
                ReadScope::OwnAgent
            },
            success: r.try_get("success")?,
            denied: r.try_get("denied")?,
            error: r.try_get("error")?,
        };
        tx.commit().await?;
        Ok(StatsResponse {
            scope: scope_of(p),
            generated_at: now,
            memories,
            versions,
            relations,
            agents,
            audit_24h,
        })
    }

    /// Audit events, newest first: the tenant's for admins, the caller's own otherwise.
    pub async fn list_audit(
        &self,
        ctx: &Ctx,
        q: &ListAuditParams,
        limit: u32,
    ) -> Result<(Vec<AuditRecord>, Option<i64>)> {
        let p = &ctx.principal;
        let mut tx = self.begin_scoped(p).await?;
        let mut qb = QueryBuilder::<Postgres>::new(
            "SELECT id, agent_id, action, resource_type, resource_id, outcome, request_id, \
             details, created_at FROM audit_events WHERE tenant_id = ",
        );
        qb.push_bind(p.tenant_id);
        if !p.role.is_admin() {
            qb.push(" AND agent_id = ").push_bind(p.agent_id);
        }
        if let Some(b) = q.before_id {
            qb.push(" AND id < ").push_bind(b);
        }
        if let Some(a) = &q.action {
            qb.push(" AND action = ").push_bind(a.clone());
        }
        if let Some(o) = q.outcome {
            qb.push(" AND outcome = ").push_bind(o.as_str());
        }
        if let Some(actor) = q.actor {
            qb.push(" AND agent_id = ").push_bind(actor);
        }
        if let Some(r) = q.resource_id {
            qb.push(" AND resource_id = ").push_bind(r);
        }
        qb.push(" ORDER BY id DESC LIMIT ")
            .push_bind(i64::from(limit) + 1);
        let rows = qb.build().fetch_all(&mut *tx).await?;
        let mut events = Vec::with_capacity(rows.len());
        for row in &rows {
            let outcome: String = row.try_get("outcome")?;
            let outcome = match outcome.as_str() {
                "success" => AuditOutcome::Success,
                "denied" => AuditOutcome::Denied,
                "error" => AuditOutcome::Error,
                _ => return Err(StoreError::Invalid("unknown audit outcome".into())),
            };
            events.push(AuditRecord {
                id: row.try_get("id")?,
                agent_id: row.try_get("agent_id")?,
                action: row.try_get("action")?,
                resource_type: row.try_get("resource_type")?,
                resource_id: row.try_get("resource_id")?,
                outcome,
                request_id: row.try_get("request_id")?,
                details: row.try_get("details")?,
                created_at: row.try_get("created_at")?,
            });
        }
        let next = if events.len() > limit as usize {
            events.truncate(limit as usize);
            events.last().map(|e| e.id)
        } else {
            None
        };
        if self.audit_reads() {
            audit::write(
                &mut tx,
                &AuditEvent::success(ctx, "audit.list", None)
                    .resource("audit")
                    .with_details(json!({ "count": events.len() })),
            )
            .await?;
        }
        tx.commit().await?;
        Ok((events, next))
    }
}
