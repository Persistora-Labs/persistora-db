//! End-to-end API tests against a real PostgreSQL + pgvector database.

use chrono::{Duration, Utc};
use persistora_client::Client;
use persistora_core::api::*;
use persistora_core::embedding::hash_embed;
use persistora_core::ranking::Fusion;
use persistora_core::{ChangeKind, MemoryType, Role};
use persistora_tests::*;
use serde_json::json;

fn mem(t: MemoryType, content: &str) -> CreateMemoryRequest {
    CreateMemoryRequest {
        memory_type: t,
        content: content.into(),
        ..Default::default()
    }
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn health_ready_metrics_openapi() {
    let ts = start().await;
    let c = Client::new(&ts.base).unwrap();
    assert_eq!(c.health().await.unwrap().status, "ok");
    assert!(c.ready().await.unwrap());
    // Readiness includes pgvector (D4): the supported database reports >= 0.8.0, with
    // the setting HNSW search needs.
    let pgvector = ts.store.pgvector_status().await.unwrap();
    assert!(pgvector.is_supported(), "{pgvector:?}");
    assert!(
        pgvector.version().unwrap() >= persistora_storage::MIN_PGVECTOR_VERSION,
        "{pgvector:?}"
    );
    assert!(ts.store.ready().await.unwrap());
    let http = reqwest::Client::new();
    let m = http
        .get(format!("{}/metrics", ts.base))
        .send()
        .await
        .unwrap();
    assert_eq!(m.status(), 200);
    let body = m.text().await.unwrap();
    assert!(body.contains("persistora_http_requests_total"), "{body}");
    // Set by the readiness check above.
    assert!(body.contains("persistora_schema_ready 1"), "{body}");
    assert!(body.contains("persistora_pgvector_supported 1"), "{body}");
    let spec: serde_json::Value = http
        .get(format!("{}/openapi.json", ts.base))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(spec["paths"]["/v1/memories/search"]["post"].is_object());
    let r = http
        .get(format!("{}/health", ts.base))
        .send()
        .await
        .unwrap();
    assert!(r.headers().get("x-request-id").is_some());
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn readiness_fails_while_draining_but_liveness_holds() {
    let ts = start().await;
    let http = reqwest::Client::new();
    let get = |p: &'static str| http.get(format!("{}{p}", ts.base)).send();
    assert_eq!(get("/ready").await.unwrap().status(), 200);
    // What the SIGTERM handler does before draining in-flight requests.
    ts.state
        .draining
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let r = get("/ready").await.unwrap();
    assert_eq!(r.status(), 503);
    let body: serde_json::Value = r.json().await.unwrap();
    assert_eq!(body["status"], "not_ready");
    // Liveness must not fail (Kubernetes would restart the pod mid-drain).
    assert_eq!(get("/health").await.unwrap().status(), 200);
    // Schema is still complete: the metric reflects the schema, not the drain.
    let m = get("/metrics").await.unwrap().text().await.unwrap();
    assert!(m.contains("persistora_schema_ready 1"), "{m}");
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn memory_crud_and_versioning() {
    let ts = start().await;
    let c = new_tenant(&ts).await;
    let me = c.whoami().await.unwrap();
    assert_eq!(me.role, Role::Admin);

    let created = c
        .create_memory(&CreateMemoryRequest {
            metadata: Some(json!({"topic": "preferences"})),
            importance: Some(0.8),
            user_id: Some("user-42".into()),
            ..mem(MemoryType::Semantic, "The user prefers dark mode")
        })
        .await
        .unwrap();
    assert_eq!(created.status, WriteStatus::Created);
    let m = created.memory;
    assert_eq!(m.version, 1);
    assert_eq!(m.agent_id, me.id, "owner derives from the credential");
    assert_eq!(m.embedding_model.as_deref(), Some("cognivex-hash-v1"));
    assert_eq!(m.embedding_dim, Some(384));
    assert!(
        m.embedding.is_none(),
        "embeddings are omitted unless requested"
    );

    let got = c.get_memory(m.id, None, true).await.unwrap();
    assert_eq!(got.content, "The user prefers dark mode");
    assert_eq!(got.embedding.as_ref().map(Vec::len), Some(384));

    let t1 = Utc::now();
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let upd = c
        .update_memory(
            m.id,
            &UpdateMemoryRequest {
                content: Some("The user prefers light mode".into()),
                change_reason: Some("user corrected".into()),
                expected_version: Some(1),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(upd.version, 2);
    assert_eq!(
        upd.metadata,
        json!({"topic": "preferences"}),
        "untouched fields preserved"
    );
    assert_eq!(
        upd.embedding_model.as_deref(),
        Some("cognivex-hash-v1"),
        "re-embedded on content change"
    );

    // Point-in-time read returns the state recorded before the correction.
    let before = c.get_memory(m.id, Some(t1), false).await.unwrap();
    assert_eq!(before.content, "The user prefers dark mode");
    assert_eq!(before.version, 1);
    let now = c.get_memory(m.id, None, false).await.unwrap();
    assert_eq!(now.content, "The user prefers light mode");

    // Stale optimistic-concurrency write is rejected.
    let err = c
        .update_memory(
            m.id,
            &UpdateMemoryRequest {
                importance: Some(0.1),
                expected_version: Some(1),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
    assert_eq!(err.status(), Some(409));
    assert_eq!(err.code(), Some("version_conflict"));

    // Soft delete keeps history; the memory disappears from reads.
    let del = c.delete_memory(m.id, false).await.unwrap();
    assert_eq!(del.version, Some(3));
    assert_eq!(
        c.get_memory(m.id, None, false).await.unwrap_err().status(),
        Some(404)
    );
    assert_eq!(
        c.delete_memory(m.id, false).await.unwrap_err().status(),
        Some(404)
    );
    let hist = c.list_versions(m.id, None, None).await.unwrap();
    let kinds: Vec<ChangeKind> = hist.versions.iter().map(|v| v.change_kind).collect();
    assert_eq!(
        kinds,
        vec![ChangeKind::Create, ChangeKind::Update, ChangeKind::Delete]
    );
    assert_eq!(
        hist.versions[1].change_reason.as_deref(),
        Some("user corrected")
    );
    // Transaction-time intervals are contiguous and only the last one is open.
    for w in hist.versions.windows(2) {
        assert_eq!(w[0].superseded_at, Some(w[1].recorded_at));
    }
    assert!(hist.versions[2].superseded_at.is_none());
    // As-of still sees the pre-delete state.
    let before_delete = c
        .get_memory(
            m.id,
            Some(hist.versions[2].recorded_at - Duration::microseconds(1)),
            false,
        )
        .await
        .unwrap();
    assert_eq!(before_delete.version, 2);

    // Purge (admin) erases memory and history.
    let p = c.delete_memory(m.id, true).await.unwrap();
    assert!(p.purged);
    assert_eq!(
        c.list_versions(m.id, None, None)
            .await
            .unwrap_err()
            .status(),
        Some(404)
    );
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn version_pagination() {
    let ts = start().await;
    let c = new_tenant(&ts).await;
    let m = c
        .create_memory(&mem(MemoryType::Semantic, "counter 0"))
        .await
        .unwrap()
        .memory;
    for i in 1..=5 {
        c.update_memory(
            m.id,
            &UpdateMemoryRequest {
                content: Some(format!("counter {i}")),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    }
    let p1 = c.list_versions(m.id, Some(4), None).await.unwrap();
    assert_eq!(
        p1.versions.iter().map(|v| v.version).collect::<Vec<_>>(),
        vec![1, 2, 3, 4]
    );
    assert_eq!(p1.next_after_version, Some(4));
    let p2 = c
        .list_versions(m.id, Some(4), p1.next_after_version)
        .await
        .unwrap();
    assert_eq!(
        p2.versions.iter().map(|v| v.version).collect::<Vec<_>>(),
        vec![5, 6]
    );
    assert_eq!(p2.next_after_version, None);
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn idempotency_and_dedup() {
    let ts = start().await;
    let c = new_tenant(&ts).await;
    let req = CreateMemoryRequest {
        idempotency_key: Some("evt-001".into()),
        ..mem(MemoryType::Episodic, "User asked about pricing")
    };
    let a = c.create_memory(&req).await.unwrap();
    let b = c.create_memory(&req).await.unwrap();
    assert_eq!(a.status, WriteStatus::Created);
    assert_eq!(b.status, WriteStatus::IdempotentReplay);
    assert_eq!(a.memory.id, b.memory.id);

    let mut different = req.clone();
    different.importance = Some(0.9);
    let e = c.create_memory(&different).await.unwrap_err();
    assert_eq!(e.code(), Some("idempotency_conflict"));

    let d1 = c
        .create_memory(&mem(MemoryType::Semantic, "Paris is the capital of France"))
        .await
        .unwrap();
    let d2 = c
        .create_memory(&mem(
            MemoryType::Semantic,
            "  Paris is   the capital of France ",
        ))
        .await
        .unwrap();
    assert_eq!(d2.status, WriteStatus::Deduplicated);
    assert_eq!(d1.memory.id, d2.memory.id);
    let d3 = c
        .create_memory(&CreateMemoryRequest {
            deduplicate: Some(false),
            ..mem(MemoryType::Semantic, "Paris is the capital of France")
        })
        .await
        .unwrap();
    assert_eq!(d3.status, WriteStatus::Created);
    assert_ne!(d3.memory.id, d1.memory.id);
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn hybrid_keyword_vector_and_filters() {
    let ts = start().await;
    let c = new_tenant(&ts).await;
    let docs = [
        (
            MemoryType::Semantic,
            "The user's favourite database is PostgreSQL",
            json!({"topic": "tech"}),
            0.9,
        ),
        (
            MemoryType::Semantic,
            "The user lives in Lisbon and works remotely",
            json!({"topic": "personal"}),
            0.5,
        ),
        (
            MemoryType::Procedural,
            "To deploy: run migrations, then restart the API pods",
            json!({"topic": "ops"}),
            0.7,
        ),
        (
            MemoryType::Episodic,
            "On Monday the user complained the dashboard was slow",
            json!({"topic": "support"}),
            0.4,
        ),
    ];
    for (t, text, md, imp) in docs {
        c.create_memory(&CreateMemoryRequest {
            metadata: Some(md),
            importance: Some(imp),
            ..mem(t, text)
        })
        .await
        .unwrap();
    }

    // Keyword + server-embedded vector (hybrid).
    let r = c
        .search(&SearchRequest {
            query: Some("which database does the user like".into()),
            limit: Some(2),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(r.keyword_candidates >= 1 && r.vector_candidates >= 1);
    assert!(r.results[0].memory.content.contains("PostgreSQL"));
    assert!(r.results[0].score >= r.results.last().unwrap().score);
    assert!(r.results[0].breakdown.keyword.is_some() && r.results[0].breakdown.vector.is_some());

    // Full-text operator characters in user input are treated as plain text, not syntax.
    let r = c
        .search(&SearchRequest {
            query: Some("database & !( user | ':* <-> \\ '".into()),
            limit: Some(5),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(
        r.results
            .iter()
            .any(|h| h.memory.content.contains("PostgreSQL"))
    );

    // Pure vector search with a client-supplied embedding.
    let v = hash_embed("deploy migrations restart pods", 384).unwrap();
    let r = c
        .search(&SearchRequest {
            embedding: Some(v),
            embedding_model: Some("cognivex-hash-v1".into()),
            limit: Some(1),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(r.results[0].memory.memory_type, MemoryType::Procedural);

    // Structured filters.
    let r = c
        .search(&SearchRequest {
            filters: Some(SearchFilters {
                metadata: Some(json!({"topic": "personal"})),
                ..Default::default()
            }),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(r.results.len(), 1);
    assert!(r.results[0].memory.content.contains("Lisbon"));
    let r = c
        .search(&SearchRequest {
            filters: Some(SearchFilters {
                memory_types: Some(vec![MemoryType::Episodic]),
                ..Default::default()
            }),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(r.results.len(), 1);
    let r = c
        .search(&SearchRequest {
            filters: Some(SearchFilters {
                min_importance: Some(0.7),
                ..Default::default()
            }),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(r.results.len(), 2);

    // RRF fusion is accepted and deterministic.
    let req = SearchRequest {
        query: Some("user".into()),
        fusion: Some(Fusion::Rrf),
        limit: Some(4),
        ..Default::default()
    };
    let a = c.search(&req).await.unwrap();
    let b = c.search(&req).await.unwrap();
    let ids = |r: &SearchResponse| r.results.iter().map(|h| h.memory.id).collect::<Vec<_>>();
    assert_eq!(ids(&a), ids(&b));

    // Dimension mismatch with stored embeddings simply yields no vector candidates.
    let r = c
        .search(&SearchRequest {
            embedding: Some(vec![0.5; 8]),
            embedding_model: Some("cognivex-hash-v1".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(r.vector_candidates, 0);
    // An embedding without its model is rejected: the embedding space is unknown.
    let e = c
        .search(&SearchRequest {
            embedding: Some(vec![0.5; 8]),
            ..Default::default()
        })
        .await
        .unwrap_err();
    assert_eq!(e.status(), Some(400));
}

/// Vectors from different embedding spaces (model, version) are never compared, even
/// when their dimensions match.
#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn embedding_spaces_are_never_mixed() {
    let ts = start().await;
    let c = new_tenant(&ts).await;
    let probe = hash_embed("garnet nebula probe", 384).unwrap();
    // Same 384-d vector stored under a different model.
    let foreign = c
        .create_memory(&CreateMemoryRequest {
            content: "unrelated words entirely".into(),
            embedding: Some(probe.clone()),
            embedding_model: Some("other-model".into()),
            embedding_model_version: Some("2026-01".into()),
            ..Default::default()
        })
        .await
        .unwrap()
        .memory;
    // Server-embedded (hash) memory with matching text.
    let native = c
        .create_memory(&CreateMemoryRequest {
            content: "garnet nebula probe".into(),
            ..Default::default()
        })
        .await
        .unwrap()
        .memory;
    assert_eq!(native.embedding_model.as_deref(), Some("cognivex-hash-v1"));
    assert_eq!(native.embedding_model_version.as_deref(), Some("dim384"));

    let ids = |r: &SearchResponse| r.results.iter().map(|h| h.memory.id).collect::<Vec<_>>();
    // Hash space: the foreign vector (identical numbers!) is not a candidate.
    let r = c
        .search(&SearchRequest {
            embedding: Some(probe.clone()),
            embedding_model: Some("cognivex-hash-v1".into()),
            limit: Some(100),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(ids(&r).contains(&native.id));
    assert!(!ids(&r).contains(&foreign.id));
    // Foreign space: only the foreign memory.
    let r = c
        .search(&SearchRequest {
            embedding: Some(probe.clone()),
            embedding_model: Some("other-model".into()),
            embedding_model_version: Some("2026-01".into()),
            limit: Some(100),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(ids(&r), vec![foreign.id]);
    // Wrong version of the foreign model: nothing.
    let r = c
        .search(&SearchRequest {
            embedding: Some(probe.clone()),
            embedding_model: Some("other-model".into()),
            embedding_model_version: Some("2027-01".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(r.vector_candidates, 0);
    // A text query naming a model the server does not run is NOT embedded with the
    // server's model (which would compare hash vectors with "other-model" vectors).
    let r = c
        .search(&SearchRequest {
            query: Some("garnet nebula probe".into()),
            embedding_model: Some("other-model".into()),
            limit: Some(100),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(r.vector_candidates, 0);
    assert!(!ids(&r).contains(&foreign.id));
    // Server-embedded query: hash space with version, foreign memory excluded.
    let r = c
        .search(&SearchRequest {
            query: Some("garnet nebula probe".into()),
            limit: Some(100),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(r.vector_candidates >= 1);
    assert!(ids(&r).contains(&native.id));
    assert!(!ids(&r).contains(&foreign.id));
    // Version without model is rejected.
    let e = c
        .search(&SearchRequest {
            query: Some("x".into()),
            embedding_model_version: Some("dim384".into()),
            ..Default::default()
        })
        .await
        .unwrap_err();
    assert_eq!(e.status(), Some(400));
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn search_as_of_and_valid_time() {
    let ts = start().await;
    let c = new_tenant(&ts).await;
    let m = c
        .create_memory(&mem(
            MemoryType::Semantic,
            "The project deadline is March 1",
        ))
        .await
        .unwrap()
        .memory;
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let t_before = Utc::now();
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    c.update_memory(
        m.id,
        &UpdateMemoryRequest {
            content: Some("The project deadline is April 15".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();

    let q = |as_of| SearchRequest {
        query: Some("project deadline".into()),
        as_of,
        ..Default::default()
    };
    let now = c.search(&q(None)).await.unwrap();
    assert!(now.results[0].memory.content.contains("April"));
    let past = c.search(&q(Some(t_before))).await.unwrap();
    assert_eq!(past.results.len(), 1);
    assert!(past.results[0].memory.content.contains("March"));

    // Valid time: a fact valid only in 2020.
    let from = "2020-01-01T00:00:00Z".parse().unwrap();
    let to = "2021-01-01T00:00:00Z".parse().unwrap();
    c.create_memory(&CreateMemoryRequest {
        valid_from: Some(from),
        valid_to: Some(to),
        ..mem(MemoryType::Semantic, "Office located in Berlin")
    })
    .await
    .unwrap();
    let vf = |t: &str| SearchRequest {
        query: Some("office located".into()),
        filters: Some(SearchFilters {
            valid_at: Some(t.parse().unwrap()),
            ..Default::default()
        }),
        ..Default::default()
    };
    assert_eq!(
        c.search(&vf("2020-06-01T00:00:00Z"))
            .await
            .unwrap()
            .results
            .len(),
        1
    );
    assert_eq!(
        c.search(&vf("2022-06-01T00:00:00Z"))
            .await
            .unwrap()
            .results
            .len(),
        0
    );
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn expiration_and_reaper() {
    let ts = start().await;
    let c = new_tenant(&ts).await;
    let m = c
        .create_memory(&CreateMemoryRequest {
            ttl_seconds: Some(1),
            ..mem(MemoryType::Working, "scratch: step 3 of 5")
        })
        .await
        .unwrap()
        .memory;
    assert!(m.expires_at.is_some());
    // Working memory gets a default TTL even without one.
    let w = c
        .create_memory(&mem(MemoryType::Working, "current task: refactor"))
        .await
        .unwrap()
        .memory;
    assert!(w.expires_at.is_some());
    let s = c
        .create_memory(&mem(MemoryType::Semantic, "a durable fact"))
        .await
        .unwrap()
        .memory;
    assert!(s.expires_at.is_none());

    assert!(c.get_memory(m.id, None, false).await.is_ok());
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    // Expired memories are invisible immediately, before the reaper runs.
    assert_eq!(
        c.get_memory(m.id, None, false).await.unwrap_err().status(),
        Some(404)
    );
    let r = c
        .search(&SearchRequest {
            query: Some("scratch step".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(r.results.iter().all(|h| h.memory.id != m.id));

    let n = ts.store.expire_due(500).await.unwrap();
    assert!(n >= 1);
    let hist = c.list_versions(m.id, None, None).await.unwrap();
    assert_eq!(
        hist.versions.last().unwrap().change_kind,
        ChangeKind::Expire
    );
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn state_persists_across_server_restart() {
    let (id, key) = {
        let ts = start().await;
        let (c, key) = new_tenant_with_key(&ts).await;
        let id = c
            .create_memory(&mem(MemoryType::Semantic, "persist me across restarts"))
            .await
            .unwrap()
            .memory
            .id;
        (id, key)
        // `ts` dropped here: server task aborted and its connection pool closed.
    };
    let ts2 = start().await;
    let c = Client::new(&ts2.base).unwrap().with_api_key(key);
    let m = c.get_memory(id, None, false).await.unwrap();
    assert_eq!(m.content, "persist me across restarts");
    let r = c
        .search(&SearchRequest {
            query: Some("persist restarts".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(r.results[0].memory.id, id);
}

async fn inspect_pool(ts: &TestServer) -> std::sync::Arc<sqlx::PgPool> {
    // `audit_events` has no RLS; a plain runtime-role pool can inspect it (test-only).
    let _ = ts;
    std::sync::Arc::new(
        sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .connect(&database_url())
            .await
            .unwrap(),
    )
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn audit_log_records_writes_without_content() {
    let ts = start().await;
    let c = new_tenant(&ts).await;
    let me = c.whoami().await.unwrap();
    let secret = "SECRET-CONTENT-should-not-appear-in-audit";
    let m = c
        .create_memory(&mem(MemoryType::Semantic, secret))
        .await
        .unwrap()
        .memory;
    c.search(&SearchRequest {
        query: Some("secret content".into()),
        ..Default::default()
    })
    .await
    .unwrap();
    let pool = inspect_pool(&ts).await;
    let rows: Vec<(String, String, serde_json::Value)> = sqlx::query_as(
        "SELECT action, outcome, details FROM audit_events WHERE tenant_id = $1 ORDER BY id",
    )
    .bind(me.tenant_id)
    .fetch_all(&*pool)
    .await
    .unwrap();
    let actions: Vec<&str> = rows.iter().map(|r| r.0.as_str()).collect();
    assert!(actions.contains(&"tenant.create"));
    assert!(actions.contains(&"memory.create"));
    assert!(actions.contains(&"memory.search"));
    for r in &rows {
        assert!(
            !r.2.to_string().contains("SECRET-CONTENT"),
            "audit must not contain content"
        );
    }
    let search = rows.iter().find(|r| r.0 == "memory.search").unwrap();
    assert!(
        search.2["returned_ids"]
            .to_string()
            .contains(&m.id.to_string())
    );
    // Audit rows are append-only.
    let err = sqlx::query("DELETE FROM audit_events WHERE tenant_id = $1")
        .bind(me.tenant_id)
        .execute(&*pool)
        .await;
    assert!(err.is_err());
}
