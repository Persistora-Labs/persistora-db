//! Independent regression tests for the PR #1 P1 fixes (historical authorization,
//! RLS bypass) and the surrounding trust boundary: visibility transitions, historical
//! search, cross-tenant history, purge, database role privileges, RLS for the owner
//! role, tenant-context leakage through pooled connections, pool recovery.

use persistora_auth::hash_key;
use persistora_client::Client;
use persistora_core::api::*;
use persistora_core::embedding::hash_embed;
use persistora_core::{MemoryType, Role, Visibility};
use persistora_storage::Ctx;
use persistora_tests::*;
use uuid::Uuid;

fn mem(content: &str, vis: Visibility) -> CreateMemoryRequest {
    CreateMemoryRequest {
        memory_type: MemoryType::Semantic,
        content: content.into(),
        visibility: Some(vis),
        ..Default::default()
    }
}

fn status<T>(r: Result<T, persistora_client::ClientError>) -> u16 {
    match r {
        Ok(_) => 200,
        Err(e) => e.status().unwrap_or(0),
    }
}

fn set_vis(v: Visibility) -> UpdateMemoryRequest {
    UpdateMemoryRequest {
        visibility: Some(v),
        ..Default::default()
    }
}

async fn found_as_of(c: &Client, id: Uuid, q: &str, t: chrono::DateTime<chrono::Utc>) -> bool {
    let kw = c
        .search(&SearchRequest {
            query: Some(q.into()),
            as_of: Some(t),
            limit: Some(100),
            ..Default::default()
        })
        .await
        .unwrap();
    let vec = c
        .search(&SearchRequest {
            embedding: Some(hash_embed(q, 384).unwrap()),
            embedding_model: Some("cognivex-hash-v1".into()),
            as_of: Some(t),
            limit: Some(100),
            ..Default::default()
        })
        .await
        .unwrap();
    kw.results.iter().any(|h| h.memory.id == id) || vec.results.iter().any(|h| h.memory.id == id)
}

/// private -> tenant -> private -> tenant: a peer sees exactly the versions that were
/// tenant-visible when recorded, and only while the memory is tenant-visible now, via
/// every read path (get as_of, history, keyword and vector as_of search).
#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn visibility_round_trip_controls_every_historical_read_path() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let owner = new_agent(&ts, &admin, Role::Writer, None).await;
    let peer = new_agent(&ts, &admin, Role::Reader, None).await;

    let v1 = owner
        .create_memory(&mem("zircon private draft one", Visibility::Private))
        .await
        .unwrap()
        .memory;
    let id = v1.id;
    let t1 = v1.updated_at;
    let v2 = owner
        .update_memory(
            id,
            &UpdateMemoryRequest {
                content: Some("zircon shared release two".into()),
                visibility: Some(Visibility::Tenant),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let t2 = v2.updated_at;

    // Tenant now: v2 readable, v1 (recorded private) never.
    assert_eq!(status(peer.get_memory(id, Some(t2), false).await), 200);
    assert_eq!(status(peer.get_memory(id, Some(t1), false).await), 404);
    assert!(found_as_of(&peer, id, "zircon shared release two", t2).await);
    assert!(!found_as_of(&peer, id, "zircon private draft one", t1).await);
    let hist: Vec<i32> = peer
        .list_versions(id, None, None)
        .await
        .unwrap()
        .versions
        .iter()
        .map(|v| v.version)
        .collect();
    assert_eq!(hist, vec![2]);

    // Private again: every historical path is revoked, including v2.
    owner
        .update_memory(id, &set_vis(Visibility::Private))
        .await
        .unwrap();
    assert_eq!(status(peer.get_memory(id, None, false).await), 404);
    assert_eq!(status(peer.get_memory(id, Some(t2), false).await), 404);
    assert_eq!(status(peer.list_versions(id, None, None).await), 404);
    assert!(!found_as_of(&peer, id, "zircon shared release two", t2).await);

    // Tenant again: v2 is readable again (it was tenant-visible when recorded), v3
    // (recorded private) is not, v1 still not.
    let v4 = owner
        .update_memory(id, &set_vis(Visibility::Tenant))
        .await
        .unwrap();
    assert_eq!(v4.version, 4);
    let hist: Vec<i32> = peer
        .list_versions(id, None, None)
        .await
        .unwrap()
        .versions
        .iter()
        .map(|v| v.version)
        .collect();
    assert_eq!(hist, vec![2, 4]);
    assert_eq!(status(peer.get_memory(id, Some(t1), false).await), 404);
    assert_eq!(status(peer.get_memory(id, Some(t2), false).await), 200);

    // Owner and admin: everything, always.
    for who in [&owner, &admin] {
        assert_eq!(
            who.list_versions(id, None, None)
                .await
                .unwrap()
                .versions
                .len(),
            4
        );
        assert!(
            who.get_memory(id, Some(t1), false)
                .await
                .unwrap()
                .content
                .contains("private draft")
        );
        assert!(found_as_of(who, id, "zircon private draft one", t1).await);
    }
}

/// Another tenant (even its admin) can never reach any version of a memory, by any path.
#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn cross_tenant_history_is_unreachable() {
    let ts = start().await;
    let a = new_tenant(&ts).await;
    let b = new_tenant(&ts).await;
    let m = a
        .create_memory(&mem("quartz tenant visible secret", Visibility::Tenant))
        .await
        .unwrap()
        .memory;
    let t = m.updated_at;
    a.update_memory(
        m.id,
        &UpdateMemoryRequest {
            content: Some("quartz updated".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(status(b.get_memory(m.id, Some(t), false).await), 404);
    assert_eq!(status(b.list_versions(m.id, None, None).await), 404);
    assert!(!found_as_of(&b, m.id, "quartz tenant visible secret", t).await);
    assert_eq!(status(b.delete_memory(m.id, true).await), 404);
    assert_eq!(
        a.list_versions(m.id, None, None)
            .await
            .unwrap()
            .versions
            .len(),
        2
    );
}

/// Purge (hard delete) removes the memory and its whole history for everyone; soft
/// delete keeps history for owner/admin but hides the current state.
#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn purge_removes_history_soft_delete_keeps_it() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let owner = new_agent(&ts, &admin, Role::Writer, None).await;
    let peer = new_agent(&ts, &admin, Role::Writer, None).await;

    let soft = owner
        .create_memory(&mem("obsidian soft deleted", Visibility::Tenant))
        .await
        .unwrap()
        .memory;
    owner.delete_memory(soft.id, false).await.unwrap();
    assert_eq!(status(owner.get_memory(soft.id, None, false).await), 404);
    assert_eq!(
        owner
            .get_memory(soft.id, Some(soft.updated_at), false)
            .await
            .unwrap()
            .content,
        "obsidian soft deleted"
    );
    assert_eq!(
        owner
            .list_versions(soft.id, None, None)
            .await
            .unwrap()
            .versions
            .len(),
        2
    );

    let hard = owner
        .create_memory(&mem("basalt purged", Visibility::Tenant))
        .await
        .unwrap()
        .memory;
    // Writers (even the owner) cannot purge; peers cannot either.
    assert_eq!(status(owner.delete_memory(hard.id, true).await), 403);
    assert_eq!(status(peer.delete_memory(hard.id, true).await), 403);
    admin.delete_memory(hard.id, true).await.unwrap();
    for who in [&owner, &peer, &admin] {
        assert_eq!(status(who.get_memory(hard.id, None, false).await), 404);
        assert_eq!(
            status(who.get_memory(hard.id, Some(hard.updated_at), false).await),
            404
        );
        assert_eq!(status(who.list_versions(hard.id, None, None).await), 404);
        assert!(!found_as_of(who, hard.id, "basalt purged", hard.updated_at).await);
    }
    let left: i64 = {
        let mut tx = ts.store.pool().begin().await.unwrap();
        sqlx::query("SELECT set_config('cognivex.tenant_id', $1, true)")
            .bind(hard.tenant_id.to_string())
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::query_scalar("SELECT count(*) FROM memory_versions WHERE memory_id = $1")
            .bind(hard.id)
            .fetch_one(&mut *tx)
            .await
            .unwrap()
    };
    assert_eq!(left, 0, "purge left history rows behind");
}

/// Runtime and migration role privileges as deployed by deploy/sql/roles.sql.
#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn database_role_privileges_are_least_privilege() {
    let ts = start().await;
    let c = new_tenant(&ts).await;
    c.create_memory(&mem("role probe", Visibility::Private))
        .await
        .unwrap();
    let runtime = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect(&database_url())
        .await
        .unwrap();
    let attrs: (bool, bool, bool, bool) = sqlx::query_as(
        "SELECT rolsuper, rolbypassrls, rolcreaterole, rolcreatedb FROM pg_roles \
         WHERE rolname = current_user",
    )
    .fetch_one(&runtime)
    .await
    .unwrap();
    assert_eq!(
        attrs,
        (false, false, false, false),
        "runtime role attributes"
    );

    let Some(owner_url) = migration_url() else {
        eprintln!("PERSISTORA_TEST_MIGRATION_DATABASE_URL not set: skipping split-role checks");
        return;
    };
    let owner = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect(&owner_url)
        .await
        .unwrap();
    let owner_attrs: (bool, bool) =
        sqlx::query_as("SELECT rolsuper, rolbypassrls FROM pg_roles WHERE rolname = current_user")
            .fetch_one(&owner)
            .await
            .unwrap();
    assert_eq!(
        owner_attrs,
        (false, false),
        "migration role must not bypass RLS"
    );

    // Runtime role: owns nothing, cannot create objects, cannot become the owner.
    let owns: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
         WHERE n.nspname = 'public' AND pg_has_role(current_user, c.relowner, 'USAGE')",
    )
    .fetch_one(&runtime)
    .await
    .unwrap();
    assert_eq!(owns, 0, "runtime role owns (or inherits) relations");
    let create: bool = sqlx::query_scalar("SELECT has_schema_privilege('public', 'CREATE')")
        .fetch_one(&runtime)
        .await
        .unwrap();
    assert!(!create, "runtime role can create objects in public");
    let mut conn = runtime.acquire().await.unwrap();
    for stmt in [
        "SET ROLE cognivex_owner",
        "TRUNCATE audit_events",
        "DELETE FROM audit_events WHERE false",
        "UPDATE audit_events SET details = '{}' WHERE false",
        "ALTER TABLE audit_events DISABLE TRIGGER audit_events_no_update_delete",
        "ALTER TABLE agents ADD COLUMN pwned int",
        "DROP TABLE memories",
        "TRUNCATE memories",
        "CREATE ROLE persistora_probe_role",
        "ALTER ROLE current_user BYPASSRLS",
        "DELETE FROM _sqlx_migrations WHERE false",
        "UPDATE _sqlx_migrations SET success = false WHERE false",
        "DELETE FROM tenants WHERE false",
        "UPDATE tenants SET name = name WHERE false",
        "DELETE FROM agents WHERE false",
        "DELETE FROM api_keys WHERE false",
        "CREATE POLICY p ON memories USING (true)",
        // v0.3: relationships are append-only for the runtime role.
        "DELETE FROM memory_relations WHERE false",
        "UPDATE memory_relations SET reason = NULL WHERE false",
        "TRUNCATE memory_relations",
        "ALTER TABLE memory_relations DISABLE ROW LEVEL SECURITY",
        // Segments are replaced (DELETE + INSERT), never edited in place.
        "UPDATE memory_segments SET content = content WHERE false",
        "TRUNCATE memory_segments",
        "ALTER TABLE memory_segments DISABLE ROW LEVEL SECURITY",
        "DROP TRIGGER memories_content_sha256 ON memories",
    ] {
        let r = sqlx::query(stmt).execute(&mut *conn).await;
        assert!(r.is_err(), "runtime role was allowed to run: {stmt}");
    }

    // FORCE ROW LEVEL SECURITY applies to the owner role too: without a tenant scope
    // even the table owner sees no tenant rows.
    for table in ["memories", "memory_versions"] {
        let n: i64 =
            sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
                .fetch_one(&owner)
                .await
                .unwrap();
        assert_eq!(n, 0, "owner role saw {table} rows without a tenant scope");
    }
}

/// Tenant scope and statement timeout are transaction-local: a pooled connection that
/// served tenant A (successfully or with an error) carries nothing into its next use.
#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn tenant_context_never_leaks_through_pooled_connections() {
    // One connection, so every request and the probe share the same backend.
    let app_name = unique("cvx-leak");
    let store = tagged_store(&app_name, 1).await;
    let ts = start_with(Options {
        store: Some(store.clone()),
        ..Options::default()
    })
    .await;
    let (a, key) = new_tenant_with_key(&ts).await;
    let m = a
        .create_memory(&mem("leak probe content", Visibility::Private))
        .await
        .unwrap()
        .memory;
    // Success path, not-found path (early return / rollback), conflict path.
    a.search(&SearchRequest {
        query: Some("leak probe".into()),
        ..Default::default()
    })
    .await
    .unwrap();
    assert_eq!(status(a.get_memory(Uuid::now_v7(), None, false).await), 404);
    assert_eq!(
        status(
            a.update_memory(
                m.id,
                &UpdateMemoryRequest {
                    expected_version: Some(99),
                    content: Some("x".into()),
                    ..Default::default()
                },
            )
            .await
        ),
        409
    );
    // Direct storage call on the same pool.
    let principal = store
        .principal_for_key_hash(&hash_key(&key))
        .await
        .unwrap()
        .unwrap();
    let ctx = Ctx {
        principal,
        request_id: None,
    };
    store.get_memory(&ctx, m.id, None, false).await.unwrap();

    let mut conn = store.pool().acquire().await.unwrap();
    let pid_app: String = sqlx::query_scalar("SELECT current_setting('application_name')")
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    assert_eq!(pid_app, app_name, "probe must reuse the served connection");
    let tenant: Option<String> =
        sqlx::query_scalar("SELECT NULLIF(current_setting('cognivex.tenant_id', true), '')")
            .fetch_one(&mut *conn)
            .await
            .unwrap();
    assert_eq!(tenant, None, "tenant id leaked into the pooled connection");
    let visible: i64 = sqlx::query_scalar("SELECT count(*) FROM memories")
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    assert_eq!(visible, 0);
    let timeout: String = sqlx::query_scalar("SHOW statement_timeout")
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    assert_ne!(timeout, "5s", "agent statement_timeout leaked");
}

/// After every pooled backend is killed (e.g. database failover or restart), the pool
/// replaces dead connections and the API recovers without a process restart.
#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn pool_recovers_after_backends_are_terminated() {
    let app_name = unique("cvx-kill");
    let store = tagged_store(&app_name, 4).await;
    let ts = start_with(Options {
        store: Some(store),
        ..Options::default()
    })
    .await;
    let a = new_tenant(&ts).await;
    let m = a
        .create_memory(&mem("survives backend termination", Visibility::Private))
        .await
        .unwrap()
        .memory;

    let killer = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect(&database_url())
        .await
        .unwrap();
    let killed: i64 = sqlx::query_scalar(
        "SELECT count(*) FILTER (WHERE pg_terminate_backend(pid)) FROM pg_stat_activity \
         WHERE application_name = $1 AND pid <> pg_backend_pid()",
    )
    .bind(&app_name)
    .fetch_one(&killer)
    .await
    .unwrap();
    assert!(killed >= 1, "expected to terminate at least one backend");

    let mut ok = false;
    for _ in 0..5 {
        if a.get_memory(m.id, None, false).await.is_ok() {
            ok = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
    assert!(ok, "API did not recover after backend termination");
    assert!(Client::new(&ts.base).unwrap().ready().await.unwrap());
    let r = a
        .create_memory(&mem("written after recovery", Visibility::Private))
        .await;
    assert!(r.is_ok());
}
