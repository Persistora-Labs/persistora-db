//! Change feed over `memory_events` (written by triggers in the mutating transaction,
//! see `migrations/20261207000001_memory_events.sql`): commit-safe paging, per-event
//! authorization and retention.
//!
//! Commit safety: a read returns only events whose transaction id is below its
//! snapshot's `xmin`. Every such transaction has finished, so no event can later appear
//! at or below the returned positions; events of transactions still in flight are
//! returned by a later read, after the cursor. Ordering is `(txid, seq)`.

use crate::audit::{self, AuditEvent};
use crate::{Ctx, Result, Store, StoreError, with_retry};
use chrono::{DateTime, Utc};
use persistora_core::api::MemoryEvent;
use persistora_core::events::{EventPosition, EventQuery, EventStart};
use persistora_core::{Principal, RelationType, Visibility};
use serde_json::json;
use sqlx::{Postgres, QueryBuilder, Row};
use std::str::FromStr;
use uuid::Uuid;

/// Rows examined per read, relative to the page size: events this agent may not read
/// are skipped, and the cursor advances past them, so a read always makes progress.
const SCAN_FACTOR: i64 = 10;
const MIN_SCAN: i64 = 1_000;

/// One page of the feed.
#[derive(Debug, Clone)]
pub struct EventPage {
    pub events: Vec<MemoryEvent>,
    /// Where the next read starts (past skipped, unreadable events too).
    pub next: EventPosition,
    /// More events are already available.
    pub has_more: bool,
}

fn parse_txid(s: &str) -> Result<u64> {
    s.parse()
        .map_err(|_| StoreError::Invalid("unexpected transaction id".into()))
}

impl Store {
    /// Reads one page of the caller's feed. `audit_action` names the read-audit event
    /// (`events.list`, or `events.stream` for the first read of a stream); `None` skips
    /// the audit row (later polls of an open stream).
    pub async fn list_events(
        &self,
        ctx: &Ctx,
        q: &EventQuery,
        audit_action: Option<&'static str>,
    ) -> Result<EventPage> {
        with_retry(|| self.list_events_once(ctx, q, audit_action)).await
    }

    async fn list_events_once(
        &self,
        ctx: &Ctx,
        q: &EventQuery,
        audit_action: Option<&'static str>,
    ) -> Result<EventPage> {
        let p = &ctx.principal;
        let (mut tx, _now) = self.begin_read(p, false).await?;
        let row = sqlx::query(
            "SELECT pg_snapshot_xmin(pg_current_snapshot())::text AS xmin, \
                    pg_snapshot_xmax(pg_current_snapshot())::text AS xmax, \
                    h.txid::text AS h_txid, h.seq AS h_seq \
             FROM (SELECT 1) one \
             LEFT JOIN memory_event_horizons h ON h.tenant_id = $1",
        )
        .bind(p.tenant_id)
        .fetch_one(&mut *tx)
        .await?;
        let xmin: String = row.try_get("xmin")?;
        let xmax = parse_txid(&row.try_get::<String, _>("xmax")?)?;
        let head = EventPosition {
            txid: parse_txid(&xmin)?,
            seq: 0,
        };
        let horizon = match row.try_get::<Option<String>, _>("h_txid")? {
            Some(t) => Some(EventPosition {
                txid: parse_txid(&t)?,
                seq: row.try_get("h_seq")?,
            }),
            None => None,
        };

        let after = match q.start {
            EventStart::Beginning => horizon.unwrap_or(EventPosition::START),
            EventStart::Now => {
                if let Some(action) = audit_action
                    && self.audit_reads()
                {
                    audit::write(
                        &mut tx,
                        &AuditEvent::success(ctx, action, None)
                            .resource("events")
                            .with_details(json!({ "count": 0 })),
                    )
                    .await?;
                }
                tx.commit().await?;
                return Ok(EventPage {
                    events: Vec::new(),
                    next: head,
                    has_more: false,
                });
            }
            EventStart::After(pos) => {
                if let Some(h) = horizon
                    && pos < h
                {
                    return Err(StoreError::Gone {
                        code: "cursor_expired",
                        message: "events after this cursor were removed by retention; \
                                  resume with `after=now` or without a cursor"
                            .into(),
                    });
                }
                // Every cursor this database hands out is at or below its snapshot's
                // xmin. One above xmax comes from another database (e.g. a cursor kept
                // across a logical restore into a new cluster, whose transaction ids
                // restart lower): it would wait for events that never come.
                if pos.txid > xmax {
                    return Err(StoreError::Gone {
                        code: "cursor_expired",
                        message: "this cursor does not belong to this database's feed \
                                  (e.g. after a restore); resume with `after=now` or \
                                  without a cursor"
                            .into(),
                    });
                }
                pos
            }
        };

        let scan = (i64::from(q.limit) * SCAN_FACTOR).max(MIN_SCAN);
        let mut qb = QueryBuilder::<Postgres>::new(
            "SELECT e.seq, e.txid::text AS txid, e.event_type, e.memory_id, e.version, \
                    e.owner_id, e.visibility, e.actor_id, e.related_id, e.relation_type, \
                    e.relation_id, e.occurred_at, ",
        );
        push_visible(&mut qb, p);
        qb.push(" AS visible FROM memory_events e WHERE e.tenant_id = ")
            .push_bind(p.tenant_id)
            .push(" AND e.txid < pg_snapshot_xmin(pg_current_snapshot()) AND (e.txid, e.seq) > (")
            .push_bind(after.txid.to_string())
            .push("::xid8, ")
            .push_bind(after.seq)
            .push(")");
        if let Some(m) = q.memory_id {
            qb.push(" AND (e.memory_id = ")
                .push_bind(m)
                .push(" OR e.related_id = ")
                .push_bind(m)
                .push(")");
        }
        if !q.types.is_empty() {
            let types: Vec<String> = q.types.iter().map(|t| (*t).to_string()).collect();
            qb.push(" AND e.event_type = ANY(")
                .push_bind(types)
                .push(")");
        }
        qb.push(" ORDER BY e.txid, e.seq LIMIT ").push_bind(scan);
        let rows = qb.build().fetch_all(&mut *tx).await?;

        let limit = q.limit as usize;
        let mut events = Vec::new();
        let mut next = after;
        let mut full = false;
        for r in &rows {
            let pos = EventPosition {
                txid: parse_txid(&r.try_get::<String, _>("txid")?)?,
                seq: r.try_get("seq")?,
            };
            if r.try_get::<bool, _>("visible")? {
                if events.len() == limit {
                    full = true;
                    break;
                }
                events.push(event_from_row(r, pos)?);
            }
            next = pos;
        }
        let has_more = full || rows.len() as i64 == scan;
        if !has_more {
            // Every finished transaction's events after the cursor were examined, and
            // none can still appear below the snapshot's xmin.
            next = next.max(head);
        }

        if let Some(action) = audit_action
            && self.audit_reads()
        {
            audit::write(
                &mut tx,
                &AuditEvent::success(ctx, action, None)
                    .resource("events")
                    .with_details(json!({ "count": events.len() })),
            )
            .await?;
        }
        tx.commit().await?;
        Ok(EventPage {
            events,
            next,
            has_more,
        })
    }

    /// Retention: deletes events that occurred before `before`, at most `batch` in
    /// total, tenant by tenant (RLS applies; no bypass). Only a prefix of each tenant's
    /// feed is deleted, and the highest deleted position is recorded so that a cursor
    /// below it gets 410 `cursor_expired` instead of silently missing events.
    pub async fn prune_events(&self, before: DateTime<Utc>, batch: i64) -> Result<u64> {
        let tenants: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM tenants ORDER BY id")
            .fetch_all(&self.pool)
            .await?;
        let mut total = 0u64;
        for tenant_id in tenants {
            let remaining = batch - total as i64;
            if remaining <= 0 {
                break;
            }
            total += self
                .prune_tenant_events(tenant_id, before, remaining)
                .await?;
        }
        Ok(total)
    }

    /// Retention for one tenant (see [`Self::prune_events`]); returns the number deleted.
    pub async fn prune_tenant_events(
        &self,
        tenant_id: Uuid,
        before: DateTime<Utc>,
        batch: i64,
    ) -> Result<u64> {
        let mut tx = self.begin_tenant_maintenance(tenant_id).await?;
        // The first `batch` finished events in feed order; delete the longest prefix
        // of them that is older than the cutoff.
        let rows = sqlx::query(
            "WITH firstn AS ( \
                 SELECT txid, seq, occurred_at FROM memory_events \
                 WHERE tenant_id = $1 AND txid < pg_snapshot_xmin(pg_current_snapshot()) \
                 ORDER BY txid, seq LIMIT $3), \
             stop AS ( \
                 SELECT txid, seq FROM firstn WHERE occurred_at >= $2 \
                 ORDER BY txid, seq LIMIT 1), \
             doomed AS ( \
                 SELECT f.txid, f.seq FROM firstn f \
                 WHERE NOT EXISTS (SELECT 1 FROM stop s WHERE (f.txid, f.seq) >= (s.txid, s.seq))) \
             DELETE FROM memory_events e USING doomed d \
             WHERE e.tenant_id = $1 AND e.txid = d.txid AND e.seq = d.seq \
             RETURNING e.txid::text AS txid, e.seq",
        )
        .bind(tenant_id)
        .bind(before)
        .bind(batch)
        .fetch_all(&mut *tx)
        .await?;
        let mut max: Option<EventPosition> = None;
        for r in &rows {
            let pos = EventPosition {
                txid: parse_txid(&r.try_get::<String, _>("txid")?)?,
                seq: r.try_get("seq")?,
            };
            max = max.max(Some(pos));
        }
        if let Some(h) = max {
            sqlx::query(
                "INSERT INTO memory_event_horizons (tenant_id, txid, seq, pruned_at) \
                 VALUES ($1, $2::xid8, $3, now()) \
                 ON CONFLICT (tenant_id) DO UPDATE \
                 SET txid = EXCLUDED.txid, seq = EXCLUDED.seq, pruned_at = EXCLUDED.pruned_at \
                 WHERE (memory_event_horizons.txid, memory_event_horizons.seq) \
                       < (EXCLUDED.txid, EXCLUDED.seq)",
            )
            .bind(tenant_id)
            .bind(h.txid.to_string())
            .bind(h.seq)
            .execute(&mut *tx)
            .await?;
            audit::write(
                &mut tx,
                &AuditEvent {
                    tenant_id: Some(tenant_id),
                    agent_id: None,
                    action: "events.prune",
                    resource_type: Some("events"),
                    resource_id: None,
                    outcome: "success",
                    request_id: None,
                    details: json!({ "deleted": rows.len() }),
                },
            )
            .await?;
        }
        tx.commit().await?;
        Ok(rows.len() as u64)
    }
}

/// Per-event authorization, evaluated at delivery time with the same rules as the
/// REST reads:
/// - admins: every event of the tenant;
/// - memory events: the owner always; other agents only if the memory was
///   tenant-visible when the change was recorded AND is tenant-visible now
///   (`Principal::can_read_version`; a purged memory no longer exists, so only its
///   owner and admins see its events);
/// - relationship events: both endpoints readable now (`Principal::can_read`).
fn push_visible(qb: &mut QueryBuilder<Postgres>, p: &Principal) {
    if p.role.is_admin() {
        qb.push("TRUE");
        return;
    }
    qb.push(
        "COALESCE(CASE WHEN e.event_type = 'relation.created' THEN \
             EXISTS (SELECT 1 FROM memories s WHERE s.tenant_id = e.tenant_id \
                     AND s.id = e.memory_id AND (s.agent_id = ",
    )
    .push_bind(p.agent_id)
    .push(
        " OR s.visibility = 'tenant')) \
         AND EXISTS (SELECT 1 FROM memories t WHERE t.tenant_id = e.tenant_id \
                     AND t.id = e.related_id AND (t.agent_id = ",
    )
    .push_bind(p.agent_id)
    .push(" OR t.visibility = 'tenant')) ELSE e.owner_id = ")
    .push_bind(p.agent_id)
    .push(
        " OR (e.visibility = 'tenant' AND EXISTS (SELECT 1 FROM memories m \
              WHERE m.tenant_id = e.tenant_id AND m.id = e.memory_id \
              AND m.visibility = 'tenant')) END, FALSE)",
    );
}

fn event_from_row(r: &sqlx::postgres::PgRow, pos: EventPosition) -> Result<MemoryEvent> {
    let visibility: Option<String> = r.try_get("visibility")?;
    let relation_type: Option<String> = r.try_get("relation_type")?;
    Ok(MemoryEvent {
        id: pos.seq,
        cursor: pos.encode(),
        event_type: r.try_get("event_type")?,
        memory_id: r.try_get("memory_id")?,
        version: r.try_get("version")?,
        owner_id: r.try_get("owner_id")?,
        visibility: visibility.and_then(|v| Visibility::from_str(&v).ok()),
        actor_id: r.try_get("actor_id")?,
        related_id: r.try_get("related_id")?,
        relation_type: relation_type.and_then(|t| RelationType::from_str(&t).ok()),
        relation_id: r.try_get("relation_id")?,
        occurred_at: r.try_get("occurred_at")?,
    })
}
