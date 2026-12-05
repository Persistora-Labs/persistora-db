//! Memory lifecycle persistence: policies (tenant configuration, admin-managed),
//! read-only preview and explicit, per-item apply.
//!
//! - Preview runs in one `REPEATABLE READ` snapshot with one reference time, over live
//!   memories the caller may read; it writes nothing but the optional read audit.
//! - Apply re-evaluates every item at apply time, in its own transaction, under the
//!   memory's row lock: the memory must still be readable (else `not_found`), modifiable
//!   by the caller (else `forbidden`), at the expected version and still matched by the
//!   enabled policy. The change goes through the versioned write path (version row +
//!   audit row; the change feed trigger adds the event) in that same transaction.
//!   Nothing is merged or purged; a dry run (the default) changes nothing.

use crate::audit::{self, AuditEvent};
use crate::memories::{db_now, lock_key, snapshot};
use crate::{Ctx, Result, Store, StoreError, with_retry};
use chrono::{DateTime, Duration, Utc};
use persistora_core::api::{
    CreateLifecyclePolicyRequest, LifecycleAction, LifecycleApplyItem, LifecycleApplyResult,
    LifecycleMatch, LifecyclePolicy, LifecycleRecommendation,
};
use persistora_core::lifecycle::{MAX_POLICIES, Subject, evaluate, recommendation_id};
use persistora_core::{ChangeKind, MemoryType, Principal};
use serde_json::json;
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, Postgres, QueryBuilder, Row};
use uuid::Uuid;

const POLICY_COLS: &str = "id, name, action, criteria, expire_after_hours, importance_factor, \
     enabled, created_by, created_at, updated_at";

/// Columns a policy may look at (no content, no embedding), plus supersession.
const SUBJECT_COLS: &str = "m.id, m.version, m.agent_id, m.visibility, m.memory_type, \
     m.importance, m.confidence, m.updated_at, m.valid_to, m.expires_at, \
     EXISTS (SELECT 1 FROM memory_relations r WHERE r.tenant_id = m.tenant_id \
             AND r.target_id = m.id AND r.relation_type = 'supersedes') AS superseded";

#[derive(Debug, Clone)]
pub struct LifecyclePreview {
    pub recommendations: Vec<LifecycleRecommendation>,
    pub policies: u32,
    pub examined: u32,
    pub truncated: bool,
    pub reference_time: DateTime<Utc>,
}

fn policy_from_row(row: &PgRow) -> Result<LifecyclePolicy> {
    let action: String = row.try_get("action")?;
    let criteria: serde_json::Value = row.try_get("criteria")?;
    let matcher: LifecycleMatch = serde_json::from_value(criteria)
        .map_err(|e| StoreError::Invalid(format!("stored lifecycle criteria: {e}")))?;
    Ok(LifecyclePolicy {
        id: row.try_get("id")?,
        name: row.try_get("name")?,
        action: action.parse().map_err(StoreError::Invalid)?,
        matcher,
        expire_after_hours: row
            .try_get::<Option<i32>, _>("expire_after_hours")?
            .map(|h| h.max(0) as u32),
        importance_factor: row.try_get("importance_factor")?,
        enabled: row.try_get("enabled")?,
        created_by: row.try_get("created_by")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

struct Candidate {
    subject: Subject,
    owner: Uuid,
    visibility: persistora_core::Visibility,
}

fn candidate_from_row(row: &PgRow) -> Result<Candidate> {
    let memory_type: String = row.try_get("memory_type")?;
    let visibility: String = row.try_get("visibility")?;
    Ok(Candidate {
        subject: Subject {
            id: row.try_get("id")?,
            version: row.try_get("version")?,
            memory_type: memory_type
                .parse::<MemoryType>()
                .map_err(StoreError::Invalid)?,
            importance: row.try_get("importance")?,
            confidence: row.try_get("confidence")?,
            updated_at: row.try_get("updated_at")?,
            valid_to: row.try_get("valid_to")?,
            expires_at: row.try_get("expires_at")?,
            superseded: row.try_get("superseded")?,
        },
        owner: row.try_get("agent_id")?,
        visibility: visibility.parse().map_err(StoreError::Invalid)?,
    })
}

/// SQL pre-filter equivalent to [`evaluate`]'s criteria (alias `m`, live memories only),
/// so that `LIMIT` cuts matches rather than candidates. `evaluate` stays the authority.
fn push_criteria(qb: &mut QueryBuilder<Postgres>, policy: &LifecyclePolicy, now: DateTime<Utc>) {
    let m = &policy.matcher;
    qb.push(" AND m.updated_at <= ")
        .push_bind(now - Duration::hours(i64::from(m.unchanged_for_hours)));
    if let Some(types) = &m.memory_types {
        let names: Vec<String> = types.iter().map(|t| t.as_str().to_owned()).collect();
        qb.push(" AND m.memory_type = ANY(")
            .push_bind(names)
            .push("::text[])");
    }
    if let Some(max) = m.max_importance {
        qb.push(" AND m.importance <= ").push_bind(max);
    }
    if let Some(max) = m.max_confidence {
        qb.push(" AND m.confidence <= ").push_bind(max);
    }
    if let Some(want) = m.superseded {
        qb.push(if want { " AND " } else { " AND NOT " }).push(
            "EXISTS (SELECT 1 FROM memory_relations r WHERE r.tenant_id = m.tenant_id \
             AND r.target_id = m.id AND r.relation_type = 'supersedes')",
        );
    }
    match m.validity_ended {
        Some(true) => {
            qb.push(" AND m.valid_to IS NOT NULL AND m.valid_to <= ")
                .push_bind(now);
        }
        Some(false) => {
            qb.push(" AND (m.valid_to IS NULL OR m.valid_to > ")
                .push_bind(now)
                .push(")");
        }
        None => {}
    }
    match policy.action {
        LifecycleAction::Expire => {
            let at = now + Duration::hours(i64::from(policy.expire_after_hours.unwrap_or(0)));
            qb.push(" AND (m.expires_at IS NULL OR m.expires_at > ")
                .push_bind(at)
                .push(")");
        }
        LifecycleAction::LowerImportance => {
            qb.push(" AND m.importance > 0");
        }
        LifecycleAction::Delete => {}
    }
}

fn push_readable(qb: &mut QueryBuilder<Postgres>, p: &Principal) {
    if !p.role.is_admin() {
        qb.push(" AND (m.agent_id = ")
            .push_bind(p.agent_id)
            .push(" OR m.visibility = 'tenant')");
    }
}

fn admin_only(p: &Principal) -> Result<()> {
    if p.role.is_admin() {
        Ok(())
    } else {
        Err(StoreError::Forbidden(
            "lifecycle policies are managed by tenant admins".into(),
        ))
    }
}

/// Load one policy. With `share_lock` the row is read `FOR SHARE` and stays locked until
/// the transaction ends: an apply holds it while it changes the memory, so a concurrent
/// disable or delete either waits for that item or is seen by it (the policy is
/// re-checked under lock, AGENTS.md invariant 26).
async fn load_policy(
    conn: &mut PgConnection,
    tenant_id: Uuid,
    id: Uuid,
    share_lock: bool,
) -> Result<Option<LifecyclePolicy>> {
    let lock = if share_lock { " FOR SHARE" } else { "" };
    let row = sqlx::query(sql!(
        "SELECT {POLICY_COLS} FROM lifecycle_policies WHERE tenant_id = $1 AND id = $2{lock}"
    ))
    .bind(tenant_id)
    .bind(id)
    .fetch_optional(conn)
    .await?;
    row.as_ref().map(policy_from_row).transpose()
}

fn skipped(item: &LifecycleApplyItem, outcome: &str, version: Option<i32>) -> LifecycleApplyResult {
    LifecycleApplyResult {
        policy_id: item.policy_id,
        memory_id: item.memory_id,
        outcome: outcome.to_owned(),
        recommendation_id: None,
        version,
        change: None,
        reasons: Vec::new(),
    }
}

impl Store {
    pub async fn create_lifecycle_policy(
        &self,
        ctx: &Ctx,
        req: &CreateLifecyclePolicyRequest,
    ) -> Result<LifecyclePolicy> {
        let p = &ctx.principal;
        admin_only(p)?;
        let mut tx = self.begin_scoped(p).await?;
        // Serialize policy creation per tenant so the count limit holds.
        lock_key(&mut tx, &format!("lifecycle-policies:{}", p.tenant_id)).await?;
        let n: i64 =
            sqlx::query_scalar("SELECT count(*) FROM lifecycle_policies WHERE tenant_id = $1")
                .bind(p.tenant_id)
                .fetch_one(&mut *tx)
                .await?;
        if n >= MAX_POLICIES {
            return Err(StoreError::Conflict {
                code: "too_many_policies",
                message: format!("a tenant may have at most {MAX_POLICIES} lifecycle policies"),
            });
        }
        let ts = db_now(&mut tx, None).await?;
        let criteria = serde_json::to_value(&req.matcher)
            .map_err(|e| StoreError::Invalid(format!("criteria: {e}")))?;
        let row = sqlx::query(sql!(
            "INSERT INTO lifecycle_policies (tenant_id, id, name, action, criteria, \
             expire_after_hours, importance_factor, enabled, created_by, created_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $10) \
             ON CONFLICT (tenant_id, name) DO NOTHING RETURNING {POLICY_COLS}"
        ))
        .bind(p.tenant_id)
        .bind(Uuid::now_v7())
        .bind(&req.name)
        .bind(req.action.as_str())
        .bind(criteria)
        .bind(req.expire_after_hours.map(|h| h as i32))
        .bind(req.importance_factor)
        .bind(req.enabled.unwrap_or(true))
        .bind(p.agent_id)
        .bind(ts)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| StoreError::Conflict {
            code: "policy_name_taken",
            message: format!("a lifecycle policy named `{}` already exists", req.name),
        })?;
        let policy = policy_from_row(&row)?;
        audit::write(
            &mut tx,
            &AuditEvent::success(ctx, "lifecycle.policy.create", Some(policy.id))
                .resource("lifecycle_policy")
                .with_details(json!({
                    "action": policy.action.as_str(),
                    "enabled": policy.enabled,
                })),
        )
        .await?;
        tx.commit().await?;
        Ok(policy)
    }

    /// Every policy of the caller's tenant, by name. Readable by every agent of the
    /// tenant: policies are configuration, not memory content.
    pub async fn list_lifecycle_policies(&self, ctx: &Ctx) -> Result<Vec<LifecyclePolicy>> {
        let p = &ctx.principal;
        let (mut tx, _) = self.begin_read(p, false).await?;
        let rows = sqlx::query(sql!(
            "SELECT {POLICY_COLS} FROM lifecycle_policies WHERE tenant_id = $1 ORDER BY name, id"
        ))
        .bind(p.tenant_id)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        rows.iter().map(policy_from_row).collect()
    }

    pub async fn set_lifecycle_policy_enabled(
        &self,
        ctx: &Ctx,
        id: Uuid,
        enabled: bool,
    ) -> Result<LifecyclePolicy> {
        let p = &ctx.principal;
        admin_only(p)?;
        let mut tx = self.begin_scoped(p).await?;
        let ts = db_now(&mut tx, None).await?;
        let row = sqlx::query(sql!(
            "UPDATE lifecycle_policies SET enabled = $3, updated_at = GREATEST($4, updated_at) \
             WHERE tenant_id = $1 AND id = $2 RETURNING {POLICY_COLS}"
        ))
        .bind(p.tenant_id)
        .bind(id)
        .bind(enabled)
        .bind(ts)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(StoreError::NotFound)?;
        let policy = policy_from_row(&row)?;
        audit::write(
            &mut tx,
            &AuditEvent::success(ctx, "lifecycle.policy.update", Some(id))
                .resource("lifecycle_policy")
                .with_details(json!({ "enabled": enabled })),
        )
        .await?;
        tx.commit().await?;
        Ok(policy)
    }

    pub async fn delete_lifecycle_policy(&self, ctx: &Ctx, id: Uuid) -> Result<()> {
        let p = &ctx.principal;
        admin_only(p)?;
        let mut tx = self.begin_scoped(p).await?;
        let n = sqlx::query("DELETE FROM lifecycle_policies WHERE tenant_id = $1 AND id = $2")
            .bind(p.tenant_id)
            .bind(id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if n == 0 {
            return Err(StoreError::NotFound);
        }
        audit::write(
            &mut tx,
            &AuditEvent::success(ctx, "lifecycle.policy.delete", Some(id))
                .resource("lifecycle_policy"),
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Read-only, deterministic preview: every enabled policy (or the given ones, which
    /// must exist and be enabled) evaluated against the caller's readable, live memories
    /// at one reference time. Order: policy (name, id), then memory (updated_at, id).
    pub async fn lifecycle_preview(
        &self,
        ctx: &Ctx,
        policy_ids: Option<&[Uuid]>,
        limit: u32,
    ) -> Result<LifecyclePreview> {
        with_retry(|| self.lifecycle_preview_once(ctx, policy_ids, limit)).await
    }

    async fn lifecycle_preview_once(
        &self,
        ctx: &Ctx,
        policy_ids: Option<&[Uuid]>,
        limit: u32,
    ) -> Result<LifecyclePreview> {
        let p = &ctx.principal;
        let (mut tx, now) = self.begin_read(p, false).await?;
        let rows = sqlx::query(sql!(
            "SELECT {POLICY_COLS} FROM lifecycle_policies WHERE tenant_id = $1 ORDER BY name, id"
        ))
        .bind(p.tenant_id)
        .fetch_all(&mut *tx)
        .await?;
        let all: Vec<LifecyclePolicy> = rows.iter().map(policy_from_row).collect::<Result<_>>()?;
        let policies: Vec<&LifecyclePolicy> = match policy_ids {
            None => all.iter().filter(|x| x.enabled).collect(),
            Some(ids) => {
                for id in ids {
                    match all.iter().find(|x| x.id == *id) {
                        None => return Err(StoreError::NotFound),
                        Some(x) if !x.enabled => {
                            return Err(StoreError::BadRequest {
                                code: "policy_disabled",
                                message: format!("lifecycle policy {id} is disabled"),
                            });
                        }
                        Some(_) => {}
                    }
                }
                all.iter().filter(|x| ids.contains(&x.id)).collect()
            }
        };

        let mut recommendations = Vec::new();
        let mut examined = 0u32;
        let mut truncated = false;
        for policy in &policies {
            let remaining = limit as usize - recommendations.len();
            if remaining == 0 {
                truncated = true;
                break;
            }
            let mut qb = QueryBuilder::<Postgres>::new(format!(
                "SELECT {SUBJECT_COLS} FROM memories m WHERE m.tenant_id = "
            ));
            qb.push_bind(p.tenant_id)
                .push(" AND m.deleted_at IS NULL AND (m.expires_at IS NULL OR m.expires_at > ")
                .push_bind(now)
                .push(")");
            push_criteria(&mut qb, policy, now);
            push_readable(&mut qb, p);
            qb.push(" ORDER BY m.updated_at, m.id LIMIT ")
                .push_bind(remaining as i64 + 1);
            let rows = qb.build().fetch_all(&mut *tx).await?;
            if rows.len() > remaining {
                truncated = true;
            }
            for row in rows.iter().take(remaining) {
                examined += 1;
                let c = candidate_from_row(row)?;
                if !p.can_read(c.owner, c.visibility) {
                    continue; // unreachable: filtered in SQL; kept as defence in depth
                }
                if let Some(e) = evaluate(policy, &c.subject, now) {
                    recommendations.push(LifecycleRecommendation {
                        id: recommendation_id(policy.id, c.subject.id, c.subject.version),
                        policy_id: policy.id,
                        policy_name: policy.name.clone(),
                        memory_id: c.subject.id,
                        memory_version: c.subject.version,
                        owner_id: c.owner,
                        memory_type: c.subject.memory_type,
                        reasons: e.reasons,
                        change: e.change,
                        can_apply: p.can_modify(c.owner),
                    });
                }
            }
        }
        if self.audit_reads() {
            audit::write(
                &mut tx,
                &AuditEvent::success(ctx, "lifecycle.preview", None).with_details(json!({
                    "policies": policies.len(),
                    "examined": examined,
                    "recommendations": recommendations.len(),
                    "truncated": truncated,
                })),
            )
            .await?;
        }
        tx.commit().await?;
        Ok(LifecyclePreview {
            recommendations,
            policies: policies.len() as u32,
            examined,
            truncated,
            reference_time: now,
        })
    }

    /// Apply (or, with `dry_run`, re-check) each item in its own transaction, then write
    /// one `lifecycle.apply` summary audit event. Item failures are outcomes, not errors.
    pub async fn lifecycle_apply(
        &self,
        ctx: &Ctx,
        items: &[LifecycleApplyItem],
        dry_run: bool,
    ) -> Result<Vec<LifecycleApplyResult>> {
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            out.push(with_retry(|| self.lifecycle_apply_one(ctx, item, dry_run)).await?);
        }
        let count = |o: &str| out.iter().filter(|r| r.outcome == o).count();
        let p = &ctx.principal;
        let mut tx = self.begin_scoped(p).await?;
        audit::write(
            &mut tx,
            &AuditEvent::success(ctx, "lifecycle.apply", None).with_details(json!({
                "dry_run": dry_run,
                "items": items.len(),
                "applied": count("applied"),
                "would_apply": count("would_apply"),
                "skipped": items.len() - count("applied") - count("would_apply"),
            })),
        )
        .await?;
        tx.commit().await?;
        Ok(out)
    }

    async fn lifecycle_apply_one(
        &self,
        ctx: &Ctx,
        item: &LifecycleApplyItem,
        dry_run: bool,
    ) -> Result<LifecycleApplyResult> {
        let p = &ctx.principal;
        let mut tx = self.begin_scoped(p).await?;
        let Some(policy) = load_policy(&mut tx, p.tenant_id, item.policy_id, !dry_run).await?
        else {
            return Ok(skipped(item, "policy_not_found", None));
        };
        if !policy.enabled {
            return Ok(skipped(item, "policy_disabled", None));
        }
        let lock = if dry_run { "" } else { " FOR UPDATE OF m" };
        let row = sqlx::query(sql!(
            "SELECT {SUBJECT_COLS} FROM memories m WHERE m.id = $1 AND m.tenant_id = $2 \
             AND m.deleted_at IS NULL AND (m.expires_at IS NULL OR m.expires_at > now()){lock}"
        ))
        .bind(item.memory_id)
        .bind(p.tenant_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(row) = row else {
            return Ok(skipped(item, "not_found", None));
        };
        let c = candidate_from_row(&row)?;
        if !p.can_read(c.owner, c.visibility) {
            return Ok(skipped(item, "not_found", None));
        }
        if !p.can_modify(c.owner) {
            return Ok(skipped(item, "forbidden", None));
        }
        if c.subject.version != item.expected_version {
            return Ok(skipped(item, "version_conflict", Some(c.subject.version)));
        }
        let now = db_now(&mut tx, Some(c.subject.updated_at)).await?;
        let Some(eval) = evaluate(&policy, &c.subject, now) else {
            return Ok(skipped(item, "no_longer_matches", Some(c.subject.version)));
        };
        let rec_id = recommendation_id(policy.id, c.subject.id, c.subject.version);
        if dry_run {
            tx.rollback().await?;
            return Ok(LifecycleApplyResult {
                policy_id: item.policy_id,
                memory_id: item.memory_id,
                outcome: "would_apply".into(),
                recommendation_id: Some(rec_id),
                version: Some(c.subject.version),
                change: Some(eval.change),
                reasons: eval.reasons,
            });
        }

        let reason = format!("lifecycle policy {} ({})", policy.name, policy.id);
        let id = item.memory_id;
        let (version, kind, audit_action) = match policy.action {
            LifecycleAction::Delete => {
                let v: i32 = sqlx::query_scalar(
                    "UPDATE memories SET deleted_at = $3, updated_at = $3, version = version + 1 \
                     WHERE id = $1 AND tenant_id = $2 RETURNING version",
                )
                .bind(id)
                .bind(p.tenant_id)
                .bind(now)
                .fetch_one(&mut *tx)
                .await?;
                (v, ChangeKind::Delete, "memory.delete")
            }
            LifecycleAction::Expire => {
                let v: i32 = sqlx::query_scalar(
                    "UPDATE memories SET expires_at = $3, updated_at = $4, version = version + 1 \
                     WHERE id = $1 AND tenant_id = $2 RETURNING version",
                )
                .bind(id)
                .bind(p.tenant_id)
                .bind(eval.change.expires_at)
                .bind(now)
                .fetch_one(&mut *tx)
                .await?;
                (v, ChangeKind::Update, "memory.update")
            }
            LifecycleAction::LowerImportance => {
                let v: i32 = sqlx::query_scalar(
                    "UPDATE memories SET importance = $3, updated_at = $4, version = version + 1 \
                     WHERE id = $1 AND tenant_id = $2 RETURNING version",
                )
                .bind(id)
                .bind(p.tenant_id)
                .bind(eval.change.importance)
                .bind(now)
                .fetch_one(&mut *tx)
                .await?;
                (v, ChangeKind::Update, "memory.update")
            }
        };
        snapshot(
            &mut tx,
            id,
            p.tenant_id,
            kind,
            Some(p.agent_id),
            Some(&reason),
            now,
        )
        .await?;
        audit::write(
            &mut tx,
            &AuditEvent::success(ctx, audit_action, Some(id)).with_details(json!({
                "version": version,
                "content_changed": false,
                "lifecycle_policy_id": policy.id,
                "lifecycle_action": policy.action.as_str(),
                "recommendation_id": rec_id,
            })),
        )
        .await?;
        tx.commit().await?;
        Ok(LifecycleApplyResult {
            policy_id: item.policy_id,
            memory_id: item.memory_id,
            outcome: "applied".into(),
            recommendation_id: Some(rec_id),
            version: Some(version),
            change: Some(eval.change),
            reasons: eval.reasons,
        })
    }
}
