//! Concurrency and transactional-correctness tests.

use persistora_core::api::*;
use persistora_core::{ChangeKind, MemoryType};
use persistora_tests::*;
use std::collections::HashSet;

fn mem(content: &str) -> CreateMemoryRequest {
    CreateMemoryRequest {
        memory_type: MemoryType::Episodic,
        content: content.into(),
        ..Default::default()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn concurrent_idempotent_creates_yield_exactly_one_memory() {
    let ts = start().await;
    let c = new_tenant(&ts).await;
    let req = CreateMemoryRequest {
        idempotency_key: Some("same-key".into()),
        ..mem("exactly once")
    };
    let mut tasks = Vec::new();
    for _ in 0..16 {
        let (c, req) = (c.clone(), req.clone());
        tasks.push(tokio::spawn(async move { c.create_memory(&req).await }));
    }
    let mut ids = HashSet::new();
    let mut created = 0;
    for t in tasks {
        let r = t.await.unwrap().unwrap();
        ids.insert(r.memory.id);
        if r.status == WriteStatus::Created {
            created += 1;
        }
    }
    assert_eq!(ids.len(), 1);
    assert_eq!(created, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn concurrent_dedup_creates_one_row() {
    let ts = start().await;
    let c = new_tenant(&ts).await;
    let mut tasks = Vec::new();
    for _ in 0..16 {
        let c = c.clone();
        tasks.push(tokio::spawn(async move {
            c.create_memory(&mem("identical content")).await
        }));
    }
    let ids: HashSet<_> = futures_join(tasks)
        .await
        .into_iter()
        .map(|r| r.memory.id)
        .collect();
    assert_eq!(ids.len(), 1);
}

async fn futures_join(
    tasks: Vec<
        tokio::task::JoinHandle<Result<CreateMemoryResponse, persistora_client::ClientError>>,
    >,
) -> Vec<CreateMemoryResponse> {
    let mut out = Vec::new();
    for t in tasks {
        out.push(t.await.unwrap().unwrap());
    }
    out
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn optimistic_concurrency_allows_one_winner() {
    let ts = start().await;
    let c = new_tenant(&ts).await;
    let m = c.create_memory(&mem("contended")).await.unwrap().memory;
    let mut tasks = Vec::new();
    for i in 0..10 {
        let c = c.clone();
        tasks.push(tokio::spawn(async move {
            c.update_memory(
                m.id,
                &UpdateMemoryRequest {
                    content: Some(format!("writer {i}")),
                    expected_version: Some(1),
                    ..Default::default()
                },
            )
            .await
        }));
    }
    let mut ok = 0;
    let mut conflicts = 0;
    for t in tasks {
        match t.await.unwrap() {
            Ok(_) => ok += 1,
            Err(e) if e.code() == Some("version_conflict") => conflicts += 1,
            Err(e) => panic!("unexpected error {e}"),
        }
    }
    assert_eq!(ok, 1);
    assert_eq!(conflicts, 9);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn concurrent_updates_produce_linear_history() {
    let ts = start().await;
    let c = new_tenant(&ts).await;
    let m = c.create_memory(&mem("v0")).await.unwrap().memory;
    let n = 20;
    let mut tasks = Vec::new();
    for i in 0..n {
        let c = c.clone();
        tasks.push(tokio::spawn(async move {
            c.update_memory(
                m.id,
                &UpdateMemoryRequest {
                    content: Some(format!("v{}", i + 1)),
                    ..Default::default()
                },
            )
            .await
        }));
    }
    for t in tasks {
        t.await.unwrap().unwrap();
    }
    let cur = c.get_memory(m.id, None, false).await.unwrap();
    assert_eq!(cur.version, n + 1);
    let hist = c.list_versions(m.id, Some(100), None).await.unwrap();
    let versions: Vec<i32> = hist.versions.iter().map(|v| v.version).collect();
    assert_eq!(
        versions,
        (1..=n + 1).collect::<Vec<_>>(),
        "no lost or duplicated versions"
    );
    assert_eq!(
        hist.versions
            .iter()
            .filter(|v| v.superseded_at.is_none())
            .count(),
        1
    );
    for w in hist.versions.windows(2) {
        assert!(
            w[0].recorded_at <= w[1].recorded_at,
            "transaction time is monotonic"
        );
        assert_eq!(w[0].superseded_at, Some(w[1].recorded_at));
    }
    assert_eq!(hist.versions[0].change_kind, ChangeKind::Create);
    // The current state equals the last version's snapshot.
    assert_eq!(hist.versions.last().unwrap().memory.content, cur.content);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn failed_write_leaves_no_partial_state() {
    let ts = start().await;
    let c = new_tenant(&ts).await;
    let m = c.create_memory(&mem("atomic")).await.unwrap().memory;
    // valid_to before valid_from violates a CHECK constraint inside the transaction
    // after the row lock is taken: the whole update must roll back.
    let e = c
        .update_memory(
            m.id,
            &UpdateMemoryRequest {
                valid_to: Some(Some("2000-01-01T00:00:00Z".parse().unwrap())),
                content: Some("should not persist".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
    assert_eq!(e.status(), Some(400));
    let cur = c.get_memory(m.id, None, false).await.unwrap();
    assert_eq!(cur.version, 1);
    assert_eq!(cur.content, "atomic");
    assert_eq!(
        c.list_versions(m.id, None, None)
            .await
            .unwrap()
            .versions
            .len(),
        1
    );
}

/// Search consistency: keyword candidates and the loaded rows come from ONE snapshot.
/// A writer flips memories between two disjoint vocabularies while searches run; every
/// hit returned for "alpha" must contain "alpha" in the returned content (under
/// per-statement snapshots, a row could match in the keyword channel and then be loaded
/// in its newer "beta" form).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn search_channels_and_rows_share_one_snapshot() {
    // Keyword channel only (no server embedder), so every hit must match "alpha".
    let ts = start_with(Options {
        embedder: None,
        ..Options::default()
    })
    .await;
    let c = new_tenant(&ts).await;
    let mut ids = Vec::new();
    for i in 0..12 {
        ids.push(
            c.create_memory(&CreateMemoryRequest {
                deduplicate: Some(false),
                ..mem(&format!("alpha marker record {i}"))
            })
            .await
            .unwrap()
            .memory
            .id,
        );
    }
    let writer = {
        let c = c.clone();
        let ids = ids.clone();
        tokio::spawn(async move {
            for round in 0..15 {
                for (i, id) in ids.iter().enumerate() {
                    let word = if (round + i) % 2 == 0 {
                        "beta"
                    } else {
                        "alpha"
                    };
                    c.update_memory(
                        *id,
                        &UpdateMemoryRequest {
                            content: Some(format!("{word} marker record {i} round {round}")),
                            ..Default::default()
                        },
                    )
                    .await
                    .unwrap();
                }
            }
        })
    };
    let mut readers = Vec::new();
    for _ in 0..3 {
        let c = c.clone();
        readers.push(tokio::spawn(async move {
            let mut checked = 0usize;
            for _ in 0..40 {
                let r = c
                    .search(&SearchRequest {
                        query: Some("alpha".into()),
                        limit: Some(50),
                        ..Default::default()
                    })
                    .await
                    .unwrap();
                for h in &r.results {
                    assert!(
                        h.memory.content.contains("alpha"),
                        "hit loaded from a different snapshot: {}",
                        h.memory.content
                    );
                    checked += 1;
                }
                assert_eq!(r.vector_candidates, 0);
                assert!(r.results.len() as u32 <= r.keyword_candidates);
            }
            checked
        }));
    }
    writer.await.unwrap();
    let mut total = 0;
    for r in readers {
        total += r.await.unwrap();
    }
    assert!(total > 0, "readers never observed a hit");
}

/// Expired memories disappear from reads at expiry (before the reaper runs), and
/// concurrent reapers (e.g. several replicas) expire each memory exactly once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn expiry_is_immediate_for_reads_and_exactly_once_under_concurrent_reapers() {
    let ts = start().await;
    let c = new_tenant(&ts).await;
    let mut ids = Vec::new();
    for i in 0..30 {
        ids.push(
            c.create_memory(&CreateMemoryRequest {
                ttl_seconds: Some(1),
                ..mem(&format!("ephemeral lapis note {i}"))
            })
            .await
            .unwrap()
            .memory
            .id,
        );
    }
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    // Reads exclude expired memories before any reaper run.
    assert_eq!(
        c.get_memory(ids[0], None, false)
            .await
            .unwrap_err()
            .status(),
        Some(404)
    );
    let r = c
        .search(&SearchRequest {
            query: Some("ephemeral lapis".into()),
            limit: Some(100),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(r.results.iter().all(|h| !ids.contains(&h.memory.id)));

    // Four concurrent reapers, small batches to force interleaving.
    let mut tasks = Vec::new();
    for _ in 0..4 {
        let store = ts.store.clone();
        tasks.push(tokio::spawn(async move {
            let mut n = 0;
            loop {
                let k = store.expire_due(3).await.unwrap();
                n += k;
                if k == 0 {
                    break n;
                }
            }
        }));
    }
    let mut expired = 0;
    for t in tasks {
        expired += t.await.unwrap();
    }
    assert!(expired >= 30, "reapers expired {expired}");
    // Exactly one `expire` version per memory (owner can read history).
    for id in &ids {
        let v = c.list_versions(*id, None, None).await.unwrap().versions;
        let kinds: Vec<ChangeKind> = v.iter().map(|v| v.change_kind).collect();
        assert_eq!(kinds, vec![ChangeKind::Create, ChangeKind::Expire], "{id}");
    }
}

/// Hard delete racing with updates: either the update wins first (and is then purged)
/// or it reports 404; nothing is left behind and no update resurrects the memory.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn purge_racing_updates_leaves_nothing_behind() {
    let ts = start().await;
    let c = new_tenant(&ts).await;
    let m = c
        .create_memory(&mem("purge race target"))
        .await
        .unwrap()
        .memory;
    let mut tasks = Vec::new();
    for i in 0..8 {
        let c = c.clone();
        tasks.push(tokio::spawn(async move {
            c.update_memory(
                m.id,
                &UpdateMemoryRequest {
                    content: Some(format!("racing update {i}")),
                    ..Default::default()
                },
            )
            .await
            .map(|_| ())
            .map_err(|e| e.status())
        }));
    }
    let purge = {
        let c = c.clone();
        tokio::spawn(async move { c.delete_memory(m.id, true).await })
    };
    for t in tasks {
        match t.await.unwrap() {
            Ok(()) | Err(Some(404)) => {}
            other => panic!("unexpected update outcome {other:?}"),
        }
    }
    assert!(purge.await.unwrap().unwrap().purged);
    assert_eq!(
        c.get_memory(m.id, None, false).await.unwrap_err().status(),
        Some(404)
    );
    assert_eq!(
        c.list_versions(m.id, None, None)
            .await
            .unwrap_err()
            .status(),
        Some(404)
    );
}
