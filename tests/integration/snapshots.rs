//! Memory snapshots (`/v1/snapshots/*`, ADR 0015) against a real database:
//! - a snapshot is a durable set of immutable versions: later updates, deletes and
//!   creates never change what it returns, and capture is one MVCC snapshot (a write that
//!   commits after capture is excluded even if its timestamp is earlier);
//! - every read is authorized per item NOW (`can_read_version`): revoking visibility
//!   hides items, private snapshots are 404 to others, other tenants see nothing;
//! - purge always wins (items cascade; counted, not named);
//! - quotas hold under concurrency; the runtime role cannot rewrite snapshots and a
//!   cross-tenant item is impossible at the schema level.
//!
//! Database-backed (PostgreSQL + pgvector).

use persistora_client::Client;
use persistora_core::api::*;
use persistora_core::{MemoryType, Role, Visibility};
use persistora_storage::SnapshotQuotas;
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

fn snap(name: &str, vis: Option<Visibility>) -> CreateSnapshotRequest {
    CreateSnapshotRequest {
        name: unique(name),
        description: None,
        visibility: vis,
        filters: None,
    }
}

async fn create(c: &Client, content: &str, vis: Visibility) -> Uuid {
    c.create_memory(&mem(content, vis))
        .await
        .expect("create memory")
        .memory
        .id
}

async fn all_items(c: &Client, id: Uuid) -> Vec<SnapshotMemory> {
    let mut out = Vec::new();
    let mut cursor = None;
    loop {
        let page = c
            .snapshot_memories(
                id,
                &ListSnapshotMemoriesParams {
                    limit: Some(2),
                    cursor,
                },
            )
            .await
            .expect("snapshot memories");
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

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn snapshot_returns_captured_versions_whatever_happens_later() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let w = new_agent(&ts, &admin, Role::Writer, None).await;

    let a = create(&w, "billing cadence is monthly", Visibility::Tenant).await;
    let b = create(
        &w,
        "escalation contact is the on-call lead",
        Visibility::Private,
    )
    .await;
    let s = w
        .create_snapshot(&CreateSnapshotRequest {
            description: Some("before the billing change".into()),
            ..snap("baseline", None)
        })
        .await
        .expect("create snapshot");
    assert_eq!(s.captured_count, Some(2));
    assert_eq!(s.purged_count, Some(0));
    assert_eq!(s.visibility, Visibility::Private);

    // Authoritative memory moves on.
    w.update_memory(
        a,
        &UpdateMemoryRequest {
            content: Some("billing cadence is annual".into()),
            ..Default::default()
        },
    )
    .await
    .expect("update");
    w.delete_memory(b, false).await.expect("soft delete");
    let c = create(&w, "billing currency is EUR", Visibility::Tenant).await;

    // The snapshot still returns exactly what it captured, with the current status.
    let items = all_items(&w, s.id).await;
    let mut ids: Vec<Uuid> = items.iter().map(|i| i.memory.id).collect();
    ids.sort();
    let mut want = vec![a, b];
    want.sort();
    assert_eq!(
        ids, want,
        "pagination is complete and excludes later creates"
    );
    let ia = w.snapshot_memory(s.id, a).await.expect("captured a");
    assert_eq!(ia.memory.content, "billing cadence is monthly");
    assert_eq!(ia.memory.version, 1);
    assert_eq!(ia.status, SnapshotItemStatus::Changed);
    assert_eq!(ia.current_version, 2);
    assert!(
        ia.memory.embedding.is_none(),
        "embeddings are never returned"
    );
    let ib = w.snapshot_memory(s.id, b).await.expect("captured b");
    assert_eq!(ib.status, SnapshotItemStatus::Deleted);
    assert_eq!(ib.memory.deleted_at, None, "the captured version is live");
    assert_eq!(
        w.snapshot_memory(s.id, c).await.unwrap_err().status(),
        Some(404),
        "not captured"
    );

    // Search and context see the captured content, not the current content. Retrieval is
    // hybrid, so the vector channel may also rank other captured items; the keyword
    // match ranks first, and nothing outside the snapshot ever appears.
    let hits = w.search_snapshot(s.id, &search("monthly")).await.unwrap();
    assert_eq!(hits.results[0].memory.id, a);
    assert_eq!(hits.results[0].memory.content, "billing cadence is monthly");
    for q in ["monthly", "annual EUR"] {
        let hits = w.search_snapshot(s.id, &search(q)).await.unwrap();
        for h in &hits.results {
            assert!(h.memory.id == a || h.memory.id == b, "only captured items");
            assert!(
                !h.memory.content.contains("annual") && !h.memory.content.contains("EUR"),
                "later content is invisible inside the snapshot"
            );
        }
    }
    let ctx = w
        .snapshot_context(
            s.id,
            &CompileContextRequest {
                query: Some("billing cadence".into()),
                max_tokens: 500,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(ctx.valid_at, s.created_at, "valid_at defaults to capture");
    assert!(ctx.context.contains("monthly"));
    assert!(!ctx.context.contains("annual"));

    // Diff: b removed, a changed, c added (in that order).
    let d = w
        .snapshot_diff(s.id, &SnapshotDiffParams::default())
        .await
        .unwrap();
    let got: Vec<(Uuid, SnapshotDiffKind)> =
        d.entries.iter().map(|e| (e.memory_id, e.kind)).collect();
    assert_eq!(
        got,
        vec![
            (b, SnapshotDiffKind::Removed),
            (a, SnapshotDiffKind::Changed),
            (c, SnapshotDiffKind::Added),
        ]
    );
    assert!(!d.truncated);
    let short = w
        .snapshot_diff(s.id, &SnapshotDiffParams { limit: Some(2) })
        .await
        .unwrap();
    assert_eq!(short.entries.len(), 2);
    assert!(short.truncated);

    // Invalid snapshot reads.
    let mut bad = search("monthly");
    bad.as_of = Some(chrono::Utc::now());
    assert_eq!(
        w.search_snapshot(s.id, &bad).await.unwrap_err().status(),
        Some(400)
    );
    let mut seg = search("monthly");
    seg.granularity = Some(Granularity::Segment);
    assert_eq!(
        w.search_snapshot(s.id, &seg).await.unwrap_err().status(),
        Some(400)
    );

    // Mutations are audited without content.
    let audit = admin
        .list_audit(&ListAuditParams {
            action: Some("snapshot.create".into()),
            resource_id: Some(s.id),
            ..Default::default()
        })
        .await
        .unwrap()
        .events;
    assert_eq!(audit.len(), 1);
    let details = audit[0].details.to_string();
    assert!(
        !details.contains("billing"),
        "no content in audit: {details}"
    );

    // Deleting the snapshot never touches memories.
    w.delete_snapshot(s.id).await.expect("delete snapshot");
    assert_eq!(w.get_snapshot(s.id).await.unwrap_err().status(), Some(404));
    assert_eq!(
        w.get_memory(a, None, false).await.unwrap().content,
        "billing cadence is annual"
    );
    assert_eq!(
        admin
            .list_audit(&ListAuditParams {
                action: Some("snapshot.delete".into()),
                resource_id: Some(s.id),
                ..Default::default()
            })
            .await
            .unwrap()
            .events
            .len(),
        1
    );
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn snapshot_reads_are_authorized_now_and_never_restore_access() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let w = new_agent(&ts, &admin, Role::Writer, None).await;
    let peer = new_agent(&ts, &admin, Role::Writer, None).await;
    let reader = new_agent(&ts, &admin, Role::Reader, None).await;
    let other = new_tenant(&ts).await;

    let shared = create(
        &w,
        "shared runbook step restart the worker",
        Visibility::Tenant,
    )
    .await;
    let private = create(
        &w,
        "private runbook note restart secret",
        Visibility::Private,
    )
    .await;
    // Captured while private, published later: the captured version stays hidden.
    let later = create(&w, "draft runbook restart plan", Visibility::Private).await;

    // An admin's tenant-visible snapshot captures everything, including private memory.
    let s = admin
        .create_snapshot(&snap("tenant-wide", Some(Visibility::Tenant)))
        .await
        .expect("admin snapshot");
    assert_eq!(s.captured_count, Some(3));
    w.update_memory(
        later,
        &UpdateMemoryRequest {
            visibility: Some(Visibility::Tenant),
            ..Default::default()
        },
    )
    .await
    .unwrap();

    // The reader can open it but reads only what it may read now.
    let seen = reader
        .get_snapshot(s.id)
        .await
        .expect("open shared snapshot");
    assert_eq!(seen.readable_count, Some(1));
    assert_eq!(
        seen.captured_count, None,
        "counts of unreadable items are hidden"
    );
    assert_eq!(seen.purged_count, None);
    let ids: Vec<Uuid> = all_items(&reader, s.id)
        .await
        .iter()
        .map(|i| i.memory.id)
        .collect();
    assert_eq!(ids, vec![shared]);
    for m in [private, later] {
        assert_eq!(
            reader.snapshot_memory(s.id, m).await.unwrap_err().status(),
            Some(404)
        );
    }
    let hits = reader
        .search_snapshot(s.id, &search("restart"))
        .await
        .unwrap();
    assert_eq!(
        hits.results.iter().map(|h| h.memory.id).collect::<Vec<_>>(),
        vec![shared]
    );
    let ctx = reader
        .snapshot_context(
            s.id,
            &CompileContextRequest {
                query: Some("restart".into()),
                max_tokens: 1000,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert!(!ctx.context.contains("secret"));
    assert!(!ctx.context.contains("draft"));
    // The owner and the admin read every captured item.
    assert_eq!(all_items(&w, s.id).await.len(), 3);
    assert_eq!(
        admin.get_snapshot(s.id).await.unwrap().readable_count,
        Some(3)
    );

    // Revocation after capture: making the shared memory private hides it at once.
    w.update_memory(
        shared,
        &UpdateMemoryRequest {
            visibility: Some(Visibility::Private),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(
        reader.get_snapshot(s.id).await.unwrap().readable_count,
        Some(0)
    );
    assert!(all_items(&reader, s.id).await.is_empty());
    assert!(
        reader
            .search_snapshot(s.id, &search("restart"))
            .await
            .unwrap()
            .results
            .is_empty()
    );
    assert!(
        reader
            .snapshot_diff(s.id, &SnapshotDiffParams::default())
            .await
            .unwrap()
            .entries
            .iter()
            .all(|e| e.memory_id != shared && e.memory_id != private),
        "diff never names memories the caller cannot read"
    );

    // Readers create nothing; a peer may not delete someone else's snapshot (403
    // because it can open it); private snapshots are 404 to others.
    assert_eq!(
        reader
            .create_snapshot(&snap("reader", None))
            .await
            .unwrap_err()
            .status(),
        Some(403)
    );
    assert_eq!(
        peer.delete_snapshot(s.id).await.unwrap_err().status(),
        Some(403)
    );
    let mine = w.create_snapshot(&snap("mine", None)).await.unwrap();
    assert_eq!(
        peer.get_snapshot(mine.id).await.unwrap_err().status(),
        Some(404)
    );
    assert_eq!(
        peer.snapshot_memories(mine.id, &Default::default())
            .await
            .unwrap_err()
            .status(),
        Some(404)
    );
    assert_eq!(
        peer.search_snapshot(mine.id, &search("restart"))
            .await
            .unwrap_err()
            .status(),
        Some(404)
    );
    assert_eq!(
        peer.snapshot_diff(mine.id, &Default::default())
            .await
            .unwrap_err()
            .status(),
        Some(404)
    );
    assert_eq!(
        peer.delete_snapshot(mine.id).await.unwrap_err().status(),
        Some(404)
    );
    let listed: Vec<Uuid> = peer
        .list_snapshots()
        .await
        .unwrap()
        .snapshots
        .iter()
        .map(|x| x.id)
        .collect();
    assert_eq!(
        listed,
        vec![s.id],
        "peers list only tenant-visible snapshots"
    );
    let all: Vec<Uuid> = admin
        .list_snapshots()
        .await
        .unwrap()
        .snapshots
        .iter()
        .map(|x| x.id)
        .collect();
    assert_eq!(all, vec![mine.id, s.id], "admins list all, newest first");

    // Other tenants see nothing.
    assert!(other.list_snapshots().await.unwrap().snapshots.is_empty());
    for id in [s.id, mine.id] {
        assert_eq!(
            other.get_snapshot(id).await.unwrap_err().status(),
            Some(404)
        );
        assert_eq!(
            other
                .snapshot_memory(id, shared)
                .await
                .unwrap_err()
                .status(),
            Some(404)
        );
        assert_eq!(
            other.delete_snapshot(id).await.unwrap_err().status(),
            Some(404)
        );
    }

    // A disabled agent cannot read snapshots at all.
    let r = reader.whoami().await.unwrap();
    admin
        .update_agent(
            r.id,
            &UpdateAgentRequest {
                disabled: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(
        reader.get_snapshot(s.id).await.unwrap_err().status(),
        Some(401)
    );
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn purge_wins_over_snapshots() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let w = new_agent(&ts, &admin, Role::Writer, None).await;
    let keep = create(&w, "retained fact", Visibility::Tenant).await;
    let gone = create(&w, "personal data to erase", Visibility::Tenant).await;
    let s = w.create_snapshot(&snap("erasure", None)).await.unwrap();

    let r = admin.delete_memory(gone, true).await.expect("purge");
    assert!(r.purged);
    let after = w.get_snapshot(s.id).await.unwrap();
    assert_eq!(after.captured_count, Some(2));
    assert_eq!(after.purged_count, Some(1));
    assert_eq!(after.readable_count, Some(1));
    assert_eq!(
        w.snapshot_memory(s.id, gone).await.unwrap_err().status(),
        Some(404)
    );
    let ids: Vec<Uuid> = all_items(&w, s.id)
        .await
        .iter()
        .map(|i| i.memory.id)
        .collect();
    assert_eq!(ids, vec![keep]);
    let hits = w
        .search_snapshot(s.id, &search("personal erase"))
        .await
        .unwrap();
    assert!(
        hits.results
            .iter()
            .all(|h| h.memory.id == keep && !h.memory.content.contains("personal")),
        "a purged memory is gone from snapshot search"
    );
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn quotas_hold_under_concurrency_and_filters_narrow_capture() {
    let ts = start_with(Options {
        snapshot_quotas: Some(SnapshotQuotas {
            max_per_tenant: 2,
            max_items: 3,
        }),
        ..Default::default()
    })
    .await;
    let admin = new_tenant(&ts).await;
    let w = new_agent(&ts, &admin, Role::Writer, None).await;
    for i in 0..3 {
        create(&w, &format!("semantic fact {i}"), Visibility::Tenant).await;
    }
    w.create_memory(&CreateMemoryRequest {
        memory_type: MemoryType::Episodic,
        ..mem("episodic event", Visibility::Tenant)
    })
    .await
    .unwrap();

    let e = w.create_snapshot(&snap("all", None)).await.unwrap_err();
    assert_eq!(
        (e.status(), e.code()),
        (Some(400), Some("snapshot_too_large"))
    );
    assert!(
        w.list_snapshots().await.unwrap().snapshots.is_empty(),
        "nothing written"
    );
    let narrow = CreateSnapshotRequest {
        filters: Some(SnapshotFilters {
            memory_types: Some(vec![MemoryType::Semantic]),
            ..Default::default()
        }),
        ..snap("semantic", None)
    };
    let s = w.create_snapshot(&narrow).await.expect("filtered capture");
    assert_eq!(s.captured_count, Some(3));
    assert_eq!(s.filters.memory_types, Some(vec![MemoryType::Semantic]));
    let dup = w.create_snapshot(&narrow).await.unwrap_err();
    assert_eq!(
        (dup.status(), dup.code()),
        (Some(409), Some("snapshot_name_taken"))
    );
    // The diff's `added` respects the capture filters: the episodic memory is not added.
    let d = w.snapshot_diff(s.id, &Default::default()).await.unwrap();
    assert!(d.entries.is_empty(), "{:?}", d.entries);

    // Concurrent creates on a fresh tenant: exactly `max_per_tenant` succeed.
    let admin2 = new_tenant(&ts).await;
    create(&admin2, "one fact", Visibility::Tenant).await;
    let tasks: Vec<_> = (0..8)
        .map(|i| {
            let c = admin2.clone();
            tokio::spawn(async move { c.create_snapshot(&snap(&format!("race{i}"), None)).await })
        })
        .collect();
    let mut ok = 0;
    for t in tasks {
        match t.await.unwrap() {
            Ok(_) => ok += 1,
            Err(e) => assert_eq!(
                (e.status(), e.code()),
                (Some(409), Some("snapshot_quota_exceeded"))
            ),
        }
    }
    assert_eq!(ok, 2);
    assert_eq!(admin2.list_snapshots().await.unwrap().snapshots.len(), 2);
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn capture_is_one_mvcc_snapshot_not_a_timestamp() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let me = admin.whoami().await.unwrap();
    let visible = create(&admin, "committed before capture", Visibility::Tenant).await;

    // A transaction that writes a memory (with its version row) BEFORE the capture but
    // commits AFTER it. Its timestamps precede the capture time.
    let pool = ts.store.pool();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('cognivex.tenant_id', $1, true)")
        .bind(me.tenant_id.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let delayed = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO memories (id, tenant_id, agent_id, memory_type, content, visibility, \
         valid_from, content_hash, created_at, updated_at) \
         VALUES ($1, $2, $3, 'semantic', 'delayed commit', 'tenant', now(), '\\x00', now(), now())",
    )
    .bind(delayed)
    .bind(me.tenant_id)
    .bind(me.id)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO memory_versions (memory_id, version, tenant_id, agent_id, change_kind, \
         memory_type, content, metadata, provenance, confidence, importance, visibility, \
         valid_from, created_at, recorded_at) \
         SELECT id, version, tenant_id, agent_id, 'create', memory_type, content, metadata, \
         provenance, confidence, importance, visibility, valid_from, created_at, now() \
         FROM memories WHERE id = $1",
    )
    .bind(delayed)
    .execute(&mut *tx)
    .await
    .unwrap();

    let s = admin.create_snapshot(&snap("mvcc", None)).await.unwrap();
    tx.commit().await.unwrap();

    let m = admin.get_memory(delayed, None, false).await.unwrap();
    assert!(
        m.created_at < s.created_at,
        "its timestamp precedes the capture"
    );
    // A timestamp-based view would now include it; the snapshot never will.
    let as_of = admin
        .search(&SearchRequest {
            as_of: Some(s.created_at),
            ..search("delayed commit")
        })
        .await
        .unwrap();
    assert!(as_of.results.iter().any(|h| h.memory.id == delayed));
    assert_eq!(
        admin
            .snapshot_memory(s.id, delayed)
            .await
            .unwrap_err()
            .status(),
        Some(404)
    );
    let ids: Vec<Uuid> = all_items(&admin, s.id)
        .await
        .iter()
        .map(|i| i.memory.id)
        .collect();
    assert_eq!(ids, vec![visible]);
    assert_eq!(s.captured_count, Some(1));
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn schema_forbids_cross_tenant_items_and_rewrites() {
    let ts = start().await;
    let a = new_tenant(&ts).await;
    let b = new_tenant(&ts).await;
    let ma = create(&a, "tenant a memory", Visibility::Tenant).await;
    create(&b, "tenant b memory", Visibility::Tenant).await;
    let sb = b.create_snapshot(&snap("b", None)).await.unwrap();
    let tb = b.whoami().await.unwrap().tenant_id;

    let pool = ts.store.pool();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('cognivex.tenant_id', $1, true)")
        .bind(tb.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    // B's snapshot cannot reference A's memory, even with the right version number.
    let r = sqlx::query(
        "INSERT INTO memory_snapshot_items (tenant_id, snapshot_id, memory_id, version) \
         VALUES ($1, $2, $3, 1)",
    )
    .bind(tb)
    .bind(sb.id)
    .bind(ma)
    .execute(&mut *tx)
    .await;
    assert!(r.is_err(), "cross-tenant snapshot item must be rejected");
    tx.rollback().await.unwrap();

    // With production-style roles (owner migrates, runtime serves) the runtime role
    // cannot rewrite snapshots or remove items directly.
    let stmts: &[&str] = if migration_url().is_some() {
        &[
            "UPDATE memory_snapshots SET name = 'x'",
            "UPDATE memory_snapshot_items SET version = 1",
            "DELETE FROM memory_snapshot_items",
            "TRUNCATE memory_snapshot_items",
            "TRUNCATE memory_snapshots",
        ]
    } else {
        &[]
    };
    for stmt in stmts.iter().copied() {
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("SELECT set_config('cognivex.tenant_id', $1, true)")
            .bind(tb.to_string())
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
    assert_eq!(b.get_snapshot(sb.id).await.unwrap().readable_count, Some(1));
}
