//! The SQL read interface (`POST /v1/query`) against a real database: every virtual
//! table returns only what the caller may read (tenant, visibility, liveness,
//! historical visibility, relationship endpoints, segment parents, own agent / audit
//! rows), refused statements never reach PostgreSQL, values are bound, ordering is
//! total and pagination is stable. Database-backed (PostgreSQL + pgvector).

use persistora_client::Client;
use persistora_core::api::*;
use persistora_core::segmentation::{SegmentationConfig, SegmentationStrategy};
use persistora_core::{Fact, MemoryType, RelationType, Role, Visibility};
use persistora_tests::*;
use serde_json::{Value, json};
use std::collections::HashSet;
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

async fn q(c: &Client, sql: &str, params: Vec<Value>) -> QueryResponse {
    c.query(sql, params)
        .await
        .unwrap_or_else(|e| panic!("{sql}: {e}"))
}

/// The first column of every row, as strings.
fn col0(r: &QueryResponse) -> Vec<String> {
    r.rows
        .iter()
        .map(|row| match &row[0] {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        })
        .collect()
}

fn ids(r: &QueryResponse) -> HashSet<Uuid> {
    col0(r).iter().map(|s| s.parse().expect("uuid")).collect()
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn memories_follow_tenant_visibility_and_liveness() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let w1 = new_agent(&ts, &admin, Role::Writer, None).await;
    let w2 = new_agent(&ts, &admin, Role::Writer, None).await;
    let other_tenant = new_tenant(&ts).await;
    let tag = unique("q");

    let private = w1
        .create_memory(&mem(&format!("{tag} private"), Visibility::Private))
        .await
        .unwrap()
        .memory;
    let shared = w1
        .create_memory(&mem(&format!("{tag} shared"), Visibility::Tenant))
        .await
        .unwrap()
        .memory;
    let deleted = w1
        .create_memory(&mem(&format!("{tag} deleted"), Visibility::Tenant))
        .await
        .unwrap()
        .memory;
    w1.delete_memory(deleted.id, false).await.unwrap();
    let mut expiring = mem(&format!("{tag} expired"), Visibility::Tenant);
    expiring.expires_at = Some(chrono::Utc::now() + chrono::Duration::milliseconds(300));
    let expired = w1.create_memory(&expiring).await.unwrap().memory;
    tokio::time::sleep(std::time::Duration::from_millis(600)).await;

    let sql = "SELECT id FROM memories WHERE content LIKE $1";
    let pat = json!(format!("{tag}%"));
    assert_eq!(
        ids(&q(&w1, sql, vec![pat.clone()]).await),
        HashSet::from([private.id, shared.id])
    );
    assert_eq!(
        ids(&q(&admin, sql, vec![pat.clone()]).await),
        HashSet::from([private.id, shared.id])
    );
    assert_eq!(
        ids(&q(&w2, sql, vec![pat.clone()]).await),
        HashSet::from([shared.id])
    );
    assert!(
        q(&other_tenant, sql, vec![pat.clone()])
            .await
            .rows
            .is_empty()
    );

    // Asking for the hidden rows by id does not reveal them either.
    for hidden in [private.id, deleted.id, expired.id] {
        let r = q(
            &w2,
            "SELECT id, content FROM memories WHERE id = $1",
            vec![json!(hidden)],
        )
        .await;
        assert!(r.rows.is_empty(), "{hidden} leaked to a peer");
    }
    let r = q(
        &other_tenant,
        "SELECT count(*) FROM memories WHERE id = $1",
        vec![json!(shared.id)],
    )
    .await;
    assert_eq!(r.rows, vec![vec![json!(0)]], "cross-tenant count must be 0");

    // Aggregates count only readable rows.
    let r = q(
        &w2,
        "SELECT visibility, count(*) FROM memories WHERE content LIKE $1 GROUP BY visibility",
        vec![pat],
    )
    .await;
    assert_eq!(r.rows, vec![vec![json!("tenant"), json!(1)]]);
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn the_documented_example_returns_typed_columns() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let entity = unique("customer");
    for (value, conf) in [("monthly", 0.6_f32), ("annual", 0.9_f32)] {
        let mut m = mem(
            &format!("{entity} prefers {value} billing"),
            Visibility::Tenant,
        );
        m.fact = Some(Fact {
            entity: entity.clone(),
            attribute: "billing_preference".into(),
            value: value.into(),
        });
        m.confidence = Some(conf);
        admin.create_memory(&m).await.unwrap();
    }
    let r = q(
        &admin,
        "SELECT content, confidence, valid_from FROM memories
         WHERE entity = $1 AND attribute = 'billing_preference'
         ORDER BY valid_from DESC LIMIT 10;",
        vec![json!(entity)],
    )
    .await;
    assert_eq!(r.table, persistora_core::query::Table::Memories);
    let types: Vec<_> = r.columns.iter().map(|c| (c.name.as_str(), c.ty)).collect();
    use persistora_core::query::ColType;
    assert_eq!(
        types,
        [
            ("content", ColType::Text),
            ("confidence", ColType::Float),
            ("valid_from", ColType::Timestamp)
        ]
    );
    assert_eq!(r.row_count, 2);
    // Newest valid_from first; REAL values read back as written.
    assert!(
        r.rows[0][0].as_str().unwrap().contains("annual"),
        "{:?}",
        r.rows
    );
    assert_eq!(r.rows[0][1], json!(0.9));
    assert_eq!(r.rows[1][1], json!(0.6));
    assert!(
        r.rows[0][2]
            .as_str()
            .unwrap()
            .parse::<chrono::DateTime<chrono::Utc>>()
            .is_ok()
    );
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn history_follows_can_read_version_and_revocation() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let owner = new_agent(&ts, &admin, Role::Writer, None).await;
    let peer = new_agent(&ts, &admin, Role::Writer, None).await;
    let m = owner
        .create_memory(&mem(&unique("secret draft"), Visibility::Private))
        .await
        .unwrap()
        .memory;
    // v2: published to the tenant with new content.
    owner
        .update_memory(
            m.id,
            &UpdateMemoryRequest {
                content: Some(unique("published")),
                visibility: Some(Visibility::Tenant),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let sql = "SELECT version, visibility, content FROM memory_versions WHERE memory_id = $1 ORDER BY version";
    let versions = |r: &QueryResponse| {
        r.rows
            .iter()
            .map(|row| row[0].as_i64().unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(versions(&q(&owner, sql, vec![json!(m.id)]).await), [1, 2]);
    assert_eq!(versions(&q(&admin, sql, vec![json!(m.id)]).await), [1, 2]);
    // The version recorded while private is never disclosed to a peer.
    let peer_view = q(&peer, sql, vec![json!(m.id)]).await;
    assert_eq!(versions(&peer_view), [2]);
    assert!(
        !peer_view
            .rows
            .iter()
            .any(|r| r[2].as_str().unwrap().contains("secret draft"))
    );

    // v3: private again; the peer loses the whole history (no restored access).
    owner
        .update_memory(
            m.id,
            &UpdateMemoryRequest {
                visibility: Some(Visibility::Private),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert!(q(&peer, sql, vec![json!(m.id)]).await.rows.is_empty());
    assert_eq!(
        versions(&q(&owner, sql, vec![json!(m.id)]).await),
        [1, 2, 3]
    );

    // Transaction-time "as of": the version that was current at a recorded instant.
    let first = q(
        &owner,
        "SELECT recorded_at FROM memory_versions WHERE memory_id = $1 AND version = 1",
        vec![json!(m.id)],
    )
    .await;
    let at = first.rows[0][0].clone();
    let r = q(
        &owner,
        "SELECT version FROM memory_versions WHERE memory_id = $1 AND recorded_at <= $2 AND (superseded_at IS NULL OR superseded_at > $2)",
        vec![json!(m.id), at],
    );
    // `$2` is used twice: the same value is bound for each use.
    assert_eq!(versions(&r.await), [1]);
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn relationships_segments_agents_and_audit_are_scoped() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let w1 = new_agent(&ts, &admin, Role::Writer, None).await;
    let w2 = new_agent(&ts, &admin, Role::Writer, None).await;
    let reader = new_agent(&ts, &admin, Role::Reader, None).await;
    let w1_id = w1.whoami().await.unwrap().id;
    let reader_id = reader.whoami().await.unwrap().id;

    // An edge from a shared memory to w1's private memory: invisible to peers.
    let shared = w1
        .create_memory(&mem(&unique("shared"), Visibility::Tenant))
        .await
        .unwrap()
        .memory;
    let private = w1
        .create_memory(&mem(&unique("private"), Visibility::Private))
        .await
        .unwrap()
        .memory;
    let shared2 = w1
        .create_memory(&mem(&unique("shared2"), Visibility::Tenant))
        .await
        .unwrap()
        .memory;
    for target in [private.id, shared2.id] {
        w1.create_relation(
            shared.id,
            &CreateRelationRequest {
                target_id: target,
                relation_type: RelationType::RelatedTo,
                reason: None,
                confidence: None,
            },
        )
        .await
        .unwrap();
    }
    let sql = "SELECT target_id FROM memory_relationships WHERE source_id = $1";
    assert_eq!(
        ids(&q(&w1, sql, vec![json!(shared.id)]).await),
        HashSet::from([private.id, shared2.id])
    );
    assert_eq!(
        ids(&q(&w2, sql, vec![json!(shared.id)]).await),
        HashSet::from([shared2.id])
    );

    // Segments: only through a readable parent, only current ones.
    let mut seg = mem(
        "The first sentence is long enough to fill most of a sixteen token segment.          The second sentence is also long enough to need a segment of its own here.          The third sentence closes the memory with yet another long clause of text.",
        Visibility::Private,
    );
    seg.segmentation = Some(SegmentationConfig {
        strategy: SegmentationStrategy::Sentence,
        max_tokens: Some(16),
        overlap_tokens: None,
    });
    let parent = w1.create_memory(&seg).await.unwrap().memory;
    let listed = w1.list_segments(parent.id).await.unwrap().segments.len();
    let sql = "SELECT seq, start_char, end_char, content FROM memory_segments WHERE memory_id = $1 ORDER BY seq";
    let r = q(&w1, sql, vec![json!(parent.id)]).await;
    assert_eq!(r.rows.len(), listed);
    assert!(listed > 1);
    assert!(q(&w2, sql, vec![json!(parent.id)]).await.rows.is_empty());
    // After an update re-segments the memory, old segments are not returned.
    w1.update_memory(
        parent.id,
        &UpdateMemoryRequest {
            content: Some("Only one now.".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let after = q(&w1, sql, vec![json!(parent.id)]).await;
    assert!(
        after
            .rows
            .iter()
            .all(|row| row[3].as_str().unwrap().contains("Only one now")),
        "{:?}",
        after.rows
    );

    // Agents: admins see the tenant, others only themselves.
    let all = q(&admin, "SELECT id FROM agents", vec![]).await;
    assert_eq!(all.row_count, 4);
    assert_eq!(
        ids(&q(&reader, "SELECT id FROM agents", vec![]).await),
        HashSet::from([reader_id])
    );
    let r = q(
        &reader,
        "SELECT count(*) FROM agents WHERE role = 'admin'",
        vec![],
    )
    .await;
    assert_eq!(r.rows, vec![vec![json!(0)]]);

    // Audit: own events only for non-admins; queries are audited without their text.
    let marker = unique("audit-marker");
    q(
        &w1,
        "SELECT id FROM memories WHERE content = $1",
        vec![json!(marker)],
    )
    .await;
    let mine = q(
        &w1,
        "SELECT agent_id, action FROM audit_events WHERE action = 'query.execute'",
        vec![],
    )
    .await;
    assert!(mine.row_count >= 1);
    assert!(
        mine.rows.iter().all(|row| row[0] == json!(w1_id)),
        "{:?}",
        mine.rows
    );
    let tenant_wide = q(
        &admin,
        "SELECT agent_id FROM audit_events WHERE action = 'query.execute' AND agent_id = $1",
        vec![json!(w1_id)],
    )
    .await;
    assert!(tenant_wide.row_count >= 1);
    let page = admin
        .list_audit(&ListAuditParams {
            action: Some("query.execute".into()),
            actor: Some(w1_id),
            ..Default::default()
        })
        .await
        .unwrap();
    for e in &page.events {
        let details = e.details.to_string();
        assert!(
            !details.contains(&marker),
            "audit must not contain query values: {details}"
        );
        assert!(
            !details.to_lowercase().contains("select"),
            "audit must not contain SQL: {details}"
        );
    }
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn refused_statements_and_injection_attempts_change_nothing() {
    let ts = start().await;
    let (admin, admin_key) = new_tenant_with_key(&ts).await;
    let m = admin
        .create_memory(&mem(&unique("keep me"), Visibility::Tenant))
        .await
        .unwrap()
        .memory;
    for (sql, code) in [
        ("DELETE FROM memories", "unsupported_query"),
        ("DROP TABLE memories", "unsupported_query"),
        ("UPDATE memories SET content = 'x'", "unsupported_query"),
        (
            "SELECT * FROM memories; DELETE FROM memories",
            "invalid_query",
        ),
        ("SELECT * FROM pg_catalog.pg_roles", "unsupported_query"),
        ("SELECT * FROM api_keys", "invalid_query"),
        ("SELECT pg_sleep(5) FROM memories", "unsupported_query"),
        (
            "SELECT id FROM memories WHERE content = current_setting('cognivex.tenant_id')",
            "unsupported_query",
        ),
        ("SELECT tenant_id FROM memories", "invalid_query"),
        ("SELECT id FROM memories LIMIT 5000", "invalid_query"),
    ] {
        let e = admin.query(sql, vec![]).await.expect_err(sql);
        assert_eq!(
            (e.status(), e.code()),
            (Some(400), Some(code)),
            "{sql}: {e}"
        );
    }
    // An injection payload in a parameter or a literal is just a value.
    for payload in [
        "x' OR '1'='1",
        "x'); DELETE FROM memories; --",
        "\\'; SELECT pg_sleep(5); --",
    ] {
        let r = q(
            &admin,
            "SELECT id FROM memories WHERE content = $1",
            vec![json!(payload)],
        )
        .await;
        assert!(r.rows.is_empty());
        let lit = format!(
            "SELECT id FROM memories WHERE content = '{}'",
            payload.replace('\'', "''")
        );
        assert!(q(&admin, &lit, vec![]).await.rows.is_empty());
    }
    let r = q(
        &admin,
        "SELECT id FROM memories WHERE id = $1",
        vec![json!(m.id)],
    )
    .await;
    assert_eq!(ids(&r), HashSet::from([m.id]), "data is intact");
    // Unknown fields (e.g. an attempt to pick the tenant) are rejected.
    let raw = reqwest::Client::new()
        .post(format!("{}/v1/query", ts.base))
        .bearer_auth(&admin_key)
        .json(&json!({"sql": "SELECT id FROM memories", "tenant_id": Uuid::nil()}))
        .send()
        .await
        .unwrap();
    assert_eq!(raw.status(), 400);
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn pagination_is_total_and_stable_and_now_is_the_snapshot_time() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let tag = unique("page");
    let mut created = HashSet::new();
    for i in 0..7 {
        // Same importance everywhere: the key (id) breaks every tie.
        let mut m = mem(&format!("{tag} {i}"), Visibility::Tenant);
        m.importance = Some(0.5);
        created.insert(admin.create_memory(&m).await.unwrap().memory.id);
    }
    let mut seen = Vec::new();
    let mut offset = 0;
    loop {
        let r = q(
            &admin,
            &format!("SELECT id FROM memories WHERE content LIKE $1 ORDER BY importance LIMIT 3 OFFSET {offset}"),
            vec![json!(format!("{tag}%"))],
        )
        .await;
        seen.extend(ids(&r));
        match r.next_offset {
            Some(o) => offset = o,
            None => break,
        }
    }
    assert_eq!(seen.len(), 7, "no duplicates or gaps");
    assert_eq!(seen.into_iter().collect::<HashSet<_>>(), created);

    let r = q(
        &admin,
        "SELECT count(*) FROM memories WHERE created_at <= now() AND content LIKE $1",
        vec![json!(format!("{tag}%"))],
    )
    .await;
    assert_eq!(r.rows, vec![vec![json!(7)]]);
    assert!(r.snapshot_time <= chrono::Utc::now() + chrono::Duration::seconds(5));
}
