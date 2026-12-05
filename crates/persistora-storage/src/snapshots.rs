//! Memory snapshots (ADR 0015): durable, named sets of references to immutable
//! `memory_versions` rows.
//!
//! - **Capture** is ONE statement (a data-modifying CTE): membership is exactly that
//!   statement's MVCC snapshot, so a write committed later is never included, whatever
//!   its `recorded_at`. Creates are serialized per tenant (advisory lock) so the
//!   snapshot quota holds under concurrency. No content is copied.
//! - **Tenant closure and purge** are schema-enforced: items reference
//!   `memories (tenant_id, id)` and `memory_versions (memory_id, version)` with
//!   `ON DELETE CASCADE`, so a cross-tenant item cannot exist and purge always wins.
//! - **Every read is authorized now, per item** with the history rule of
//!   `Principal::can_read_version`: owners and admins read every item; others only items
//!   whose captured version was tenant-visible AND whose memory is tenant-visible now.
//!   The snapshot object itself is readable by its creator, admins and (when
//!   `visibility = tenant`) the tenant; otherwise 404.
//! - Reads run in one `REPEATABLE READ` snapshot with one reference time and are
//!   read-audited (ids and counts only).

use crate::audit::{self, AuditEvent};
use crate::memories::lock_key;
use crate::rows::{VER_COLS, memory_from_row, strip_embedding};
use crate::{Ctx, Result, Store, StoreError, with_retry};
use chrono::{DateTime, Utc};
use persistora_core::api::{
    CreateSnapshotRequest, Snapshot, SnapshotDiffEntry, SnapshotDiffKind, SnapshotFilters,
    SnapshotItemStatus, SnapshotMemory,
};
use persistora_core::{Principal, Visibility};
use serde_json::json;
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, Postgres, QueryBuilder, Row};
use uuid::Uuid;

/// Default `PERSISTORA_MAX_SNAPSHOTS_PER_TENANT`.
pub const DEFAULT_MAX_SNAPSHOTS_PER_TENANT: u32 = 100;
/// Default `PERSISTORA_MAX_SNAPSHOT_ITEMS`.
pub const DEFAULT_MAX_SNAPSHOT_ITEMS: u32 = 10_000;

/// Quotas applied at capture.
#[derive(Debug, Clone, Copy)]
pub struct SnapshotQuotas {
    pub max_per_tenant: u32,
    pub max_items: u32,
}

impl Default for SnapshotQuotas {
    fn default() -> Self {
        Self {
            max_per_tenant: DEFAULT_MAX_SNAPSHOTS_PER_TENANT,
            max_items: DEFAULT_MAX_SNAPSHOT_ITEMS,
        }
    }
}

const SNAP_COLS: &str = "s.id, s.name, s.description, s.visibility, s.created_by, s.created_at, \
     s.filters, s.captured_count, \
     (SELECT count(*) FROM memory_snapshot_items i \
      WHERE i.tenant_id = s.tenant_id AND i.snapshot_id = s.id)::int AS remaining";

/// A snapshot row as stored (before per-caller redaction).
#[derive(Debug, Clone)]
pub(crate) struct SnapshotRow {
    pub id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub visibility: Visibility,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
    pub filters: SnapshotFilters,
    pub captured_count: i32,
    pub remaining: i32,
}

fn snapshot_from_row(r: &PgRow) -> Result<SnapshotRow> {
    let vis: String = r.try_get("visibility")?;
    let filters: serde_json::Value = r.try_get("filters")?;
    Ok(SnapshotRow {
        id: r.try_get("id")?,
        name: r.try_get("name")?,
        description: r.try_get("description")?,
        visibility: vis
            .parse()
            .map_err(|e: String| StoreError::Database(sqlx::Error::Decode(e.into())))?,
        created_by: r.try_get("created_by")?,
        created_at: r.try_get("created_at")?,
        filters: serde_json::from_value(filters)
            .map_err(|e| StoreError::Database(sqlx::Error::Decode(e.into())))?,
        captured_count: r.try_get("captured_count")?,
        remaining: r.try_get("remaining")?,
    })
}

impl SnapshotRow {
    fn manages(&self, p: &Principal) -> bool {
        p.role.is_admin() || self.created_by == p.agent_id
    }

    /// The API view for `p`: counts that describe items the caller may not read are
    /// shown only to the creator and admins.
    fn view(&self, p: &Principal, readable: Option<u32>) -> Snapshot {
        let manages = self.manages(p);
        let captured = u32::try_from(self.captured_count).unwrap_or(0);
        let remaining = u32::try_from(self.remaining).unwrap_or(0);
        Snapshot {
            id: self.id,
            name: self.name.clone(),
            description: self.description.clone(),
            visibility: self.visibility,
            created_by: self.created_by,
            created_at: self.created_at,
            filters: self.filters.clone(),
            captured_count: manages.then_some(captured),
            purged_count: manages.then_some(captured.saturating_sub(remaining)),
            readable_count: readable,
        }
    }
}

/// Appends the "snapshot is open to `p`" predicate for alias `s`.
fn push_snapshot_visible(qb: &mut QueryBuilder<Postgres>, p: &Principal) {
    if !p.role.is_admin() {
        qb.push(" AND (s.created_by = ")
            .push_bind(p.agent_id)
            .push(" OR s.visibility = 'tenant')");
    }
}

/// Loads the snapshot if `p` may open it (404 otherwise: no existence leak).
pub(crate) async fn open_snapshot(
    conn: &mut PgConnection,
    p: &Principal,
    id: Uuid,
) -> Result<SnapshotRow> {
    let mut qb = QueryBuilder::<Postgres>::new(format!(
        "SELECT {SNAP_COLS} FROM memory_snapshots s WHERE s.tenant_id = "
    ));
    qb.push_bind(p.tenant_id).push(" AND s.id = ").push_bind(id);
    push_snapshot_visible(&mut qb, p);
    let row = qb
        .build()
        .fetch_optional(conn)
        .await?
        .ok_or(StoreError::NotFound)?;
    snapshot_from_row(&row)
}

/// Appends the per-item read rule (`Principal::can_read_version`) for the captured
/// version `m` and the current memory `c`.
fn push_item_readable(qb: &mut QueryBuilder<Postgres>, p: &Principal) {
    if !p.role.is_admin() {
        qb.push(" AND (m.agent_id = ")
            .push_bind(p.agent_id)
            .push(" OR (m.visibility = 'tenant' AND c.visibility = 'tenant'))");
    }
}

/// Appends the capture filters for live memories aliased `m`.
fn push_capture_filters(qb: &mut QueryBuilder<Postgres>, f: &SnapshotFilters) {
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
    if let Some(md) = &f.metadata {
        qb.push(" AND m.metadata @> ").push_bind(md.clone());
    }
    if let Some(e) = &f.entity {
        qb.push(" AND lower(m.fact_entity) = lower(")
            .push_bind(e.trim().to_string())
            .push(")");
    }
}

/// Live memories `p` may read now (alias `m` over `memories`) at reference time `now`.
fn push_live_readable(qb: &mut QueryBuilder<Postgres>, p: &Principal, now: DateTime<Utc>) {
    qb.push(" WHERE m.tenant_id = ").push_bind(p.tenant_id);
    qb.push(" AND m.deleted_at IS NULL AND (m.expires_at IS NULL OR m.expires_at > ")
        .push_bind(now)
        .push(")");
    if !p.role.is_admin() {
        qb.push(" AND (m.agent_id = ")
            .push_bind(p.agent_id)
            .push(" OR m.visibility = 'tenant')");
    }
}

/// Item columns: the captured version (`VER_COLS`, alias `m`) plus the current state.
const ITEM_SELECT: &str = "c.version AS current_version, \
     (c.deleted_at IS NOT NULL) AS current_deleted, \
     (SELECT cv.change_kind FROM memory_versions cv \
      WHERE cv.tenant_id = c.tenant_id AND cv.memory_id = c.id \
      AND cv.superseded_at IS NULL) AS current_kind \
     FROM memory_snapshot_items si \
     JOIN memory_versions m ON m.tenant_id = si.tenant_id AND m.memory_id = si.memory_id \
       AND m.version = si.version \
     JOIN memories c ON c.tenant_id = si.tenant_id AND c.id = si.memory_id";

fn item_from_row(r: &PgRow) -> Result<SnapshotMemory> {
    let memory = strip_embedding(memory_from_row(r)?, false);
    let current_version: i32 = r.try_get("current_version")?;
    let deleted: bool = r.try_get("current_deleted")?;
    let kind: Option<String> = r.try_get("current_kind")?;
    let status = if deleted {
        if kind.as_deref() == Some("expire") {
            SnapshotItemStatus::Expired
        } else {
            SnapshotItemStatus::Deleted
        }
    } else if current_version != memory.version {
        SnapshotItemStatus::Changed
    } else {
        SnapshotItemStatus::Unchanged
    };
    Ok(SnapshotMemory {
        memory,
        status,
        current_version,
    })
}

pub(crate) fn push_items_base(qb: &mut QueryBuilder<Postgres>, p: &Principal, snapshot: Uuid) {
    qb.push(" WHERE si.tenant_id = ")
        .push_bind(p.tenant_id)
        .push(" AND si.snapshot_id = ")
        .push_bind(snapshot)
        .push(" AND m.tenant_id = ")
        .push_bind(p.tenant_id);
    push_item_readable(qb, p);
}

impl Store {
    /// Captures the caller's readable live memories (narrowed by `filters`) as a new
    /// snapshot. Writers and admins only.
    pub async fn create_snapshot(
        &self,
        ctx: &Ctx,
        req: &CreateSnapshotRequest,
        quotas: SnapshotQuotas,
    ) -> Result<Snapshot> {
        let p = &ctx.principal;
        if !p.role.can_write() {
            return Err(StoreError::Forbidden(
                "creating snapshots requires the writer or admin role".into(),
            ));
        }
        let filters = req.filters.clone().unwrap_or_default();
        let visibility = req.visibility.unwrap_or_default();
        let mut tx = self.begin_scoped(p).await?;
        // Serialize snapshot creation per tenant so the count quota holds.
        lock_key(&mut tx, &format!("snapshots:{}", p.tenant_id)).await?;
        let n: i64 =
            sqlx::query_scalar("SELECT count(*) FROM memory_snapshots WHERE tenant_id = $1")
                .bind(p.tenant_id)
                .fetch_one(&mut *tx)
                .await?;
        if n >= i64::from(quotas.max_per_tenant) {
            return Err(StoreError::Conflict {
                code: "snapshot_quota_exceeded",
                message: format!(
                    "a tenant may have at most {} snapshots; delete one first",
                    quotas.max_per_tenant
                ),
            });
        }
        let id = Uuid::now_v7();
        let filters_json = serde_json::to_value(&filters)
            .map_err(|e| StoreError::Invalid(format!("filters: {e}")))?;

        // ONE statement: select (one MVCC snapshot), count, insert the snapshot row only
        // if within the item quota and the name is free, then its items.
        let mut qb = QueryBuilder::<Postgres>::new(
            "WITH sel AS MATERIALIZED (SELECT m.id, m.version FROM memories m",
        );
        qb.push(" WHERE m.tenant_id = ").push_bind(p.tenant_id);
        qb.push(
            " AND m.deleted_at IS NULL \
             AND (m.expires_at IS NULL OR m.expires_at > statement_timestamp())",
        );
        if !p.role.is_admin() {
            qb.push(" AND (m.agent_id = ")
                .push_bind(p.agent_id)
                .push(" OR m.visibility = 'tenant')");
        }
        push_capture_filters(&mut qb, &filters);
        qb.push(" ORDER BY m.id LIMIT ")
            .push_bind(i64::from(quotas.max_items) + 1);
        qb.push(
            "), n AS (SELECT count(*)::int AS n FROM sel), \
             snap AS (INSERT INTO memory_snapshots (tenant_id, id, name, description, \
             visibility, created_by, created_at, filters, captured_count) SELECT ",
        );
        qb.push_bind(p.tenant_id)
            .push(", ")
            .push_bind(id)
            .push(", ")
            .push_bind(req.name.clone())
            .push(", ")
            .push_bind(req.description.clone())
            .push(", ")
            .push_bind(visibility.as_str())
            .push(", ")
            .push_bind(p.agent_id)
            .push(", statement_timestamp(), ")
            .push_bind(filters_json)
            .push(", n.n FROM n WHERE n.n <= ")
            .push_bind(i64::from(quotas.max_items));
        qb.push(
            " ON CONFLICT (tenant_id, created_by, name) DO NOTHING RETURNING created_at), \
             ins AS (INSERT INTO memory_snapshot_items (tenant_id, snapshot_id, memory_id, \
             version) SELECT ",
        );
        qb.push_bind(p.tenant_id).push(", ").push_bind(id).push(
            ", sel.id, sel.version FROM sel WHERE EXISTS (SELECT 1 FROM snap) RETURNING 1) \
                 SELECT n.n, (SELECT created_at FROM snap) AS created_at, \
                 (SELECT count(*) FROM ins)::int AS inserted FROM n",
        );
        let row = qb.build().fetch_one(&mut *tx).await?;
        let selected: i32 = row.try_get("n")?;
        let created_at: Option<DateTime<Utc>> = row.try_get("created_at")?;
        let inserted: i32 = row.try_get("inserted")?;
        if i64::from(selected) > i64::from(quotas.max_items) {
            return Err(StoreError::BadRequest {
                code: "snapshot_too_large",
                message: format!(
                    "more than {} memories match; narrow the capture with filters",
                    quotas.max_items
                ),
            });
        }
        let Some(created_at) = created_at else {
            return Err(StoreError::Conflict {
                code: "snapshot_name_taken",
                message: format!("you already have a snapshot named `{}`", req.name),
            });
        };
        audit::write(
            &mut tx,
            &AuditEvent::success(ctx, "snapshot.create", Some(id))
                .resource("snapshot")
                .with_details(json!({
                    "captured": inserted,
                    "visibility": visibility.as_str(),
                    "filtered": filters != SnapshotFilters::default(),
                })),
        )
        .await?;
        tx.commit().await?;
        let captured = u32::try_from(inserted).unwrap_or(0);
        Ok(Snapshot {
            id,
            name: req.name.clone(),
            description: req.description.clone(),
            visibility,
            created_by: p.agent_id,
            created_at,
            filters,
            captured_count: Some(captured),
            purged_count: Some(0),
            readable_count: Some(captured),
        })
    }

    /// Snapshots the caller may open, newest first (bounded by the tenant quota).
    pub async fn list_snapshots(&self, ctx: &Ctx) -> Result<Vec<Snapshot>> {
        let p = &ctx.principal;
        let (mut tx, _) = self.begin_read(p, false).await?;
        let mut qb = QueryBuilder::<Postgres>::new(format!(
            "SELECT {SNAP_COLS} FROM memory_snapshots s WHERE s.tenant_id = "
        ));
        qb.push_bind(p.tenant_id);
        push_snapshot_visible(&mut qb, p);
        qb.push(" ORDER BY s.created_at DESC, s.id LIMIT 1000");
        let rows = qb.build().fetch_all(&mut *tx).await?;
        tx.commit().await?;
        rows.iter()
            .map(|r| snapshot_from_row(r).map(|s| s.view(p, None)))
            .collect()
    }

    /// Inspect one snapshot, with the number of items the caller may read now.
    pub async fn get_snapshot(&self, ctx: &Ctx, id: Uuid) -> Result<Snapshot> {
        with_retry(|| self.get_snapshot_once(ctx, id)).await
    }

    async fn get_snapshot_once(&self, ctx: &Ctx, id: Uuid) -> Result<Snapshot> {
        let p = &ctx.principal;
        let (mut tx, _) = self.begin_read(p, false).await?;
        let snap = open_snapshot(&mut tx, p, id).await?;
        let mut cq = QueryBuilder::<Postgres>::new(
            "SELECT count(*) FROM memory_snapshot_items si \
             JOIN memory_versions m ON m.tenant_id = si.tenant_id \
               AND m.memory_id = si.memory_id AND m.version = si.version \
             JOIN memories c ON c.tenant_id = si.tenant_id AND c.id = si.memory_id",
        );
        push_items_base(&mut cq, p, id);
        let readable: i64 = cq.build_query_scalar().fetch_one(&mut *tx).await?;
        if self.audit_reads() {
            audit::write(
                &mut tx,
                &AuditEvent::success(ctx, "snapshot.read", Some(id))
                    .resource("snapshot")
                    .with_details(json!({ "readable": readable })),
            )
            .await?;
        }
        tx.commit().await?;
        Ok(snap.view(p, Some(u32::try_from(readable).unwrap_or(0))))
    }

    /// Captured memories the caller may read now, keyset-paginated by memory id.
    pub async fn snapshot_memories(
        &self,
        ctx: &Ctx,
        id: Uuid,
        cursor: Option<Uuid>,
        limit: u32,
    ) -> Result<(Vec<SnapshotMemory>, Option<Uuid>)> {
        with_retry(|| self.snapshot_memories_once(ctx, id, cursor, limit)).await
    }

    async fn snapshot_memories_once(
        &self,
        ctx: &Ctx,
        id: Uuid,
        cursor: Option<Uuid>,
        limit: u32,
    ) -> Result<(Vec<SnapshotMemory>, Option<Uuid>)> {
        let p = &ctx.principal;
        let (mut tx, _) = self.begin_read(p, false).await?;
        open_snapshot(&mut tx, p, id).await?;
        let mut qb = QueryBuilder::<Postgres>::new(format!("SELECT {VER_COLS}, {ITEM_SELECT}"));
        push_items_base(&mut qb, p, id);
        if let Some(c) = cursor {
            qb.push(" AND si.memory_id > ").push_bind(c);
        }
        qb.push(" ORDER BY si.memory_id LIMIT ")
            .push_bind(i64::from(limit) + 1);
        let rows = qb.build().fetch_all(&mut *tx).await?;
        let mut items = rows.iter().map(item_from_row).collect::<Result<Vec<_>>>()?;
        let next = if items.len() > limit as usize {
            items.truncate(limit as usize);
            items.last().map(|i| i.memory.id)
        } else {
            None
        };
        if self.audit_reads() {
            let ids: Vec<Uuid> = items.iter().map(|i| i.memory.id).collect();
            audit::write(
                &mut tx,
                &AuditEvent::success(ctx, "snapshot.list_memories", Some(id))
                    .resource("snapshot")
                    .with_details(json!({ "returned_ids": ids })),
            )
            .await?;
        }
        tx.commit().await?;
        Ok((items, next))
    }

    /// One captured memory as captured, if the caller may read it now (404 otherwise).
    pub async fn snapshot_memory(
        &self,
        ctx: &Ctx,
        id: Uuid,
        memory_id: Uuid,
    ) -> Result<SnapshotMemory> {
        let p = &ctx.principal;
        let (mut tx, _) = self.begin_read(p, false).await?;
        open_snapshot(&mut tx, p, id).await?;
        let mut qb = QueryBuilder::<Postgres>::new(format!("SELECT {VER_COLS}, {ITEM_SELECT}"));
        push_items_base(&mut qb, p, id);
        qb.push(" AND si.memory_id = ").push_bind(memory_id);
        let row = qb
            .build()
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(StoreError::NotFound)?;
        let item = item_from_row(&row)?;
        if self.audit_reads() {
            audit::write(
                &mut tx,
                &AuditEvent::success(ctx, "snapshot.get_memory", Some(memory_id))
                    .with_details(json!({ "snapshot_id": id, "version": item.memory.version })),
            )
            .await?;
        }
        tx.commit().await?;
        Ok(item)
    }

    /// The snapshot's capture time if the caller may open it (404 otherwise).
    pub async fn snapshot_captured_at(&self, ctx: &Ctx, id: Uuid) -> Result<DateTime<Utc>> {
        let p = &ctx.principal;
        let (mut tx, _) = self.begin_read(p, false).await?;
        let snap = open_snapshot(&mut tx, p, id).await?;
        tx.commit().await?;
        Ok(snap.created_at)
    }

    /// How authoritative memory differs from the snapshot, for what the caller may read:
    /// `removed` and `changed` captured items, then `added` live memories matching the
    /// capture filters. Content-free; one snapshot and one reference time.
    pub async fn snapshot_diff(
        &self,
        ctx: &Ctx,
        id: Uuid,
        limit: u32,
    ) -> Result<(DateTime<Utc>, DateTime<Utc>, Vec<SnapshotDiffEntry>, bool)> {
        with_retry(|| self.snapshot_diff_once(ctx, id, limit)).await
    }

    async fn snapshot_diff_once(
        &self,
        ctx: &Ctx,
        id: Uuid,
        limit: u32,
    ) -> Result<(DateTime<Utc>, DateTime<Utc>, Vec<SnapshotDiffEntry>, bool)> {
        let p = &ctx.principal;
        let (mut tx, now) = self.begin_read(p, true).await?;
        let snap = open_snapshot(&mut tx, p, id).await?;
        let cap = i64::from(limit) + 1;

        // Captured items that were removed (deleted / expired) or changed since capture.
        let mut qb = QueryBuilder::<Postgres>::new(
            "SELECT si.memory_id, si.version, c.version AS current_version, \
             (c.deleted_at IS NOT NULL OR (c.expires_at IS NOT NULL AND c.expires_at <= ",
        );
        qb.push_bind(now).push(
            ")) AS removed FROM memory_snapshot_items si \
             JOIN memory_versions m ON m.tenant_id = si.tenant_id \
               AND m.memory_id = si.memory_id AND m.version = si.version \
             JOIN memories c ON c.tenant_id = si.tenant_id AND c.id = si.memory_id",
        );
        push_items_base(&mut qb, p, id);
        qb.push(" AND (c.version <> si.version OR c.deleted_at IS NOT NULL OR (c.expires_at IS NOT NULL AND c.expires_at <= ")
            .push_bind(now)
            .push(")) ORDER BY 4 DESC, si.memory_id LIMIT ")
            .push_bind(cap);
        let rows = qb.build().fetch_all(&mut *tx).await?;
        let mut entries = Vec::with_capacity(rows.len());
        for r in &rows {
            let removed: bool = r.try_get("removed")?;
            entries.push(SnapshotDiffEntry {
                memory_id: r.try_get("memory_id")?,
                kind: if removed {
                    SnapshotDiffKind::Removed
                } else {
                    SnapshotDiffKind::Changed
                },
                snapshot_version: Some(r.try_get("version")?),
                current_version: r.try_get("current_version")?,
            });
        }

        // Live readable memories matching the capture filters, not in the snapshot.
        if (entries.len() as i64) < cap {
            let mut qb = QueryBuilder::<Postgres>::new("SELECT m.id, m.version FROM memories m");
            push_live_readable(&mut qb, p, now);
            push_capture_filters(&mut qb, &snap.filters);
            qb.push(
                " AND NOT EXISTS (SELECT 1 FROM memory_snapshot_items si \
                 WHERE si.tenant_id = m.tenant_id AND si.snapshot_id = ",
            )
            .push_bind(id)
            .push(" AND si.memory_id = m.id) ORDER BY m.id LIMIT ")
            .push_bind(cap - entries.len() as i64);
            for r in qb.build().fetch_all(&mut *tx).await? {
                entries.push(SnapshotDiffEntry {
                    memory_id: r.try_get("id")?,
                    kind: SnapshotDiffKind::Added,
                    snapshot_version: None,
                    current_version: r.try_get("version")?,
                });
            }
        }
        let truncated = entries.len() > limit as usize;
        entries.truncate(limit as usize);
        if self.audit_reads() {
            audit::write(
                &mut tx,
                &AuditEvent::success(ctx, "snapshot.diff", Some(id))
                    .resource("snapshot")
                    .with_details(json!({ "entries": entries.len(), "truncated": truncated })),
            )
            .await?;
        }
        tx.commit().await?;
        Ok((snap.created_at, now, entries, truncated))
    }

    /// Deletes a snapshot (its items cascade). Memories are never touched. Creator or
    /// admin; 404 if the caller cannot open it, 403 if it can but may not delete it.
    pub async fn delete_snapshot(&self, ctx: &Ctx, id: Uuid) -> Result<()> {
        let p = &ctx.principal;
        let mut tx = self.begin_scoped(p).await?;
        let snap = open_snapshot(&mut tx, p, id).await?;
        if !snap.manages(p) {
            return Err(StoreError::Forbidden(
                "only the snapshot's creator or a tenant admin may delete it".into(),
            ));
        }
        // Branches keep their snapshot (FK, NO ACTION): delete them first.
        let n = sqlx::query("DELETE FROM memory_snapshots WHERE tenant_id = $1 AND id = $2")
            .bind(p.tenant_id)
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(|e| {
                crate::branches::fk_violation(
                    e.into(),
                    StoreError::Conflict {
                        code: "snapshot_has_branches",
                        message: "branches are based on this snapshot; delete them first".into(),
                    },
                )
            })?
            .rows_affected();
        if n == 0 {
            return Err(StoreError::NotFound);
        }
        audit::write(
            &mut tx,
            &AuditEvent::success(ctx, "snapshot.delete", Some(id))
                .resource("snapshot")
                .with_details(json!({ "captured": snap.captured_count })),
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }
}
