//! Security tests: authentication, authorization, tenant isolation (API and RLS),
//! injection resistance, input limits and rate limiting.

use persistora_client::Client;
use persistora_core::api::*;
use persistora_core::{MemoryType, Role, Visibility};
use persistora_tests::*;
use serde_json::json;
use uuid::Uuid;

fn mem(content: &str) -> CreateMemoryRequest {
    CreateMemoryRequest {
        memory_type: MemoryType::Semantic,
        content: content.into(),
        ..Default::default()
    }
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn authentication_required_and_validated() {
    let ts = start().await;
    let http = reqwest::Client::new();
    let url = format!("{}/v1/memories/search", ts.base);
    let r = http.post(&url).json(&json!({})).send().await.unwrap();
    assert_eq!(r.status(), 401);
    let body: serde_json::Value = r.json().await.unwrap();
    assert_eq!(body["error"]["code"], "unauthorized");
    assert!(body["error"]["request_id"].is_string());
    for bad in [
        "Bearer nope",
        "Basic abc",
        &format!("Bearer cvx_{}", "0".repeat(64)),
    ] {
        let r = http
            .post(&url)
            .header("authorization", bad)
            .json(&json!({}))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 401, "{bad}");
    }
    // Admin endpoint: wrong token rejected.
    let r = http
        .post(format!("{}/v1/admin/tenants", ts.base))
        .bearer_auth("wrong-token-wrong-token-wrong-token-xx")
        .json(&json!({"name": "x"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401);
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn cross_tenant_isolation_via_api() {
    let ts = start().await;
    let a = new_tenant(&ts).await;
    let b = new_tenant(&ts).await;
    let m = a
        .create_memory(&CreateMemoryRequest {
            visibility: Some(Visibility::Tenant),
            ..mem("tenant A confidential plan")
        })
        .await
        .unwrap()
        .memory;

    // Tenant B (even its admin) cannot see, change, delete, or list history of A's memory.
    assert_eq!(
        b.get_memory(m.id, None, false).await.unwrap_err().status(),
        Some(404)
    );
    assert_eq!(
        b.update_memory(
            m.id,
            &UpdateMemoryRequest {
                content: Some("pwned".into()),
                ..Default::default()
            }
        )
        .await
        .unwrap_err()
        .status(),
        Some(404)
    );
    assert_eq!(
        b.delete_memory(m.id, false).await.unwrap_err().status(),
        Some(404)
    );
    assert_eq!(
        b.delete_memory(m.id, true).await.unwrap_err().status(),
        Some(404)
    );
    assert_eq!(
        b.list_versions(m.id, None, None)
            .await
            .unwrap_err()
            .status(),
        Some(404)
    );
    let r = b
        .search(&SearchRequest {
            query: Some("confidential plan".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(r.results.is_empty());
    // Filtering by A's agent id from B returns nothing.
    let a_agent = a.whoami().await.unwrap().id;
    let r = b
        .search(&SearchRequest {
            filters: Some(SearchFilters {
                agent_ids: Some(vec![a_agent]),
                ..Default::default()
            }),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(r.results.is_empty());
    // A still sees it unchanged.
    assert_eq!(
        a.get_memory(m.id, None, false).await.unwrap().content,
        "tenant A confidential plan"
    );
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn request_supplied_identity_is_rejected() {
    let ts = start().await;
    let a = new_tenant(&ts).await;
    let http = reqwest::Client::new();
    let key = new_tenant_with_key(&ts).await.1;
    let other_tenant = a.whoami().await.unwrap().tenant_id;
    let r = http
        .post(format!("{}/v1/memories", ts.base))
        .bearer_auth(&key)
        .json(&json!({"memory_type": "semantic", "content": "x", "tenant_id": other_tenant}))
        .send()
        .await
        .unwrap();
    assert_eq!(
        r.status(),
        400,
        "unknown fields like tenant_id are rejected"
    );
    let r = http
        .post(format!("{}/v1/memories", ts.base))
        .bearer_auth(&key)
        .json(&json!({"memory_type": "semantic", "content": "x", "agent_id": Uuid::new_v4()}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 400);
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn role_and_visibility_enforcement() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let w1 = new_agent(&ts, &admin, Role::Writer, None).await;
    let w2 = new_agent(&ts, &admin, Role::Writer, None).await;
    let reader = new_agent(&ts, &admin, Role::Reader, None).await;

    let private = w1
        .create_memory(&mem("w1 private note"))
        .await
        .unwrap()
        .memory;
    let shared = w1
        .create_memory(&CreateMemoryRequest {
            visibility: Some(Visibility::Tenant),
            ..mem("w1 shared note")
        })
        .await
        .unwrap()
        .memory;

    // Private: invisible (404) to other non-admin agents, visible to admin.
    assert_eq!(
        w2.get_memory(private.id, None, false)
            .await
            .unwrap_err()
            .status(),
        Some(404)
    );
    assert_eq!(
        reader
            .get_memory(private.id, None, false)
            .await
            .unwrap_err()
            .status(),
        Some(404)
    );
    assert!(admin.get_memory(private.id, None, false).await.is_ok());
    // Shared: readable by all, writable only by owner/admin.
    assert!(w2.get_memory(shared.id, None, false).await.is_ok());
    assert!(reader.get_memory(shared.id, None, false).await.is_ok());
    let e = w2
        .update_memory(
            shared.id,
            &UpdateMemoryRequest {
                content: Some("edited by w2".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
    assert_eq!(e.status(), Some(403));
    assert_eq!(
        w2.delete_memory(shared.id, false)
            .await
            .unwrap_err()
            .status(),
        Some(403)
    );
    assert!(
        admin
            .update_memory(
                shared.id,
                &UpdateMemoryRequest {
                    importance: Some(0.9),
                    ..Default::default()
                }
            )
            .await
            .is_ok()
    );
    // Search respects visibility.
    let r = w2
        .search(&SearchRequest {
            query: Some("note".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    let ids: Vec<Uuid> = r.results.iter().map(|h| h.memory.id).collect();
    assert!(ids.contains(&shared.id) && !ids.contains(&private.id));

    // Reader cannot write; writer cannot purge or create agents.
    assert_eq!(
        reader
            .create_memory(&mem("reader write"))
            .await
            .unwrap_err()
            .status(),
        Some(403)
    );
    assert_eq!(
        w1.delete_memory(private.id, true)
            .await
            .unwrap_err()
            .status(),
        Some(403)
    );
    let e = w1
        .create_agent(&CreateAgentRequest {
            name: "sneaky".into(),
            role: Role::Admin,
            rate_limit_per_minute: None,
            query_timeout_ms: None,
        })
        .await
        .unwrap_err();
    assert_eq!(e.status(), Some(403));
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn row_level_security_blocks_unfiltered_queries() {
    let ts = start().await;
    let a = new_tenant(&ts).await;
    let b = new_tenant(&ts).await;
    let ta = a.whoami().await.unwrap().tenant_id;
    let tb = b.whoami().await.unwrap().tenant_id;
    a.create_memory(&mem("rls probe A")).await.unwrap();
    b.create_memory(&mem("rls probe B")).await.unwrap();

    let pool = ts.store.pool();
    // No tenant set: RLS hides every row even without a WHERE clause.
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM memories")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
    // Tenant A set: an unfiltered query sees only A's rows.
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('cognivex.tenant_id', $1, true)")
        .bind(ta.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let tenants: Vec<Uuid> = sqlx::query_scalar("SELECT DISTINCT tenant_id FROM memories")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    assert_eq!(tenants, vec![ta]);
    let nb: i64 = sqlx::query_scalar("SELECT count(*) FROM memory_versions WHERE tenant_id = $1")
        .bind(tb)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(nb, 0);
    // Writes into another tenant are rejected by the policy's WITH CHECK.
    let r = sqlx::query("UPDATE memories SET tenant_id = $1")
        .bind(tb)
        .execute(&mut *tx)
        .await;
    assert!(r.is_err(), "moving rows to another tenant must violate RLS");
    tx.rollback().await.unwrap();
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn sql_injection_payloads_are_inert() {
    let ts = start().await;
    let c = new_tenant(&ts).await;
    let payloads = [
        "'; DROP TABLE memories; --",
        "\" OR 1=1 --",
        "x') UNION SELECT key_hash FROM api_keys --",
        "$$; DELETE FROM tenants; $$",
        "!@#$%^&*()_+{}|:<>?~`-=[]\\;',./",
    ];
    for p in payloads {
        let m = c
            .create_memory(&CreateMemoryRequest {
                metadata: Some(json!({ p: p })),
                source: Some(p.into()),
                user_id: Some(p.into()),
                ..mem(p)
            })
            .await
            .unwrap()
            .memory;
        assert_eq!(c.get_memory(m.id, None, false).await.unwrap().content, p);
        let r = c
            .search(&SearchRequest {
                query: Some(p.into()),
                filters: Some(SearchFilters {
                    metadata: Some(json!({ p: p })),
                    user_id: Some(p.into()),
                    source: Some(p.into()),
                    ..Default::default()
                }),
                ..Default::default()
            })
            .await;
        assert!(r.is_ok(), "payload {p:?} must not break the query");
    }
    // Tables are intact.
    assert!(c.whoami().await.is_ok());
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM tenants")
        .fetch_one(ts.store.pool())
        .await
        .unwrap();
    assert!(n >= 1);
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn input_limits_and_vector_validation() {
    let ts = start_with(Options {
        max_body_bytes: 256 * 1024,
        ..Options::default()
    })
    .await;
    let c = new_tenant(&ts).await;
    // Content over 64 KiB.
    let e = c
        .create_memory(&mem(&"a".repeat(64 * 1024 + 1)))
        .await
        .unwrap_err();
    assert_eq!(e.status(), Some(400));
    // Body over the configured limit.
    let e = c
        .create_memory(&mem(&"a ".repeat(200 * 1024)))
        .await
        .unwrap_err();
    assert_eq!(e.status(), Some(413));
    // Embedding without model, zero vector, oversize dimension.
    let bad = [
        CreateMemoryRequest {
            embedding: Some(vec![0.1; 4]),
            ..mem("e1")
        },
        CreateMemoryRequest {
            embedding: Some(vec![0.0; 4]),
            embedding_model: Some("m".into()),
            ..mem("e2")
        },
        CreateMemoryRequest {
            embedding: Some(vec![0.1; 4097]),
            embedding_model: Some("m".into()),
            ..mem("e3")
        },
    ];
    for b in bad {
        assert_eq!(c.create_memory(&b).await.unwrap_err().status(), Some(400));
    }
    // Client embedding of a non-indexed dimension is accepted and searchable exactly.
    let ok = c
        .create_memory(&CreateMemoryRequest {
            embedding: Some(vec![0.1, 0.2, 0.3]),
            embedding_model: Some("tiny-3d".into()),
            ..mem("three dims")
        })
        .await
        .unwrap();
    let r = c
        .search(&SearchRequest {
            embedding: Some(vec![0.1, 0.2, 0.31]),
            embedding_model: Some("tiny-3d".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(r.results[0].memory.id, ok.memory.id);
    // NUL bytes and bad JSON shapes.
    assert_eq!(
        c.create_memory(&mem("a\u{0}b")).await.unwrap_err().status(),
        Some(400)
    );
    assert_eq!(
        c.search(&SearchRequest {
            limit: Some(1000),
            ..Default::default()
        })
        .await
        .unwrap_err()
        .status(),
        Some(400)
    );
    let http = reqwest::Client::new();
    let r = http
        .post(format!("{}/v1/memories", ts.base))
        .header("content-type", "application/json")
        .body("{not json")
        .send()
        .await
        .unwrap();
    assert!(r.status() == 400 || r.status() == 401);
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn rate_limit_enforced_per_agent() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let limited = new_agent(&ts, &admin, Role::Writer, Some(3)).await;
    for _ in 0..3 {
        limited.whoami().await.unwrap();
    }
    let e = limited.whoami().await.unwrap_err();
    assert_eq!(e.status(), Some(429));
    assert_eq!(e.code(), Some("rate_limited"));
    // Other agents are unaffected.
    assert!(admin.whoami().await.is_ok());
    let _ = Client::new(&ts.base);
}

fn status<T: std::fmt::Debug>(r: Result<T, persistora_client::ClientError>) -> u16 {
    match r {
        Err(persistora_client::ClientError::Api { status, .. }) => status,
        other => panic!("expected an API error, got {other:?}"),
    }
}

/// Owner agent A and peer agent B (both writers) in one fresh tenant, plus its admin.
async fn owner_and_peer(ts: &TestServer) -> (Client, Client, Client) {
    let admin = new_tenant(ts).await;
    let a = new_agent(ts, &admin, Role::Writer, None).await;
    let b = new_agent(ts, &admin, Role::Writer, None).await;
    (admin, a, b)
}

/// Review P1: content recorded while private must not leak to peers after the memory
/// is later made tenant-visible (history, as-of reads and as-of search).
#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn history_does_not_disclose_versions_recorded_while_private() {
    let ts = start().await;
    let (admin, a, b) = owner_and_peer(&ts).await;
    let v1 = a
        .create_memory(&CreateMemoryRequest {
            visibility: Some(Visibility::Private),
            ..mem("SECRET-V1 alpha launch codes")
        })
        .await
        .unwrap()
        .memory;
    let t1 = v1.updated_at;
    a.update_memory(
        v1.id,
        &UpdateMemoryRequest {
            content: Some("public v2 alpha announcement".into()),
            visibility: Some(Visibility::Tenant),
            ..Default::default()
        },
    )
    .await
    .unwrap();

    // Peer: current state is readable, but only versions that were tenant-visible.
    assert_eq!(b.get_memory(v1.id, None, false).await.unwrap().version, 2);
    let hist = b.list_versions(v1.id, None, None).await.unwrap();
    let seen: Vec<i32> = hist.versions.iter().map(|v| v.version).collect();
    assert_eq!(seen, vec![2]);
    assert!(
        hist.versions
            .iter()
            .all(|v| !v.memory.content.contains("SECRET"))
    );
    assert_eq!(status(b.get_memory(v1.id, Some(t1), false).await), 404);
    let r = b
        .search(&SearchRequest {
            query: Some("alpha launch codes".into()),
            as_of: Some(t1),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(r.results.iter().all(|h| h.memory.id != v1.id));

    // Owner and tenant admin still see the full history.
    for who in [&a, &admin] {
        let all = who.list_versions(v1.id, None, None).await.unwrap();
        assert_eq!(all.versions.len(), 2);
        let old = who.get_memory(v1.id, Some(t1), false).await.unwrap();
        assert!(old.content.contains("SECRET-V1"));
    }
}

/// Review P1: making a memory private revokes peers' access to its history too.
#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn making_a_memory_private_revokes_historical_access() {
    let ts = start().await;
    let (_admin, a, b) = owner_and_peer(&ts).await;
    let v1 = a
        .create_memory(&CreateMemoryRequest {
            visibility: Some(Visibility::Tenant),
            ..mem("shared beta roadmap notes")
        })
        .await
        .unwrap()
        .memory;
    let t1 = v1.updated_at;
    // Before revocation the peer can read the version as of t1.
    assert_eq!(
        b.get_memory(v1.id, Some(t1), false).await.unwrap().content,
        "shared beta roadmap notes"
    );
    a.update_memory(
        v1.id,
        &UpdateMemoryRequest {
            visibility: Some(Visibility::Private),
            ..Default::default()
        },
    )
    .await
    .unwrap();

    assert_eq!(status(b.get_memory(v1.id, None, false).await), 404);
    assert_eq!(status(b.list_versions(v1.id, None, None).await), 404);
    assert_eq!(status(b.get_memory(v1.id, Some(t1), false).await), 404);
    let r = b
        .search(&SearchRequest {
            query: Some("beta roadmap".into()),
            as_of: Some(t1),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(r.results.iter().all(|h| h.memory.id != v1.id));
    // The owner keeps access to its own history.
    assert!(a.get_memory(v1.id, Some(t1), false).await.is_ok());
    assert_eq!(
        a.list_versions(v1.id, None, None)
            .await
            .unwrap()
            .versions
            .len(),
        2
    );
}

/// Review P1: the runtime role cannot switch row-level security off for itself.
#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn runtime_role_cannot_bypass_or_alter_rls() {
    let ts = start().await;
    let c = new_tenant(&ts).await;
    let me = c.whoami().await.unwrap();
    c.create_memory(&mem("rls bypass probe")).await.unwrap();

    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect(&database_url())
        .await
        .unwrap();
    let mut conn = pool.acquire().await.unwrap();
    // The former escape hatch no longer works: without a tenant, nothing is visible.
    sqlx::query("SELECT set_config('cognivex.bypass_rls', 'on', false)")
        .execute(&mut *conn)
        .await
        .unwrap();
    for (table, sql) in [
        ("memories", "SELECT count(*) FROM memories"),
        ("memory_versions", "SELECT count(*) FROM memory_versions"),
    ] {
        let n: i64 = sqlx::query_scalar(sql).fetch_one(&mut *conn).await.unwrap();
        assert_eq!(n, 0, "{table} rows visible without a tenant scope");
    }
    // Scoped to a tenant, only that tenant's rows are visible.
    sqlx::query("SELECT set_config('cognivex.tenant_id', $1, false)")
        .bind(me.tenant_id.to_string())
        .execute(&mut *conn)
        .await
        .unwrap();
    let other: i64 = sqlx::query_scalar("SELECT count(*) FROM memories WHERE tenant_id <> $1")
        .bind(me.tenant_id)
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    assert_eq!(other, 0);
    let mine: i64 = sqlx::query_scalar("SELECT count(*) FROM memories")
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    assert!(mine >= 1);

    // With production-style roles (owner migrates, runtime serves) the runtime role
    // cannot alter tables, policies or the audit log.
    if migration_url().is_some() {
        assert!(!ts.store.role_owns_schema().await.unwrap());
        for ddl in [
            "ALTER TABLE memories DISABLE ROW LEVEL SECURITY",
            "ALTER TABLE memories NO FORCE ROW LEVEL SECURITY",
            "DROP POLICY memories_tenant_isolation ON memories",
            "CREATE TABLE persistora_probe (x int)",
            "DROP TRIGGER audit_events_no_update_delete ON audit_events",
        ] {
            assert!(
                sqlx::query(ddl).execute(&mut *conn).await.is_err(),
                "runtime role was allowed to run: {ddl}"
            );
        }
        let e = sqlx::query("UPDATE audit_events SET outcome = 'error' WHERE false")
            .execute(&mut *conn)
            .await
            .unwrap_err();
        let code = e
            .as_database_error()
            .and_then(|d| d.code().map(|c| c.to_string()));
        assert_eq!(code.as_deref(), Some("42501"), "expected permission denied");
    }
}

/// Phase 2 coverage gap: the operator token and agent keys are separate credentials. The
/// operator token is not an agent key on `/v1` routes, and no agent key (not even a
/// tenant admin's) is the operator token on `/v1/admin`.
#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn operator_and_agent_credentials_are_not_interchangeable() {
    let ts = start().await;
    let (_, admin_key) = new_tenant_with_key(&ts).await;
    let http = reqwest::Client::new();

    for (method, path, body) in [
        ("GET", "/v1/agents/me", None),
        ("GET", "/v1/memories", None),
        ("POST", "/v1/memories/search", Some(json!({"query": "x"}))),
        ("GET", "/v1/audit", None),
        (
            "POST",
            "/v1/agents",
            Some(json!({"name": "x", "role": "admin"})),
        ),
    ] {
        let mut req = http
            .request(method.parse().unwrap(), format!("{}{path}", ts.base))
            .bearer_auth(ADMIN_TOKEN);
        if let Some(b) = body {
            req = req.json(&b);
        }
        let r = req.send().await.unwrap();
        assert_eq!(r.status(), 401, "operator token on {method} {path}");
    }

    let r = http
        .post(format!("{}/v1/admin/tenants", ts.base))
        .bearer_auth(&admin_key)
        .json(&json!({"name": unique("not-created")}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401, "a tenant admin's agent key on /v1/admin");
}

/// Phase 2 coverage gap: identity never comes from query parameters or headers. List
/// endpoints reject unknown parameters (400); endpoints that ignore unknown parameters
/// still answer only for the caller's tenant (another tenant's memory stays 404).
#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn query_parameters_and_headers_never_select_identity() {
    let ts = start().await;
    let (a, a_key) = new_tenant_with_key(&ts).await;
    let b = new_tenant(&ts).await;
    let b_me = b.whoami().await.unwrap();
    let a_me = a.whoami().await.unwrap();
    let mut shared = mem("tenant B note");
    shared.visibility = Some(Visibility::Tenant);
    let mb = b.create_memory(&shared).await.unwrap().memory;
    let ma = a.create_memory(&mem("tenant A note")).await.unwrap().memory;
    let http = reqwest::Client::new();
    let get = |path: String| {
        http.get(format!("{}{path}", ts.base))
            .bearer_auth(&a_key)
            .header("x-tenant-id", b_me.tenant_id.to_string())
            .header("x-agent-id", b_me.id.to_string())
            .send()
    };
    let who = format!("tenant_id={}&agent_id={}", b_me.tenant_id, b_me.id);

    // Unknown parameters are refused where the parameters are strict.
    for path in ["/v1/memories", "/v1/audit", "/v1/events", "/v1/agents"] {
        let r = get(format!("{path}?{who}")).await.unwrap();
        assert_eq!(r.status(), 400, "{path} with identity parameters");
    }
    // Elsewhere they are ignored: B's memory stays invisible, A's is A's.
    for path in [
        format!("/v1/memories/{}", mb.id),
        format!("/v1/memories/{}/versions", mb.id),
        format!("/v1/memories/{}/relationships", mb.id),
    ] {
        let r = get(format!("{path}?{who}")).await.unwrap();
        assert_eq!(r.status(), 404, "{path}");
    }
    let r = get(format!("/v1/memories/{}?{who}", ma.id)).await.unwrap();
    assert_eq!(r.status(), 200);
    let m: serde_json::Value = r.json().await.unwrap();
    assert_eq!(m["tenant_id"], a_me.tenant_id.to_string());
    assert_eq!(m["agent_id"], a_me.id.to_string());
    let r = http
        .delete(format!("{}/v1/memories/{}?{who}", ts.base, mb.id))
        .bearer_auth(&a_key)
        .header("x-tenant-id", b_me.tenant_id.to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 404);
    assert_eq!(b.get_memory(mb.id, None, false).await.unwrap().version, 1);

    // Listing with headers only: A sees only A's tenant.
    let r = get("/v1/memories".into()).await.unwrap();
    assert_eq!(r.status(), 200);
    let list: serde_json::Value = r.json().await.unwrap();
    let ids: Vec<_> = list["memories"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].clone())
        .collect();
    assert!(ids.contains(&json!(ma.id)));
    assert!(!ids.contains(&json!(mb.id)));
}
