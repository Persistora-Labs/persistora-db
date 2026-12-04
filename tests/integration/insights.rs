//! Read-only listing, statistics and audit endpoints (`GET /v1/memories`, `/v1/stats`,
//! `/v1/audit`): pagination, visibility, cross-tenant isolation and the rule that no
//! count reveals an unreadable memory. Database-backed (PostgreSQL + pgvector).

use persistora_core::api::*;
use persistora_core::{Fact, MemoryType, Role, Visibility};
use persistora_tests::*;
use std::collections::HashSet;
use uuid::Uuid;

fn mem(content: &str, vis: Visibility, fact: Option<(&str, &str, &str)>) -> CreateMemoryRequest {
    CreateMemoryRequest {
        memory_type: MemoryType::Semantic,
        content: content.into(),
        visibility: Some(vis),
        fact: fact.map(|(e, a, v)| Fact {
            entity: e.into(),
            attribute: a.into(),
            value: v.into(),
        }),
        deduplicate: Some(false),
        ..Default::default()
    }
}

fn status(e: &persistora_client::ClientError) -> Option<u16> {
    e.status()
}

/// Every page of `GET /v1/memories` for `params`, following `next_cursor`.
async fn list_all(c: &persistora_client::Client, mut params: ListMemoriesParams) -> Vec<Uuid> {
    let mut ids = Vec::new();
    let mut last_key = None;
    loop {
        let page = c.list_memories(&params).await.expect("list memories");
        for m in &page.memories {
            // Newest first, strictly decreasing (created_at, id).
            let key = (m.created_at, m.id);
            if let Some(prev) = last_key {
                assert!(key < prev, "page order must be (created_at, id) descending");
            }
            last_key = Some(key);
            assert!(m.embedding.is_none(), "listings never include embeddings");
            ids.push(m.id);
        }
        match page.next_cursor {
            Some(c) => params.cursor = Some(c),
            None => break,
        }
    }
    ids
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn memory_listing_paginates_within_what_the_caller_can_read() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let w1 = new_agent(&ts, &admin, Role::Writer, None).await;
    let w2 = new_agent(&ts, &admin, Role::Writer, None).await;
    let w1_id = w1.whoami().await.unwrap().id;

    let mut w1_private = HashSet::new();
    let mut w1_tenant = HashSet::new();
    for i in 0..3 {
        let m = w1
            .create_memory(&mem(&format!("w1 private {i}"), Visibility::Private, None))
            .await
            .unwrap()
            .memory;
        w1_private.insert(m.id);
    }
    for i in 0..2 {
        let fact = (i == 0).then_some(("project:apollo", "status", "green"));
        let m = w1
            .create_memory(&mem(&format!("w1 shared {i}"), Visibility::Tenant, fact))
            .await
            .unwrap()
            .memory;
        w1_tenant.insert(m.id);
    }
    let mut w2_own = HashSet::new();
    for i in 0..3 {
        let vis = if i == 0 {
            Visibility::Tenant
        } else {
            Visibility::Private
        };
        let m = w2
            .create_memory(&mem(&format!("w2 note {i}"), vis, None))
            .await
            .unwrap()
            .memory;
        w2_own.insert(m.id);
    }
    // A deleted memory is never listed.
    let gone = w2
        .create_memory(&mem("w2 deleted", Visibility::Tenant, None))
        .await
        .unwrap()
        .memory;
    w2.delete_memory(gone.id, false).await.unwrap();

    // Peer: own + tenant-visible, in pages of 2, never W1's private memories.
    let page = ListMemoriesParams {
        limit: Some(2),
        ..Default::default()
    };
    let seen: HashSet<Uuid> = list_all(&w2, page.clone()).await.into_iter().collect();
    let expected: HashSet<Uuid> = w2_own.union(&w1_tenant).copied().collect();
    assert_eq!(seen, expected);
    assert!(seen.is_disjoint(&w1_private));
    assert!(!seen.contains(&gone.id));

    // Admin: the whole tenant; the filters only narrow.
    let all: HashSet<Uuid> = list_all(&admin, page.clone()).await.into_iter().collect();
    assert_eq!(all.len(), 8);
    let owner_filter = ListMemoriesParams {
        owner: Some(w1_id),
        ..Default::default()
    };
    let by_owner: HashSet<Uuid> = list_all(&w2, owner_filter.clone())
        .await
        .into_iter()
        .collect();
    assert_eq!(
        by_owner, w1_tenant,
        "the owner filter never widens visibility"
    );
    assert_eq!(list_all(&admin, owner_filter).await.len(), 5);
    let with_fact = list_all(
        &w2,
        ListMemoriesParams {
            has_fact: Some(true),
            fact_entity: Some("project:apollo".into()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(with_fact.len(), 1);
    assert!(w1_tenant.contains(&with_fact[0]));
    // The fact filter uses the same key as search and conflict detection:
    // case-insensitive and trimmed (audit finding F3).
    let mixed_case = list_all(
        &w2,
        ListMemoriesParams {
            fact_entity: Some("  Project:APOLLO ".into()),
            fact_attribute: Some("STATUS".into()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(mixed_case, with_fact);

    // Another tenant sees nothing of this one.
    let other = new_tenant(&ts).await;
    assert!(list_all(&other, page).await.is_empty());

    // Bad input is rejected, including identity-selecting parameters.
    for bad in [
        ListMemoriesParams {
            cursor: Some("not-a-cursor".into()),
            ..Default::default()
        },
        ListMemoriesParams {
            limit: Some(0),
            ..Default::default()
        },
    ] {
        let e = w2.list_memories(&bad).await.unwrap_err();
        assert_eq!(status(&e), Some(400));
    }
    let raw = reqwest::Client::new()
        .get(format!(
            "{}/v1/memories?tenant_id={}",
            ts.base,
            Uuid::new_v4()
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(raw.status().as_u16(), 401, "unauthenticated");
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn stats_never_count_what_the_caller_cannot_read() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let w1 = new_agent(&ts, &admin, Role::Writer, None).await;
    let w2 = new_agent(&ts, &admin, Role::Writer, None).await;

    // W1: a tenant-visible fact superseded by W1's PRIVATE successor.
    let t1 = w1
        .create_memory(&mem(
            "Acme pays monthly",
            Visibility::Tenant,
            Some(("customer:acme", "billing", "monthly")),
        ))
        .await
        .unwrap()
        .memory;
    let p2 = w1
        .create_memory(&mem(
            "Acme pays annually",
            Visibility::Private,
            Some(("customer:acme", "billing", "annual")),
        ))
        .await
        .unwrap()
        .memory;
    w1.supersede(
        t1.id,
        &SupersedeRequest {
            superseded_by: p2.id,
            expected_version: None,
            reason: Some("plan change".into()),
        },
    )
    .await
    .unwrap();
    // W1: private first, then shared (version 1 must stay hidden from peers).
    let v = w1
        .create_memory(&mem("Release train is weekly", Visibility::Private, None))
        .await
        .unwrap()
        .memory;
    w1.update_memory(
        v.id,
        &UpdateMemoryRequest {
            visibility: Some(Visibility::Tenant),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    // W2: one private memory.
    w2.create_memory(&mem("w2 scratch", Visibility::Private, None))
        .await
        .unwrap();

    // Peer W2: T1, V, own Q. The successor P2 is private, so T1 does not count as
    // superseded and the edge is not counted.
    let s = w2.stats().await.unwrap();
    assert_eq!(s.scope, ReadScope::Readable);
    assert_eq!(s.memories.live, 3);
    assert_eq!(s.memories.private, 1);
    assert_eq!(s.memories.tenant_visible, 2);
    assert_eq!(s.memories.with_fact, 1);
    assert_eq!(s.memories.superseded, 0);
    assert_eq!(s.relations, RelationCounts::default());
    assert_eq!(s.versions, 4, "T1 v1+v2, V v2 only, Q v1");
    assert!(s.agents.is_none(), "agent counts are admin-only");
    assert_eq!(s.audit_24h.scope, ReadScope::OwnAgent);
    assert!(s.audit_24h.success >= 1);

    // Owner W1 sees its private successor and therefore the supersession.
    let s = w1.stats().await.unwrap();
    assert_eq!(s.memories.live, 3);
    assert_eq!(s.memories.superseded, 1);
    assert_eq!(s.relations.supersedes, 1);
    assert_eq!(s.versions, 5);

    // Admin: whole tenant, agents included.
    let s = admin.stats().await.unwrap();
    assert_eq!(s.scope, ReadScope::Tenant);
    assert_eq!(s.memories.live, 4);
    assert_eq!(s.versions, 6);
    assert_eq!(s.memories.superseded, 1);
    assert_eq!(
        s.agents,
        Some(AgentCounts {
            total: 3,
            admins: 1,
            writers: 2,
            readers: 0,
            disabled: 0
        })
    );
    assert_eq!(s.audit_24h.scope, ReadScope::Tenant);

    // Another tenant: zero everywhere.
    let other = new_tenant(&ts).await;
    let s = other.stats().await.unwrap();
    assert_eq!(s.memories, MemoryStats::default());
    assert_eq!(s.versions, 0);
    assert_eq!(s.agents.unwrap().total, 1);
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn audit_listing_is_tenant_and_agent_scoped_and_content_free() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let w1 = new_agent(&ts, &admin, Role::Writer, None).await;
    let w2 = new_agent(&ts, &admin, Role::Writer, None).await;
    let w1_id = w1.whoami().await.unwrap().id;
    let w2_id = w2.whoami().await.unwrap().id;
    let secret = format!("confidential-{}", Uuid::new_v4());
    let m1 = w1
        .create_memory(&mem(&secret, Visibility::Private, None))
        .await
        .unwrap()
        .memory;
    w2.create_memory(&mem("w2 entry", Visibility::Private, None))
        .await
        .unwrap();
    // A denied action is recorded with outcome `denied`.
    let reader = new_agent(&ts, &admin, Role::Reader, None).await;
    let reader_id = reader.whoami().await.unwrap().id;
    assert!(
        reader
            .create_memory(&mem("not allowed", Visibility::Private, None))
            .await
            .is_err()
    );

    // Admin: tenant events from several agents, never memory content.
    let all = admin.list_audit(&ListAuditParams::default()).await.unwrap();
    assert_eq!(all.scope, ReadScope::Tenant);
    let actors: HashSet<Option<Uuid>> = all.events.iter().map(|e| e.agent_id).collect();
    assert!(actors.contains(&Some(w1_id)) && actors.contains(&Some(w2_id)));
    let body = serde_json::to_string(&all.events).unwrap();
    assert!(
        !body.contains(&secret),
        "audit never contains memory content"
    );
    let mine = admin
        .list_audit(&ListAuditParams {
            resource_id: Some(m1.id),
            action: Some("memory.create".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(mine.events.len(), 1);
    assert_eq!(mine.events[0].agent_id, Some(w1_id));
    // Denials are audited asynchronously (off the request path): allow a moment.
    let mut denied = Vec::new();
    for _ in 0..50 {
        denied = admin
            .list_audit(&ListAuditParams {
                outcome: Some(AuditOutcome::Denied),
                actor: Some(reader_id),
                ..Default::default()
            })
            .await
            .unwrap()
            .events;
        if !denied.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert!(!denied.is_empty(), "denials are listed");
    assert!(denied.iter().all(|e| e.outcome == AuditOutcome::Denied));

    // Peer: own events only; asking for another agent's yields nothing.
    let own = w2.list_audit(&ListAuditParams::default()).await.unwrap();
    assert_eq!(own.scope, ReadScope::OwnAgent);
    assert!(!own.events.is_empty());
    assert!(own.events.iter().all(|e| e.agent_id == Some(w2_id)));
    let other_agent = w2
        .list_audit(&ListAuditParams {
            actor: Some(w1_id),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(other_agent.events.is_empty());

    // Pagination: descending ids, no duplicates, ends.
    let mut seen = HashSet::new();
    let mut params = ListAuditParams {
        limit: Some(1),
        ..Default::default()
    };
    let mut last = i64::MAX;
    loop {
        let page = admin.list_audit(&params).await.unwrap();
        for e in &page.events {
            assert!(e.id < last);
            last = e.id;
            assert!(seen.insert(e.id));
        }
        match page.next_before_id {
            Some(b) => params.before_id = Some(b),
            None => break,
        }
    }
    assert!(
        all.events.iter().all(|e| seen.contains(&e.id)),
        "paging reaches every event of the first page"
    );

    // Another tenant sees none of these events.
    let other = new_tenant(&ts).await;
    let theirs = other.list_audit(&ListAuditParams::default()).await.unwrap();
    assert!(
        theirs
            .events
            .iter()
            .all(|e| ![Some(w1_id), Some(w2_id), Some(reader_id)].contains(&e.agent_id))
    );

    let e = admin
        .list_audit(&ListAuditParams {
            action: Some("memory create; --".into()),
            ..Default::default()
        })
        .await
        .unwrap_err();
    assert_eq!(status(&e), Some(400));
}
