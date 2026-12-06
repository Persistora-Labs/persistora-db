//! Writable memory branches (`/v1/branches/*`, ADR 0015 §5) against a real database:
//! - a branch is an overlay: overrides, hides and additions change what the branch
//!   reads, searches and compiles, and nothing else (authoritative search and the
//!   snapshot are untouched);
//! - the three-way comparison is deterministic (ready, rebasable, conflict, stale) and a
//!   merge applies only what the approver saw (token), in one transaction, through
//!   versioned, audited writes;
//! - every read is authorized now: revoked access is not restored, purge removes derived
//!   changes, other agents and tenants see nothing;
//! - quotas hold under concurrency; concurrent merges apply a change once; the schema
//!   rejects cross-tenant changes.
//!
//! Database-backed (PostgreSQL + pgvector).

use persistora_client::Client;
use persistora_core::api::*;
use persistora_core::{Fact, MemoryType, Role, Visibility};
use persistora_storage::BranchQuotas;
use persistora_tests::*;
use uuid::Uuid;

fn mem(content: &str, vis: Visibility) -> CreateMemoryRequest {
    CreateMemoryRequest {
        memory_type: MemoryType::Semantic,
        content: content.into(),
        visibility: Some(vis),
        deduplicate: Some(false),
        ..Default::default()
    }
}

fn fact(entity: &str, attribute: &str, value: &str) -> Fact {
    Fact {
        entity: entity.into(),
        attribute: attribute.into(),
        value: value.into(),
    }
}

async fn create(c: &Client, content: &str, vis: Visibility) -> Uuid {
    c.create_memory(&mem(content, vis))
        .await
        .expect("create memory")
        .memory
        .id
}

async fn snapshot(c: &Client, name: &str, vis: Option<Visibility>) -> Snapshot {
    c.create_snapshot(&CreateSnapshotRequest {
        name: unique(name),
        description: None,
        visibility: vis,
        filters: None,
    })
    .await
    .expect("create snapshot")
}

async fn branch(c: &Client, snapshot_id: Uuid, name: &str) -> Branch {
    c.create_branch(&CreateBranchRequest {
        snapshot_id,
        name: unique(name),
        description: Some("experiment".into()),
    })
    .await
    .expect("create branch")
}

fn add(m: CreateMemoryRequest) -> BranchChangeRequest {
    BranchChangeRequest {
        kind: BranchChangeKind::Add,
        memory_id: None,
        memory: Some(CreateMemoryRequest {
            deduplicate: None,
            ..m
        }),
        changes: None,
    }
}

fn override_(id: Uuid, o: BranchOverride) -> BranchChangeRequest {
    BranchChangeRequest {
        kind: BranchChangeKind::Override,
        memory_id: Some(id),
        memory: None,
        changes: Some(o),
    }
}

fn hide(id: Uuid) -> BranchChangeRequest {
    BranchChangeRequest {
        kind: BranchChangeKind::Hide,
        memory_id: Some(id),
        memory: None,
        changes: None,
    }
}

fn content(c: &str) -> BranchOverride {
    BranchOverride {
        content: Some(c.into()),
        ..Default::default()
    }
}

async fn all_memories(c: &Client, id: Uuid) -> Vec<BranchMemory> {
    let mut out = Vec::new();
    let mut cursor = None;
    loop {
        let page = c
            .branch_memories(
                id,
                &ListSnapshotMemoriesParams {
                    limit: Some(2),
                    cursor,
                },
            )
            .await
            .expect("branch memories");
        out.extend(page.items);
        match page.next_cursor {
            Some(n) => cursor = Some(n),
            None => return out,
        }
    }
}

fn search(q: &str) -> SearchRequest {
    SearchRequest {
        query: Some(q.into()),
        limit: Some(10),
        ..Default::default()
    }
}

fn entry(cmp: &BranchCompareResponse, change: Uuid) -> BranchComparisonEntry {
    cmp.entries
        .iter()
        .find(|e| e.change_id == change)
        .cloned()
        .unwrap_or_else(|| panic!("no entry for {change}: {:?}", cmp.entries))
}

fn approve(entries: &[&BranchComparisonEntry]) -> MergeBranchRequest {
    MergeBranchRequest {
        items: entries
            .iter()
            .map(|e| MergeItem {
                change_id: e.change_id,
                token: e.token.clone().expect("approvable entry has a token"),
            })
            .collect(),
        change_reason: Some("approved after review".into()),
    }
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn branch_is_an_overlay_and_merges_explicitly() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let w = new_agent(&ts, &admin, Role::Writer, None).await;

    let a = w
        .create_memory(&CreateMemoryRequest {
            fact: Some(fact("customer:acme", "billing_cadence", "monthly")),
            ..mem("acme billing cadence is monthly", Visibility::Tenant)
        })
        .await
        .unwrap()
        .memory
        .id;
    let b = create(
        &w,
        "escalation contact is the on-call lead",
        Visibility::Private,
    )
    .await;
    let c = create(&w, "acme support tier is gold", Visibility::Tenant).await;
    let s = snapshot(&w, "baseline", None).await;
    let br = branch(&w, s.id, "quarterly-billing").await;
    assert_eq!(br.snapshot_id, s.id);
    assert_eq!(br.changes, BranchChangeCounts::default());
    assert_eq!(
        all_memories(&w, br.id).await.len(),
        3,
        "starts as the snapshot"
    );

    // Experiment: override a (content + fact), hide b, add d.
    let ca = w
        .write_branch_change(
            br.id,
            &override_(
                a,
                BranchOverride {
                    fact: Some(fact("customer:acme", "billing_cadence", "quarterly")),
                    ..content("acme billing cadence is quarterly")
                },
            ),
        )
        .await
        .expect("override");
    assert_eq!(ca.kind, BranchChangeKind::Override);
    assert_eq!(ca.base_version, Some(1));
    assert_eq!(ca.revision, 1);
    let cm = ca.memory.as_ref().expect("branch view");
    assert_eq!(cm.content, "acme billing cadence is quarterly");
    assert!(cm.embedding.is_none(), "embeddings are never returned");
    let cb = w.write_branch_change(br.id, &hide(b)).await.expect("hide");
    let cd = w
        .write_branch_change(
            br.id,
            &add(CreateMemoryRequest {
                provenance: Some(serde_json::json!({"source": "pricing experiment"})),
                ..mem("acme billing currency is EUR", Visibility::Tenant)
            }),
        )
        .await
        .expect("add");
    let d_local = cd.id;
    let got = w.get_branch(br.id).await.unwrap();
    assert_eq!(
        got.changes,
        BranchChangeCounts {
            added: 1,
            overridden: 1,
            hidden: 1,
            applied: 0
        }
    );
    assert!(got.stored_bytes > 0);

    // An override that changes nothing is refused; an edit bumps the revision.
    let same = w
        .write_branch_change(br.id, &override_(c, content("acme support tier is gold")))
        .await
        .unwrap_err();
    assert_eq!(
        (same.status(), same.code()),
        (Some(400), Some("override_changes_nothing"))
    );

    // The branch reads its overlay: a overridden, b hidden, c base, d added.
    let items = all_memories(&w, br.id).await;
    let by_id = |id: Uuid| items.iter().find(|i| i.memory.id == id);
    assert!(by_id(b).is_none(), "hidden");
    assert_eq!(by_id(a).unwrap().origin, BranchMemoryOrigin::Overridden);
    assert_eq!(
        by_id(a).unwrap().memory.content,
        "acme billing cadence is quarterly"
    );
    assert_eq!(by_id(c).unwrap().origin, BranchMemoryOrigin::Base);
    assert_eq!(by_id(d_local).unwrap().origin, BranchMemoryOrigin::Added);
    assert_eq!(items.len(), 3);

    let hits = w.search_branch(br.id, &search("quarterly")).await.unwrap();
    assert_eq!(hits.results[0].memory.id, a);
    for q in ["quarterly", "EUR", "escalation on-call", "monthly"] {
        for h in &w.search_branch(br.id, &search(q)).await.unwrap().results {
            assert!(
                [a, c, d_local].contains(&h.memory.id),
                "only branch rows: {}",
                h.memory.content
            );
            assert!(!h.memory.content.contains("monthly"), "overridden");
            assert!(!h.memory.content.contains("escalation"), "hidden");
        }
    }
    let ctx = w
        .branch_context(
            br.id,
            &CompileContextRequest {
                query: Some("acme billing".into()),
                max_tokens: 1000,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert!(ctx.context.contains("quarterly") && ctx.context.contains("EUR"));
    assert!(!ctx.context.contains("monthly") && !ctx.context.contains("escalation"));

    // Branch-local knowledge never enters authoritative search, and the snapshot is
    // unchanged.
    for q in ["quarterly", "EUR"] {
        assert!(
            w.search(&search(q))
                .await
                .unwrap()
                .results
                .iter()
                .all(|h| !h.memory.content.contains(q)),
            "branch content leaked into authoritative search ({q})"
        );
        assert!(
            w.search_snapshot(s.id, &search(q))
                .await
                .unwrap()
                .results
                .iter()
                .all(|h| !h.memory.content.contains(q))
        );
    }
    assert_eq!(
        w.get_memory(a, None, false).await.unwrap().content,
        "acme billing cadence is monthly"
    );

    // Compare: all ready; the override changed content and fact only.
    let cmp = w.compare_branch(br.id).await.unwrap();
    assert_eq!(cmp.entries.len(), 3);
    let ea = entry(&cmp, ca.id);
    assert_eq!(ea.state, MergeState::Ready);
    assert_eq!(ea.action, MergeAction::Update);
    let fields: Vec<&str> = ea.fields.iter().map(|f| f.field.as_str()).collect();
    assert_eq!(fields, vec!["content", "fact"]);
    assert_eq!(entry(&cmp, cb.id).state, MergeState::Ready);
    assert_eq!(entry(&cmp, cd.id).action, MergeAction::Create);

    // Authoritative memory moves on in a field the branch did not touch: the override
    // becomes rebasable and the earlier token is refused.
    w.update_memory(
        a,
        &UpdateMemoryRequest {
            importance: Some(0.9),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let stale = w.merge_branch(br.id, &approve(&[&ea])).await.unwrap_err();
    assert_eq!(
        (stale.status(), stale.code()),
        (Some(409), Some("merge_token_mismatch"))
    );
    let cmp = w.compare_branch(br.id).await.unwrap();
    let ea = entry(&cmp, ca.id);
    assert_eq!(ea.state, MergeState::Rebasable);
    assert_eq!(ea.current_version, Some(2));
    assert_eq!(ea.authoritative_changed, vec!["importance".to_string()]);
    let ed = entry(&cmp, cd.id);

    // Approve the override and the addition (not the hide).
    let merged = w
        .merge_branch(br.id, &approve(&[&ea, &ed]))
        .await
        .expect("merge");
    assert_eq!(merged.applied.len(), 2);
    let ma = merged
        .applied
        .iter()
        .find(|m| m.change_id == ca.id)
        .unwrap();
    assert_eq!((ma.memory_id, ma.version), (a, 3));
    let now_a = w.get_memory(a, None, false).await.unwrap();
    assert_eq!(now_a.content, "acme billing cadence is quarterly");
    assert_eq!(now_a.fact.unwrap().value, "quarterly");
    assert!(
        (now_a.importance - 0.9).abs() < 1e-6,
        "authoritative change kept"
    );
    let md = merged
        .applied
        .iter()
        .find(|m| m.change_id == cd.id)
        .unwrap();
    assert_ne!(md.memory_id, d_local, "a new authoritative id");
    let d = w.get_memory(md.memory_id, None, false).await.unwrap();
    assert_eq!(d.content, "acme billing currency is EUR");
    assert_eq!(d.provenance["source"], "pricing experiment");
    assert_eq!(
        d.provenance["cognivex_branch"]["branch_id"],
        br.id.to_string()
    );
    let versions = w.list_versions(a, None, None).await.unwrap().versions;
    assert_eq!(versions.len(), 3);
    assert_eq!(
        versions[2].change_reason.as_deref(),
        Some("approved after review")
    );
    assert!(
        w.search(&search("quarterly"))
            .await
            .unwrap()
            .results
            .iter()
            .any(|h| h.memory.id == a),
        "merged content is authoritative now"
    );

    // Applied changes are final; the hide is still pending.
    let cmp = w.compare_branch(br.id).await.unwrap();
    assert_eq!(entry(&cmp, ca.id).state, MergeState::Applied);
    assert!(entry(&cmp, ca.id).token.is_none());
    let again = w
        .write_branch_change(br.id, &override_(a, content("something else")))
        .await
        .unwrap_err();
    assert_eq!(
        (again.status(), again.code()),
        (Some(409), Some("change_applied"))
    );
    assert_eq!(
        w.revert_branch_change(br.id, ca.id)
            .await
            .unwrap_err()
            .code(),
        Some("change_applied")
    );
    w.revert_branch_change(br.id, cb.id)
        .await
        .expect("revert the hide");
    assert!(
        all_memories(&w, br.id)
            .await
            .iter()
            .any(|i| i.memory.id == b)
    );

    // Audit: branch events carry ids only.
    for action in ["branch.change", "branch.merge"] {
        let events = admin
            .list_audit(&ListAuditParams {
                action: Some(action.into()),
                resource_id: Some(br.id),
                ..Default::default()
            })
            .await
            .unwrap()
            .events;
        assert!(!events.is_empty(), "{action} audited");
        for e in events {
            let d = e.details.to_string();
            assert!(
                !d.contains("billing") && !d.contains("EUR"),
                "content in audit: {d}"
            );
        }
    }

    // The snapshot cannot be deleted under a branch; deleting the branch touches no
    // memory.
    let e = w.delete_snapshot(s.id).await.unwrap_err();
    assert_eq!(
        (e.status(), e.code()),
        (Some(409), Some("snapshot_has_branches"))
    );
    w.delete_branch(br.id).await.expect("delete branch");
    assert_eq!(w.get_branch(br.id).await.unwrap_err().status(), Some(404));
    assert_eq!(
        w.get_memory(a, None, false).await.unwrap().content,
        "acme billing cadence is quarterly"
    );
    assert!(w.get_memory(b, None, false).await.is_ok());
    w.delete_snapshot(s.id)
        .await
        .expect("snapshot deletable now");
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn conflicts_stale_hides_and_concurrent_merges() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let w = new_agent(&ts, &admin, Role::Writer, None).await;
    let e = create(&w, "deploy window is friday", Visibility::Tenant).await;
    let f = create(&w, "legacy runbook link", Visibility::Tenant).await;
    let s = snapshot(&w, "ops", None).await;
    let br = branch(&w, s.id, "ops-experiment").await;
    let ce = w
        .write_branch_change(br.id, &override_(e, content("deploy window is tuesday")))
        .await
        .unwrap();
    let cf = w.write_branch_change(br.id, &hide(f)).await.unwrap();
    let ready = w.compare_branch(br.id).await.unwrap();
    let old_e = entry(&ready, ce.id);

    // Both sides change the same field to different values: conflict, no token.
    w.update_memory(
        e,
        &UpdateMemoryRequest {
            content: Some("deploy window is thursday".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    // The hidden memory changed: the hide is stale (a delete is never implied).
    w.update_memory(
        f,
        &UpdateMemoryRequest {
            importance: Some(0.1),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let cmp = w.compare_branch(br.id).await.unwrap();
    let ee = entry(&cmp, ce.id);
    assert_eq!(ee.state, MergeState::Conflict);
    assert!(ee.token.is_none());
    assert_eq!(ee.fields[0].status, FieldMergeStatus::Conflict);
    assert_eq!(ee.fields[0].current, "deploy window is thursday");
    assert_eq!(entry(&cmp, cf.id).state, MergeState::Stale);
    let r = w
        .merge_branch(br.id, &approve(&[&old_e]))
        .await
        .unwrap_err();
    assert_eq!(
        (r.status(), r.code()),
        (Some(409), Some("merge_not_approvable"))
    );
    assert_eq!(
        w.get_memory(e, None, false).await.unwrap().content,
        "deploy window is thursday",
        "nothing applied"
    );

    // Concurrent approvals of the same addition: applied exactly once.
    let add_change = w
        .write_branch_change(
            br.id,
            &add(mem("change freeze starts dec 20", Visibility::Tenant)),
        )
        .await
        .unwrap();
    let cmp = w.compare_branch(br.id).await.unwrap();
    let ea = entry(&cmp, add_change.id);
    let tasks: Vec<_> = (0..6)
        .map(|_| {
            let c = w.clone();
            let req = approve(&[&ea]);
            let id = br.id;
            tokio::spawn(async move { c.merge_branch(id, &req).await })
        })
        .collect();
    let mut ok = 0;
    for t in tasks {
        match t.await.unwrap() {
            Ok(_) => ok += 1,
            Err(e) => assert_eq!(e.status(), Some(409), "{e:?}"),
        }
    }
    assert_eq!(ok, 1, "one merge wins");
    let hits = w.search(&search("change freeze")).await.unwrap();
    assert_eq!(
        hits.results
            .iter()
            .filter(|h| h.memory.content == "change freeze starts dec 20")
            .count(),
        1,
        "created once"
    );
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn branch_reads_are_authorized_now_and_never_restore_access() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let owner = new_agent(&ts, &admin, Role::Writer, None).await;
    let peer = new_agent(&ts, &admin, Role::Writer, None).await;
    let reader = new_agent(&ts, &admin, Role::Reader, None).await;
    let other = new_tenant(&ts).await;

    let shared = create(
        &owner,
        "shared plan uses blue green deploys",
        Visibility::Tenant,
    )
    .await;
    let private = create(
        &owner,
        "private note secret rollback key",
        Visibility::Private,
    )
    .await;
    let s = snapshot(&admin, "tenant-wide", Some(Visibility::Tenant)).await;

    // The peer branches the admin's tenant-visible snapshot: it sees only what it may
    // read now, and cannot touch the private memory (404, not 403).
    let br = branch(&peer, s.id, "peer-experiment").await;
    let ids: Vec<Uuid> = all_memories(&peer, br.id)
        .await
        .iter()
        .map(|i| i.memory.id)
        .collect();
    assert_eq!(ids, vec![shared]);
    let e = peer
        .write_branch_change(br.id, &override_(private, content("guess")))
        .await
        .unwrap_err();
    assert_eq!(e.status(), Some(404));
    assert_eq!(
        peer.write_branch_change(br.id, &hide(private))
            .await
            .unwrap_err()
            .status(),
        Some(404)
    );
    let co = peer
        .write_branch_change(
            br.id,
            &override_(shared, content("shared plan uses canary deploys")),
        )
        .await
        .unwrap();

    // The peer may read the shared memory but not modify it: merging fails with 403
    // and the addition in the same request is not applied either (all or nothing).
    let ca = peer
        .write_branch_change(
            br.id,
            &add(mem("peer note canary metrics", Visibility::Tenant)),
        )
        .await
        .unwrap();
    let cmp = peer.compare_branch(br.id).await.unwrap();
    let r = peer
        .merge_branch(br.id, &approve(&[&entry(&cmp, ca.id), &entry(&cmp, co.id)]))
        .await
        .unwrap_err();
    assert_eq!(r.status(), Some(403));
    assert!(
        peer.search(&search("canary metrics"))
            .await
            .unwrap()
            .results
            .iter()
            .all(|h| h.memory.content != "peer note canary metrics"),
        "rolled back"
    );
    assert_eq!(peer.get_branch(br.id).await.unwrap().changes.applied, 0);

    // Others: the owner, a reader and another tenant cannot open the peer's branch;
    // readers create none; the admin can read it but not change it.
    for c in [&owner, &reader, &other] {
        assert_eq!(c.get_branch(br.id).await.unwrap_err().status(), Some(404));
        assert_eq!(
            c.search_branch(br.id, &search("deploys"))
                .await
                .unwrap_err()
                .status(),
            Some(404)
        );
        assert_eq!(
            c.compare_branch(br.id).await.unwrap_err().status(),
            Some(404)
        );
        assert_eq!(
            c.delete_branch(br.id).await.unwrap_err().status(),
            Some(404)
        );
    }
    assert_eq!(
        reader
            .create_branch(&CreateBranchRequest {
                snapshot_id: s.id,
                name: unique("reader"),
                description: None,
            })
            .await
            .unwrap_err()
            .status(),
        Some(403)
    );
    assert_eq!(
        all_memories(&admin, br.id).await.len(),
        3,
        "an admin reads every item, including the owner's private memory"
    );
    assert_eq!(
        admin
            .write_branch_change(br.id, &hide(shared))
            .await
            .unwrap_err()
            .status(),
        Some(403)
    );
    let private_snap = snapshot(&owner, "owner-private", None).await;
    assert_eq!(
        peer.create_branch(&CreateBranchRequest {
            snapshot_id: private_snap.id,
            name: unique("not-mine"),
            description: None,
        })
        .await
        .unwrap_err()
        .status(),
        Some(404),
        "cannot branch a snapshot it cannot open"
    );
    assert!(other.list_branches().await.unwrap().branches.is_empty());

    // Revocation: the owner makes the shared memory private. The peer's branch no
    // longer shows it, its override or its comparison: access is not restored.
    owner
        .update_memory(
            shared,
            &UpdateMemoryRequest {
                visibility: Some(Visibility::Private),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let left: Vec<Uuid> = all_memories(&peer, br.id)
        .await
        .iter()
        .map(|i| i.memory.id)
        .collect();
    assert_eq!(left, vec![ca.id], "only the branch-local memory remains");
    for q in ["blue green", "canary deploys"] {
        assert!(
            peer.search_branch(br.id, &search(q))
                .await
                .unwrap()
                .results
                .iter()
                .all(|h| h.memory.id == ca.id),
            "{q}"
        );
    }
    let changes = peer.branch_changes(br.id).await.unwrap().changes;
    assert_eq!(
        changes.iter().map(|c| c.id).collect::<Vec<_>>(),
        vec![ca.id]
    );
    let cmp = peer.compare_branch(br.id).await.unwrap();
    assert!(cmp.entries.iter().all(|e| e.change_id != co.id));
    assert_eq!(
        peer.get_branch(br.id).await.unwrap().changes.overridden,
        0,
        "counts cover only what the caller may see"
    );
    let r = peer
        .merge_branch(
            br.id,
            &MergeBranchRequest {
                items: vec![MergeItem {
                    change_id: co.id,
                    token: "0123456789abcdef0123456789abcdef".into(),
                }],
                change_reason: None,
            },
        )
        .await
        .unwrap_err();
    assert_eq!(r.status(), Some(404));

    // A disabled agent cannot use its branches at all.
    let p = peer.whoami().await.unwrap();
    admin
        .update_agent(
            p.id,
            &UpdateAgentRequest {
                disabled: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(
        peer.get_branch(br.id).await.unwrap_err().status(),
        Some(401)
    );
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn purge_removes_every_change_derived_from_a_memory() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let keep = create(&admin, "retained fact about routing", Visibility::Tenant).await;
    let gone = create(&admin, "personal data to erase", Visibility::Tenant).await;
    let s = snapshot(&admin, "erasure", None).await;
    let br = branch(&admin, s.id, "erasure-branch").await;
    let ch = admin
        .write_branch_change(
            br.id,
            &override_(gone, content("personal data copied into a branch")),
        )
        .await
        .unwrap();

    assert!(admin.delete_memory(gone, true).await.unwrap().purged);
    let ids: Vec<Uuid> = all_memories(&admin, br.id)
        .await
        .iter()
        .map(|i| i.memory.id)
        .collect();
    assert_eq!(ids, vec![keep]);
    assert!(
        admin
            .branch_changes(br.id)
            .await
            .unwrap()
            .changes
            .is_empty()
    );
    assert!(
        admin
            .search_branch(br.id, &search("personal data"))
            .await
            .unwrap()
            .results
            .iter()
            .all(|h| !h.memory.content.contains("personal")),
        "purged content cannot reappear through a branch"
    );
    let tid = admin.whoami().await.unwrap().tenant_id;
    let mut tx = ts.store.pool().begin().await.unwrap();
    sqlx::query("SELECT set_config('cognivex.tenant_id', $1, true)")
        .bind(tid.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM memory_branch_changes WHERE id = $1")
        .bind(ch.id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(rows, 0, "the change row itself is gone (cascade)");
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn quotas_hold_and_the_schema_is_tenant_closed() {
    let ts = start_with(Options {
        branch_quotas: Some(BranchQuotas {
            max_per_tenant: 1,
            max_changes: 2,
            // A 384-d embedding is 1,536 bytes: two short notes fit, a 4 KB one does not.
            max_bytes: 5_000,
        }),
        ..Default::default()
    })
    .await;
    let admin = new_tenant(&ts).await;
    create(&admin, "one fact", Visibility::Tenant).await;
    let s = snapshot(&admin, "quota", None).await;

    // Concurrent creates: exactly one branch.
    let tasks: Vec<_> = (0..6)
        .map(|i| {
            let c = admin.clone();
            let sid = s.id;
            tokio::spawn(async move {
                c.create_branch(&CreateBranchRequest {
                    snapshot_id: sid,
                    name: format!("race{i}"),
                    description: None,
                })
                .await
            })
        })
        .collect();
    let mut created = Vec::new();
    for t in tasks {
        match t.await.unwrap() {
            Ok(b) => created.push(b),
            Err(e) => assert_eq!(
                (e.status(), e.code()),
                (Some(409), Some("branch_quota_exceeded"))
            ),
        }
    }
    assert_eq!(created.len(), 1);
    let br = created.pop().unwrap();

    // Change count and byte quotas.
    admin
        .write_branch_change(br.id, &add(mem("short note one", Visibility::Tenant)))
        .await
        .unwrap();
    let big = "x".repeat(4_000);
    let e = admin
        .write_branch_change(br.id, &add(mem(&big, Visibility::Tenant)))
        .await
        .unwrap_err();
    assert_eq!(
        (e.status(), e.code()),
        (Some(409), Some("branch_quota_exceeded"))
    );
    admin
        .write_branch_change(br.id, &add(mem("short note two", Visibility::Tenant)))
        .await
        .unwrap();
    let e = admin
        .write_branch_change(br.id, &add(mem("short note three", Visibility::Tenant)))
        .await
        .unwrap_err();
    assert_eq!(e.code(), Some("branch_quota_exceeded"));

    // Schema: a change cannot target another tenant's memory or branch.
    let other = new_tenant(&ts).await;
    let theirs = create(&other, "other tenant memory", Visibility::Tenant).await;
    let tid = admin.whoami().await.unwrap().tenant_id;
    let me = admin.whoami().await.unwrap().id;
    let pool = ts.store.pool();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('cognivex.tenant_id', $1, true)")
        .bind(tid.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let r = sqlx::query(
        "INSERT INTO memory_branch_changes (tenant_id, branch_id, snapshot_id, id, kind, \
         target_id, base_version, created_by, created_at, updated_at) \
         VALUES ($1, $2, $3, $4, 'hide', $5, 1, $6, now(), now())",
    )
    .bind(tid)
    .bind(br.id)
    .bind(s.id)
    .bind(Uuid::now_v7())
    .bind(theirs)
    .bind(me)
    .execute(&mut *tx)
    .await;
    assert!(r.is_err(), "cross-tenant change must be rejected");
    tx.rollback().await.unwrap();

    if migration_url().is_some() {
        for stmt in ["TRUNCATE memory_branch_changes", "TRUNCATE memory_branches"] {
            let mut tx = pool.begin().await.unwrap();
            sqlx::query("SELECT set_config('cognivex.tenant_id', $1, true)")
                .bind(tid.to_string())
                .execute(&mut *tx)
                .await
                .unwrap();
            let e = sqlx::query(stmt).execute(&mut *tx).await.unwrap_err();
            let code = e
                .as_database_error()
                .and_then(|d| d.code().map(|c| c.to_string()));
            assert_eq!(code.as_deref(), Some("42501"), "{stmt}: {e}");
            tx.rollback().await.unwrap();
        }
    }
}

/// Deleting a branch re-opens its snapshot, like every other branch read and write
/// (AGENTS.md invariant 28; Phase 5 review). A creator who can no longer open the
/// snapshot gets 404 and the branch stays; a tenant admin can still delete it. Before
/// the fix, the demoted creator's delete succeeded.
#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn deleting_a_branch_rechecks_its_snapshot() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let creator = new_agent(&ts, &admin, Role::Admin, None).await;
    let creator_id = creator.whoami().await.unwrap().id;
    create(&admin, "admin private rollout note", Visibility::Private).await;

    // The admin's private snapshot: the second admin may open and branch it.
    let s = snapshot(&admin, "admin-private", None).await;
    let br = branch(&creator, s.id, "while-admin").await;
    assert_eq!(creator.get_branch(br.id).await.unwrap().id, br.id);

    // Demoted to writer, the creator can no longer open the snapshot, so no branch
    // read or write, deletion included, may open the branch.
    admin
        .update_agent(
            creator_id,
            &UpdateAgentRequest {
                role: Some(Role::Writer),
                ..Default::default()
            },
        )
        .await
        .expect("demote");
    assert_eq!(
        creator.get_branch(br.id).await.unwrap_err().status(),
        Some(404)
    );
    assert_eq!(
        creator.delete_branch(br.id).await.unwrap_err().status(),
        Some(404),
        "a creator who cannot open the snapshot cannot delete the branch"
    );
    assert_eq!(
        admin.get_branch(br.id).await.unwrap().id,
        br.id,
        "the refused delete removed nothing"
    );

    // The tenant admin can.
    admin.delete_branch(br.id).await.expect("admin deletes");
    assert_eq!(
        admin.get_branch(br.id).await.unwrap_err().status(),
        Some(404)
    );
}
