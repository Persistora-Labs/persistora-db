//! Memory lifecycle (`/v1/lifecycle/*`) against a real database: policies are
//! admin-managed tenant configuration (403 for others, 404 across tenants); preview is
//! read-only, deterministic, explainable, content-free and sees only readable memories;
//! apply is a dry run unless asked, re-checks every item at apply time (readability,
//! modify right, expected version, still matching, policy enabled) and changes memories
//! only through the versioned, audited write path. Database-backed
//! (PostgreSQL + pgvector).

use persistora_client::Client;
use persistora_core::api::*;
use persistora_core::{ChangeKind, MemoryType, Role, Visibility};
use persistora_tests::*;
use std::time::{Duration, Instant};
use uuid::Uuid;

fn mem(content: &str, t: MemoryType, vis: Visibility, importance: f32) -> CreateMemoryRequest {
    CreateMemoryRequest {
        memory_type: t,
        content: content.into(),
        visibility: Some(vis),
        importance: Some(importance),
        deduplicate: Some(false),
        ..Default::default()
    }
}

fn policy(name: &str, action: LifecycleAction, m: LifecycleMatch) -> CreateLifecyclePolicyRequest {
    CreateLifecyclePolicyRequest {
        name: unique(name),
        action,
        matcher: m,
        expire_after_hours: (action == LifecycleAction::Expire).then_some(24),
        importance_factor: (action == LifecycleAction::LowerImportance).then_some(0.5),
        enabled: None,
    }
}

fn low_importance() -> LifecycleMatch {
    LifecycleMatch {
        unchanged_for_hours: 0,
        max_importance: Some(0.2),
        ..Default::default()
    }
}

fn only(id: Uuid) -> LifecyclePreviewRequest {
    LifecyclePreviewRequest {
        policy_ids: Some(vec![id]),
        limit: None,
    }
}

fn item(p: Uuid, m: Uuid, v: i32) -> LifecycleApplyItem {
    LifecycleApplyItem {
        policy_id: p,
        memory_id: m,
        expected_version: v,
    }
}

async fn apply(
    c: &Client,
    items: Vec<LifecycleApplyItem>,
    dry_run: Option<bool>,
) -> LifecycleApplyResponse {
    c.lifecycle_apply(&LifecycleApplyRequest { items, dry_run })
        .await
        .expect("apply")
}

async fn audit(admin: &Client, action: &str, resource: Option<Uuid>) -> Vec<AuditRecord> {
    admin
        .list_audit(&ListAuditParams {
            action: Some(action.into()),
            resource_id: resource,
            limit: Some(100),
            ..Default::default()
        })
        .await
        .expect("audit")
        .events
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn policies_are_admin_managed_and_tenant_closed() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let writer = new_agent(&ts, &admin, Role::Writer, None).await;
    let reader = new_agent(&ts, &admin, Role::Reader, None).await;
    let other = new_tenant(&ts).await;

    let req = policy("stale", LifecycleAction::Delete, low_importance());
    for c in [&writer, &reader] {
        let e = c.create_lifecycle_policy(&req).await.unwrap_err();
        assert_eq!(e.status(), Some(403), "only admins manage policies");
    }
    let p = admin.create_lifecycle_policy(&req).await.expect("create");
    assert!(p.enabled);
    assert_eq!(p.matcher, req.matcher);
    let dup = admin.create_lifecycle_policy(&req).await.unwrap_err();
    assert_eq!(
        (dup.status(), dup.code()),
        (Some(409), Some("policy_name_taken"))
    );
    let mut bad = policy("bad", LifecycleAction::Expire, low_importance());
    bad.expire_after_hours = None;
    assert_eq!(
        admin
            .create_lifecycle_policy(&bad)
            .await
            .unwrap_err()
            .status(),
        Some(400)
    );

    // Every agent of the tenant can read policies; other tenants cannot see them.
    for c in [&writer, &reader] {
        let ps = c.lifecycle_policies().await.unwrap().policies;
        assert_eq!(ps.iter().map(|x| x.id).collect::<Vec<_>>(), vec![p.id]);
    }
    assert!(
        other
            .lifecycle_policies()
            .await
            .unwrap()
            .policies
            .is_empty()
    );
    assert_eq!(
        other
            .set_lifecycle_policy_enabled(p.id, false)
            .await
            .unwrap_err()
            .status(),
        Some(404)
    );
    assert_eq!(
        other
            .delete_lifecycle_policy(p.id)
            .await
            .unwrap_err()
            .status(),
        Some(404)
    );
    assert_eq!(
        other
            .lifecycle_preview(&only(p.id))
            .await
            .unwrap_err()
            .status(),
        Some(404)
    );
    let r = apply(&other, vec![item(p.id, Uuid::now_v7(), 1)], Some(false)).await;
    assert_eq!(r.results[0].outcome, "policy_not_found");
    assert_eq!(
        writer
            .set_lifecycle_policy_enabled(p.id, false)
            .await
            .unwrap_err()
            .status(),
        Some(403)
    );

    // Disabled policies are neither previewed nor applied.
    let m = writer
        .create_memory(&mem("low", MemoryType::Episodic, Visibility::Private, 0.1))
        .await
        .unwrap()
        .memory;
    let off = admin
        .set_lifecycle_policy_enabled(p.id, false)
        .await
        .unwrap();
    assert!(!off.enabled);
    let pre = writer
        .lifecycle_preview(&LifecyclePreviewRequest::default())
        .await
        .unwrap();
    assert_eq!((pre.policies, pre.recommendations.len()), (0, 0));
    let e = writer.lifecycle_preview(&only(p.id)).await.unwrap_err();
    assert_eq!((e.status(), e.code()), (Some(400), Some("policy_disabled")));
    let r = apply(&writer, vec![item(p.id, m.id, 1)], Some(false)).await;
    assert_eq!(r.results[0].outcome, "policy_disabled");
    assert!(
        writer.get_memory(m.id, None, false).await.is_ok(),
        "nothing deleted"
    );

    admin.delete_lifecycle_policy(p.id).await.expect("delete");
    assert!(
        admin
            .lifecycle_policies()
            .await
            .unwrap()
            .policies
            .is_empty()
    );

    let created = audit(&admin, "lifecycle.policy.create", Some(p.id)).await;
    assert_eq!(created.len(), 1);
    assert_eq!(
        created[0].resource_type.as_deref(),
        Some("lifecycle_policy")
    );
    assert_eq!(
        audit(&admin, "lifecycle.policy.update", Some(p.id))
            .await
            .len(),
        1
    );
    assert_eq!(
        audit(&admin, "lifecycle.policy.delete", Some(p.id))
            .await
            .len(),
        1
    );
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn preview_is_read_only_deterministic_and_authorized() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let a = new_agent(&ts, &admin, Role::Writer, None).await;
    let b = new_agent(&ts, &admin, Role::Writer, None).await;
    let reader = new_agent(&ts, &admin, Role::Reader, None).await;
    let secret = unique("SECRET-CONTENT");

    let shared = a
        .create_memory(&mem(&secret, MemoryType::Episodic, Visibility::Tenant, 0.1))
        .await
        .unwrap()
        .memory;
    let private = a
        .create_memory(&mem(
            &secret,
            MemoryType::Episodic,
            Visibility::Private,
            0.15,
        ))
        .await
        .unwrap()
        .memory;
    let important = a
        .create_memory(&mem(&secret, MemoryType::Episodic, Visibility::Tenant, 0.9))
        .await
        .unwrap()
        .memory;
    let b_private = b
        .create_memory(&mem(
            &secret,
            MemoryType::Semantic,
            Visibility::Private,
            0.1,
        ))
        .await
        .unwrap()
        .memory;

    let lower = admin
        .create_lifecycle_policy(&policy(
            "lower",
            LifecycleAction::LowerImportance,
            low_importance(),
        ))
        .await
        .unwrap();
    // Fresh memories never match an age criterion.
    let old = admin
        .create_lifecycle_policy(&policy(
            "old",
            LifecycleAction::Delete,
            LifecycleMatch {
                unchanged_for_hours: 1000,
                ..Default::default()
            },
        ))
        .await
        .unwrap();

    let ids = |r: &LifecyclePreviewResponse| -> Vec<(Uuid, bool)> {
        r.recommendations
            .iter()
            .map(|x| (x.memory_id, x.can_apply))
            .collect()
    };
    let pa = a
        .lifecycle_preview(&LifecyclePreviewRequest::default())
        .await
        .unwrap();
    assert_eq!(pa.policies, 2);
    assert!(!pa.applied);
    let mut got = ids(&pa);
    got.sort();
    let mut want = vec![(shared.id, true), (private.id, true)];
    want.sort();
    assert_eq!(
        got, want,
        "own + tenant-visible, criteria applied, never another agent's private memory"
    );
    assert!(
        pa.recommendations
            .iter()
            .all(|r| r.policy_id == lower.id && r.policy_id != old.id)
    );
    assert!(
        !ids(&pa)
            .iter()
            .any(|(id, _)| *id == important.id || *id == b_private.id)
    );

    let r = pa
        .recommendations
        .iter()
        .find(|r| r.memory_id == shared.id)
        .unwrap();
    assert_eq!(r.memory_version, 1);
    assert_eq!(r.change.action, LifecycleAction::LowerImportance);
    assert_eq!(r.change.importance, Some(0.05));
    assert!(
        r.reasons
            .iter()
            .any(|s| s == "importance 0.1 <= 0.2 (max_importance)"),
        "{:?}",
        r.reasons
    );
    assert!(r.id.starts_with("l1."));
    assert!(
        !serde_json::to_string(&pa).unwrap().contains(&secret),
        "preview never carries content"
    );

    // Deterministic: the same snapshot of data gives the same recommendations and ids.
    let again = a
        .lifecycle_preview(&LifecyclePreviewRequest::default())
        .await
        .unwrap();
    assert_eq!(again.recommendations, pa.recommendations);

    // B sees A's tenant memory (cannot apply it) and its own private one, not A's private.
    let mut pb = ids(&b
        .lifecycle_preview(&LifecyclePreviewRequest::default())
        .await
        .unwrap());
    pb.sort();
    let mut want = vec![(shared.id, false), (b_private.id, true)];
    want.sort();
    assert_eq!(pb, want);

    // A reader can preview (read-only) with bounded output.
    let pr = reader
        .lifecycle_preview(&LifecyclePreviewRequest {
            policy_ids: None,
            limit: Some(1),
        })
        .await
        .unwrap();
    assert_eq!(pr.recommendations.len(), 1);
    assert!(pr.truncated);
    assert!(!pr.recommendations[0].can_apply);

    // Nothing changed.
    for id in [shared.id, private.id] {
        let m = a.get_memory(id, None, false).await.unwrap();
        assert_eq!(
            (m.version, m.importance),
            (1, if id == shared.id { 0.1 } else { 0.15 })
        );
    }
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn apply_is_a_dry_run_by_default_and_rechecks_everything() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let a = new_agent(&ts, &admin, Role::Writer, None).await;
    let b = new_agent(&ts, &admin, Role::Writer, None).await;
    let secret = unique("SECRET-CONTENT");
    let m = a
        .create_memory(&mem(&secret, MemoryType::Episodic, Visibility::Tenant, 0.1))
        .await
        .unwrap()
        .memory;
    let hidden = a
        .create_memory(&mem(
            "private",
            MemoryType::Episodic,
            Visibility::Private,
            0.1,
        ))
        .await
        .unwrap()
        .memory;
    let p = admin
        .create_lifecycle_policy(&policy(
            "lower",
            LifecycleAction::LowerImportance,
            low_importance(),
        ))
        .await
        .unwrap();

    // 1. No `dry_run`: nothing changes.
    let r = apply(&a, vec![item(p.id, m.id, 1)], None).await;
    assert!(r.dry_run);
    assert_eq!((r.applied, r.would_apply, r.skipped), (0, 1, 0));
    assert_eq!(r.results[0].outcome, "would_apply");
    assert_eq!(r.results[0].change.as_ref().unwrap().importance, Some(0.05));
    assert_eq!(a.get_memory(m.id, None, false).await.unwrap().version, 1);

    // 2. Authorization is re-checked per item: readable but not modifiable → forbidden;
    //    unreadable → not_found (no existence leak). Nothing changes.
    let r = apply(
        &b,
        vec![item(p.id, m.id, 1), item(p.id, hidden.id, 1)],
        Some(false),
    )
    .await;
    assert_eq!(
        r.results
            .iter()
            .map(|x| x.outcome.as_str())
            .collect::<Vec<_>>(),
        vec!["forbidden", "not_found"]
    );
    assert_eq!(r.skipped, 2);

    // 3. Stale preview → version_conflict; changed so it no longer matches → skipped.
    let r = apply(&a, vec![item(p.id, m.id, 2)], Some(false)).await;
    assert_eq!(
        (r.results[0].outcome.as_str(), r.results[0].version),
        ("version_conflict", Some(1))
    );
    a.update_memory(
        m.id,
        &UpdateMemoryRequest {
            importance: Some(0.9),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let r = apply(&a, vec![item(p.id, m.id, 2)], Some(false)).await;
    assert_eq!(r.results[0].outcome, "no_longer_matches");
    a.update_memory(
        m.id,
        &UpdateMemoryRequest {
            importance: Some(0.1),
            ..Default::default()
        },
    )
    .await
    .unwrap();

    // 4. Explicit apply: one new version, with a reason; audited without content.
    let r = apply(&a, vec![item(p.id, m.id, 3)], Some(false)).await;
    assert!(!r.dry_run);
    assert_eq!((r.applied, r.skipped), (1, 0));
    let res = &r.results[0];
    assert_eq!((res.outcome.as_str(), res.version), ("applied", Some(4)));
    let rec_id = res.recommendation_id.clone().unwrap();
    let now = a.get_memory(m.id, None, false).await.unwrap();
    assert_eq!(
        (now.version, now.importance, now.content.as_str()),
        (4, 0.05, secret.as_str())
    );
    let versions = a.list_versions(m.id, None, None).await.unwrap().versions;
    let v4 = versions.iter().find(|v| v.version == 4).unwrap();
    assert_eq!(v4.change_kind, ChangeKind::Update);
    assert!(
        v4.change_reason
            .as_deref()
            .unwrap()
            .starts_with("lifecycle policy ")
    );
    assert_eq!(
        versions
            .iter()
            .find(|v| v.version == 3)
            .unwrap()
            .memory
            .importance,
        0.1,
        "history kept"
    );

    let upd = audit(&admin, "memory.update", Some(m.id)).await;
    let lc = upd
        .iter()
        .find(|e| e.details["lifecycle_policy_id"] == serde_json::json!(p.id))
        .expect("audited");
    assert_eq!(lc.details["recommendation_id"], serde_json::json!(rec_id));
    let summaries = audit(&admin, "lifecycle.apply", None).await;
    assert!(
        summaries
            .iter()
            .any(|e| e.details["dry_run"] == serde_json::json!(true))
    );
    assert!(
        summaries
            .iter()
            .any(|e| e.details["dry_run"] == serde_json::json!(false)
                && e.details["applied"] == serde_json::json!(1))
    );
    for e in upd.iter().chain(&summaries) {
        assert!(
            !e.details.to_string().contains(&secret),
            "audit never holds content"
        );
    }

    // 5. Applying the same recommendation twice is refused (its version moved on).
    let r = apply(&a, vec![item(p.id, m.id, 3)], Some(false)).await;
    assert_eq!(r.results[0].outcome, "version_conflict");

    // 6. The change feed carries the lifecycle update like any other update.
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let evs = a
            .list_events(&ListEventsParams {
                memory_id: Some(m.id),
                limit: Some(500),
                ..Default::default()
            })
            .await
            .unwrap()
            .events;
        if evs
            .iter()
            .any(|e| e.event_type == "memory.updated" && e.version == Some(4))
        {
            break;
        }
        assert!(Instant::now() < deadline, "event for the lifecycle update");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn expire_and_delete_keep_history_and_never_postpone() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let w = new_agent(&ts, &admin, Role::Writer, None).await;

    // expire: sets expires_at once; never moves an earlier expiry later.
    let e = w
        .create_memory(&mem(
            "draft",
            MemoryType::Episodic,
            Visibility::Private,
            0.2,
        ))
        .await
        .unwrap()
        .memory;
    let exp = admin
        .create_lifecycle_policy(&policy(
            "expire",
            LifecycleAction::Expire,
            LifecycleMatch {
                unchanged_for_hours: 0,
                memory_types: Some(vec![MemoryType::Episodic]),
                ..Default::default()
            },
        ))
        .await
        .unwrap();
    let r = apply(&w, vec![item(exp.id, e.id, 1)], Some(false)).await;
    assert_eq!(r.results[0].outcome, "applied");
    let after = w.get_memory(e.id, None, false).await.unwrap();
    let at = after.expires_at.expect("expires_at set");
    let hours = (at - chrono::Utc::now()).num_minutes() as f64 / 60.0;
    assert!(
        (23.5..=24.1).contains(&hours),
        "expires in ~24 h, got {hours}"
    );
    let pre = w.lifecycle_preview(&only(exp.id)).await.unwrap();
    assert!(
        pre.recommendations.iter().all(|x| x.memory_id != e.id),
        "already expiring"
    );

    // delete superseded memories only: soft delete with a reason, history kept.
    let old = w
        .create_memory(&mem(
            "v1 of the plan",
            MemoryType::Semantic,
            Visibility::Private,
            0.5,
        ))
        .await
        .unwrap()
        .memory;
    tokio::time::sleep(Duration::from_millis(5)).await;
    let new = w
        .create_memory(&mem(
            "v2 of the plan",
            MemoryType::Semantic,
            Visibility::Private,
            0.5,
        ))
        .await
        .unwrap()
        .memory;
    w.supersede(
        old.id,
        &SupersedeRequest {
            superseded_by: new.id,
            expected_version: None,
            reason: None,
        },
    )
    .await
    .expect("supersede");
    let del = admin
        .create_lifecycle_policy(&policy(
            "superseded",
            LifecycleAction::Delete,
            LifecycleMatch {
                unchanged_for_hours: 0,
                superseded: Some(true),
                ..Default::default()
            },
        ))
        .await
        .unwrap();
    let pre = w.lifecycle_preview(&only(del.id)).await.unwrap();
    let recs: Vec<_> = pre.recommendations.iter().map(|x| x.memory_id).collect();
    assert_eq!(recs, vec![old.id], "only the superseded memory");
    assert!(
        pre.recommendations[0]
            .reasons
            .iter()
            .any(|s| s.starts_with("superseded"))
    );
    let v = pre.recommendations[0].memory_version;
    let r = apply(&w, vec![item(del.id, old.id, v)], Some(false)).await;
    assert_eq!(r.results[0].outcome, "applied");
    assert_eq!(
        w.get_memory(old.id, None, false)
            .await
            .unwrap_err()
            .status(),
        Some(404)
    );
    assert!(w.get_memory(new.id, None, false).await.is_ok());
    let versions = w.list_versions(old.id, None, None).await.unwrap().versions;
    let last = versions.last().unwrap();
    assert_eq!(last.change_kind, ChangeKind::Delete);
    assert!(
        last.change_reason
            .as_deref()
            .unwrap()
            .contains(&del.id.to_string())
    );
    assert!(
        versions
            .iter()
            .any(|v| v.memory.content == "v1 of the plan"),
        "content history kept"
    );
    let audited = audit(&admin, "memory.delete", Some(old.id)).await;
    assert_eq!(
        audited[0].details["lifecycle_action"],
        serde_json::json!("delete")
    );
}

/// Phase 2 (F-C3): apply re-checks "policy enabled" under a lock on the policy row. A
/// disable that is in flight when an apply reaches the item makes the apply wait, and the
/// apply then sees the policy disabled; without the lock it applied on the stale read.
#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn apply_waits_for_and_honours_a_concurrent_policy_disable() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let a = new_agent(&ts, &admin, Role::Writer, None).await;
    let m = a
        .create_memory(&mem("note", MemoryType::Episodic, Visibility::Tenant, 0.1))
        .await
        .unwrap()
        .memory;
    let p = admin
        .create_lifecycle_policy(&policy(
            "lower",
            LifecycleAction::LowerImportance,
            low_importance(),
        ))
        .await
        .unwrap();
    let tid = admin.whoami().await.unwrap().tenant_id;
    let pool = ts.store.pool();

    // A disable that has not committed yet holds the policy row.
    let mut disable = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('cognivex.tenant_id', $1, true)")
        .bind(tid.to_string())
        .execute(&mut *disable)
        .await
        .unwrap();
    let n = sqlx::query(
        "UPDATE lifecycle_policies SET enabled = false WHERE tenant_id = $1 AND id = $2",
    )
    .bind(tid)
    .bind(p.id)
    .execute(&mut *disable)
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(n, 1);

    // The apply must block on that row (not read the committed `enabled = true` and go on).
    let applying = apply(&a, vec![item(p.id, m.id, 1)], Some(false));
    tokio::pin!(applying);
    let waits_for_policy_lock = async {
        let deadline = Instant::now() + Duration::from_secs(15);
        while Instant::now() < deadline {
            let waiting: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() \
                 AND wait_event_type = 'Lock' AND pid <> pg_backend_pid() \
                 AND query LIKE '%FROM lifecycle_policies%FOR SHARE%'",
            )
            .fetch_one(pool)
            .await
            .unwrap();
            if waiting > 0 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("apply never waited for the policy row lock");
    };
    tokio::select! {
        r = &mut applying => panic!(
            "apply finished while a disable held the policy row: {:?}",
            r.results.iter().map(|x| x.outcome.as_str()).collect::<Vec<_>>()
        ),
        () = waits_for_policy_lock => {}
    }
    disable.commit().await.unwrap();

    let r = applying.await;
    assert_eq!(r.results[0].outcome, "policy_disabled");
    assert_eq!((r.applied, r.skipped), (0, 1));
    let now = a.get_memory(m.id, None, false).await.unwrap();
    assert_eq!(now.version, 1, "the memory was not changed");
    assert!((now.importance - 0.1).abs() < 1e-6);
}
