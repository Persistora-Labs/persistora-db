//! Adaptive vector retrieval: exact search matches brute force, the planner picks exact
//! search for small or selective candidate sets and falls back from an under-filled
//! index scan, diagnostics count only what the caller may read, and the choice never
//! changes authorization. Database-backed (PostgreSQL + pgvector).

use chrono::Utc;
use persistora_client::Client;
use persistora_core::api::*;
use persistora_core::embedding::hash_embed;
use persistora_core::ranking::RankWeights;
use persistora_core::{MemoryType, Role, Visibility};
use persistora_storage::StoreConfig;
use persistora_tests::*;
use std::collections::HashSet;
use uuid::Uuid;

const MODEL: &str = "cognivex-hash-v1";
const WORDS: &[&str] = &[
    "postgres",
    "vector",
    "billing",
    "invoice",
    "deploy",
    "kubernetes",
    "latency",
    "memory",
    "agent",
    "customer",
    "refund",
    "schema",
    "index",
    "replica",
    "backup",
    "token",
    "context",
    "graph",
    "audit",
    "tenant",
];

/// Deterministic synthetic text number `i` (3 words, no randomness).
fn text(i: usize) -> String {
    let n = WORDS.len();
    format!(
        "{} {} {} note {i}",
        WORDS[i % n],
        WORDS[(i * 7 + 3) % n],
        WORDS[(i * 13 + 5) % n]
    )
}

fn note(content: String, vis: Visibility) -> CreateMemoryRequest {
    CreateMemoryRequest {
        memory_type: MemoryType::Semantic,
        content,
        visibility: Some(vis),
        deduplicate: Some(false),
        ..Default::default()
    }
}

async fn seed(c: &Client, from: usize, n: usize, vis: Visibility) -> Vec<Uuid> {
    let mut ids = Vec::with_capacity(n);
    for i in from..from + n {
        ids.push(
            c.create_memory(&note(text(i), vis))
                .await
                .unwrap()
                .memory
                .id,
        );
    }
    ids
}

fn vector_only() -> RankWeights {
    RankWeights {
        keyword: 0.0,
        vector: 1.0,
        recency: 0.0,
        importance: 0.0,
        confidence: 0.0,
    }
}

fn probe(strategy: Option<VectorStrategy>, limit: u32) -> SearchRequest {
    SearchRequest {
        embedding: Some(hash_embed("postgres billing latency", 384).unwrap()),
        embedding_model: Some(MODEL.into()),
        limit: Some(limit),
        weights: Some(vector_only()),
        vector_strategy: strategy,
        ..Default::default()
    }
}

fn cosine(a: &[f32], b: &[f32]) -> f64 {
    let dot: f64 = a
        .iter()
        .zip(b)
        .map(|(x, y)| f64::from(*x) * f64::from(*y))
        .sum();
    let na: f64 = a.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>().sqrt();
    let nb: f64 = b.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>().sqrt();
    if na == 0.0 || nb == 0.0 {
        0.0
    } else {
        (dot / (na * nb)).clamp(0.0, 1.0)
    }
}

fn diag(r: &SearchResponse) -> &RetrievalDiagnostics {
    r.retrieval.as_ref().expect("retrieval diagnostics")
}

fn ids(r: &SearchResponse) -> Vec<Uuid> {
    r.results.iter().map(|h| h.memory.id).collect()
}

async fn server_with_threshold(rows: u32) -> TestServer {
    let store = store_with(StoreConfig {
        max_connections: 10,
        exact_search_max_rows: rows,
        ..StoreConfig::default()
    })
    .await;
    start_with(Options {
        store: Some(store),
        ..Options::default()
    })
    .await
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn exact_search_matches_brute_force() {
    let ts = start().await;
    let c = new_tenant(&ts).await;
    let n = 80;
    let created = seed(&c, 0, n, Visibility::Private).await;
    let req = probe(Some(VectorStrategy::Exact), 10);
    let q = req.embedding.clone().unwrap();
    // Brute force over every stored memory (the server embeds the same text).
    let mut expected: Vec<(f64, Uuid)> = (0..n)
        .map(|i| (cosine(&q, &hash_embed(&text(i), 384).unwrap()), created[i]))
        .collect();
    expected.sort_by(|a, b| b.0.total_cmp(&a.0));

    let r = c.search(&req).await.unwrap();
    let d = diag(&r);
    assert_eq!(d.vector_strategy, VectorStrategy::Exact);
    assert_eq!(d.vector_path, VectorPath::Exact);
    assert_eq!(d.reason, RetrievalReason::Requested);
    assert_eq!(d.ef_search, None);
    assert_eq!(r.results.len(), 10);
    // Same similarities, in the same order: recall@10 = 1.0 against brute force.
    for (hit, (sim, _)) in r.results.iter().zip(&expected) {
        let got = hit.breakdown.vector.unwrap();
        assert!((got - sim).abs() < 1e-4, "got {got}, brute force {sim}");
    }
    // Where the brute-force similarity is not tied, the ids match too.
    let cutoff = expected[9].0;
    let strict: HashSet<Uuid> = expected
        .iter()
        .filter(|(s, _)| *s > cutoff + 1e-6)
        .map(|(_, id)| *id)
        .collect();
    let got: HashSet<Uuid> = ids(&r).into_iter().collect();
    assert!(strict.is_subset(&got));

    // Auto on this small set takes the exact path and returns the same hits; the
    // approximate path (HNSW, or a sequential scan if the planner prefers) agrees here.
    let auto = c.search(&probe(None, 10)).await.unwrap();
    assert_eq!(diag(&auto).vector_path, VectorPath::Exact);
    assert_eq!(diag(&auto).reason, RetrievalReason::SmallCandidateSet);
    assert_eq!(diag(&auto).estimated_candidates, Some(n as u32));
    assert_eq!(diag(&auto).exact_threshold, 2_000);
    assert_eq!(ids(&auto), ids(&r));
    let approx = c
        .search(&probe(Some(VectorStrategy::Approximate), 10))
        .await
        .unwrap();
    assert_eq!(diag(&approx).vector_path, VectorPath::Approximate);
    assert_eq!(diag(&approx).ef_search, Some(100));
    let overlap = ids(&approx).iter().filter(|i| got.contains(i)).count();
    assert!(
        overlap >= 9,
        "approximate recall@10 below 0.9 on 80 rows: {overlap}/10"
    );
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn diagnostics_and_paths_for_each_mode() {
    let ts = start().await;
    let c = new_tenant(&ts).await;
    seed(&c, 0, 5, Visibility::Private).await;
    // No vector query: the vector channel does not run.
    let r = c
        .search(&SearchRequest {
            filters: Some(SearchFilters {
                memory_types: Some(vec![MemoryType::Semantic]),
                ..Default::default()
            }),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(diag(&r).vector_path, VectorPath::None);
    assert_eq!(diag(&r).reason, RetrievalReason::NoVectorQuery);
    // History is always exact (no index over versions).
    let mut hist = probe(None, 5);
    hist.as_of = Some(Utc::now());
    let r = c.search(&hist).await.unwrap();
    assert_eq!(diag(&r).vector_path, VectorPath::Exact);
    assert_eq!(diag(&r).reason, RetrievalReason::History);
    // Unindexed dimension: exact.
    let r = c
        .search(&SearchRequest {
            embedding: Some(vec![0.25; 8]),
            embedding_model: Some(MODEL.into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(diag(&r).reason, RetrievalReason::UnindexedDimension);
    // ef_search is bounded and reported (never below the candidate count).
    let mut req = probe(Some(VectorStrategy::Approximate), 10);
    req.ef_search = Some(300);
    assert_eq!(diag(&c.search(&req).await.unwrap()).ef_search, Some(300));
    req.ef_search = Some(10);
    assert_eq!(diag(&c.search(&req).await.unwrap()).ef_search, Some(50));
    for bad in [0, 1001] {
        req.ef_search = Some(bad);
        assert_eq!(c.search(&req).await.unwrap_err().status(), Some(400));
    }
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn threshold_zero_always_uses_the_index() {
    let ts = server_with_threshold(0).await;
    let c = new_tenant(&ts).await;
    seed(&c, 0, 10, Visibility::Private).await;
    let r = c.search(&probe(None, 5)).await.unwrap();
    assert_eq!(diag(&r).vector_path, VectorPath::Approximate);
    assert_eq!(diag(&r).reason, RetrievalReason::ExactDisabled);
    assert_eq!(diag(&r).exact_threshold, 0);
    assert_eq!(diag(&r).estimated_candidates, None);
    // An explicit request still wins.
    let r = c
        .search(&probe(Some(VectorStrategy::Exact), 5))
        .await
        .unwrap();
    assert_eq!(diag(&r).vector_path, VectorPath::Exact);
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn large_sets_use_the_index_and_underfills_fall_back_to_exact() {
    let ts = server_with_threshold(5).await;
    let c = new_tenant(&ts).await;
    // 20 readable rows > threshold 5, but fewer than the 50 candidates the channel
    // asks for: the index scan under-fills, and exact search (cap 4 x 5 = 20) runs.
    seed(&c, 0, 20, Visibility::Private).await;
    let exact = c
        .search(&probe(Some(VectorStrategy::Exact), 5))
        .await
        .unwrap();
    let r = c.search(&probe(None, 5)).await.unwrap();
    assert_eq!(diag(&r).vector_path, VectorPath::ApproximateThenExact);
    assert_eq!(diag(&r).reason, RetrievalReason::Underfilled);
    assert_eq!(diag(&r).estimated_candidates, Some(20));
    assert_eq!(ids(&r), ids(&exact));
    // Remembered for this caller and space: the next request goes exact directly.
    let r = c.search(&probe(None, 5)).await.unwrap();
    assert_eq!(diag(&r).vector_path, VectorPath::Exact);
    assert_eq!(diag(&r).reason, RetrievalReason::RecentUnderfill);
    assert_eq!(ids(&r), ids(&exact));

    // Another tenant with more rows than the channel needs: the index result stands.
    let big = new_tenant(&ts).await;
    seed(&big, 0, 60, Visibility::Private).await;
    let r = big.search(&probe(None, 5)).await.unwrap();
    assert_eq!(diag(&r).vector_path, VectorPath::Approximate);
    // On a shared test database the HNSW scan is post-filtered by tenant and may
    // under-fill; 60 rows exceed the exact cap (20) either way, so the index stands.
    match diag(&r).reason {
        RetrievalReason::LargeCandidateSet => {
            assert_eq!(diag(&r).estimated_candidates, Some(6), "bounded: cap + 1")
        }
        RetrievalReason::UnderfilledLargeCandidateSet => {
            assert_eq!(
                diag(&r).estimated_candidates,
                Some(21),
                "bounded: 4 x cap + 1"
            )
        }
        other => panic!("unexpected reason {other:?}"),
    }
    assert!(diag(&r).ef_search.is_some());
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn selective_filters_are_estimated_and_answered_exactly() {
    let ts = server_with_threshold(5).await;
    let admin = new_tenant(&ts).await;
    let small = new_agent(&ts, &admin, Role::Writer, None).await;
    let small_id = small.whoami().await.unwrap().id;
    let mine = seed(&small, 1000, 3, Visibility::Tenant).await;
    seed(&admin, 0, 40, Visibility::Tenant).await;
    // One agent's 3 rows among 43: the filtered estimate is 3 <= 5, so exact search
    // finds all of them (an HNSW scan followed by the filter could miss them).
    let mut req = probe(None, 10);
    req.filters = Some(SearchFilters {
        agent_ids: Some(vec![small_id]),
        ..Default::default()
    });
    let r = admin.search(&req).await.unwrap();
    assert_eq!(diag(&r).vector_path, VectorPath::Exact);
    assert_eq!(diag(&r).reason, RetrievalReason::SmallCandidateSet);
    assert_eq!(diag(&r).estimated_candidates, Some(3));
    let got: HashSet<Uuid> = ids(&r).into_iter().collect();
    assert_eq!(got, mine.into_iter().collect());
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn estimates_and_results_cover_only_readable_memories() {
    let ts = start().await;
    let admin = new_tenant(&ts).await;
    let a = new_agent(&ts, &admin, Role::Writer, None).await;
    let b = new_agent(&ts, &admin, Role::Reader, None).await;
    let private = seed(&a, 0, 12, Visibility::Private).await;
    let shared = seed(&a, 100, 4, Visibility::Tenant).await;
    // Another tenant's rows are never counted either.
    let other = new_tenant(&ts).await;
    seed(&other, 200, 30, Visibility::Tenant).await;

    for strategy in [
        None,
        Some(VectorStrategy::Exact),
        Some(VectorStrategy::Approximate),
    ] {
        let r = b.search(&probe(strategy, 50)).await.unwrap();
        let got: HashSet<Uuid> = ids(&r).into_iter().collect();
        let readable: HashSet<Uuid> = shared.iter().copied().collect();
        if strategy == Some(VectorStrategy::Approximate) {
            // Approximate may miss rows, never add unreadable ones.
            assert!(got.is_subset(&readable), "{strategy:?}");
        } else {
            assert_eq!(got, readable, "{strategy:?}");
        }
        if strategy.is_none() {
            assert_eq!(diag(&r).estimated_candidates, Some(4));
        }
    }
    let r = a.search(&probe(None, 50)).await.unwrap();
    assert_eq!(diag(&r).estimated_candidates, Some(16));
    assert_eq!(r.results.len(), 16);
    let r = admin.search(&probe(None, 50)).await.unwrap();
    assert_eq!(diag(&r).estimated_candidates, Some(16));
    assert!(ids(&r).iter().any(|i| private.contains(i)));
    let r = other.search(&probe(None, 50)).await.unwrap();
    assert_eq!(diag(&r).estimated_candidates, Some(30));
    assert!(
        ids(&r)
            .iter()
            .all(|i| !private.contains(i) && !shared.contains(i))
    );
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn concurrent_adaptive_searches_agree() {
    let ts = server_with_threshold(5).await;
    let c = new_tenant(&ts).await;
    seed(&c, 0, 20, Visibility::Private).await;
    let expected = ids(&c
        .search(&probe(Some(VectorStrategy::Exact), 5))
        .await
        .unwrap());
    let mut set = tokio::task::JoinSet::new();
    for _ in 0..16 {
        let c = c.clone();
        set.spawn(async move { c.search(&probe(None, 5)).await });
    }
    while let Some(r) = set.join_next().await {
        let r = r.unwrap().unwrap();
        // Underfilled (first ones) or RecentUnderfill (later): both end in exact search.
        assert_ne!(diag(&r).vector_path, VectorPath::Approximate);
        assert_eq!(ids(&r), expected);
    }
}

/// Creates `n` memories with `metadata` (texts `from..from + n`) and returns their ids.
async fn seed_tagged(
    c: &Client,
    from: usize,
    n: usize,
    vis: Visibility,
    metadata: serde_json::Value,
) -> Vec<Uuid> {
    let mut ids = Vec::with_capacity(n);
    for i in from..from + n {
        let req = CreateMemoryRequest {
            metadata: Some(metadata.clone()),
            ..note(text(i), vis)
        };
        ids.push(c.create_memory(&req).await.unwrap().memory.id);
    }
    ids
}

/// Highly selective vector searches in a tenant full of other agents' private memories
/// and beside another tenant with the same data shape: for every caller, filter and
/// `vector_strategy`, results never include another tenant's memories or another
/// agent's private memories, exact and auto return exactly the readable set (so the
/// approximate -> exact fallback finds what the post-filtered index scan cannot), and
/// the diagnostics report the path taken with candidate counts that cover only what
/// the caller may read.
#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn selective_vector_searches_never_cross_tenants_or_private_memories() {
    // Threshold 5 (exact cap after an under-fill: 4 x 5 = 20).
    let ts = server_with_threshold(5).await;
    let admin = new_tenant(&ts).await;
    let w = new_agent(&ts, &admin, Role::Writer, Some(1_000_000)).await;
    let r = new_agent(&ts, &admin, Role::Reader, Some(1_000_000)).await;
    let o = new_agent(&ts, &admin, Role::Writer, Some(1_000_000)).await;
    let other = new_tenant(&ts).await;
    let other_writer = new_agent(&ts, &other, Role::Writer, Some(1_000_000)).await;
    let vip = serde_json::json!({ "segment": "vip" });
    let gold = serde_json::json!({ "segment": "gold" });
    let none = serde_json::json!({});

    // Tenant A. Readable for w: 10 tenant-visible + 8 own = 18; for r: 10.
    let shared_plain = seed_tagged(&admin, 0, 4, Visibility::Tenant, none.clone()).await;
    let shared_vip = seed_tagged(&admin, 10, 2, Visibility::Tenant, vip.clone()).await;
    let shared_gold = seed_tagged(&admin, 20, 4, Visibility::Tenant, gold.clone()).await;
    let w_plain = seed_tagged(&w, 30, 4, Visibility::Private, none.clone()).await;
    let w_vip = seed_tagged(&w, 40, 1, Visibility::Private, vip.clone()).await;
    let w_gold = seed_tagged(&w, 50, 3, Visibility::Private, gold.clone()).await;
    // Another agent's private memories, many matching the same filters.
    let mut o_private = seed_tagged(&o, 100, 60, Visibility::Private, none.clone()).await;
    o_private.extend(seed_tagged(&o, 200, 30, Visibility::Private, vip.clone()).await);
    o_private.extend(seed_tagged(&o, 300, 40, Visibility::Private, gold.clone()).await);
    // Tenant B: the same shape, tenant-visible, so every filter matches there too.
    let mut tenant_b = seed_tagged(&other_writer, 400, 40, Visibility::Tenant, none).await;
    tenant_b.extend(seed_tagged(&other_writer, 500, 30, Visibility::Tenant, vip.clone()).await);
    tenant_b.extend(seed_tagged(&other_writer, 600, 40, Visibility::Tenant, gold.clone()).await);
    let forbidden_a: HashSet<Uuid> = o_private.iter().chain(&tenant_b).copied().collect();

    let set = |parts: &[&Vec<Uuid>]| -> HashSet<Uuid> {
        parts.iter().flat_map(|p| p.iter().copied()).collect()
    };
    struct Case {
        filter: Option<serde_json::Value>,
        readable: HashSet<Uuid>,
        /// Expected auto path, reason and estimate on the first auto request.
        auto: (VectorPath, RetrievalReason, u32),
    }
    let under = (
        VectorPath::ApproximateThenExact,
        RetrievalReason::Underfilled,
    );
    let small = (VectorPath::Exact, RetrievalReason::SmallCandidateSet);
    let callers: Vec<(&str, &Client, Vec<Case>)> = vec![
        (
            "writer",
            &w,
            vec![
                Case {
                    filter: None,
                    readable: set(&[
                        &shared_plain,
                        &shared_vip,
                        &shared_gold,
                        &w_plain,
                        &w_vip,
                        &w_gold,
                    ]),
                    auto: (under.0, under.1, 18),
                },
                Case {
                    filter: Some(vip.clone()),
                    readable: set(&[&shared_vip, &w_vip]),
                    auto: (small.0, small.1, 3),
                },
                Case {
                    filter: Some(gold.clone()),
                    readable: set(&[&shared_gold, &w_gold]),
                    auto: (under.0, under.1, 7),
                },
            ],
        ),
        (
            "reader",
            &r,
            vec![
                Case {
                    filter: None,
                    readable: set(&[&shared_plain, &shared_vip, &shared_gold]),
                    auto: (under.0, under.1, 10),
                },
                Case {
                    filter: Some(vip.clone()),
                    readable: set(&[&shared_vip]),
                    auto: (small.0, small.1, 2),
                },
                Case {
                    filter: Some(gold.clone()),
                    readable: set(&[&shared_gold]),
                    auto: (small.0, small.1, 4),
                },
            ],
        ),
    ];
    let with_filter = |strategy: Option<VectorStrategy>, f: &Option<serde_json::Value>| {
        let mut req = probe(strategy, 50);
        req.filters = f.as_ref().map(|m| SearchFilters {
            metadata: Some(m.clone()),
            ..Default::default()
        });
        req
    };
    for (who, c, cases) in &callers {
        for case in cases {
            let what = format!("{who} {:?}", case.filter);
            // Auto first (fresh per-replica state for this caller and filter shape).
            let res = c.search(&with_filter(None, &case.filter)).await.unwrap();
            let d = diag(&res);
            assert_eq!(
                (d.vector_path, d.reason, d.estimated_candidates),
                (case.auto.0, case.auto.1, Some(case.auto.2)),
                "auto diagnostics for {what}"
            );
            let got: HashSet<Uuid> = ids(&res).into_iter().collect();
            assert_eq!(got, case.readable, "auto results for {what}");
            if case.auto.1 == RetrievalReason::Underfilled {
                // Remembered: the next auto request goes exact directly.
                let again = c.search(&with_filter(None, &case.filter)).await.unwrap();
                assert_eq!(diag(&again).reason, RetrievalReason::RecentUnderfill);
                assert_eq!(diag(&again).vector_path, VectorPath::Exact);
                let got: HashSet<Uuid> = ids(&again).into_iter().collect();
                assert_eq!(got, case.readable, "recent-underfill results for {what}");
            }
            let res = c
                .search(&with_filter(Some(VectorStrategy::Exact), &case.filter))
                .await
                .unwrap();
            assert_eq!(
                (diag(&res).vector_path, diag(&res).reason),
                (VectorPath::Exact, RetrievalReason::Requested)
            );
            let got: HashSet<Uuid> = ids(&res).into_iter().collect();
            assert_eq!(got, case.readable, "exact results for {what}");
            let res = c
                .search(&with_filter(
                    Some(VectorStrategy::Approximate),
                    &case.filter,
                ))
                .await
                .unwrap();
            assert_eq!(
                (diag(&res).vector_path, diag(&res).reason),
                (VectorPath::Approximate, RetrievalReason::Requested)
            );
            assert!(diag(&res).ef_search.is_some());
            let got: HashSet<Uuid> = ids(&res).into_iter().collect();
            assert!(
                got.is_subset(&case.readable),
                "approximate returned unreadable memories for {what}: {:?}",
                got.difference(&case.readable).collect::<Vec<_>>()
            );
            // History (as_of): exact over versions, same authorization.
            let mut hist = with_filter(None, &case.filter);
            hist.as_of = Some(Utc::now());
            let res = c.search(&hist).await.unwrap();
            assert_eq!(diag(&res).reason, RetrievalReason::History);
            let got: HashSet<Uuid> = ids(&res).into_iter().collect();
            assert_eq!(got, case.readable, "history results for {what}");
            // Keyword + vector hybrid with the same filter: still only readable rows.
            let mut hybrid = with_filter(None, &case.filter);
            hybrid.query = Some("postgres billing latency note".into());
            hybrid.weights = None;
            let res = c.search(&hybrid).await.unwrap();
            for id in ids(&res) {
                assert!(case.readable.contains(&id), "hybrid leaked {id} for {what}");
            }
            assert!(!ids(&res).iter().any(|i| forbidden_a.contains(i)));
        }
    }

    // A filtered set too large for exact search after an under-fill keeps the index
    // results: still only the caller's tenant (the admin reads every private memory).
    let res = admin
        .search(&with_filter(None, &Some(gold.clone())))
        .await
        .unwrap();
    assert_eq!(
        (diag(&res).vector_path, diag(&res).reason),
        (
            VectorPath::Approximate,
            RetrievalReason::UnderfilledLargeCandidateSet
        )
    );
    let admin_gold: HashSet<Uuid> = shared_gold
        .iter()
        .chain(&w_gold)
        .chain(&o_private[90..])
        .copied()
        .collect();
    let got: HashSet<Uuid> = ids(&res).into_iter().collect();
    assert!(
        got.is_subset(&admin_gold),
        "admin search left its tenant or filter"
    );
    // The owner of the private gold memories: its own plus tenant-visible, never w's.
    let res = o
        .search(&with_filter(
            Some(VectorStrategy::Exact),
            &Some(gold.clone()),
        ))
        .await
        .unwrap();
    let got: HashSet<Uuid> = ids(&res).into_iter().collect();
    assert!(got.is_disjoint(&w_gold.iter().copied().collect()));
    assert!(got.is_disjoint(&tenant_b.iter().copied().collect()));
    // Tenant B never sees tenant A, whatever the strategy.
    let a_all: HashSet<Uuid> = [
        &shared_plain,
        &shared_vip,
        &shared_gold,
        &w_plain,
        &w_vip,
        &w_gold,
        &o_private,
    ]
    .iter()
    .flat_map(|v| v.iter().copied())
    .collect();
    for strategy in [
        None,
        Some(VectorStrategy::Exact),
        Some(VectorStrategy::Approximate),
    ] {
        for f in [None, Some(vip.clone()), Some(gold.clone())] {
            let res = other.search(&with_filter(strategy, &f)).await.unwrap();
            assert!(
                ids(&res).iter().all(|i| !a_all.contains(i)),
                "tenant B saw tenant A ({strategy:?}, {f:?})"
            );
        }
    }
}

fn keyword_probe(q: &str, ranking: KeywordRanking) -> SearchRequest {
    SearchRequest {
        query: Some(q.into()),
        limit: Some(20),
        keyword_ranking: Some(ranking),
        // Keyword signal only, so scores do not move with the clock.
        weights: Some(RankWeights {
            keyword: 1.0,
            vector: 0.0,
            recency: 0.0,
            importance: 0.0,
            confidence: 0.0,
        }),
        ..Default::default()
    }
}

fn keyword_scores(r: &SearchResponse) -> Vec<(Uuid, f64)> {
    r.results
        .iter()
        .map(|h| (h.memory.id, h.breakdown.keyword.unwrap_or(-1.0)))
        .collect()
}

/// BM25 weighs rare terms (IDF) where cover density counts occurrences, and its document
/// frequencies come only from memories the caller can read: another agent's private
/// memories and another tenant's memories never change a caller's scores.
#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn bm25_uses_only_readable_memories_for_term_statistics() {
    // No server embedder: the keyword channel alone decides which memories match.
    let ts = start_with(Options {
        embedder: None,
        ..Default::default()
    })
    .await;
    let admin = new_tenant(&ts).await;
    let owner = new_agent(&ts, &admin, Role::Writer, None).await;
    let reader = new_agent(&ts, &admin, Role::Reader, None).await;
    let mut shared = Vec::new();
    for content in [
        "kraken sighting near the harbour",
        "invoice invoice invoice reminder",
        "invoice for the ledger",
        "invoice archive memo",
        "invoice approval flow",
        "weekly harbour report",
    ] {
        let m = owner
            .create_memory(&note(content.into(), Visibility::Tenant))
            .await
            .unwrap();
        shared.push(m.memory.id);
    }
    let q = "kraken invoice";

    // Cover density counts occurrences: the triple "invoice" wins. BM25: "kraken" is
    // rare among the readable memories, so the single kraken sighting wins.
    let cd = reader
        .search(&keyword_probe(q, KeywordRanking::CoverDensity))
        .await
        .unwrap();
    assert_eq!(ids(&cd)[0], shared[1]);
    let before = reader
        .search(&keyword_probe(q, KeywordRanking::Bm25))
        .await
        .unwrap();
    assert_eq!(ids(&before)[0], shared[0]);
    let got: HashSet<Uuid> = ids(&before).into_iter().collect();
    let expected: HashSet<Uuid> = shared[..5].iter().copied().collect();
    assert_eq!(got, expected, "same matches as cover density, other order");

    // Make "kraken" common in memories the reader cannot read.
    for i in 0..40 {
        owner
            .create_memory(&note(
                format!("kraken kraken private note {i}"),
                Visibility::Private,
            ))
            .await
            .unwrap();
    }
    let other = new_tenant(&ts).await;
    for i in 0..40 {
        other
            .create_memory(&note(format!("kraken tenant two {i}"), Visibility::Tenant))
            .await
            .unwrap();
    }
    let after = reader
        .search(&keyword_probe(q, KeywordRanking::Bm25))
        .await
        .unwrap();
    let (b, a) = (keyword_scores(&before), keyword_scores(&after));
    assert_eq!(b.len(), a.len());
    for ((ib, sb), (ia, sa)) in b.iter().zip(&a) {
        assert_eq!(ib, ia);
        assert!(
            (sb - sa).abs() < 1e-9,
            "{sb} vs {sa}: unreadable rows changed a score"
        );
    }

    // The owner reads its private notes: for it, "kraken" is now common.
    let mine = owner
        .search(&keyword_probe(q, KeywordRanking::Bm25))
        .await
        .unwrap();
    assert_ne!(ids(&mine)[0], shared[0]);

    // History search (memory_versions) supports BM25 with the same readable set.
    let hist = reader
        .search(&SearchRequest {
            as_of: Some(Utc::now()),
            ..keyword_probe(q, KeywordRanking::Bm25)
        })
        .await
        .unwrap();
    assert_eq!(ids(&hist)[0], shared[0]);
    let hist_set: HashSet<Uuid> = ids(&hist).into_iter().collect();
    assert_eq!(hist_set, expected);

    // Context compilation with BM25 candidates, utility selection and compact lines.
    let ctx = reader
        .compile_context(&CompileContextRequest {
            query: Some(q.into()),
            max_tokens: 400,
            keyword_ranking: Some(KeywordRanking::Bm25),
            selection: Some(ContextSelection::Utility),
            format: Some(ContextFormat::Compact),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(ctx.estimated_tokens <= 400);
    assert!(!ctx.items.is_empty());
    for (n, item) in ctx.items.iter().enumerate() {
        assert!(shared.contains(&item.memory_id), "only readable memories");
        let line = ctx.context.lines().nth(n + 1).unwrap();
        assert!(line.starts_with(&format!("[{}] ", n + 1)), "{line}");
    }
}

/// `(statement, generic_plans, custom_plans)` of this connection's prepared statements
/// that read `memories m` (every search channel, the estimate and the final load).
async fn memory_statement_plans(
    store: &persistora_storage::Store,
) -> std::collections::HashMap<String, (i64, i64)> {
    let rows: Vec<(String, i64, i64)> = sqlx::query_as(
        "SELECT statement, generic_plans, custom_plans FROM pg_prepared_statements \
         WHERE statement LIKE '%FROM memories m%' \
           AND statement NOT LIKE '%pg_prepared_statements%'",
    )
    .fetch_all(store.pool())
    .await
    .unwrap();
    rows.into_iter().map(|(s, g, c)| (s, (g, c))).collect()
}

/// Regression for the filtered `auto` anomaly (docs/benchmarks/SCALE_RESULTS.md: 58 ms
/// against 4.3 ms for `exact` at 100K rows). sqlx reuses prepared statements, and after
/// five executions PostgreSQL may switch a statement to a generic plan. For the bounded
/// candidate estimate (`LIMIT threshold + 1`) a generic plan can pick a sequential scan
/// that expects the LIMIT to stop it early; when the filter matches at most `threshold`
/// rows it never stops, and the whole table is read on every request.
///
/// One connection runs many filtered and unfiltered `auto`, `exact`, `approximate` and
/// BM25 searches; afterwards no statement that reads `memories` gained a generic plan,
/// and the filtered estimate was planned for its parameters on every request.
#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn search_statements_are_always_planned_for_their_parameters() {
    // A single connection, so pg_prepared_statements sees the server's statements.
    let store = tagged_store(&unique("cvx-plans"), 1).await;
    let ts = start_with(Options {
        store: Some(store.clone()),
        ..Options::default()
    })
    .await;
    let admin = new_tenant(&ts).await;
    let w = new_agent(&ts, &admin, Role::Writer, Some(1_000_000)).await;
    let wid = w.whoami().await.unwrap().id;
    let mine = seed(&w, 0, 12, Visibility::Tenant).await;
    seed(&admin, 100, 30, Visibility::Tenant).await;

    let mut filtered = probe(None, 10);
    filtered.filters = Some(SearchFilters {
        agent_ids: Some(vec![wid]),
        ..Default::default()
    });
    let bm25 = SearchRequest {
        query: Some("postgres billing latency".into()),
        keyword_ranking: Some(KeywordRanking::Bm25),
        limit: Some(10),
        ..Default::default()
    };
    let before = memory_statement_plans(&store).await;
    const ROUNDS: i64 = 12;
    for _ in 0..ROUNDS {
        let r = admin.search(&filtered).await.unwrap();
        assert_eq!(diag(&r).vector_path, VectorPath::Exact);
        assert_eq!(diag(&r).reason, RetrievalReason::SmallCandidateSet);
        assert_eq!(diag(&r).estimated_candidates, Some(12));
        // Exact over the writer's 12 memories: 10 hits, all of them the writer's.
        assert_eq!(r.results.len(), 10);
        assert!(ids(&r).iter().all(|id| mine.contains(id)));
        admin.search(&probe(None, 10)).await.unwrap();
        admin
            .search(&probe(Some(VectorStrategy::Exact), 10))
            .await
            .unwrap();
        admin
            .search(&probe(Some(VectorStrategy::Approximate), 10))
            .await
            .unwrap();
        admin.search(&bm25).await.unwrap();
    }
    let after = memory_statement_plans(&store).await;

    let mut estimate_custom = 0;
    for (stmt, (generic, custom)) in &after {
        let (g0, c0) = before.get(stmt).copied().unwrap_or((0, 0));
        assert_eq!(
            generic - g0,
            0,
            "a search statement used a generic plan: {stmt}"
        );
        if stmt.starts_with("SELECT count(*) FROM (SELECT 1 FROM memories m")
            && stmt.contains("agent_id = ANY(")
        {
            estimate_custom += custom - c0;
        }
    }
    assert!(
        estimate_custom >= ROUNDS,
        "filtered estimate custom plans: {estimate_custom} < {ROUNDS}"
    );
}

/// `PERSISTORA_READ_AUDIT_ASYNC_COMMIT` (opt-in) only changes how audited *reads* commit:
/// they run in one `REPEATABLE READ` snapshot for the caller's tenant, are still audited
/// (search, get, versions), and writes keep `synchronous_commit = on`. With the default
/// configuration reads commit synchronously too.
#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn async_read_audit_keeps_reads_audited_and_writes_synchronous() {
    let store = store_with(StoreConfig {
        max_connections: 4,
        read_audit_async_commit: true,
        ..StoreConfig::default()
    })
    .await;
    let ts = start_with(Options {
        store: Some(store.clone()),
        ..Options::default()
    })
    .await;
    let (c, key) = new_tenant_with_key(&ts).await;
    let principal = store
        .principal_for_key_hash(&persistora_auth::hash_key(&key))
        .await
        .expect("lookup")
        .expect("principal");

    let (iso, sync, plans, tenant) = store
        .transaction_settings(&principal, true)
        .await
        .expect("read settings");
    assert_eq!(iso, "repeatable read");
    assert_eq!(sync, "off", "opted-in reads commit asynchronously");
    assert_ne!(
        plans, "force_custom_plan",
        "only search forces custom plans"
    );
    assert_eq!(tenant, principal.tenant_id.to_string());
    let (iso, sync, _, tenant) = store
        .transaction_settings(&principal, false)
        .await
        .expect("write settings");
    assert_eq!(iso, "read committed");
    assert_eq!(
        sync, "on",
        "writes and their audit rows always commit synchronously"
    );
    assert_eq!(tenant, principal.tenant_id.to_string());

    // Reads are still audited, atomically with the read.
    let m = c
        .create_memory(&note("async read audit probe".into(), Visibility::Private))
        .await
        .expect("create")
        .memory;
    c.get_memory(m.id, None, false).await.expect("get");
    c.list_versions(m.id, None, None).await.expect("versions");
    let hits = c
        .search(&SearchRequest {
            query: Some("probe".into()),
            ..SearchRequest::default()
        })
        .await
        .expect("search");
    assert_eq!(hits.results.len(), 1);
    for action in ["memory.read", "memory.search", "memory.versions"] {
        let events = c
            .list_audit(&ListAuditParams {
                action: Some(action.into()),
                ..ListAuditParams::default()
            })
            .await
            .expect("audit");
        assert_eq!(events.events.len(), 1, "{action} is audited");
    }

    // The default stays synchronous.
    let default_store = store_with(StoreConfig::default()).await;
    let (_, sync, _, _) = default_store
        .transaction_settings(&principal, true)
        .await
        .expect("default read settings");
    assert_eq!(sync, "on");
}
