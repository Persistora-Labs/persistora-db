//! Memory segmentation: storage, inspection, segment retrieval and segment context.
//! Segments must inherit every access and lifecycle rule of their parent memory and
//! must never surface text the parent no longer holds, whichever binary wrote it.
//! Requires PostgreSQL + pgvector (`PERSISTORA_TEST_DATABASE_URL`).

use chrono::Utc;
use persistora_client::Client;
use persistora_core::api::*;
use persistora_core::segmentation::{SegmentationConfig, SegmentationStrategy};
use persistora_core::{Fact, MemoryType, Role, Visibility};
use persistora_tests::*;
use std::collections::HashSet;
use uuid::Uuid;

fn seg(strategy: SegmentationStrategy, max: u32, overlap: u32) -> Option<SegmentationConfig> {
    Some(SegmentationConfig {
        strategy,
        max_tokens: Some(max),
        overlap_tokens: Some(overlap),
    })
}

fn segmented(content: &str, vis: Visibility) -> CreateMemoryRequest {
    CreateMemoryRequest {
        memory_type: MemoryType::Episodic,
        content: content.into(),
        visibility: Some(vis),
        segmentation: seg(SegmentationStrategy::Sentence, 16, 0),
        ..Default::default()
    }
}

fn seg_search(q: &str) -> SearchRequest {
    SearchRequest {
        query: Some(q.into()),
        granularity: Some(Granularity::Segment),
        limit: Some(50),
        ..Default::default()
    }
}

/// Every segment hit of `q` as (parent id, segment content). The test server embeds
/// queries, so this is hybrid retrieval: the vector channel also returns the nearest
/// readable segments that do not contain `q`. Empty means nothing readable at all.
async fn all_hits(c: &Client, q: &str) -> Vec<(Uuid, String)> {
    c.search(&seg_search(q))
        .await
        .unwrap()
        .results
        .into_iter()
        .map(|h| {
            let s = h.segment.expect("segment hits carry their segment");
            (h.memory.id, s.content)
        })
        .collect()
}

/// The returned segments whose text contains `q`.
async fn hits(c: &Client, q: &str) -> Vec<(Uuid, String)> {
    all_hits(c, q)
        .await
        .into_iter()
        .filter(|(_, text)| text.contains(q))
        .collect()
}

/// A long conversation whose middle turn holds `secret`.
fn conversation(secret: &str) -> String {
    format!(
        "User: I adopted a cat named Miso last spring and she loves the window.\n\
         Assistant: Congratulations! How is Miso settling in with the other pets?\n\
         User: The {secret} is stored in the blue folder on the second shelf.\n\
         Assistant: Noted, I will remember where the folder is kept for later.\n\
         User: Thanks. Also, my sister visits every second weekend of the month.\n"
    )
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn segments_are_stored_inspected_and_reassembled() {
    let ts = start().await;
    let c = new_tenant(&ts).await;
    let secret = unique("passport");
    let content = conversation(&secret);
    let m = c
        .create_memory(&CreateMemoryRequest {
            segmentation: seg(SegmentationStrategy::Turn, 32, 0),
            ..segmented(&content, Visibility::Private)
        })
        .await
        .unwrap()
        .memory;
    // The memory itself is stored whole.
    assert_eq!(m.content, content);
    let l = c.list_segments(m.id).await.unwrap();
    assert!(l.current);
    assert_eq!(l.segmentation, seg(SegmentationStrategy::Turn, 32, 0));
    assert!(l.segments.len() >= 5, "one segment per turn at least");
    // Deterministic reassembly: without overlap the segments concatenate to the content,
    // offsets are contiguous Unicode scalar offsets, seq is dense.
    let joined: String = l.segments.iter().map(|s| s.content.as_str()).collect();
    assert_eq!(joined, content);
    let chars: Vec<char> = content.chars().collect();
    let mut at = 0;
    for (i, s) in l.segments.iter().enumerate() {
        assert_eq!(s.seq as usize, i);
        assert_eq!(s.start_char as usize, at);
        let text: String = chars[s.start_char as usize..s.end_char as usize]
            .iter()
            .collect();
        assert_eq!(text, s.content);
        assert!(s.approx_tokens <= 32);
        // The test server embeds with the hash provider (384 dims).
        assert_eq!(s.embedding_dim, Some(384));
        assert!(s.embedding_model.is_some());
        at = s.end_char as usize;
    }
    // Turns start at speaker labels.
    assert!(
        l.segments
            .iter()
            .all(|s| s.content.starts_with("User:") || s.content.starts_with("Assistant:"))
    );

    // Segment retrieval returns the one turn, with its parent.
    let h = hits(&c, &secret).await;
    assert_eq!(h.len(), 1);
    assert_eq!(h[0].0, m.id);
    assert!(h[0].1.contains(&secret) && h[0].1.starts_with("User: The "));
    // Whole-memory search is unchanged and carries no segment.
    let whole = c
        .search(&SearchRequest {
            query: Some(secret.clone()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(whole.results.len(), 1);
    assert!(whole.results[0].segment.is_none());

    // An unsegmented memory has no segments and is never a segment hit.
    let plain = c
        .create_memory(&CreateMemoryRequest {
            segmentation: None,
            ..segmented(&format!("{secret} plain copy"), Visibility::Private)
        })
        .await
        .unwrap()
        .memory;
    let l = c.list_segments(plain.id).await.unwrap();
    assert!(l.current && l.segmentation.is_none() && l.segments.is_empty());
    assert!(hits(&c, &secret).await.iter().all(|(id, _)| *id == m.id));
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn segments_inherit_parent_visibility_and_tenant() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let owner = new_agent(&ts, &admin, Role::Writer, None).await;
    let peer = new_agent(&ts, &admin, Role::Writer, None).await;
    let other_tenant = new_tenant(&ts).await;
    let secret = unique("vault");
    let m = owner
        .create_memory(&segmented(&conversation(&secret), Visibility::Private))
        .await
        .unwrap()
        .memory;

    assert_eq!(hits(&owner, &secret).await.len(), 1);
    // A peer in the tenant and another tenant see nothing and get 404 (not 403).
    for c in [&peer, &other_tenant] {
        assert!(all_hits(c, &secret).await.is_empty());
        let e = c.list_segments(m.id).await.unwrap_err();
        assert_eq!(e.status(), Some(404), "{e}");
    }
    // The tenant admin reads everything in its tenant.
    assert_eq!(hits(&admin, &secret).await.len(), 1);

    // Visibility follows the parent at read time, both ways.
    owner
        .update_memory(
            m.id,
            &UpdateMemoryRequest {
                visibility: Some(Visibility::Tenant),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(hits(&peer, &secret).await.len(), 1);
    assert!(peer.list_segments(m.id).await.unwrap().current);
    assert!(all_hits(&other_tenant, &secret).await.is_empty());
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
    assert!(all_hits(&peer, &secret).await.is_empty());

    // Request filters apply to the parent (another agent's id filters the hit out).
    let me = owner.whoami().await.unwrap();
    let not_me = peer.whoami().await.unwrap();
    let filtered = |agent: Uuid| SearchRequest {
        filters: Some(SearchFilters {
            agent_ids: Some(vec![agent]),
            ..Default::default()
        }),
        ..seg_search(&secret)
    };
    let mine = owner.search(&filtered(me.id)).await.unwrap().results;
    assert_eq!(
        mine.iter()
            .filter(|h| h.segment.as_ref().unwrap().content.contains(&secret))
            .count(),
        1
    );
    assert!(mine.iter().all(|h| h.memory.agent_id == me.id));
    assert!(
        owner
            .search(&filtered(not_me.id))
            .await
            .unwrap()
            .results
            .is_empty()
    );
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn content_updates_recut_segments_and_never_return_stale_text() {
    let ts = start().await;
    let c = new_tenant(&ts).await;
    let old = unique("zebra");
    let new = unique("giraffe");
    let m = c
        .create_memory(&segmented(&conversation(&old), Visibility::Private))
        .await
        .unwrap()
        .memory;
    let before = c.list_segments(m.id).await.unwrap().segments;
    c.update_memory(
        m.id,
        &UpdateMemoryRequest {
            content: Some(conversation(&new)),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(
        hits(&c, &old).await.is_empty(),
        "stale segment text returned"
    );
    let h = hits(&c, &new).await;
    assert_eq!(h.len(), 1);
    assert!(h[0].1.contains(&new));
    let after = c.list_segments(m.id).await.unwrap();
    assert!(after.current);
    let joined: String = after.segments.iter().map(|s| s.content.as_str()).collect();
    assert_eq!(joined, conversation(&new));
    let old_ids: HashSet<Uuid> = before.iter().map(|s| s.id).collect();
    assert!(after.segments.iter().all(|s| !old_ids.contains(&s.id)));
    // The re-cut segments are embedded again (same server provider).
    assert!(after.segments.iter().all(|s| s.embedding_dim == Some(384)));

    // A metadata-only update keeps the segments as they are.
    c.update_memory(
        m.id,
        &UpdateMemoryRequest {
            metadata: Some(serde_json::json!({ "k": 1 })),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let same = c.list_segments(m.id).await.unwrap();
    assert_eq!(
        same.segments.iter().map(|s| s.id).collect::<Vec<_>>(),
        after.segments.iter().map(|s| s.id).collect::<Vec<_>>()
    );
}

/// Mixed-version rollout: a binary without segmentation support updates content with
/// its own SQL and never touches `memory_segments`. The trigger-maintained
/// `content_sha256` must make those segments stale at once, including for a
/// whitespace-only edit (which leaves the normalized `content_hash` unchanged but shifts
/// segment offsets).
#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn older_binary_content_updates_hide_stale_segments() {
    // The update statement of binaries before segmentation (unchanged since v0.2 apart
    // from columns this test does not need): content and content_hash only.
    const OLD_UPDATE: &str = "UPDATE memories SET content = $3, content_hash = $4, \
        version = version + 1, updated_at = clock_timestamp() \
        WHERE id = $1 AND tenant_id = $2";
    let ts = start().await;
    let c = new_tenant(&ts).await;
    let me = c.whoami().await.unwrap();
    let secret = unique("heron");
    let content = conversation(&secret);
    let m = c
        .create_memory(&segmented(&content, Visibility::Private))
        .await
        .unwrap()
        .memory;
    assert_eq!(hits(&c, &secret).await.len(), 1);

    let old_update = |text: String| {
        let store = ts.store.clone();
        let tenant = me.tenant_id;
        let id = m.id;
        async move {
            let mut tx = store.pool().begin().await.unwrap();
            sqlx::query("SELECT set_config('cognivex.tenant_id', $1, true)")
                .bind(tenant.to_string())
                .execute(&mut *tx)
                .await
                .unwrap();
            let hash = persistora_core::validation::content_hash(MemoryType::Episodic, &text);
            sqlx::query(OLD_UPDATE)
                .bind(id)
                .bind(tenant)
                .bind(&text)
                .bind(hash)
                .execute(&mut *tx)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
    };

    // Whitespace-only edit: same normalized hash, different offsets.
    let squeezed = content.replace("Miso last spring", "Miso  last  spring");
    assert_eq!(
        persistora_core::validation::content_hash(MemoryType::Episodic, &squeezed),
        persistora_core::validation::content_hash(MemoryType::Episodic, &content)
    );
    old_update(squeezed).await;
    let l = c.list_segments(m.id).await.unwrap();
    assert!(
        !l.current && l.segments.is_empty(),
        "stale segments exposed"
    );
    assert!(l.segmentation.is_some());
    assert!(hits(&c, &secret).await.is_empty());

    // A real content change by the older binary: the old text never comes back.
    old_update(conversation("nothing to see")).await;
    assert!(hits(&c, &secret).await.is_empty());
    // Whole-memory search sees the older binary's content as usual.
    assert!(
        c.search(&SearchRequest {
            query: Some(secret.clone()),
            ..Default::default()
        })
        .await
        .unwrap()
        .results
        .iter()
        .all(|h| !h.memory.content.contains(&secret))
    );

    // The next content update by this binary re-cuts with the stored segmentation.
    let again = unique("ibis");
    c.update_memory(
        m.id,
        &UpdateMemoryRequest {
            content: Some(conversation(&again)),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let l = c.list_segments(m.id).await.unwrap();
    assert!(l.current && !l.segments.is_empty());
    assert_eq!(hits(&c, &again).await.len(), 1);
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn delete_expiry_supersede_and_purge_reach_segments() {
    let ts = start().await;
    let c = new_tenant(&ts).await;
    let me = c.whoami().await.unwrap();

    // Soft delete.
    let deleted = unique("deleted");
    let m = c
        .create_memory(&segmented(&conversation(&deleted), Visibility::Private))
        .await
        .unwrap()
        .memory;
    c.delete_memory(m.id, false).await.unwrap();
    assert!(all_hits(&c, &deleted).await.is_empty());
    assert_eq!(c.list_segments(m.id).await.unwrap_err().status(), Some(404));

    // Expiry (no reaper needed: reads compare expires_at with the search time).
    let expiring = unique("expiring");
    let e = c
        .create_memory(&CreateMemoryRequest {
            ttl_seconds: Some(1),
            ..segmented(&conversation(&expiring), Visibility::Private)
        })
        .await
        .unwrap()
        .memory;
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    assert!(all_hits(&c, &expiring).await.is_empty());
    assert_eq!(c.list_segments(e.id).await.unwrap_err().status(), Some(404));

    // Supersession ends validity: valid-time searches and segment context exclude it.
    let topic = unique("billing");
    let fact = |v: &str| Fact {
        entity: format!("customer:{topic}"),
        attribute: "billing".into(),
        value: v.into(),
    };
    let old = c
        .create_memory(&CreateMemoryRequest {
            fact: Some(fact("monthly")),
            ..segmented(
                &format!("{topic} pays monthly. The invoice goes to the finance team."),
                Visibility::Private,
            )
        })
        .await
        .unwrap()
        .memory;
    let new = c
        .create_memory(&CreateMemoryRequest {
            fact: Some(fact("annual")),
            ..segmented(
                &format!("{topic} pays annually now. The invoice goes to procurement."),
                Visibility::Private,
            )
        })
        .await
        .unwrap()
        .memory;
    c.supersede(
        old.id,
        &SupersedeRequest {
            superseded_by: new.id,
            expected_version: None,
            reason: None,
        },
    )
    .await
    .unwrap();
    let valid_now = SearchRequest {
        filters: Some(SearchFilters {
            valid_at: Some(Utc::now()),
            ..Default::default()
        }),
        ..seg_search(&topic)
    };
    let r = c.search(&valid_now).await.unwrap();
    assert!(!r.results.is_empty());
    assert!(r.results.iter().all(|h| h.memory.id == new.id));
    let ctx = c
        .compile_context(&CompileContextRequest {
            query: Some(topic.clone()),
            max_tokens: 2000,
            granularity: Some(Granularity::Segment),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(!ctx.items.is_empty());
    assert!(ctx.items.iter().all(|i| i.memory_id == new.id));
    assert!(!ctx.context.contains("pays monthly"));

    // Purge (admin) removes the segment rows with the memory.
    let purged = unique("purged");
    let p = c
        .create_memory(&segmented(&conversation(&purged), Visibility::Private))
        .await
        .unwrap()
        .memory;
    let count = || {
        let store = ts.store.clone();
        let (tenant, id) = (me.tenant_id, p.id);
        async move {
            let mut tx = store.pool().begin().await.unwrap();
            sqlx::query("SELECT set_config('cognivex.tenant_id', $1, true)")
                .bind(tenant.to_string())
                .execute(&mut *tx)
                .await
                .unwrap();
            let n: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM memory_segments WHERE tenant_id = $1 AND memory_id = $2",
            )
            .bind(tenant)
            .bind(id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            tx.commit().await.unwrap();
            n
        }
    };
    assert!(count().await > 0);
    c.delete_memory(p.id, true).await.unwrap();
    assert_eq!(count().await, 0);
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn segment_context_merges_overlapping_segments_without_duplicate_text() {
    let ts = start().await;
    let c = new_tenant(&ts).await;
    let topic = unique("orchid");
    let sentences: Vec<String> = (0..12)
        .map(|i| format!("Fact {i} about the {topic} greenhouse is number {i}."))
        .collect();
    let content = sentences.join(" ");
    let m = c
        .create_memory(&CreateMemoryRequest {
            // ~19-token sentences: three per segment, one repeated as overlap.
            segmentation: seg(SegmentationStrategy::Sentence, 64, 24),
            ..segmented(&content, Visibility::Private)
        })
        .await
        .unwrap()
        .memory;
    let l = c.list_segments(m.id).await.unwrap();
    assert!(
        l.segments
            .windows(2)
            .any(|w| w[1].start_char < w[0].end_char),
        "the configuration overlaps segments"
    );
    let ctx = c
        .compile_context(&CompileContextRequest {
            query: Some(topic.clone()),
            max_tokens: 8000,
            candidate_limit: Some(100),
            granularity: Some(Granularity::Segment),
            ..Default::default()
        })
        .await
        .unwrap();
    // Every segment matches the topic: one merged excerpt covering the whole memory.
    assert_eq!(ctx.items.len(), 1, "{:?}", ctx.items);
    let item = &ctx.items[0];
    let ex = item
        .excerpt
        .as_ref()
        .expect("segment items carry an excerpt");
    assert_eq!(
        (ex.start_char, ex.end_char),
        (0, content.chars().count() as u32)
    );
    assert_eq!(ex.segment_ids.len(), l.segments.len());
    assert_eq!(item.content, content);
    for s in &sentences {
        assert_eq!(ctx.context.matches(s.as_str()).count(), 1, "{s} repeated");
    }
    // Whole-memory context of the same memory carries no excerpt.
    let whole = c
        .compile_context(&CompileContextRequest {
            query: Some(topic.clone()),
            max_tokens: 8000,
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(whole.items.iter().all(|i| i.excerpt.is_none()));
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn segmentation_requests_are_validated_and_batches_segment() {
    let ts = start().await;
    let c = new_tenant(&ts).await;
    let bad = c
        .create_memory(&CreateMemoryRequest {
            segmentation: seg(SegmentationStrategy::Sentence, 8, 0),
            ..segmented("Short.", Visibility::Private)
        })
        .await
        .unwrap_err();
    assert_eq!(bad.status(), Some(400));
    for req in [
        SearchRequest {
            as_of: Some(Utc::now()),
            ..seg_search("x")
        },
        SearchRequest {
            keyword_ranking: Some(KeywordRanking::Bm25),
            ..seg_search("x")
        },
        SearchRequest {
            query: None,
            ..seg_search("x")
        },
    ] {
        assert_eq!(c.search(&req).await.unwrap_err().status(), Some(400));
    }

    // Batch items segment like single creates, in the batch transaction.
    let secret = unique("batched");
    let r = c
        .create_memories_batch(&BatchCreateMemoriesRequest {
            memories: vec![
                segmented(&conversation(&secret), Visibility::Private),
                segmented("A plain short note.", Visibility::Private),
            ],
            atomic: None,
        })
        .await
        .unwrap();
    assert_eq!(r.created, 2);
    let id = r.results[0].id.unwrap();
    let l = c.list_segments(id).await.unwrap();
    assert!(l.current && l.segments.len() >= 3);
    let joined: String = l.segments.iter().map(|s| s.content.as_str()).collect();
    assert_eq!(joined, conversation(&secret));
    assert_eq!(hits(&c, &secret).await.len(), 1);
}
