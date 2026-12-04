//! Adversarial security tests for failure and race windows: a database connection lost
//! in the middle of a write, memory visibility flipping while other agents read it, and
//! credentials revoked while their agent has requests in flight.
//!
//! Faults are injected with the runtime role only: PostgreSQL lets a role terminate its
//! own backends and lock rows it may update, so no superuser connection is needed
//! (AGENTS.md invariant 8). Each test tags its server pool with a unique
//! `application_name` and touches only those backends, so parallel tests are unaffected.

use chrono::{DateTime, Utc};
use persistora_client::{Client, ClientError};
use persistora_core::api::*;
use persistora_core::embedding::hash_embed;
use persistora_core::validation::content_hash;
use persistora_core::{Fact, MemoryType, RelationType, Role, Visibility};
use persistora_tests::*;
use sqlx::PgPool;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use uuid::Uuid;

const MODEL: &str = "cognivex-hash-v1";

fn mem(content: &str, vis: Visibility) -> CreateMemoryRequest {
    CreateMemoryRequest {
        memory_type: MemoryType::Semantic,
        content: content.into(),
        visibility: Some(vis),
        deduplicate: Some(false),
        ..Default::default()
    }
}

fn status<T>(r: &Result<T, ClientError>) -> u16 {
    match r {
        Ok(_) => 200,
        Err(e) => e.status().unwrap_or(0),
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A small runtime-role pool for fault injection and probes (not the server's pool).
async fn probe_pool() -> PgPool {
    sqlx::postgres::PgPoolOptions::new()
        .max_connections(3)
        .connect(&database_url())
        .await
        .expect("probe pool")
}

/// Starts a tenant-scoped transaction on `pool` (RLS needs the tenant id).
async fn scoped_tx(pool: &PgPool, tenant: Uuid) -> sqlx::Transaction<'static, sqlx::Postgres> {
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('cognivex.tenant_id', $1, true)")
        .bind(tenant.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    tx
}

/// `sql` (one `$1` = a memory id) counted in `tenant`'s scope, straight from the tables.
async fn scoped_count(pool: &PgPool, tenant: Uuid, sql: &'static str, id: Uuid) -> i64 {
    let mut tx = scoped_tx(pool, tenant).await;
    let n: i64 = sqlx::query_scalar(sql)
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    n
}

const VERSION_ROWS: &str = "SELECT count(*) FROM memory_versions WHERE memory_id = $1";
const UPDATE_AUDITS: &str =
    "SELECT count(*) FROM audit_events WHERE resource_id = $1 AND action = 'memory.update'";

/// Waits until a backend of the server pool tagged `app` is blocked on a lock; returns
/// its pid and the statement it is blocked in.
async fn lock_waiter(probe: &PgPool, app: &str) -> (i32, String) {
    for _ in 0..500 {
        let row: Option<(i32, Option<String>)> = sqlx::query_as(
            "SELECT pid, query FROM pg_stat_activity \
             WHERE application_name = $1 AND wait_event_type = 'Lock' ORDER BY pid LIMIT 1",
        )
        .bind(app)
        .fetch_optional(probe)
        .await
        .unwrap();
        if let Some((pid, query)) = row {
            return (pid, query.unwrap_or_default());
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("no backend of {app} is waiting on a lock");
}

async fn terminate(probe: &PgPool, pid: i32) {
    let ok: bool = sqlx::query_scalar("SELECT pg_terminate_backend($1)")
        .bind(pid)
        .fetch_one(probe)
        .await
        .unwrap();
    assert!(ok, "could not terminate backend {pid}");
}

fn api_error(r: &Result<impl std::fmt::Debug, ClientError>) -> (u16, String) {
    match r {
        Err(ClientError::Api { status, code, .. }) => (*status, code.clone()),
        other => panic!("expected an API error, got {other:?}"),
    }
}

// ---------------------------------------------------------------------------------
// 1. Database interruption during an active request.
// ---------------------------------------------------------------------------------

/// The server's connection is terminated while a PATCH is inside its transaction: the
/// `memories` row is already updated and the statement that supersedes the previous
/// version row is waiting on a row lock. The request must fail cleanly (503, no
/// internals), nothing of the update may survive (memory, version and audit are one
/// transaction, invariant 4), the server keeps serving, and the next request on the
/// same pool succeeds. A create interrupted while it waits on its deduplication lock
/// leaves no row behind, so retrying it with the same idempotency key creates it once.
#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn database_interruption_mid_write_is_all_or_nothing_and_the_pool_recovers() {
    let app = unique("cvx-fault");
    let store = tagged_store(&app, 4).await;
    let ts = start_with(Options {
        store: Some(store),
        ..Options::default()
    })
    .await;
    let a = new_tenant(&ts).await;
    let me = a.whoami().await.unwrap();
    let probe = probe_pool().await;
    let m = a
        .create_memory(&mem(
            "fault injection: original content",
            Visibility::Private,
        ))
        .await
        .unwrap()
        .memory;

    // --- an UPDATE cut off after its first write ---
    let mut holder = scoped_tx(&probe, me.tenant_id).await;
    sqlx::query(
        "SELECT 1 FROM memory_versions WHERE memory_id = $1 AND tenant_id = $2 \
         AND superseded_at IS NULL FOR UPDATE",
    )
    .bind(m.id)
    .bind(me.tenant_id)
    .fetch_one(&mut *holder)
    .await
    .unwrap();
    let patch = UpdateMemoryRequest {
        content: Some("fault injection: must never be committed".into()),
        change_reason: Some("interrupted".into()),
        ..Default::default()
    };
    let in_flight = {
        let (a, patch) = (a.clone(), patch.clone());
        tokio::spawn(async move { a.update_memory(m.id, &patch).await })
    };
    let (pid, query) = lock_waiter(&probe, &app).await;
    assert!(
        query.contains("UPDATE memory_versions SET superseded_at"),
        "the request must be blocked mid-transaction (after updating memories), got: {query}"
    );
    terminate(&probe, pid).await;
    let r = in_flight.await.expect("handler must not panic");
    let (code_status, code) = api_error(&r);
    assert_eq!(
        (code_status, code.as_str()),
        (503, "unavailable"),
        "a lost database connection is a clean, retryable 503"
    );
    if let Err(ClientError::Api { message, .. }) = &r {
        assert!(
            !message.contains("terminating") && !message.contains("57P01"),
            "database internals leaked: {message}"
        );
    }
    holder.rollback().await.unwrap();

    // Nothing of the interrupted transaction survived, and the very next request on the
    // same pool works (no retry loop: the dead connection must not be reused).
    let cur = a.get_memory(m.id, None, false).await.unwrap();
    assert_eq!(
        (cur.version, cur.content.as_str()),
        (1, "fault injection: original content")
    );
    assert_eq!(
        a.list_versions(m.id, None, None)
            .await
            .unwrap()
            .versions
            .len(),
        1
    );
    assert_eq!(
        scoped_count(&probe, me.tenant_id, VERSION_ROWS, m.id).await,
        1
    );
    assert_eq!(
        scoped_count(&probe, me.tenant_id, UPDATE_AUDITS, m.id).await,
        0
    );
    assert!(Client::new(&ts.base).unwrap().ready().await.unwrap());

    // The retried update commits exactly once, with its version and audit event.
    let done = a.update_memory(m.id, &patch).await.unwrap();
    assert_eq!(done.version, 2);
    assert_eq!(
        scoped_count(&probe, me.tenant_id, VERSION_ROWS, m.id).await,
        2
    );
    assert_eq!(
        scoped_count(&probe, me.tenant_id, UPDATE_AUDITS, m.id).await,
        1
    );

    // --- a CREATE (with idempotency key) cut off while it waits for its dedup lock ---
    let content = "fault injection: interrupted create";
    let key = unique("idem");
    let lock = format!(
        "dedup:{}:{}:{}",
        me.tenant_id,
        me.id,
        hex(&content_hash(MemoryType::Semantic, content))
    );
    let mut holder = probe.begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(&lock)
        .execute(&mut *holder)
        .await
        .unwrap();
    let req = CreateMemoryRequest {
        idempotency_key: Some(key.clone()),
        deduplicate: Some(true),
        ..mem(content, Visibility::Private)
    };
    let in_flight = {
        let (a, req) = (a.clone(), req.clone());
        tokio::spawn(async move { a.create_memory(&req).await })
    };
    let (pid, _) = lock_waiter(&probe, &app).await;
    terminate(&probe, pid).await;
    let r = in_flight.await.expect("handler must not panic");
    assert_eq!(api_error(&r), (503, "unavailable".to_string()));
    holder.rollback().await.unwrap();
    let first = a.create_memory(&req).await.unwrap();
    assert_eq!(
        first.status,
        WriteStatus::Created,
        "the interrupted create must not have committed"
    );
    let again = a.create_memory(&req).await.unwrap();
    assert_eq!(again.status, WriteStatus::IdempotentReplay);
    assert_eq!(again.memory.id, first.memory.id);
    let listed = a
        .list_memories(&ListMemoriesParams {
            limit: Some(100),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(
        listed
            .memories
            .iter()
            .filter(|x| x.content == content)
            .count(),
        1
    );
    assert!(Client::new(&ts.base).unwrap().ready().await.unwrap());
}

// ---------------------------------------------------------------------------------
// 2. Authorization while visibility changes concurrently.
// ---------------------------------------------------------------------------------

const SECRET: &str = "PRIVATE-SECRET";

fn subject_fact(value: &str) -> Fact {
    Fact {
        entity: "toggle:subject".into(),
        attribute: "state".into(),
        value: value.into(),
    }
}

/// One version of the toggled memory. Every field a reader could see carries the tag
/// of the visibility the version is recorded with, so "the reader saw the content of a
/// version recorded while private" is exactly "a response contains `PRIVATE-SECRET`".
fn toggle_patch(i: usize) -> UpdateMemoryRequest {
    let (vis, tag) = if !i.is_multiple_of(2) {
        (Visibility::Private, format!("{SECRET}-{i}"))
    } else {
        (Visibility::Tenant, format!("PUBLIC-{i}"))
    };
    UpdateMemoryRequest {
        visibility: Some(vis),
        content: Some(format!("toggle subject statement {tag}")),
        metadata: Some(serde_json::json!({ "tag": tag })),
        source: Some(Some(format!("source {tag}"))),
        fact: Some(Some(subject_fact(&tag))),
        change_reason: Some(format!("reason {tag}")),
        ..Default::default()
    }
}

/// Every read path of a non-owner, non-admin agent. Returns how often the subject was
/// visible. Panics if any response discloses a private version's content, or if a
/// request fails with anything but the documented 404 for an unreadable memory.
async fn read_everything(
    c: &Client,
    subject: Uuid,
    anchor: Uuid,
    recorded: &Mutex<Vec<DateTime<Utc>>>,
) -> usize {
    let mut seen = 0;
    let check = |what: &str, json: String| {
        assert!(
            !json.contains(SECRET),
            "{what} disclosed content recorded while private: {json}"
        );
        usize::from(json.contains("PUBLIC-"))
    };
    let ok_or_404 = |what: &str, r: Result<String, ClientError>| match r {
        Ok(json) => Some(json),
        Err(e) => {
            assert_eq!(e.status(), Some(404), "{what}: {e}");
            None
        }
    };
    let current = c.get_memory(subject, None, false).await;
    if let Some(j) = ok_or_404("get", current.map(|m| to_json(&m))) {
        seen += check("get", j);
    }
    let times: Vec<DateTime<Utc>> = {
        let t = recorded.lock().unwrap();
        t.iter().rev().take(2).copied().collect()
    };
    for t in times.into_iter().chain([Utc::now()]) {
        let r = c.get_memory(subject, Some(t), false).await;
        if let Some(j) = ok_or_404("get as_of", r.map(|m| to_json(&m))) {
            seen += check("get as_of", j);
        }
    }
    let versions = c.list_versions(subject, Some(100), None).await;
    if let Some(j) = ok_or_404("versions", versions.map(|v| to_json(&v))) {
        seen += check("versions", j);
    }
    let keyword = SearchRequest {
        query: Some("toggle subject statement".into()),
        limit: Some(50),
        ..Default::default()
    };
    seen += check(
        "keyword search",
        to_json(&c.search(&keyword).await.unwrap()),
    );
    let historical = SearchRequest {
        as_of: Some(Utc::now()),
        ..keyword.clone()
    };
    seen += check(
        "as_of search",
        to_json(&c.search(&historical).await.unwrap()),
    );
    for strategy in [
        VectorStrategy::Auto,
        VectorStrategy::Exact,
        VectorStrategy::Approximate,
    ] {
        let req = SearchRequest {
            embedding: Some(hash_embed("toggle subject statement PUBLIC", 384).unwrap()),
            embedding_model: Some(MODEL.into()),
            limit: Some(50),
            vector_strategy: Some(strategy),
            ..Default::default()
        };
        seen += check("vector search", to_json(&c.search(&req).await.unwrap()));
    }
    let list = c
        .list_memories(&ListMemoriesParams {
            limit: Some(100),
            ..Default::default()
        })
        .await
        .unwrap();
    seen += check("list", to_json(&list));
    for format in [ContextFormat::Text, ContextFormat::Messages] {
        let ctx = c
            .compile_context(&CompileContextRequest {
                query: Some("toggle subject statement".into()),
                max_tokens: 4000,
                format: Some(format),
                include_provenance: Some(true),
                ..Default::default()
            })
            .await
            .unwrap();
        seen += check("context", to_json(&ctx));
    }
    let graph = c.relationships(anchor, Some(2), None, None).await.unwrap();
    seen += check("relationships", to_json(&graph));
    let conflicts = c
        .detect_conflicts(&DetectConflictsRequest {
            proposed: Some(ProposedMemory {
                fact: Some(subject_fact("probe")),
                ..Default::default()
            }),
            ..Default::default()
        })
        .await
        .unwrap();
    seen += check("conflicts", to_json(&conflicts));
    let consolidation = c
        .consolidation(&ConsolidationRequest {
            entity: Some("toggle:subject".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    seen += check("consolidation", to_json(&consolidation));
    seen
}

fn to_json<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_string(v).expect("serialize response")
}

/// The owner flips a memory between `tenant` and `private` (each flip is one PATCH that
/// also replaces content, fact, metadata and source) while other agents read it through
/// every read path. Oracle (snapshot semantics, `Principal::can_read_version`): a
/// non-owner, non-admin agent may see a version only if it was recorded `tenant`-visible
/// AND the memory is `tenant`-visible in the snapshot of that read; every response is a
/// single snapshot, so content written while private is never returned, whatever the
/// interleaving. After the flips stop, the visible history is exactly the
/// tenant-recorded versions, and nothing while the memory is private.
#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn visibility_flips_never_disclose_private_versions_to_concurrent_readers() {
    const ROUNDS: usize = 21; // odd: ends private
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let owner = new_agent(&ts, &admin, Role::Writer, Some(1_000_000)).await;
    let reader = new_agent(&ts, &admin, Role::Reader, Some(1_000_000)).await;
    let peer = new_agent(&ts, &admin, Role::Writer, Some(1_000_000)).await;
    let hammer = new_agent(&ts, &admin, Role::Reader, Some(1_000_000)).await;

    let subject = owner
        .create_memory(&CreateMemoryRequest {
            content: "toggle subject statement PUBLIC-0".into(),
            metadata: Some(serde_json::json!({ "tag": "PUBLIC-0" })),
            source: Some("source PUBLIC-0".into()),
            fact: Some(subject_fact("PUBLIC-0")),
            ..mem("", Visibility::Tenant)
        })
        .await
        .unwrap()
        .memory;
    // A readable neighbour linked to the subject (graph traversal), and a tenant-visible
    // statement of the same fact (conflicts and consolidation compare against it).
    let anchor = owner
        .create_memory(&mem("toggle anchor note", Visibility::Tenant))
        .await
        .unwrap()
        .memory;
    owner
        .create_relation(
            anchor.id,
            &CreateRelationRequest {
                target_id: subject.id,
                relation_type: RelationType::RelatedTo,
                reason: None,
                confidence: None,
            },
        )
        .await
        .unwrap();
    owner
        .create_memory(&CreateMemoryRequest {
            fact: Some(subject_fact("PUBLIC-0")),
            ..mem(
                "toggle subject statement PUBLIC-0 (copy)",
                Visibility::Tenant,
            )
        })
        .await
        .unwrap();

    let recorded = Arc::new(Mutex::new(vec![subject.updated_at]));
    let done = Arc::new(AtomicBool::new(false));
    let iterations: Arc<Vec<AtomicUsize>> = Arc::new((0..2).map(|_| AtomicUsize::new(0)).collect());
    let mut readers = tokio::task::JoinSet::new();
    for (slot, c) in [reader.clone(), peer.clone(), hammer.clone()]
        .into_iter()
        .enumerate()
    {
        let (recorded, done, iterations) = (recorded.clone(), done.clone(), iterations.clone());
        let (s, a) = (subject.id, anchor.id);
        readers.spawn(async move {
            let (mut visible, mut loops) = (0usize, 0usize);
            while !done.load(Ordering::SeqCst) {
                visible += read_everything(&c, s, a, &recorded).await;
                loops += 1;
                if let Some(n) = iterations.get(slot) {
                    n.fetch_add(1, Ordering::SeqCst);
                }
            }
            (slot, visible, loops)
        });
    }

    let mut hidden_rounds = 0;
    for i in 1..=ROUNDS {
        let updated = owner
            .update_memory(subject.id, &toggle_patch(i))
            .await
            .unwrap();
        assert_eq!(updated.version as usize, i + 1);
        recorded.lock().unwrap().push(updated.updated_at);
        // Let each handshake reader complete at least one whole pass in this state (two
        // increments), so both states are certainly observed; the passes that straddle
        // a flip race it.
        let marks: Vec<usize> = iterations
            .iter()
            .map(|n| n.load(Ordering::SeqCst))
            .collect();
        let deadline = Instant::now() + Duration::from_secs(30);
        while iterations
            .iter()
            .zip(&marks)
            .any(|(n, m)| n.load(Ordering::SeqCst) < m + 2)
        {
            if let Some(r) = readers.try_join_next() {
                r.expect("reader failed: see the assertion above");
                panic!("a reader stopped early");
            }
            assert!(Instant::now() < deadline, "readers stalled");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        if !i.is_multiple_of(2) {
            hidden_rounds += 1;
            // While private, the subject is unreadable for every non-owner.
            for c in [&reader, &peer] {
                assert_eq!(status(&c.get_memory(subject.id, None, false).await), 404);
                assert_eq!(status(&c.list_versions(subject.id, None, None).await), 404);
            }
        }
    }
    done.store(true, Ordering::SeqCst);
    while let Some(r) = readers.join_next().await {
        let (slot, visible, loops) = r.expect("reader task panicked: see the assertion above");
        assert!(loops >= 2, "reader {slot} made {loops} passes");
        if slot < 2 {
            assert!(
                visible > 0,
                "reader {slot} never saw the tenant-visible state"
            );
        }
    }
    assert!(hidden_rounds > 0);

    // Final state: private. Nothing about it reaches a non-owner, for any recorded time.
    let times = recorded.lock().unwrap().clone();
    for c in [&reader, &peer] {
        assert_eq!(status(&c.get_memory(subject.id, None, false).await), 404);
        assert_eq!(status(&c.list_versions(subject.id, None, None).await), 404);
        for t in &times {
            assert_eq!(
                status(&c.get_memory(subject.id, Some(*t), false).await),
                404
            );
        }
        // The tenant-visible copy and the anchor may still be seen; SECRET never.
        read_everything(c, subject.id, anchor.id, &Mutex::new(times.clone())).await;
        let hits = c
            .search(&SearchRequest {
                query: Some("toggle subject statement".into()),
                limit: Some(50),
                ..Default::default()
            })
            .await
            .unwrap();
        assert!(hits.results.iter().all(|h| h.memory.id != subject.id));
    }

    // Tenant again: peers see exactly the versions recorded tenant-visible.
    let last = owner
        .update_memory(subject.id, &toggle_patch(ROUNDS + 1))
        .await
        .unwrap();
    let expected: Vec<i32> = (1..=last.version).filter(|v| v % 2 == 1).collect();
    for c in [&reader, &peer] {
        let vs = c.list_versions(subject.id, Some(100), None).await.unwrap();
        let got: Vec<i32> = vs.versions.iter().map(|v| v.version).collect();
        assert_eq!(
            got, expected,
            "peer history = tenant-recorded versions only"
        );
        assert!(!serde_json::to_string(&vs).unwrap().contains(SECRET));
    }
    // The owner and admins keep the whole history.
    for c in [&owner, &admin] {
        let vs = c.list_versions(subject.id, Some(100), None).await.unwrap();
        assert_eq!(vs.versions.len(), last.version as usize);
    }
}

// ---------------------------------------------------------------------------------
// 3. Credential revocation during active operations.
// ---------------------------------------------------------------------------------

struct Op {
    started: Instant,
    status: u16,
    code: Option<String>,
    created: Option<Uuid>,
}

async fn count_owned(admin: &Client, owner: Uuid) -> HashSet<Uuid> {
    let mut out = HashSet::new();
    let mut cursor = None;
    loop {
        let page = admin
            .list_memories(&ListMemoriesParams {
                limit: Some(100),
                owner: Some(owner),
                cursor,
                ..Default::default()
            })
            .await
            .unwrap();
        out.extend(page.memories.iter().map(|m| m.id));
        match page.next_cursor {
            Some(c) => cursor = Some(c),
            None => return out,
        }
    }
}

async fn audit_count(admin: &Client, actor: Uuid, action: &str) -> usize {
    let mut n = 0;
    let mut before = None;
    loop {
        let page = admin
            .list_audit(&ListAuditParams {
                limit: Some(100),
                actor: Some(actor),
                action: Some(action.into()),
                before_id: before,
                ..Default::default()
            })
            .await
            .unwrap();
        n += page.events.len();
        match page.next_before_id {
            Some(b) => before = Some(b),
            None => return n,
        }
    }
}

/// Workers keep writing and searching with one key while an admin revokes it. Every
/// request sent after the revocation response arrived (so after it committed) is
/// rejected with 401 `unauthorized`; only requests sent before it can succeed; nothing
/// else fails; and exactly the acknowledged writes exist (with their audit events).
/// Documented in-flight semantics (docs/SECURITY_MODEL.md section 2): a request that
/// authenticated before the revocation committed may still finish.
#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn requests_started_after_a_key_revocation_commits_are_rejected() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let created = admin
        .create_agent(&CreateAgentRequest {
            name: unique("revoked"),
            role: Role::Writer,
            rate_limit_per_minute: Some(1_000_000),
            query_timeout_ms: None,
        })
        .await
        .unwrap();
    let agent_id = created.agent.id;
    let w = Client::new(&ts.base)
        .unwrap()
        .with_api_key(created.api_key.clone());
    let key_id = admin.list_api_keys(agent_id).await.unwrap().keys[0].id;

    let stop = Arc::new(AtomicBool::new(false));
    let ok = Arc::new(AtomicUsize::new(0));
    let after = Arc::new(AtomicUsize::new(0));
    let revoked_at: Arc<Mutex<Option<Instant>>> = Arc::new(Mutex::new(None));
    let mut workers = tokio::task::JoinSet::new();
    for worker in 0..4usize {
        let (w, stop, ok, after, revoked_at) = (
            w.clone(),
            stop.clone(),
            ok.clone(),
            after.clone(),
            revoked_at.clone(),
        );
        workers.spawn(async move {
            let mut ops = Vec::new();
            let mut n = 0;
            while !stop.load(Ordering::SeqCst) {
                let started = Instant::now();
                let (status, code, created) = if worker.is_multiple_of(2) {
                    let r = w
                        .create_memory(&mem(
                            &format!("revocation probe {worker}-{n}"),
                            Visibility::Private,
                        ))
                        .await;
                    let id = r.as_ref().ok().map(|c| c.memory.id);
                    (
                        status(&r),
                        r.err().and_then(|e| e.code().map(String::from)),
                        id,
                    )
                } else {
                    let r = w
                        .search(&SearchRequest {
                            query: Some("revocation probe".into()),
                            ..Default::default()
                        })
                        .await;
                    (
                        status(&r),
                        r.err().and_then(|e| e.code().map(String::from)),
                        None,
                    )
                };
                if status == 200 {
                    ok.fetch_add(1, Ordering::SeqCst);
                }
                if revoked_at.lock().unwrap().is_some_and(|t| started >= t) {
                    after.fetch_add(1, Ordering::SeqCst);
                }
                ops.push(Op {
                    started,
                    status,
                    code,
                    created,
                });
                n += 1;
            }
            ops
        });
    }
    let deadline = Instant::now() + Duration::from_secs(30);
    while ok.load(Ordering::SeqCst) < 20 {
        assert!(Instant::now() < deadline, "workers made no progress");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let revoked = admin.revoke_api_key(agent_id, key_id).await.unwrap();
    assert!(revoked.revoked_at.is_some());
    let t_rev = Instant::now();
    *revoked_at.lock().unwrap() = Some(t_rev);
    let deadline = Instant::now() + Duration::from_secs(30);
    while after.load(Ordering::SeqCst) < 16 {
        assert!(
            Instant::now() < deadline,
            "workers stopped after the revocation"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    stop.store(true, Ordering::SeqCst);

    let mut ops = Vec::new();
    while let Some(r) = workers.join_next().await {
        ops.extend(r.unwrap());
    }
    let mut acknowledged = HashSet::new();
    let (mut ok_before, mut rejected_after) = (0, 0);
    for op in &ops {
        assert!(
            op.status == 200 || op.status == 401,
            "unexpected status {} ({:?})",
            op.status,
            op.code
        );
        if op.started >= t_rev {
            assert_eq!(
                (op.status, op.code.as_deref()),
                (401, Some("unauthorized")),
                "a request sent after the revocation committed was accepted"
            );
            rejected_after += 1;
        } else if op.status == 200 {
            // Sent before the revocation returned; it may have finished after it.
            ok_before += 1;
        }
        if let Some(id) = op.created {
            assert!(op.started < t_rev);
            acknowledged.insert(id);
        }
    }
    assert!(ok_before >= 20 && rejected_after >= 16);

    // Exactly the acknowledged writes exist; rejected requests wrote nothing.
    assert_eq!(count_owned(&admin, agent_id).await, acknowledged);
    assert_eq!(
        audit_count(&admin, agent_id, "memory.create").await,
        acknowledged.len()
    );
    // The key stays dead for every kind of request.
    assert_eq!(status(&w.whoami().await), 401);
    assert_eq!(
        status(&w.create_memory(&mem("after", Visibility::Private)).await),
        401
    );
    assert_eq!(count_owned(&admin, agent_id).await, acknowledged);
}

/// Deterministic in-flight window: an agent's PATCH has authenticated and is blocked
/// inside its transaction (row lock held by another session) when an admin disables the
/// agent (or revokes its key). Observed semantics, as documented: the request that
/// already authenticated completes and records its version and audit event; every
/// request sent after the change committed gets 401 and writes nothing; once the
/// in-flight request finished, nothing more of that agent is ever written.
#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn in_flight_requests_finish_but_nothing_after_revocation_or_disable_is_accepted() {
    let app = unique("cvx-revoke");
    let store = tagged_store(&app, 6).await;
    let ts = start_with(Options {
        store: Some(store),
        ..Options::default()
    })
    .await;
    let admin = new_tenant(&ts).await;
    let tenant = admin.whoami().await.unwrap().tenant_id;
    let probe = probe_pool().await;

    for revoke in [false, true] {
        let created = admin
            .create_agent(&CreateAgentRequest {
                name: unique("inflight"),
                role: Role::Writer,
                rate_limit_per_minute: None,
                query_timeout_ms: Some(30_000),
            })
            .await
            .unwrap();
        let agent_id = created.agent.id;
        let w = Client::new(&ts.base).unwrap().with_api_key(created.api_key);
        let m = w
            .create_memory(&mem("in-flight subject", Visibility::Private))
            .await
            .unwrap()
            .memory;

        let mut holder = scoped_tx(&probe, tenant).await;
        sqlx::query("SELECT 1 FROM memories WHERE id = $1 AND tenant_id = $2 FOR UPDATE")
            .bind(m.id)
            .bind(tenant)
            .fetch_one(&mut *holder)
            .await
            .unwrap();
        let in_flight = {
            let w = w.clone();
            tokio::spawn(async move {
                w.update_memory(
                    m.id,
                    &UpdateMemoryRequest {
                        content: Some("written by a request authenticated earlier".into()),
                        ..Default::default()
                    },
                )
                .await
            })
        };
        let (_, query) = lock_waiter(&probe, &app).await;
        assert!(query.contains("FOR UPDATE"), "blocked in: {query}");

        if revoke {
            let key_id = admin.list_api_keys(agent_id).await.unwrap().keys[0].id;
            admin.revoke_api_key(agent_id, key_id).await.unwrap();
        } else {
            admin
                .update_agent(
                    agent_id,
                    &UpdateAgentRequest {
                        disabled: Some(true),
                        ..Default::default()
                    },
                )
                .await
                .unwrap();
        }
        // Sent after the change committed: rejected, whatever the operation.
        assert_eq!(status(&w.get_memory(m.id, None, false).await), 401);
        assert_eq!(
            status(
                &w.create_memory(&mem("late write", Visibility::Private))
                    .await
            ),
            401
        );
        assert_eq!(
            status(
                &w.update_memory(
                    m.id,
                    &UpdateMemoryRequest {
                        content: Some("late update".into()),
                        ..Default::default()
                    }
                )
                .await
            ),
            401
        );
        assert_eq!(status(&w.delete_memory(m.id, false).await), 401);

        holder.rollback().await.unwrap();
        let finished = in_flight.await.unwrap();
        let finished = finished.expect("documented: an authenticated in-flight request finishes");
        assert_eq!(finished.version, 2);

        // Exactly: the create, the in-flight update. Nothing of the rejected requests.
        let vs = admin.list_versions(m.id, None, None).await.unwrap();
        assert_eq!(vs.versions.len(), 2, "revoke={revoke}");
        assert_eq!(
            admin.get_memory(m.id, None, false).await.unwrap().content,
            "written by a request authenticated earlier"
        );
        assert_eq!(count_owned(&admin, agent_id).await, HashSet::from([m.id]));
        assert_eq!(audit_count(&admin, agent_id, "memory.create").await, 1);
        assert_eq!(audit_count(&admin, agent_id, "memory.update").await, 1);
        assert_eq!(audit_count(&admin, agent_id, "memory.delete").await, 0);
        assert_eq!(status(&w.whoami().await), 401);
    }
}
