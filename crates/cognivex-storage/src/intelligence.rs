//! Memory intelligence persistence: conflict candidates, transactional supersession,
//! typed relationships and bounded, authorization-checked graph traversal.
//!
//! Authorization rules (same as the rest of the API):
//! - every endpoint memory must be readable by the caller (`Principal::can_read`),
//!   otherwise 404 (no existence leak);
//! - asserting a relationship or superseding requires the writer/admin role and the
//!   right to modify the *source* memory (for supersession: the memory whose validity
//!   ends); otherwise 403;
//! - traversal checks readability at every hop, inside SQL, and only returns edges
//!   whose both endpoints were returned.

use crate::audit::{self, AuditEvent};
use crate::memories::{db_now, lock_key, snapshot};
use crate::rows::{MEM_COLS, REL_COLS, memory_from_row, relation_from_row, strip_embedding};
use crate::{Ctx, Isolation, Result, Store, StoreError, with_retry};
use chrono::{DateTime, Utc};
use cognivex_core::api::{ConflictAssessment, ConsolidationGroup, GraphNode, SupersedeStatus};
use cognivex_core::intelligence::{Proposal, assess_all};
use cognivex_core::{ChangeKind, Fact, Memory, MemoryRelation, Principal, RelationType};
use serde_json::json;
use sqlx::{PgConnection, Postgres, QueryBuilder, Row};
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

/// Upper bound on stored memories whose validity overlaps the proposal (the only ones
/// that can contradict it). Beyond it `candidates_truncated` is set.
pub const MAX_CONFLICT_OVERLAP: i64 = 1000;
/// Upper bound on same-value memories (duplicates) compared, whatever their validity.
pub const MAX_CONFLICT_DUPLICATES: i64 = 50;
/// Non-overlapping, different-value memories (temporal changes) compared on each side
/// of the proposal's validity period: the nearest ones in valid time.
pub const MAX_CONFLICT_NEIGHBOURS: i64 = 25;
/// Fact keys (entity, attribute, value) examined by one consolidation request.
pub const MAX_CONSOLIDATION_KEYS: i64 = 500;
/// Memories examined per fact key by consolidation (earliest valid first).
pub const MAX_CONSOLIDATION_MEMBERS: i64 = 100;
/// Upper bound on supersession/derivation chain length followed by the cycle check.
pub const MAX_CHAIN_DEPTH: i32 = 256;
/// Upper bound on traversal rows examined (before grouping by node).
const MAX_WALK_ROWS: i64 = 5000;
/// Upper bound on edges returned by one traversal (`truncated` is set beyond it).
pub const MAX_GRAPH_EDGES: i64 = 1000;

/// What to check for conflicts.
#[derive(Debug, Clone)]
pub enum ConflictSubject {
    /// A statement that is not (necessarily) stored. `valid_from = None` means now.
    Proposed {
        fact: Fact,
        valid_from: Option<DateTime<Utc>>,
        valid_to: Option<DateTime<Utc>>,
        confidence: f32,
    },
    /// A stored memory (must carry a fact), compared with the others.
    Existing(Uuid),
}

#[derive(Debug, Clone)]
pub struct ConflictOutcome {
    pub conflicts: Vec<ConflictAssessment>,
    pub compared: u32,
    pub proposed_fact: Fact,
    /// More than [`MAX_CONFLICT_OVERLAP`] memories overlap the proposal; the oldest
    /// (by `valid_from`) were not compared.
    pub candidates_truncated: bool,
}

#[derive(Debug, Clone)]
pub struct ConsolidationOutcome {
    pub groups: Vec<ConsolidationGroup>,
    /// Keys, members per key or groups beyond the bounds were not returned.
    pub truncated: bool,
    pub reference_time: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct SupersedeOutcome {
    pub status: SupersedeStatus,
    pub superseded: Memory,
    pub relation: MemoryRelation,
}

#[derive(Debug, Clone)]
pub struct GraphOutcome {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<MemoryRelation>,
    pub truncated: bool,
}

/// SQL predicate (alias `m`) restricting rows to those the principal may read.
fn push_readable(qb: &mut QueryBuilder<Postgres>, p: &Principal) {
    if !p.role.is_admin() {
        qb.push(" AND (m.agent_id = ")
            .push_bind(p.agent_id)
            .push(" OR m.visibility = 'tenant')");
    }
}

/// Live (not deleted, not expired at `now`) memory readable by `p`, or `NotFound`.
async fn load_live_readable(
    conn: &mut PgConnection,
    p: &Principal,
    id: Uuid,
    lock: &'static str,
) -> Result<Memory> {
    let row = sqlx::query(sql!(
        "SELECT {MEM_COLS} FROM memories m WHERE m.id = $1 AND m.tenant_id = $2 \
         AND m.deleted_at IS NULL AND (m.expires_at IS NULL OR m.expires_at > now()) {lock}"
    ))
    .bind(id)
    .bind(p.tenant_id)
    .fetch_optional(conn)
    .await?
    .ok_or(StoreError::NotFound)?;
    let m = memory_from_row(&row)?;
    if !p.can_read(m.agent_id, m.visibility) {
        return Err(StoreError::NotFound);
    }
    Ok(m)
}

/// Whether `to` is reachable from `from` by following `rel` edges source -> target.
async fn reachable(
    conn: &mut PgConnection,
    tenant_id: Uuid,
    rel: RelationType,
    from: Uuid,
    to: Uuid,
) -> Result<bool> {
    Ok(sqlx::query_scalar(
        "WITH RECURSIVE chain(id, depth) AS ( \
           SELECT $2::uuid, 0 \
           UNION \
           SELECT r.target_id, c.depth + 1 FROM chain c \
           JOIN memory_relations r ON r.tenant_id = $1 AND r.source_id = c.id \
             AND r.relation_type = $3 \
           WHERE c.depth < $5) \
         SELECT EXISTS (SELECT 1 FROM chain WHERE id = $4)",
    )
    .bind(tenant_id)
    .bind(from)
    .bind(rel.as_str())
    .bind(to)
    .bind(MAX_CHAIN_DEPTH)
    .fetch_one(conn)
    .await?)
}

impl Store {
    /// Deterministic conflict check against the caller's readable, live memories with
    /// the same fact entity and attribute. One snapshot; read-only.
    pub async fn detect_conflicts(
        &self,
        ctx: &Ctx,
        subject: &ConflictSubject,
        limit: u32,
    ) -> Result<ConflictOutcome> {
        with_retry(|| self.detect_conflicts_once(ctx, subject, limit)).await
    }

    async fn detect_conflicts_once(
        &self,
        ctx: &Ctx,
        subject: &ConflictSubject,
        limit: u32,
    ) -> Result<ConflictOutcome> {
        let p = &ctx.principal;
        let mut tx = self.begin_scoped_with(p, Isolation::RepeatableRead).await?;
        let now: DateTime<Utc> = sqlx::query_scalar("SELECT now()")
            .fetch_one(&mut *tx)
            .await?;
        let (proposal, exclude) = match subject {
            ConflictSubject::Proposed {
                fact,
                valid_from,
                valid_to,
                confidence,
            } => (
                Proposal {
                    fact: fact.canonical(),
                    valid_from: valid_from.unwrap_or(now),
                    valid_to: *valid_to,
                    confidence: *confidence,
                },
                None,
            ),
            ConflictSubject::Existing(id) => {
                let m = load_live_readable(&mut tx, p, *id, "").await?;
                let fact = m.fact.clone().ok_or_else(|| {
                    StoreError::Invalid("the memory has no structured fact to compare".into())
                })?;
                (
                    Proposal {
                        fact,
                        valid_from: m.valid_from,
                        valid_to: m.valid_to,
                        confidence: m.confidence,
                    },
                    Some(*id),
                )
            }
        };
        // Bounded candidate generation on the (tenant, lower(entity), lower(attribute))
        // index, in one snapshot. The three validity classes partition the rows:
        // overlapping (can contradict or duplicate), ending at or before the proposal
        // starts, and starting at or after it ends (temporal changes or duplicates).
        let from = proposal.valid_from;
        let to = proposal.valid_to;
        let value = proposal.fact.value.clone();
        let base = |qb: &mut QueryBuilder<Postgres>| {
            qb.push(" FROM memories m WHERE m.tenant_id = ")
                .push_bind(p.tenant_id)
                .push(" AND m.deleted_at IS NULL AND (m.expires_at IS NULL OR m.expires_at > ")
                .push_bind(now)
                .push(") AND m.fact_entity IS NOT NULL AND lower(m.fact_entity) = lower(")
                .push_bind(proposal.fact.entity.clone())
                .push(") AND lower(m.fact_attribute) = lower(")
                .push_bind(proposal.fact.attribute.clone())
                .push(")");
            if let Some(id) = exclude {
                qb.push(" AND m.id <> ").push_bind(id);
            }
            push_readable(qb, p);
        };
        let mut by_id: BTreeMap<Uuid, Memory> = BTreeMap::new();
        let mut fetch = async |qb: &mut QueryBuilder<Postgres>| -> Result<usize> {
            let rows = qb.build().fetch_all(&mut *tx).await?;
            let n = rows.len();
            for row in &rows {
                let m = memory_from_row(row)?;
                by_id.entry(m.id).or_insert(m);
            }
            Ok(n)
        };

        // 1. Every overlapping memory (up to the cap): contradictions and duplicates.
        let mut qb = QueryBuilder::<Postgres>::new(format!("SELECT {MEM_COLS}"));
        base(&mut qb);
        qb.push(" AND (m.valid_to IS NULL OR m.valid_to > ")
            .push_bind(from)
            .push(")");
        if let Some(to) = to {
            qb.push(" AND m.valid_from < ").push_bind(to);
        }
        qb.push(" ORDER BY m.valid_from DESC, m.id LIMIT ")
            .push_bind(MAX_CONFLICT_OVERLAP + 1);
        let overlapping = fetch(&mut qb).await?;
        let candidates_truncated = overlapping as i64 > MAX_CONFLICT_OVERLAP;

        // 2. Same value at any time: duplicates.
        let mut qb = QueryBuilder::<Postgres>::new(format!("SELECT {MEM_COLS}"));
        base(&mut qb);
        qb.push(" AND lower(m.fact_value) = lower(")
            .push_bind(value.clone())
            .push(") ORDER BY m.valid_from DESC, m.id LIMIT ")
            .push_bind(MAX_CONFLICT_DUPLICATES);
        fetch(&mut qb).await?;

        // 3. Nearest different-value memories before and after: temporal changes.
        let mut qb = QueryBuilder::<Postgres>::new(format!("SELECT {MEM_COLS}"));
        base(&mut qb);
        qb.push(" AND lower(m.fact_value) <> lower(")
            .push_bind(value.clone())
            .push(") AND m.valid_to IS NOT NULL AND m.valid_to <= ")
            .push_bind(from)
            .push(" ORDER BY m.valid_to DESC, m.valid_from DESC, m.id LIMIT ")
            .push_bind(MAX_CONFLICT_NEIGHBOURS);
        fetch(&mut qb).await?;
        if let Some(to) = to {
            let mut qb = QueryBuilder::<Postgres>::new(format!("SELECT {MEM_COLS}"));
            base(&mut qb);
            qb.push(" AND lower(m.fact_value) <> lower(")
                .push_bind(value)
                .push(") AND m.valid_from >= ")
                .push_bind(to)
                .push(" ORDER BY m.valid_from ASC, m.id LIMIT ")
                .push_bind(MAX_CONFLICT_NEIGHBOURS);
            fetch(&mut qb).await?;
        }
        let candidates: Vec<Memory> = by_id.into_values().collect();
        let conflicts = assess_all(&candidates, &proposal, limit as usize);
        if self.audit_reads() {
            audit::write(
                &mut tx,
                &AuditEvent::success(ctx, "memory.conflicts", exclude).with_details(json!({
                    "compared": candidates.len(),
                    "returned": conflicts.len(),
                    "candidates_truncated": candidates_truncated,
                })),
            )
            .await?;
        }
        tx.commit().await?;
        Ok(ConflictOutcome {
            conflicts,
            compared: candidates.len() as u32,
            proposed_fact: proposal.fact,
            candidates_truncated,
        })
    }

    /// Read-only consolidation proposals over the caller's readable, live memories that
    /// state the same fact. One snapshot; writes nothing but the optional read audit.
    pub async fn consolidation_proposals(
        &self,
        ctx: &Ctx,
        entity: Option<&str>,
        attribute: Option<&str>,
        limit: u32,
    ) -> Result<ConsolidationOutcome> {
        with_retry(|| self.consolidation_once(ctx, entity, attribute, limit)).await
    }

    async fn consolidation_once(
        &self,
        ctx: &Ctx,
        entity: Option<&str>,
        attribute: Option<&str>,
        limit: u32,
    ) -> Result<ConsolidationOutcome> {
        let p = &ctx.principal;
        let mut tx = self.begin_scoped_with(p, Isolation::RepeatableRead).await?;
        let now: DateTime<Utc> = sqlx::query_scalar("SELECT now()")
            .fetch_one(&mut *tx)
            .await?;
        let base = |qb: &mut QueryBuilder<Postgres>| {
            qb.push(" WHERE m.tenant_id = ")
                .push_bind(p.tenant_id)
                .push(" AND m.deleted_at IS NULL AND (m.expires_at IS NULL OR m.expires_at > ")
                .push_bind(now)
                .push(") AND m.fact_entity IS NOT NULL");
            if let Some(e) = entity {
                qb.push(" AND lower(m.fact_entity) = lower(")
                    .push_bind(e.to_owned())
                    .push(")");
            }
            if let Some(a) = attribute {
                qb.push(" AND lower(m.fact_attribute) = lower(")
                    .push_bind(a.to_owned())
                    .push(")");
            }
            push_readable(qb, p);
        };
        // 1. Fact keys stated more than once (by readable memories), in key order.
        let mut qb = QueryBuilder::<Postgres>::new(
            "SELECT lower(m.fact_entity) AS e, lower(m.fact_attribute) AS a, \
             lower(m.fact_value) AS v, count(*) AS n FROM memories m",
        );
        base(&mut qb);
        qb.push(" GROUP BY 1, 2, 3 HAVING count(*) > 1 ORDER BY 1, 2, 3 LIMIT ")
            .push_bind(MAX_CONSOLIDATION_KEYS + 1);
        let keys = qb.build().fetch_all(&mut *tx).await?;
        let mut truncated = keys.len() as i64 > MAX_CONSOLIDATION_KEYS;
        let (mut es, mut as_, mut vs) = (Vec::new(), Vec::new(), Vec::new());
        for k in keys.iter().take(MAX_CONSOLIDATION_KEYS as usize) {
            es.push(k.try_get::<String, _>("e")?);
            as_.push(k.try_get::<String, _>("a")?);
            vs.push(k.try_get::<String, _>("v")?);
            truncated |= k.try_get::<i64, _>("n")? > MAX_CONSOLIDATION_MEMBERS;
        }
        let mut members = Vec::new();
        if !es.is_empty() {
            // 2. Their members, at most MAX_CONSOLIDATION_MEMBERS per key, earliest first.
            let mut qb = QueryBuilder::<Postgres>::new(format!(
                "SELECT {MEM_COLS} FROM (SELECT m.*, row_number() OVER (PARTITION BY \
                 k.e, k.a, k.v ORDER BY m.valid_from, m.created_at, m.id) AS rn \
                 FROM memories m JOIN unnest("
            ));
            qb.push_bind(es)
                .push("::text[], ")
                .push_bind(as_)
                .push("::text[], ")
                .push_bind(vs)
                .push(
                    "::text[]) AS k(e, a, v) ON lower(m.fact_entity) = k.e \
                     AND lower(m.fact_attribute) = k.a AND lower(m.fact_value) = k.v",
                );
            base(&mut qb);
            qb.push(") m WHERE m.rn <= ")
                .push_bind(MAX_CONSOLIDATION_MEMBERS)
                .push(" ORDER BY m.id");
            for row in qb.build().fetch_all(&mut *tx).await? {
                members.push(strip_embedding(memory_from_row(&row)?, false));
            }
        }
        // 3. Existing `duplicate_of` edges between these (readable) members only.
        let ids: Vec<Uuid> = members.iter().map(|m| m.id).collect();
        let edges: Vec<(Uuid, Uuid)> = if ids.is_empty() {
            Vec::new()
        } else {
            sqlx::query_as(
                "SELECT source_id, target_id FROM memory_relations WHERE tenant_id = $1 \
                 AND relation_type = 'duplicate_of' AND source_id = ANY($2) \
                 AND target_id = ANY($2)",
            )
            .bind(p.tenant_id)
            .bind(&ids)
            .fetch_all(&mut *tx)
            .await?
        };
        let mut groups = cognivex_core::intelligence::consolidation_groups(&members, &edges, p);
        if groups.len() > limit as usize {
            groups.truncate(limit as usize);
            truncated = true;
        }
        if self.audit_reads() {
            let proposals: usize = groups.iter().map(|g| g.proposals.len()).sum();
            audit::write(
                &mut tx,
                &AuditEvent::success(ctx, "memory.consolidation", None).with_details(json!({
                    "examined": members.len(),
                    "groups": groups.len(),
                    "proposals": proposals,
                    "truncated": truncated,
                })),
            )
            .await?;
        }
        tx.commit().await?;
        Ok(ConsolidationOutcome {
            groups,
            truncated,
            reference_time: now,
        })
    }

    /// Supersede `old_id` by `new_id` in one transaction: lock both memories (id order),
    /// authorize, reject self/cyclic/competing supersession, end `old_id`'s validity at
    /// `new_id`'s `valid_from` (new version + audit), and record the relationship.
    /// Repeating the same supersession is a no-op (`AlreadyApplied`).
    pub async fn supersede(
        &self,
        ctx: &Ctx,
        old_id: Uuid,
        new_id: Uuid,
        expected_version: Option<i32>,
        reason: Option<&str>,
    ) -> Result<SupersedeOutcome> {
        let p = &ctx.principal;
        if old_id == new_id {
            return Err(StoreError::Invalid(
                "a memory cannot supersede itself".into(),
            ));
        }
        let mut tx = self.begin_scoped(p).await?;
        // Serialize supersession per tenant so concurrent operations cannot form a
        // cycle that each cycle check alone would miss.
        lock_key(&mut tx, &format!("rel:{}:supersedes", p.tenant_id)).await?;
        let rows = sqlx::query(sql!(
            "SELECT {MEM_COLS} FROM memories m WHERE m.tenant_id = $1 AND m.id = ANY($2) \
             AND m.deleted_at IS NULL AND (m.expires_at IS NULL OR m.expires_at > now()) \
             ORDER BY m.id FOR UPDATE"
        ))
        .bind(p.tenant_id)
        .bind(vec![old_id, new_id])
        .fetch_all(&mut *tx)
        .await?;
        let mut by_id: HashMap<Uuid, Memory> = HashMap::new();
        for r in &rows {
            let m = memory_from_row(r)?;
            by_id.insert(m.id, m);
        }
        let (Some(old), Some(new)) = (by_id.remove(&old_id), by_id.remove(&new_id)) else {
            return Err(StoreError::NotFound);
        };
        if !p.can_read(old.agent_id, old.visibility) || !p.can_read(new.agent_id, new.visibility) {
            return Err(StoreError::NotFound);
        }
        if !p.can_modify(old.agent_id) {
            return Err(StoreError::Forbidden(
                "only the owning agent of the superseded memory or an admin may supersede it"
                    .into(),
            ));
        }

        let existing = sqlx::query(sql!(
            "SELECT {REL_COLS} FROM memory_relations r WHERE r.tenant_id = $1 \
             AND r.target_id = $2 AND r.relation_type = 'supersedes'"
        ))
        .bind(p.tenant_id)
        .bind(old_id)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(row) = existing {
            let rel = relation_from_row(&row)?;
            if rel.source_id == new_id {
                tx.commit().await?;
                return Ok(SupersedeOutcome {
                    status: SupersedeStatus::AlreadyApplied,
                    superseded: strip_embedding(old, false),
                    relation: rel,
                });
            }
            return Err(StoreError::Conflict {
                code: "already_superseded",
                message: format!("memory is already superseded by {}", rel.source_id),
            });
        }
        if let Some(v) = expected_version
            && v != old.version
        {
            return Err(StoreError::Conflict {
                code: "version_conflict",
                message: format!(
                    "expected version {v} but current version is {}",
                    old.version
                ),
            });
        }
        if reachable(
            &mut tx,
            p.tenant_id,
            RelationType::Supersedes,
            old_id,
            new_id,
        )
        .await?
        {
            return Err(StoreError::Conflict {
                code: "supersession_cycle",
                message: "the superseded memory already (transitively) supersedes the other one"
                    .into(),
            });
        }
        let effective = new.valid_from;
        if effective <= old.valid_from {
            return Err(StoreError::Conflict {
                code: "invalid_supersession",
                message: "the superseding memory must become valid after the superseded one \
                          (compare valid_from)"
                    .into(),
            });
        }

        let ts = db_now(&mut tx, Some(old.updated_at)).await?;
        let change_reason = match reason {
            Some(r) => format!("superseded by {new_id}: {r}"),
            None => format!("superseded by {new_id}"),
        };
        // Only shorten validity; a memory that already ended earlier keeps its end.
        let ends_now = old.valid_to.is_none_or(|t| t > effective);
        let superseded = if ends_now {
            let row = sqlx::query(sql!(
                "UPDATE memories AS m SET valid_to = $3, version = m.version + 1, \
                 updated_at = $4 WHERE m.id = $1 AND m.tenant_id = $2 RETURNING {MEM_COLS}"
            ))
            .bind(old_id)
            .bind(p.tenant_id)
            .bind(effective)
            .bind(ts)
            .fetch_one(&mut *tx)
            .await?;
            snapshot(
                &mut tx,
                old_id,
                ChangeKind::Update,
                Some(p.agent_id),
                Some(&change_reason),
                ts,
            )
            .await?;
            memory_from_row(&row)?
        } else {
            old
        };
        let row = sqlx::query(sql!(
            "INSERT INTO memory_relations AS r (id, tenant_id, source_id, target_id, \
             relation_type, created_by, reason, confidence, created_at) \
             VALUES ($1, $2, $3, $4, 'supersedes', $5, $6, NULL, $7) RETURNING {REL_COLS}"
        ))
        .bind(Uuid::now_v7())
        .bind(p.tenant_id)
        .bind(new_id)
        .bind(old_id)
        .bind(p.agent_id)
        .bind(reason)
        .bind(ts)
        .fetch_one(&mut *tx)
        .await?;
        let relation = relation_from_row(&row)?;
        audit::write(
            &mut tx,
            &AuditEvent::success(ctx, "memory.supersede", Some(old_id)).with_details(json!({
                "superseded_by": new_id,
                "relation_id": relation.id,
                "version": superseded.version,
                "validity_ended": ends_now,
            })),
        )
        .await?;
        tx.commit().await?;
        Ok(SupersedeOutcome {
            status: SupersedeStatus::Superseded,
            superseded: strip_embedding(superseded, false),
            relation,
        })
    }

    /// Assert `source --rel--> target`. Idempotent: returns `(false, existing)` when
    /// the identical relationship exists. `supersedes` is rejected (use `supersede`).
    pub async fn create_relation(
        &self,
        ctx: &Ctx,
        source_id: Uuid,
        target_id: Uuid,
        rel: RelationType,
        reason: Option<&str>,
        confidence: Option<f32>,
    ) -> Result<(bool, MemoryRelation)> {
        let p = &ctx.principal;
        if rel == RelationType::Supersedes {
            return Err(StoreError::Invalid(
                "use the supersede operation for `supersedes`".into(),
            ));
        }
        if source_id == target_id {
            return Err(StoreError::Invalid(
                "a memory cannot be related to itself".into(),
            ));
        }
        let mut tx = self.begin_scoped(p).await?;
        if rel.must_be_acyclic() {
            lock_key(&mut tx, &format!("rel:{}:{}", p.tenant_id, rel.as_str())).await?;
        }
        // FOR SHARE: neither endpoint can be purged or deleted until we commit.
        let source = load_live_readable(&mut tx, p, source_id, "FOR SHARE").await?;
        load_live_readable(&mut tx, p, target_id, "FOR SHARE").await?;
        if !p.can_modify(source.agent_id) {
            return Err(StoreError::Forbidden(
                "only the owning agent of the source memory or an admin may relate it".into(),
            ));
        }
        if rel.must_be_acyclic()
            && reachable(&mut tx, p.tenant_id, rel, target_id, source_id).await?
        {
            return Err(StoreError::Conflict {
                code: "relation_cycle",
                message: format!("this `{rel}` relationship would create a cycle"),
            });
        }
        let ts = db_now(&mut tx, None).await?;
        let inserted = sqlx::query(sql!(
            "INSERT INTO memory_relations AS r (id, tenant_id, source_id, target_id, \
             relation_type, created_by, reason, confidence, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) \
             ON CONFLICT (tenant_id, source_id, target_id, relation_type) DO NOTHING \
             RETURNING {REL_COLS}"
        ))
        .bind(Uuid::now_v7())
        .bind(p.tenant_id)
        .bind(source_id)
        .bind(target_id)
        .bind(rel.as_str())
        .bind(p.agent_id)
        .bind(reason)
        .bind(confidence)
        .bind(ts)
        .fetch_optional(&mut *tx)
        .await?;
        let (created, relation) = match inserted {
            Some(row) => (true, relation_from_row(&row)?),
            None => {
                let row = sqlx::query(sql!(
                    "SELECT {REL_COLS} FROM memory_relations r WHERE r.tenant_id = $1 \
                     AND r.source_id = $2 AND r.target_id = $3 AND r.relation_type = $4"
                ))
                .bind(p.tenant_id)
                .bind(source_id)
                .bind(target_id)
                .bind(rel.as_str())
                .fetch_one(&mut *tx)
                .await?;
                (false, relation_from_row(&row)?)
            }
        };
        audit::write(
            &mut tx,
            &AuditEvent::success(ctx, "memory.relate", Some(source_id)).with_details(json!({
                "target_id": target_id,
                "relation_type": rel.as_str(),
                "relation_id": relation.id,
                "created": created,
            })),
        )
        .await?;
        tx.commit().await?;
        Ok((created, relation))
    }

    /// Bounded breadth traversal from `root` over relationships of the given types (any
    /// direction), up to `depth` hops and `limit` nodes. Every hop joins `memories`
    /// with the caller's read predicate, so unreadable memories are neither returned
    /// nor traversed through. One snapshot.
    pub async fn relationships(
        &self,
        ctx: &Ctx,
        root: Uuid,
        depth: u32,
        types: Option<&[RelationType]>,
        limit: u32,
    ) -> Result<GraphOutcome> {
        with_retry(|| self.relationships_once(ctx, root, depth, types, limit)).await
    }

    async fn relationships_once(
        &self,
        ctx: &Ctx,
        root: Uuid,
        depth: u32,
        types: Option<&[RelationType]>,
        limit: u32,
    ) -> Result<GraphOutcome> {
        let p = &ctx.principal;
        let mut tx = self.begin_scoped_with(p, Isolation::RepeatableRead).await?;
        load_live_readable(&mut tx, p, root, "").await?;
        let type_names: Option<Vec<String>> =
            types.map(|t| t.iter().map(|x| x.as_str().to_string()).collect());

        let mut qb =
            QueryBuilder::<Postgres>::new("WITH RECURSIVE walk(node, depth, path) AS (SELECT ");
        qb.push_bind(root)
            .push("::uuid, 0, ARRAY[")
            .push_bind(root)
            .push(
                "::uuid] UNION ALL SELECT m.id, w.depth + 1, w.path || m.id FROM walk w \
                   JOIN memory_relations r ON r.tenant_id = ",
            )
            .push_bind(p.tenant_id)
            .push(" AND (r.source_id = w.node OR r.target_id = w.node)");
        if let Some(t) = &type_names {
            qb.push(" AND r.relation_type = ANY(")
                .push_bind(t.clone())
                .push(")");
        }
        qb.push(
            " JOIN memories m ON m.id = CASE WHEN r.source_id = w.node THEN r.target_id \
             ELSE r.source_id END AND m.tenant_id = ",
        )
        .push_bind(p.tenant_id)
        .push(" AND m.deleted_at IS NULL AND (m.expires_at IS NULL OR m.expires_at > now())");
        push_readable(&mut qb, p);
        qb.push(" WHERE w.depth < ")
            .push_bind(depth as i32)
            .push(
                " AND NOT m.id = ANY(w.path)) SELECT node, min(depth) AS depth FROM \
                   (SELECT node, depth FROM walk WHERE depth > 0 LIMIT ",
            )
            .push_bind(MAX_WALK_ROWS)
            .push(") x GROUP BY node ORDER BY min(depth), node LIMIT ")
            .push_bind(i64::from(limit) + 1);
        let rows = qb.build().fetch_all(&mut *tx).await?;
        let mut reached: Vec<(Uuid, u32)> = rows
            .iter()
            .map(|r| -> Result<(Uuid, u32)> {
                let d: i32 = r.try_get("depth")?;
                Ok((r.try_get("node")?, d as u32))
            })
            .collect::<Result<_>>()?;
        let truncated = reached.len() > limit as usize;
        reached.truncate(limit as usize);

        let ids: Vec<Uuid> = reached.iter().map(|r| r.0).collect();
        let mut by_id: HashMap<Uuid, Memory> = HashMap::new();
        if !ids.is_empty() {
            let mut qb = QueryBuilder::<Postgres>::new(format!(
                "SELECT {MEM_COLS} FROM memories m WHERE m.tenant_id = "
            ));
            qb.push_bind(p.tenant_id)
                .push(" AND m.id = ANY(")
                .push_bind(ids.clone())
                .push(")");
            push_readable(&mut qb, p);
            for r in qb.build().fetch_all(&mut *tx).await? {
                let m = memory_from_row(&r)?;
                by_id.insert(m.id, strip_embedding(m, false));
            }
        }
        let nodes: Vec<GraphNode> = reached
            .iter()
            .filter_map(|(id, d)| {
                by_id
                    .remove(id)
                    .map(|memory| GraphNode { memory, depth: *d })
            })
            .collect();

        let mut all: Vec<Uuid> = nodes.iter().map(|n| n.memory.id).collect();
        all.push(root);
        let mut qb = QueryBuilder::<Postgres>::new(format!(
            "SELECT {REL_COLS} FROM memory_relations r WHERE r.tenant_id = "
        ));
        qb.push_bind(p.tenant_id)
            .push(" AND r.source_id = ANY(")
            .push_bind(all.clone())
            .push(") AND r.target_id = ANY(")
            .push_bind(all)
            .push(")");
        if let Some(t) = &type_names {
            qb.push(" AND r.relation_type = ANY(")
                .push_bind(t.clone())
                .push(")");
        }
        qb.push(" ORDER BY r.created_at, r.id LIMIT ")
            .push_bind(MAX_GRAPH_EDGES + 1);
        let mut edges = qb
            .build()
            .fetch_all(&mut *tx)
            .await?
            .iter()
            .map(relation_from_row)
            .collect::<Result<Vec<_>>>()?;
        // Report a cut edge list instead of silently returning a partial graph.
        let truncated = truncated || edges.len() > MAX_GRAPH_EDGES as usize;
        edges.truncate(MAX_GRAPH_EDGES as usize);

        if self.audit_reads() {
            audit::write(
                &mut tx,
                &AuditEvent::success(ctx, "memory.relationships", Some(root)).with_details(
                    json!({ "nodes": nodes.len(), "edges": edges.len(), "depth": depth }),
                ),
            )
            .await?;
        }
        tx.commit().await?;
        Ok(GraphOutcome {
            nodes,
            edges,
            truncated,
        })
    }
}
