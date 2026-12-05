//! Agent governance: listing, permissions, budgets, disable/enable, key rotation and
//! revocation, audit trail, pre-authentication abuse protection, metrics exposure.

use persistora_client::Client;
use persistora_core::Role;
use persistora_core::api::*;
use persistora_tests::*;
use serde_json::json;
use uuid::Uuid;

async fn agent_with_key(ts: &TestServer, admin: &Client, role: Role) -> (Uuid, String, Client) {
    let r = admin
        .create_agent(&CreateAgentRequest {
            name: unique("agent"),
            role,
            rate_limit_per_minute: None,
            query_timeout_ms: None,
        })
        .await
        .expect("create agent");
    let c = Client::new(&ts.base)
        .unwrap()
        .with_api_key(r.api_key.clone());
    (r.agent.id, r.api_key, c)
}

fn client(ts: &TestServer, key: &str) -> Client {
    Client::new(&ts.base).unwrap().with_api_key(key.to_string())
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn admin_lists_and_reads_agents_others_cannot() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let me = admin.whoami().await.unwrap();
    let (writer_id, _, writer) = agent_with_key(&ts, &admin, Role::Writer).await;
    let (reader_id, _, _) = agent_with_key(&ts, &admin, Role::Reader).await;

    // Pagination is complete and ordered by id.
    let mut seen = Vec::new();
    let mut after = None;
    loop {
        let page = admin.list_agents(Some(1), after).await.unwrap();
        assert!(page.agents.len() <= 1);
        seen.extend(page.agents.iter().map(|a| a.id));
        match page.next_after {
            Some(n) => after = Some(n),
            None => break,
        }
    }
    let mut expected = vec![me.id, writer_id, reader_id];
    expected.sort();
    assert_eq!(seen, expected);

    // Non-admins: listing is forbidden, other agents are invisible, self is readable.
    assert_eq!(
        writer.list_agents(None, None).await.unwrap_err().status(),
        Some(403)
    );
    assert_eq!(
        writer.get_agent(reader_id).await.unwrap_err().status(),
        Some(404)
    );
    assert_eq!(writer.get_agent(writer_id).await.unwrap().id, writer_id);
    assert_eq!(admin.get_agent(reader_id).await.unwrap().role, Role::Reader);

    // Another tenant's admin sees none of it.
    let other = new_tenant(&ts).await;
    for status in [
        other.get_agent(writer_id).await.unwrap_err().status(),
        other
            .update_agent(
                writer_id,
                &UpdateAgentRequest {
                    disabled: Some(true),
                    ..Default::default()
                },
            )
            .await
            .unwrap_err()
            .status(),
        other.list_api_keys(writer_id).await.unwrap_err().status(),
        other
            .rotate_api_key(writer_id, &RotateApiKeyRequest::default())
            .await
            .unwrap_err()
            .status(),
    ] {
        assert_eq!(status, Some(404));
    }
    assert!(
        writer.whoami().await.is_ok(),
        "cross-tenant calls changed nothing"
    );
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn disable_enable_and_permission_changes_take_effect_immediately() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let (id, _, agent) = agent_with_key(&ts, &admin, Role::Writer).await;
    agent
        .create_memory(&CreateMemoryRequest {
            content: "governance probe".into(),
            ..Default::default()
        })
        .await
        .unwrap();

    let a = admin
        .update_agent(
            id,
            &UpdateAgentRequest {
                disabled: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert!(a.disabled);
    assert_eq!(agent.whoami().await.unwrap_err().status(), Some(401));

    admin
        .update_agent(
            id,
            &UpdateAgentRequest {
                disabled: Some(false),
                role: Some(Role::Reader),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(agent.whoami().await.unwrap().role, Role::Reader);
    // Demoted to reader: writes are now forbidden.
    assert_eq!(
        agent
            .create_memory(&CreateMemoryRequest {
                content: "should fail".into(),
                ..Default::default()
            })
            .await
            .unwrap_err()
            .status(),
        Some(403)
    );

    // Rate limit budget applies on the next request.
    admin
        .update_agent(
            id,
            &UpdateAgentRequest {
                rate_limit_per_minute: Some(1),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let mut statuses = Vec::new();
    for _ in 0..3 {
        statuses.push(agent.whoami().await.err().and_then(|e| e.status()));
    }
    assert!(statuses.contains(&Some(429)), "{statuses:?}");

    // Validation.
    for bad in [
        UpdateAgentRequest::default(),
        UpdateAgentRequest {
            rate_limit_per_minute: Some(0),
            ..Default::default()
        },
        UpdateAgentRequest {
            query_timeout_ms: Some(5),
            ..Default::default()
        },
    ] {
        assert_eq!(
            admin.update_agent(id, &bad).await.unwrap_err().status(),
            Some(400)
        );
    }
    // Unknown fields (e.g. an attempt to move the agent to another tenant) are rejected.
    let r = reqwest::Client::new()
        .patch(format!("{}/v1/agents/{id}", ts.base))
        .bearer_auth(new_tenant_with_key(&ts).await.1)
        .json(&json!({"tenant_id": Uuid::new_v4()}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 400);
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn key_rotation_and_revocation() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let (id, old_key, _) = agent_with_key(&ts, &admin, Role::Writer).await;

    // Default rotation revokes the old key in the same transaction.
    let rot = admin
        .rotate_api_key(id, &RotateApiKeyRequest::default())
        .await
        .unwrap();
    assert_eq!(rot.revoked_keys, 1);
    assert!(rot.api_key.starts_with("cvx_") && rot.api_key.len() == 68);
    assert!(rot.api_key.starts_with(&rot.key.key_prefix));
    assert_eq!(
        client(&ts, &old_key).whoami().await.unwrap_err().status(),
        Some(401)
    );
    assert_eq!(client(&ts, &rot.api_key).whoami().await.unwrap().id, id);

    // Zero-downtime rollover: keep the current key, then revoke it explicitly.
    let next = admin
        .rotate_api_key(
            id,
            &RotateApiKeyRequest {
                revoke_existing: Some(false),
            },
        )
        .await
        .unwrap();
    assert_eq!(next.revoked_keys, 0);
    assert!(client(&ts, &rot.api_key).whoami().await.is_ok());
    assert!(client(&ts, &next.api_key).whoami().await.is_ok());
    let revoked = admin.revoke_api_key(id, rot.key.id).await.unwrap();
    assert!(revoked.revoked_at.is_some());
    // Idempotent.
    let again = admin.revoke_api_key(id, rot.key.id).await.unwrap();
    assert_eq!(again.revoked_at, revoked.revoked_at);
    assert_eq!(
        client(&ts, &rot.api_key)
            .whoami()
            .await
            .unwrap_err()
            .status(),
        Some(401)
    );
    assert!(client(&ts, &next.api_key).whoami().await.is_ok());

    // Listing shows metadata only.
    let keys = admin.list_api_keys(id).await.unwrap().keys;
    assert_eq!(keys.len(), 3);
    assert_eq!(keys.iter().filter(|k| k.revoked_at.is_none()).count(), 1);
    let raw = reqwest::Client::new()
        .get(format!("{}/v1/agents/{id}/keys", ts.base))
        .bearer_auth(new_tenant_with_key(&ts).await.1)
        .send()
        .await
        .unwrap();
    assert_eq!(raw.status(), 404, "other tenant's admin");

    // Unknown key id / key of another agent: 404.
    let (other_agent, _, _) = agent_with_key(&ts, &admin, Role::Reader).await;
    assert_eq!(
        admin
            .revoke_api_key(other_agent, next.key.id)
            .await
            .unwrap_err()
            .status(),
        Some(404)
    );

    // Bounded number of active keys.
    let mut last = None;
    for _ in 0..10 {
        match admin
            .rotate_api_key(
                id,
                &RotateApiKeyRequest {
                    revoke_existing: Some(false),
                },
            )
            .await
        {
            Ok(_) => {}
            Err(e) => {
                last = e.code().map(str::to_string);
                break;
            }
        }
    }
    assert_eq!(last.as_deref(), Some("too_many_keys"));
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn admins_cannot_lock_themselves_out_and_non_admins_cannot_manage() {
    let ts = start().await;
    let (admin, admin_key) = new_tenant_with_key(&ts).await;
    let me = admin.whoami().await.unwrap();
    for patch in [
        UpdateAgentRequest {
            disabled: Some(true),
            ..Default::default()
        },
        UpdateAgentRequest {
            role: Some(Role::Writer),
            ..Default::default()
        },
    ] {
        let e = admin.update_agent(me.id, &patch).await.unwrap_err();
        assert_eq!(e.code(), Some("self_lockout"));
    }
    let keys = admin.list_api_keys(me.id).await.unwrap().keys;
    let e = admin.revoke_api_key(me.id, keys[0].id).await.unwrap_err();
    assert_eq!(e.code(), Some("self_lockout"));
    assert!(client(&ts, &admin_key).whoami().await.is_ok());

    let (_, _, writer) = agent_with_key(&ts, &admin, Role::Writer).await;
    assert_eq!(
        writer
            .update_agent(
                me.id,
                &UpdateAgentRequest {
                    disabled: Some(true),
                    ..Default::default()
                },
            )
            .await
            .unwrap_err()
            .status(),
        Some(403)
    );
    assert_eq!(
        writer
            .rotate_api_key(me.id, &RotateApiKeyRequest::default())
            .await
            .unwrap_err()
            .status(),
        Some(403)
    );
    assert_eq!(
        writer.list_api_keys(me.id).await.unwrap_err().status(),
        Some(403)
    );
}

/// Exactly one of two racing governance requests may win, and the tenant must keep an
/// enabled admin that can still authenticate. The loser fails with 401 (it ran after
/// the winner committed), 403 (its caller was disabled meanwhile) or 409 `last_admin`.
async fn assert_one_winner_and_admin_survives(
    ts: &TestServer,
    results: [Result<(), persistora_client::ClientError>; 2],
    keys: [&str; 2],
) {
    let wins = results.iter().filter(|r| r.is_ok()).count();
    assert_eq!(wins, 1, "{results:?}");
    for r in results.iter().filter_map(|r| r.as_ref().err()) {
        let ok = matches!(r.status(), Some(401 | 403)) || r.code() == Some("last_admin");
        assert!(ok, "unexpected loser error: {r:?}");
    }
    let mut usable = 0;
    for k in keys {
        if let Ok(me) = client(ts, k).whoami().await
            && me.role == Role::Admin
            && client(ts, k).list_agents(None, None).await.is_ok()
        {
            usable += 1;
        }
    }
    assert!(usable >= 1, "tenant lost every usable admin");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn concurrent_admin_changes_never_remove_every_admin() {
    let ts = start().await;
    for _ in 0..5 {
        // Two admins disable each other at the same time.
        let (a, a_key) = new_tenant_with_key(&ts).await;
        let a_id = a.whoami().await.unwrap().id;
        let (b_id, b_key, b) = agent_with_key(&ts, &a, Role::Admin).await;
        let disable = UpdateAgentRequest {
            disabled: Some(true),
            ..Default::default()
        };
        let (r1, r2) = tokio::join!(
            a.update_agent(b_id, &disable),
            b.update_agent(a_id, &disable)
        );
        assert_one_winner_and_admin_survives(
            &ts,
            [r1.map(|_| ()), r2.map(|_| ())],
            [&a_key, &b_key],
        )
        .await;

        // Two admins demote each other.
        let (a, a_key) = new_tenant_with_key(&ts).await;
        let a_id = a.whoami().await.unwrap().id;
        let (b_id, b_key, b) = agent_with_key(&ts, &a, Role::Admin).await;
        let demote = UpdateAgentRequest {
            role: Some(Role::Reader),
            ..Default::default()
        };
        let (r1, r2) = tokio::join!(a.update_agent(b_id, &demote), b.update_agent(a_id, &demote));
        assert_one_winner_and_admin_survives(
            &ts,
            [r1.map(|_| ()), r2.map(|_| ())],
            [&a_key, &b_key],
        )
        .await;

        // Two admins revoke each other's only key.
        let (a, a_key) = new_tenant_with_key(&ts).await;
        let a_id = a.whoami().await.unwrap().id;
        let (b_id, b_key, b) = agent_with_key(&ts, &a, Role::Admin).await;
        let a_key_id = a.list_api_keys(a_id).await.unwrap().keys[0].id;
        let b_key_id = a.list_api_keys(b_id).await.unwrap().keys[0].id;
        let (r1, r2) = tokio::join!(
            a.revoke_api_key(b_id, b_key_id),
            b.revoke_api_key(a_id, a_key_id)
        );
        assert_one_winner_and_admin_survives(
            &ts,
            [r1.map(|_| ()), r2.map(|_| ())],
            [&a_key, &b_key],
        )
        .await;
    }
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn governance_actions_are_audited_without_secrets() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let me = admin.whoami().await.unwrap();
    let (id, _, writer) = agent_with_key(&ts, &admin, Role::Writer).await;
    admin
        .update_agent(
            id,
            &UpdateAgentRequest {
                disabled: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    admin
        .update_agent(
            id,
            &UpdateAgentRequest {
                disabled: Some(false),
                query_timeout_ms: Some(2_000),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let rot = admin
        .rotate_api_key(
            id,
            &RotateApiKeyRequest {
                revoke_existing: Some(false),
            },
        )
        .await
        .unwrap();
    admin.revoke_api_key(id, rot.key.id).await.unwrap();
    // A denied attempt is audited too (written asynchronously).
    let _ = writer.list_agents(None, None).await;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;

    let rows: Vec<(String, String, serde_json::Value)> = sqlx::query_as(
        "SELECT action, outcome, details FROM audit_events WHERE tenant_id = $1 ORDER BY id",
    )
    .bind(me.tenant_id)
    .fetch_all(ts.store.pool())
    .await
    .unwrap();
    let actions: Vec<(&str, &str)> = rows.iter().map(|r| (r.0.as_str(), r.1.as_str())).collect();
    for expected in [
        ("agent.disable", "success"),
        ("agent.enable", "success"),
        ("agent.key.rotate", "success"),
        ("agent.key.revoke", "success"),
        ("agent.list", "denied"),
    ] {
        assert!(
            actions.contains(&expected),
            "missing {expected:?} in {actions:?}"
        );
    }
    let all = serde_json::to_string(&rows.iter().map(|r| &r.2).collect::<Vec<_>>()).unwrap();
    assert!(!all.contains(&rot.api_key), "plaintext key in audit log");
    assert!(
        !all.contains(&rot.api_key[12..]),
        "key material in audit log"
    );
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn repeated_auth_failures_are_rejected_before_credential_lookup() {
    let ts = start_with(Options {
        auth_failures_per_minute: 3,
        client_ip_header: Some("x-forwarded-for"),
        // The test client is the "proxy": it connects from loopback.
        trusted_proxies: &["127.0.0.0/8", "::1/128"],
        ..Options::default()
    })
    .await;
    let (_, good_key) = new_tenant_with_key(&ts).await;
    let http = reqwest::Client::new();
    let url = format!("{}/v1/agents/me", ts.base);
    let bad = format!("cvx_{}", "ab".repeat(32));
    let call = |key: String, ip: &'static str| {
        let http = http.clone();
        let url = url.clone();
        async move {
            http.get(&url)
                .bearer_auth(key)
                .header("x-forwarded-for", format!("198.51.100.1, {ip}"))
                .send()
                .await
                .unwrap()
        }
    };
    for _ in 0..3 {
        assert_eq!(call(bad.clone(), "203.0.113.7").await.status(), 401);
    }
    let blocked = call(bad.clone(), "203.0.113.7").await;
    assert_eq!(blocked.status(), 429);
    assert!(blocked.headers().contains_key("retry-after"));
    // While blocked, even a valid key from that client is rejected (no DB lookup)...
    assert_eq!(call(good_key.clone(), "203.0.113.7").await.status(), 429);
    // ...but other clients are unaffected.
    assert_eq!(call(good_key.clone(), "203.0.113.8").await.status(), 200);

    // The admin endpoint shares the protection.
    for _ in 0..3 {
        let r = http
            .post(format!("{}/v1/admin/tenants", ts.base))
            .bearer_auth("wrong-token-wrong-token-wrong-token-xx")
            .header("x-forwarded-for", "203.0.113.9")
            .json(&json!({"name": "x"}))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 401);
    }
    let r = http
        .post(format!("{}/v1/admin/tenants", ts.base))
        .bearer_auth(ADMIN_TOKEN)
        .header("x-forwarded-for", "203.0.113.9")
        .json(&json!({"name": unique("t")}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 429);

    let metrics = http
        .get(format!("{}/metrics", ts.base))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(
        metrics.contains("persistora_preauth_rejected_total 3"),
        "{metrics}"
    );
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn forwarded_header_from_untrusted_peer_cannot_evade_preauth_limit() {
    // The header is configured, but the connecting peer (loopback) is not a trusted
    // proxy: rotating X-Forwarded-For must not give the client fresh budgets.
    let ts = start_with(Options {
        auth_failures_per_minute: 3,
        client_ip_header: Some("x-forwarded-for"),
        trusted_proxies: &["10.0.0.0/8"],
        ..Options::default()
    })
    .await;
    let http = reqwest::Client::new();
    let url = format!("{}/v1/agents/me", ts.base);
    let bad = format!("cvx_{}", "cd".repeat(32));
    for i in 0..3 {
        let r = http
            .get(&url)
            .bearer_auth(&bad)
            .header("x-forwarded-for", format!("203.0.113.{i}"))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 401);
    }
    let r = http
        .get(&url)
        .bearer_auth(&bad)
        .header("x-forwarded-for", "203.0.113.200")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 429, "spoofed header must not reset the budget");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn concurrent_failed_auth_cannot_overshoot_the_preauth_budget() {
    let ts = start_with(Options {
        auth_failures_per_minute: 5,
        ..Options::default()
    })
    .await;
    let http = reqwest::Client::new();
    let url = format!("{}/v1/agents/me", ts.base);
    let bad = format!("cvx_{}", "ef".repeat(32));
    let tasks: Vec<_> = (0..40)
        .map(|_| {
            let http = http.clone();
            let url = url.clone();
            let bad = bad.clone();
            tokio::spawn(async move {
                http.get(&url)
                    .bearer_auth(bad)
                    .send()
                    .await
                    .unwrap()
                    .status()
                    .as_u16()
            })
        })
        .collect();
    let mut statuses = Vec::new();
    for t in tasks {
        statuses.push(t.await.unwrap());
    }
    let unauthorized = statuses.iter().filter(|s| **s == 401).count();
    let limited = statuses.iter().filter(|s| **s == 429).count();
    assert_eq!(unauthorized + limited, 40, "{statuses:?}");
    // Each attempt reserves budget before the credential lookup, so concurrency
    // cannot exceed it (refill during the test may add at most one more).
    assert!(
        unauthorized <= 6,
        "{unauthorized} attempts reached the lookup"
    );
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn metrics_can_be_moved_off_the_api_listener() {
    let ts = start_with(Options {
        metrics_on_main_listener: false,
        ..Options::default()
    })
    .await;
    let r = reqwest::get(format!("{}/metrics", ts.base)).await.unwrap();
    assert_eq!(r.status(), 404);
    // The dedicated router serves it.
    let app = persistora_server::metrics_router(ts.state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    let body = reqwest::get(format!("http://{addr}/metrics"))
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(body.contains("persistora_build_info"));
    assert!(body.contains("persistora_db_pool_max_connections"));
    let r = reqwest::get(format!("http://{addr}/v1/agents/me"))
        .await
        .unwrap();
    assert_eq!(r.status(), 404, "API is not served on the metrics listener");
    task.abort();
}

/// Every governance mutation re-checks its caller under the admin lock
/// (SECURITY_MODEL.md §2): a request that authenticated as an admin just before that
/// admin was disabled or demoted completes nothing afterwards. Phase 2 regression:
/// creating agents, rotating keys and binding or revoking identities used to check only
/// the role captured at authentication, so a disabled admin's in-flight request could
/// still mint an admin agent or take over another admin's keys.
#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn governance_mutations_recheck_a_caller_disabled_or_demoted_after_authentication() {
    use persistora_auth::{ApiKey, hash_key};
    use persistora_storage::{Ctx, NewAgent, StoreError};

    let ts = start().await;
    let (a, a_key) = new_tenant_with_key(&ts).await;
    let a_id = a.whoami().await.unwrap().id;
    let (b_id, b_key, _) = agent_with_key(&ts, &a, Role::Admin).await;
    let (c_id, c_key, _) = agent_with_key(&ts, &a, Role::Admin).await;
    let (w_id, _, _) = agent_with_key(&ts, &a, Role::Writer).await;
    // The principals the middleware resolved for requests that were already in flight.
    let principal = |key: String| {
        let store = ts.store.clone();
        async move {
            Ctx {
                principal: store
                    .principal_for_key_hash(&hash_key(&key))
                    .await
                    .unwrap()
                    .expect("active key"),
                request_id: None,
            }
        }
    };
    let (a_ctx, b_ctx, c_ctx) = (
        principal(a_key.clone()).await,
        principal(b_key).await,
        principal(c_key).await,
    );
    let issuer = "https://issuer.invalid";
    let binding = ts
        .store
        .create_agent_identity(&a_ctx, w_id, issuer, &unique("subject"))
        .await
        .unwrap();
    let a_key_id = a.list_api_keys(a_id).await.unwrap().keys[0].id;

    // A disables B and demotes C; both still hold a principal from before the change.
    a.update_agent(
        b_id,
        &UpdateAgentRequest {
            disabled: Some(true),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    a.update_agent(
        c_id,
        &UpdateAgentRequest {
            role: Some(Role::Writer),
            ..Default::default()
        },
    )
    .await
    .unwrap();

    fn refused<T: std::fmt::Debug>(what: &str, r: Result<T, StoreError>) {
        assert!(
            matches!(r, Err(StoreError::Forbidden(_))),
            "{what} must be refused for a stale admin, got {r:?}"
        );
    }
    for ctx in [&b_ctx, &c_ctx] {
        let new_agent = NewAgent {
            name: unique("minted"),
            role: Role::Admin,
            rate_limit_per_minute: None,
            query_timeout_ms: None,
        };
        let key = ApiKey::generate().unwrap();
        refused(
            "create_agent",
            ts.store.create_agent(ctx, &new_agent, &key).await,
        );
        let key = ApiKey::generate().unwrap();
        refused(
            "rotate_api_key",
            ts.store.rotate_api_key(ctx, a_id, &key, true).await,
        );
        refused(
            "create_agent_identity",
            ts.store
                .create_agent_identity(ctx, w_id, issuer, &unique("subject"))
                .await,
        );
        refused(
            "revoke_agent_identity",
            ts.store.revoke_agent_identity(ctx, w_id, binding.id).await,
        );
        let patch = UpdateAgentRequest {
            rate_limit_per_minute: Some(1),
            ..Default::default()
        };
        refused(
            "update_agent",
            ts.store.update_agent(ctx, a_id, &patch).await,
        );
        refused(
            "revoke_api_key",
            ts.store.revoke_api_key(ctx, a_id, a_key_id).await,
        );
    }

    // Nothing changed: A's only key still works, no agent was minted, the binding is
    // active, and no governance success was recorded for B or C.
    assert_eq!(client(&ts, &a_key).whoami().await.unwrap().id, a_id);
    let keys = a.list_api_keys(a_id).await.unwrap().keys;
    assert_eq!(keys.len(), 1);
    assert!(keys[0].revoked_at.is_none());
    assert_eq!(a.list_agents(None, None).await.unwrap().agents.len(), 4);
    let identities = a.list_agent_identities(w_id).await.unwrap().identities;
    assert_eq!(identities.len(), 1);
    assert!(identities[0].revoked_at.is_none());
    let me = a.get_agent(a_id).await.unwrap();
    assert_ne!(me.rate_limit_per_minute, 1);
    let recorded: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE agent_id = ANY($1) AND outcome = 'success' \
         AND action LIKE 'agent.%'",
    )
    .bind(vec![b_id, c_id])
    .fetch_one(ts.store.pool())
    .await
    .unwrap();
    assert_eq!(recorded, 0);
}
