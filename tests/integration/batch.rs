//! `POST /v1/memories/batch`: per-item semantics of single creates (validation,
//! idempotency, deduplication, history, audit), atomic and partial modes, tenant
//! isolation, role and rate limits, and concurrent identical batches.
//! Requires PostgreSQL + pgvector (`PERSISTORA_TEST_DATABASE_URL`).

use persistora_client::Client;
use persistora_core::api::*;
use persistora_core::{MemoryType, Role, Visibility};
use persistora_tests::*;
use std::collections::HashSet;
use uuid::Uuid;

fn item(content: &str) -> CreateMemoryRequest {
    CreateMemoryRequest {
        memory_type: MemoryType::Semantic,
        content: content.into(),
        visibility: Some(Visibility::Tenant),
        ..Default::default()
    }
}

fn keyed(content: &str, key: &str) -> CreateMemoryRequest {
    CreateMemoryRequest {
        idempotency_key: Some(key.into()),
        ..item(content)
    }
}

fn batch(items: Vec<CreateMemoryRequest>, atomic: Option<bool>) -> BatchCreateMemoriesRequest {
    BatchCreateMemoriesRequest {
        memories: items,
        atomic,
    }
}

async fn count_memories(c: &Client) -> usize {
    let mut n = 0;
    let mut cursor = None;
    loop {
        let page = c
            .list_memories(&ListMemoriesParams {
                limit: Some(100),
                cursor: cursor.clone(),
                ..Default::default()
            })
            .await
            .unwrap();
        n += page.memories.len();
        match page.next_cursor {
            Some(c) => cursor = Some(c),
            None => return n,
        }
    }
}

fn ids(r: &BatchCreateMemoriesResponse) -> Vec<Uuid> {
    r.results.iter().filter_map(|x| x.id).collect()
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn batch_creates_memories_with_history_and_audit() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let w = new_agent(&ts, &admin, Role::Writer, Some(1_000_000)).await;
    let secret = unique("batch-content-never-audited");
    let items: Vec<_> = (0..50)
        .map(|i| item(&format!("{secret} postgres billing note {i}")))
        .collect();
    let r = w.create_memories_batch(&batch(items, None)).await.unwrap();
    assert!(r.atomic && r.committed && r.error.is_none());
    assert_eq!((r.created, r.failed, r.deduplicated), (50, 0, 0));
    assert_eq!(r.results.len(), 50);
    for (i, x) in r.results.iter().enumerate() {
        assert_eq!(x.index as usize, i);
        assert_eq!(x.status, Some(WriteStatus::Created));
    }
    let created = ids(&r);
    assert_eq!(created.iter().collect::<HashSet<_>>().len(), 50);
    // UUIDv7 in item order.
    let mut sorted = created.clone();
    sorted.sort();
    assert_eq!(sorted, created);

    // Each memory is readable, embedded by the server, and has exactly one version.
    for (i, id) in created.iter().enumerate().step_by(7) {
        let m = w.get_memory(*id, None, true).await.unwrap();
        assert_eq!(m.content, format!("{secret} postgres billing note {i}"));
        assert!(m.embedding.is_some(), "server-side embedding");
        let v = w.list_versions(*id, None, None).await.unwrap();
        assert_eq!(v.versions.len(), 1);
        assert_eq!(v.versions[0].version, 1);
    }
    // One audit row per created memory, without content.
    let mut events = Vec::new();
    let mut before_id = None;
    loop {
        let page = admin
            .list_audit(&ListAuditParams {
                limit: Some(100),
                before_id,
                action: Some("memory.create".into()),
                ..Default::default()
            })
            .await
            .unwrap();
        events.extend(page.events);
        match page.next_before_id {
            Some(b) => before_id = Some(b),
            None => break,
        }
    }
    let batch_events: Vec<_> = events
        .iter()
        .filter(|e| e.details.get("batch") == Some(&serde_json::json!(true)))
        .collect();
    assert_eq!(batch_events.len(), 50, "exactly one audit row per memory");
    let audited: HashSet<Uuid> = batch_events.iter().filter_map(|e| e.resource_id).collect();
    assert_eq!(audited, created.iter().copied().collect());
    for e in &events {
        assert!(!e.details.to_string().contains(&secret));
    }
    // Searchable like any other memory.
    let s = w
        .search(&SearchRequest {
            query: Some(format!("{secret} note 3")),
            limit: Some(5),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(!s.results.is_empty());
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn atomic_batch_with_an_invalid_item_writes_nothing() {
    let ts = start().await;
    let c = new_tenant(&ts).await;
    let bad = item("");
    let r = c
        .create_memories_batch(&batch(vec![item("a"), bad, item("c")], None))
        .await
        .unwrap();
    assert!(!r.committed);
    assert_eq!(r.error.as_ref().unwrap().code, "batch_rejected");
    assert_eq!(r.created, 0);
    assert_eq!(
        r.results[1].error.as_ref().unwrap().code,
        "validation_error"
    );
    for i in [0, 2] {
        assert_eq!(r.results[i].error.as_ref().unwrap().code, "not_written");
        assert!(r.results[i].id.is_none());
    }
    assert_eq!(count_memories(&c).await, 0);
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn partial_batch_writes_valid_items_and_reports_failures() {
    let ts = start().await;
    let c = new_tenant(&ts).await;
    let r = c
        .create_memories_batch(&batch(
            vec![
                item("a"),
                item(""),
                item("c"),
                keyed("d", "k1"),
                keyed("e", "k1"),
            ],
            Some(false),
        ))
        .await
        .unwrap();
    assert!(!r.atomic && r.committed && r.error.is_none());
    assert_eq!((r.created, r.failed), (3, 2));
    assert_eq!(
        r.results[1].error.as_ref().unwrap().code,
        "validation_error"
    );
    let repeated = r.results[4].error.as_ref().unwrap();
    assert_eq!(repeated.code, "validation_error");
    assert!(repeated.message.contains("item 3"));
    assert_eq!(count_memories(&c).await, 3);
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn batch_idempotency_replays_and_conflicts() {
    let ts = start().await;
    let c = new_tenant(&ts).await;
    let first = batch(vec![keyed("one", "k1"), keyed("two", "k2")], None);
    let a = c.create_memories_batch(&first).await.unwrap();
    assert_eq!(a.created, 2);
    // The same batch again: replays of the same memories, nothing new.
    let b = c.create_memories_batch(&first).await.unwrap();
    assert!(b.committed);
    assert_eq!((b.created, b.idempotent_replays), (0, 2));
    assert_eq!(ids(&a), ids(&b));
    // A single create with the same key and body also replays (shared lock keys).
    let single = c.create_memory(&keyed("one", "k1")).await.unwrap();
    assert_eq!(single.status, WriteStatus::IdempotentReplay);
    assert_eq!(single.memory.id, ids(&a)[0]);

    // Same key, different body: atomic -> 409, nothing written.
    let conflict = batch(vec![keyed("one changed", "k1"), item("new")], None);
    let r = c.create_memories_batch(&conflict).await.unwrap();
    assert!(!r.committed);
    assert_eq!(r.error.as_ref().unwrap().code, "idempotency_conflict");
    assert_eq!(
        r.results[0].error.as_ref().unwrap().code,
        "idempotency_conflict"
    );
    assert_eq!(r.results[1].error.as_ref().unwrap().code, "not_written");
    assert_eq!(count_memories(&c).await, 2);
    // Partial: the conflict is reported, the other item is written.
    let r = c
        .create_memories_batch(&BatchCreateMemoriesRequest {
            atomic: Some(false),
            ..conflict
        })
        .await
        .unwrap();
    assert!(r.committed);
    assert_eq!((r.created, r.failed), (1, 1));
    assert_eq!(count_memories(&c).await, 3);

    // A deleted memory's key cannot be replayed.
    c.delete_memory(ids(&a)[1], false).await.unwrap();
    let r = c
        .create_memories_batch(&batch(vec![keyed("two", "k2")], None))
        .await
        .unwrap();
    assert!(!r.committed);
    assert_eq!(
        r.results[0].error.as_ref().unwrap().code,
        "idempotency_conflict"
    );
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn batch_deduplicates_against_stored_and_within_the_batch() {
    let ts = start().await;
    let c = new_tenant(&ts).await;
    let stored = c.create_memory(&item("already stored")).await.unwrap();
    let no_dedup = CreateMemoryRequest {
        deduplicate: Some(false),
        ..item("twice on purpose")
    };
    let r = c
        .create_memories_batch(&batch(
            vec![
                item("already stored"),
                item("new fact"),
                item("new fact"),
                no_dedup.clone(),
                no_dedup,
            ],
            None,
        ))
        .await
        .unwrap();
    assert!(r.committed);
    assert_eq!((r.created, r.deduplicated), (3, 2));
    assert_eq!(r.results[0].status, Some(WriteStatus::Deduplicated));
    assert_eq!(r.results[0].id, Some(stored.memory.id));
    assert_eq!(r.results[2].status, Some(WriteStatus::Deduplicated));
    assert_eq!(r.results[2].id, r.results[1].id);
    // deduplicate: false creates both copies.
    assert_eq!(r.results[3].status, Some(WriteStatus::Created));
    assert_eq!(r.results[4].status, Some(WriteStatus::Created));
    assert_ne!(r.results[3].id, r.results[4].id);
    assert_eq!(count_memories(&c).await, 4);
    // A later single create deduplicates against a batch-created memory.
    let again = c.create_memory(&item("new fact")).await.unwrap();
    assert_eq!(again.status, WriteStatus::Deduplicated);
    assert_eq!(Some(again.memory.id), r.results[1].id);
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn batch_is_tenant_isolated_and_role_checked() {
    let ts = start().await;
    let a = new_tenant(&ts).await;
    let b = new_tenant(&ts).await;
    let r = a
        .create_memories_batch(&batch(vec![item("tenant a secret")], None))
        .await
        .unwrap();
    let id = ids(&r)[0];
    // Another tenant cannot read it (404, not 403) or find it.
    assert_eq!(
        b.get_memory(id, None, false).await.unwrap_err().status(),
        Some(404)
    );
    assert_eq!(count_memories(&b).await, 0);
    // The same idempotency key in another tenant is independent.
    let ka = a
        .create_memories_batch(&batch(vec![keyed("x", "shared-key")], None))
        .await
        .unwrap();
    let kb = b
        .create_memories_batch(&batch(vec![keyed("y", "shared-key")], None))
        .await
        .unwrap();
    assert_eq!((ka.created, kb.created), (1, 1));
    assert_ne!(ids(&ka), ids(&kb));

    // Readers cannot create.
    let reader = new_agent(&ts, &a, Role::Reader, None).await;
    let e = reader
        .create_memories_batch(&batch(vec![item("nope")], None))
        .await
        .unwrap_err();
    assert_eq!(e.status(), Some(403));

    // Identity comes from the key only: unknown fields (e.g. tenant_id) are rejected.
    let raw = reqwest::Client::new()
        .post(format!("{}/v1/memories/batch", ts.base))
        .bearer_auth(new_tenant_with_key(&ts).await.1)
        .json(&serde_json::json!({
            "memories": [{"memory_type": "semantic", "content": "x"}],
            "tenant_id": Uuid::new_v4(),
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(raw.status().as_u16(), 400);
    let raw = reqwest::Client::new()
        .post(format!("{}/v1/memories/batch", ts.base))
        .bearer_auth(new_tenant_with_key(&ts).await.1)
        .json(&serde_json::json!({
            "memories": [{"memory_type": "semantic", "content": "x", "agent_id": Uuid::new_v4()}],
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(raw.status().as_u16(), 400);
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn batch_size_header_and_rate_limits() {
    let ts = start().await;
    let (admin, key) = new_tenant_with_key(&ts).await;
    // Empty and oversized batches are rejected before any work.
    let e = admin
        .create_memories_batch(&batch(vec![], None))
        .await
        .unwrap_err();
    assert_eq!(e.status(), Some(400));
    let too_many: Vec<_> = (0..501).map(|i| item(&format!("n{i}"))).collect();
    let e = admin
        .create_memories_batch(&batch(too_many, None))
        .await
        .unwrap_err();
    assert_eq!(e.status(), Some(400));
    // The Idempotency-Key header is single-create only.
    let raw = reqwest::Client::new()
        .post(format!("{}/v1/memories/batch", ts.base))
        .bearer_auth(&key)
        .header("idempotency-key", "abc")
        .json(&batch(vec![item("x")], None))
        .send()
        .await
        .unwrap();
    assert_eq!(raw.status().as_u16(), 400);

    // One token per item: 10/min allows a batch of 8, then a batch of 3 is refused
    // and writes nothing.
    let w = new_agent(&ts, &admin, Role::Writer, Some(10)).await;
    let items: Vec<_> = (0..8).map(|i| item(&format!("r{i}"))).collect();
    assert_eq!(
        w.create_memories_batch(&batch(items, None))
            .await
            .unwrap()
            .created,
        8
    );
    let items: Vec<_> = (0..3).map(|i| item(&format!("s{i}"))).collect();
    let e = w
        .create_memories_batch(&batch(items, None))
        .await
        .unwrap_err();
    assert_eq!(e.status(), Some(429));
    assert_eq!(count_memories(&admin).await, 8);
    // A batch larger than the whole per-minute quota can never succeed.
    let big = new_agent(&ts, &admin, Role::Writer, Some(5)).await;
    let items: Vec<_> = (0..7).map(|i| item(&format!("t{i}"))).collect();
    let e = big
        .create_memories_batch(&batch(items, None))
        .await
        .unwrap_err();
    assert_eq!(e.status(), Some(429));
}

/// Concurrent identical batches (same idempotency keys, same deduplicable content):
/// exactly one copy of each memory exists afterwards and no request fails (the advisory
/// locks are taken in lock-id order, so batches cannot deadlock each other).
#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn concurrent_identical_batches_write_each_memory_once() {
    let ts = start().await;
    let c = new_tenant(&ts).await;
    let keyed_items: Vec<_> = (0..20)
        .map(|i| keyed(&format!("keyed {i}"), &format!("key-{i}")))
        .collect();
    let mut rev: Vec<_> = (0..20).map(|i| item(&format!("dedup {i}"))).collect();
    rev.reverse();
    let mut tasks = Vec::new();
    for t in 0..6 {
        let c = c.clone();
        // Different item orders across tasks exercise the lock ordering.
        let mut items = keyed_items.clone();
        let mut d = rev.clone();
        if t % 2 == 0 {
            items.reverse();
            d.reverse();
        }
        items.extend(d);
        tasks.push(tokio::spawn(async move {
            c.create_memories_batch(&batch(items, None)).await.unwrap()
        }));
    }
    let mut created = 0;
    for t in tasks {
        let r = t.await.unwrap();
        assert!(r.committed, "{:?}", r.error);
        assert_eq!(r.failed, 0);
        created += r.created;
    }
    assert_eq!(created, 40, "each memory created exactly once overall");
    assert_eq!(count_memories(&c).await, 40);
}
