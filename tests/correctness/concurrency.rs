//! Concurrency and transactional-correctness tests.

use cognivex_core::api::*;
use cognivex_core::{ChangeKind, MemoryType};
use cognivex_tests::*;
use std::collections::HashSet;

fn mem(content: &str) -> CreateMemoryRequest {
    CreateMemoryRequest {
        memory_type: MemoryType::Episodic,
        content: content.into(),
        ..Default::default()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires PostgreSQL+pgvector (COGNIVEX_TEST_DATABASE_URL)"]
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
#[ignore = "requires PostgreSQL+pgvector (COGNIVEX_TEST_DATABASE_URL)"]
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
    tasks: Vec<tokio::task::JoinHandle<Result<CreateMemoryResponse, cognivex_client::ClientError>>>,
) -> Vec<CreateMemoryResponse> {
    let mut out = Vec::new();
    for t in tasks {
        out.push(t.await.unwrap().unwrap());
    }
    out
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires PostgreSQL+pgvector (COGNIVEX_TEST_DATABASE_URL)"]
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
#[ignore = "requires PostgreSQL+pgvector (COGNIVEX_TEST_DATABASE_URL)"]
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
#[ignore = "requires PostgreSQL+pgvector (COGNIVEX_TEST_DATABASE_URL)"]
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
