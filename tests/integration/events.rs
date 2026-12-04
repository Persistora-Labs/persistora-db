//! The change feed (`GET /v1/events`, `GET /v1/events/stream`) against a real
//! database: events are written in the mutating transaction (a rolled-back change has
//! none), carry no content, are authorized per event with the REST read rules, never
//! skip a transaction that commits late, are delivered exactly once per cursor walk
//! under concurrent writers, expire with retention (410 `cursor_expired`), and stream
//! over SSE with resume and revocation. Database-backed (PostgreSQL + pgvector).

use persistora_client::Client;
use persistora_core::api::*;
use persistora_core::{MemoryType, RelationType, Role, Visibility};
use persistora_tests::*;
use std::collections::HashSet;
use std::time::{Duration, Instant};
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

fn after(cursor: Option<&str>) -> ListEventsParams {
    ListEventsParams {
        after: cursor.map(str::to_string),
        limit: Some(500),
        ..Default::default()
    }
}

/// Every event currently delivered to `c` from the beginning of the feed.
async fn all_events(c: &Client) -> Vec<MemoryEvent> {
    let mut out = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let page = c
            .list_events(&after(cursor.as_deref()))
            .await
            .expect("list");
        out.extend(page.events);
        cursor = Some(page.next_cursor);
        if !page.has_more {
            return out;
        }
    }
}

/// Polls until `pred` holds for the events delivered from the start (other tests'
/// short transactions can hold back the snapshot horizon for a moment).
async fn wait_for(c: &Client, pred: impl Fn(&[MemoryEvent]) -> bool) -> Vec<MemoryEvent> {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let evs = all_events(c).await;
        if pred(&evs) || Instant::now() > deadline {
            return evs;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn of(evs: &[MemoryEvent], id: Uuid) -> Vec<&str> {
    evs.iter()
        .filter(|e| e.memory_id == id)
        .map(|e| e.event_type.as_str())
        .collect()
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn every_mutation_emits_one_content_free_event() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let w = new_agent(&ts, &admin, Role::Writer, None).await;
    let me = w.whoami().await.unwrap();
    let secret = unique("SECRET-CONTENT");

    let a = w
        .create_memory(&mem(&secret, Visibility::Tenant))
        .await
        .unwrap()
        .memory;
    let b = w
        .create_memory(&mem("second", Visibility::Tenant))
        .await
        .unwrap()
        .memory;
    w.update_memory(
        a.id,
        &UpdateMemoryRequest {
            content: Some(format!("{secret} v2")),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    w.create_relation(
        a.id,
        &CreateRelationRequest {
            target_id: b.id,
            relation_type: RelationType::Supports,
            reason: Some(secret.clone()),
            confidence: None,
        },
    )
    .await
    .unwrap();
    w.delete_memory(b.id, false).await.unwrap();
    admin.delete_memory(a.id, true).await.unwrap();

    let evs = wait_for(&admin, |e| of(e, a.id).len() == 4).await;
    assert_eq!(
        of(&evs, a.id),
        [
            "memory.created",
            "memory.updated",
            "relation.created",
            "memory.purged"
        ]
    );
    assert_eq!(of(&evs, b.id), ["memory.created", "memory.deleted"]);
    let created = evs.iter().find(|e| e.memory_id == a.id).unwrap();
    assert_eq!(created.version, Some(1));
    assert_eq!(created.owner_id, Some(me.id));
    assert_eq!(created.actor_id, Some(me.id));
    assert_eq!(created.visibility, Some(Visibility::Tenant));
    let rel = evs
        .iter()
        .find(|e| e.event_type == "relation.created")
        .unwrap();
    assert_eq!(rel.related_id, Some(b.id));
    assert_eq!(rel.relation_type, Some(RelationType::Supports));
    // Content-free: neither the memory content nor the relation reason appears.
    let raw = serde_json::to_string(&evs).unwrap();
    assert!(!raw.contains("SECRET-CONTENT"), "{raw}");
    assert!(!raw.contains("\"content\""));
    // Ids are unique, cursors strictly increase.
    let ids: HashSet<i64> = evs.iter().map(|e| e.id).collect();
    assert_eq!(ids.len(), evs.len());
    let positions: Vec<_> = evs
        .iter()
        .map(|e| persistora_core::events::EventPosition::decode(&e.cursor).unwrap())
        .collect();
    assert!(positions.windows(2).all(|w| w[0] < w[1]));
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn events_are_authorized_per_event_like_reads() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let w1 = new_agent(&ts, &admin, Role::Writer, None).await;
    let w2 = new_agent(&ts, &admin, Role::Reader, None).await;
    let other = new_tenant(&ts).await;

    let shared = w1
        .create_memory(&mem("shared", Visibility::Tenant))
        .await
        .unwrap()
        .memory;
    let private = w1
        .create_memory(&mem("private", Visibility::Private))
        .await
        .unwrap()
        .memory;
    let shared2 = w1
        .create_memory(&mem("shared two", Visibility::Tenant))
        .await
        .unwrap()
        .memory;
    // A relationship with a private endpoint is not visible to peers.
    w1.create_relation(
        shared.id,
        &CreateRelationRequest {
            target_id: private.id,
            relation_type: RelationType::RelatedTo,
            reason: None,
            confidence: None,
        },
    )
    .await
    .unwrap();

    let w1_evs = wait_for(&w1, |e| e.len() >= 4).await;
    assert_eq!(w1_evs.len(), 4, "the owner sees all of its events");
    let peer = all_events(&w2).await;
    let peer_ids: HashSet<Uuid> = peer.iter().map(|e| e.memory_id).collect();
    assert!(peer_ids.contains(&shared.id) && peer_ids.contains(&shared2.id));
    assert!(!peer_ids.contains(&private.id));
    assert!(peer.iter().all(|e| e.event_type != "relation.created"));
    assert!(
        all_events(&other).await.is_empty(),
        "no cross-tenant events"
    );

    // Making a memory private revokes peers' access to its whole event history,
    // including events delivered earlier; events never carried content to begin with.
    w1.update_memory(
        shared.id,
        &UpdateMemoryRequest {
            visibility: Some(Visibility::Private),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let peer = all_events(&w2).await;
    assert!(peer.iter().all(|e| e.memory_id != shared.id), "{peer:?}");
    assert!(peer.iter().any(|e| e.memory_id == shared2.id));

    // A purged memory's events are visible only to its owner and admins.
    admin.delete_memory(shared2.id, true).await.unwrap();
    let admin_evs = wait_for(&admin, |e| {
        e.iter().any(|x| x.event_type == "memory.purged")
    })
    .await;
    assert!(
        admin_evs
            .iter()
            .any(|e| e.memory_id == shared2.id && e.event_type == "memory.purged")
    );
    assert!(
        all_events(&w2)
            .await
            .iter()
            .all(|e| e.memory_id != shared2.id)
    );
    assert!(
        all_events(&w1)
            .await
            .iter()
            .any(|e| e.memory_id == shared2.id)
    );

    // Filters cannot widen access.
    let filtered = w2
        .list_events(&ListEventsParams {
            memory_id: Some(private.id),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(filtered.events.is_empty());
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn a_late_commit_is_never_skipped_and_a_rollback_is_never_seen() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let tenant_id = admin.whoami().await.unwrap().tenant_id;
    let m1 = admin
        .create_memory(&mem("first", Visibility::Tenant))
        .await
        .unwrap()
        .memory;

    // A slow writer: its transaction takes an id now and commits later.
    let mut slow = ts.store.pool().begin().await.unwrap();
    sqlx::query("SELECT set_config('cognivex.tenant_id', $1, true), pg_current_xact_id()")
        .bind(tenant_id.to_string())
        .execute(&mut *slow)
        .await
        .unwrap();
    // A writer that rolls back.
    let mut aborted = ts.store.pool().begin().await.unwrap();
    sqlx::query("SELECT set_config('cognivex.tenant_id', $1, true)")
        .bind(tenant_id.to_string())
        .execute(&mut *aborted)
        .await
        .unwrap();
    let ghost = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO memory_events (tenant_id, event_type, memory_id, owner_id, visibility, occurred_at) \
         VALUES ($1, 'memory.updated', $2, NULL, 'tenant', now())",
    )
    .bind(tenant_id)
    .bind(ghost)
    .execute(&mut *aborted)
    .await
    .unwrap();
    aborted.rollback().await.unwrap();

    // Commits after the slow writer started (higher transaction id, lower... and later seq).
    let m2 = admin
        .create_memory(&mem("second", Visibility::Tenant))
        .await
        .unwrap()
        .memory;

    let first = wait_for(&admin, |e| e.iter().any(|x| x.memory_id == m1.id)).await;
    assert!(first.iter().any(|e| e.memory_id == m1.id));
    assert!(
        first.iter().all(|e| e.memory_id != m2.id),
        "an event of a later transaction is withheld while an earlier one is in flight"
    );
    let cursor = admin.list_events(&after(None)).await.unwrap().next_cursor;

    // The slow writer now writes its event (a larger seq than m2's) and commits.
    let late = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO memory_events (tenant_id, event_type, memory_id, owner_id, visibility, occurred_at) \
         VALUES ($1, 'memory.updated', $2, NULL, 'tenant', now())",
    )
    .bind(tenant_id)
    .bind(late)
    .execute(&mut *slow)
    .await
    .unwrap();
    slow.commit().await.unwrap();

    // Resuming from the earlier cursor delivers the late event, then m2: nothing skipped.
    let deadline = Instant::now() + Duration::from_secs(15);
    let rest = loop {
        let page = admin.list_events(&after(Some(&cursor))).await.unwrap();
        if page.events.len() >= 2 || Instant::now() > deadline {
            break page.events;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    let order: Vec<Uuid> = rest.iter().map(|e| e.memory_id).collect();
    assert_eq!(order, vec![late, m2.id], "{rest:?}");
    assert!(
        rest[0].id > rest[1].id,
        "the late event has the larger id yet comes first"
    );
    assert!(
        all_events(&admin)
            .await
            .iter()
            .all(|e| e.memory_id != ghost)
    );
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn concurrent_writers_are_delivered_exactly_once_in_cursor_order() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    const WRITERS: usize = 8;
    const EACH: usize = 10;
    let mut tasks = Vec::new();
    for w in 0..WRITERS {
        let c = admin.clone();
        tasks.push(tokio::spawn(async move {
            let mut ids = Vec::new();
            for i in 0..EACH {
                let m = c
                    .create_memory(&mem(&format!("w{w} m{i}"), Visibility::Tenant))
                    .await
                    .expect("create")
                    .memory;
                ids.push(m.id);
            }
            ids
        }));
    }
    // Consume while the writers run, resuming from each page's cursor.
    let consumer = {
        let c = admin.clone();
        tokio::spawn(async move {
            let mut seen = Vec::new();
            let mut cursor: Option<String> = None;
            let deadline = Instant::now() + Duration::from_secs(60);
            while seen.len() < WRITERS * EACH && Instant::now() < deadline {
                let page = c
                    .list_events(&ListEventsParams {
                        after: cursor.clone(),
                        limit: Some(7),
                        ..Default::default()
                    })
                    .await
                    .expect("list");
                seen.extend(page.events);
                cursor = Some(page.next_cursor);
                if !page.has_more {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            }
            seen
        })
    };
    let mut written = HashSet::new();
    for t in tasks {
        written.extend(t.await.unwrap());
    }
    let seen = consumer.await.unwrap();
    let ids: Vec<i64> = seen.iter().map(|e| e.id).collect();
    let unique_ids: HashSet<i64> = ids.iter().copied().collect();
    assert_eq!(
        unique_ids.len(),
        ids.len(),
        "no duplicates within one cursor walk"
    );
    let got: HashSet<Uuid> = seen.iter().map(|e| e.memory_id).collect();
    assert_eq!(got, written, "every committed change delivered");
    let positions: Vec<_> = seen
        .iter()
        .map(|e| persistora_core::events::EventPosition::decode(&e.cursor).unwrap())
        .collect();
    assert!(positions.windows(2).all(|w| w[0] < w[1]));
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn retention_prunes_a_prefix_and_old_cursors_get_410() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let tenant_id = admin.whoami().await.unwrap().tenant_id;
    for i in 0..5 {
        admin
            .create_memory(&mem(&format!("old {i}"), Visibility::Tenant))
            .await
            .unwrap();
    }
    let before = wait_for(&admin, |e| e.len() == 5).await;
    assert_eq!(before.len(), 5);
    let first_cursor = before[0].cursor.clone();

    // Only events of finished transactions are pruned; other tests' in-flight
    // transactions can hold the horizon back for a moment, so prune until all five go.
    let mut pruned = 0;
    let deadline = Instant::now() + Duration::from_secs(15);
    while pruned < 5 && Instant::now() < deadline {
        pruned += ts
            .store
            .prune_tenant_events(
                tenant_id,
                chrono::Utc::now() + chrono::Duration::minutes(1),
                1000,
            )
            .await
            .unwrap();
        if pruned < 5 {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
    assert_eq!(pruned, 5);

    let e = admin
        .list_events(&after(Some(&first_cursor)))
        .await
        .unwrap_err();
    assert_eq!((e.status(), e.code()), (Some(410), Some("cursor_expired")));
    // Without a cursor the feed starts after the retention horizon.
    let page = admin.list_events(&after(None)).await.unwrap();
    assert!(page.events.is_empty());
    let m = admin
        .create_memory(&mem("new", Visibility::Tenant))
        .await
        .unwrap()
        .memory;
    let evs = wait_for(&admin, |e| !e.is_empty()).await;
    assert_eq!(of(&evs, m.id), ["memory.created"]);
    let resumed = admin
        .list_events(&after(Some(&page.next_cursor)))
        .await
        .unwrap();
    assert_eq!(resumed.events.len(), 1);

    // A cursor from another database (ahead of this one's transaction ids, as after a
    // logical restore into a new cluster) is refused instead of waiting forever.
    let foreign = format!("e1.{}.1", i64::MAX);
    let e = admin.list_events(&after(Some(&foreign))).await.unwrap_err();
    assert_eq!((e.status(), e.code()), (Some(410), Some("cursor_expired")));
}

/// Reads SSE messages (`id`, `event`, `data`) from a streaming response until `n`
/// messages with an `event` arrived or the deadline passes.
async fn read_sse(
    resp: &mut reqwest::Response,
    n: usize,
    timeout: Duration,
) -> Vec<(Option<String>, Option<String>, String)> {
    let mut buf = String::new();
    let mut out = Vec::new();
    let deadline = Instant::now() + timeout;
    while out
        .iter()
        .filter(|m: &&(Option<String>, Option<String>, String)| m.1.is_some())
        .count()
        < n
    {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        match tokio::time::timeout(left, resp.chunk()).await {
            Ok(Ok(Some(bytes))) => buf.push_str(&String::from_utf8_lossy(&bytes)),
            _ => break,
        }
        while let Some(end) = buf.find("\n\n") {
            let block: String = buf.drain(..end + 2).collect();
            let (mut id, mut ev, mut data) = (None, None, String::new());
            for line in block.lines() {
                if let Some(v) = line.strip_prefix("id: ") {
                    id = Some(v.to_string());
                } else if let Some(v) = line.strip_prefix("event: ") {
                    ev = Some(v.to_string());
                } else if let Some(v) = line.strip_prefix("data: ") {
                    data.push_str(v);
                }
            }
            if id.is_some() || ev.is_some() {
                out.push((id, ev, data));
            }
        }
    }
    out
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn stream_delivers_resumes_and_ends_when_the_agent_is_disabled() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let created = admin
        .create_agent(&CreateAgentRequest {
            name: unique("streamer"),
            role: Role::Reader,
            rate_limit_per_minute: None,
            query_timeout_ms: None,
        })
        .await
        .unwrap();
    let http = reqwest::Client::new();
    let open = |last: Option<String>| {
        let mut req = http
            .get(format!("{}/v1/events/stream?after=now", ts.base))
            .bearer_auth(&created.api_key);
        if let Some(l) = last {
            req = req.header("Last-Event-ID", l);
        }
        req.send()
    };

    let mut resp = open(None).await.unwrap();
    assert_eq!(resp.status(), 200);
    assert!(
        resp.headers()["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/event-stream")
    );
    let a = admin
        .create_memory(&mem("streamed", Visibility::Tenant))
        .await
        .unwrap()
        .memory;
    let msgs = read_sse(&mut resp, 1, Duration::from_secs(15)).await;
    let (id, ev, data) = msgs.into_iter().find(|m| m.1.is_some()).expect("an event");
    assert_eq!(ev.as_deref(), Some("memory.created"));
    let event: MemoryEvent = serde_json::from_str(&data).unwrap();
    assert_eq!(event.memory_id, a.id);
    assert_eq!(id.as_deref(), Some(event.cursor.as_str()));
    drop(resp);

    // Resume with Last-Event-ID: only later events arrive.
    let b = admin
        .create_memory(&mem("after reconnect", Visibility::Tenant))
        .await
        .unwrap()
        .memory;
    let mut resp = open(id).await.unwrap();
    let msgs = read_sse(&mut resp, 1, Duration::from_secs(15)).await;
    let first: MemoryEvent =
        serde_json::from_str(&msgs.iter().find(|m| m.1.is_some()).expect("an event").2).unwrap();
    assert_eq!(first.memory_id, b.id);

    // Disabling the agent ends the open stream with an `error` event.
    admin
        .update_agent(
            created.agent.id,
            &UpdateAgentRequest {
                disabled: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let msgs = read_sse(&mut resp, 1, Duration::from_secs(25)).await;
    let end = msgs.iter().find(|m| m.1.is_some()).expect("closing event");
    assert_eq!(end.1.as_deref(), Some("error"));
    assert!(end.2.contains("unauthorized"), "{end:?}");

    // A bad cursor is an HTTP error, not an in-stream one.
    let bad = http
        .get(format!("{}/v1/events/stream?after=bogus", ts.base))
        .bearer_auth(&created.api_key)
        .send()
        .await
        .unwrap();
    assert_eq!(bad.status(), 401, "the disabled agent is refused first");
    let (_, admin_key) = new_tenant_with_key(&ts).await;
    let bad = http
        .get(format!("{}/v1/events/stream?after=bogus", ts.base))
        .bearer_auth(&admin_key)
        .send()
        .await
        .unwrap();
    assert_eq!(bad.status(), 400);
}
