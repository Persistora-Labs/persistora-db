# Query Engine: Hybrid Retrieval

Code: `crates/cognivex-storage/src/search.rs` (candidate generation) and
`crates/cognivex-core/src/ranking.rs` (fusion). Decision record:
[ADR 0005](adr/0005-deterministic-hybrid-ranking.md).

## 1. Pipeline

```
SearchRequest ─validate─► resolve embedding (client-supplied, or server embedder on `query`)
  │
  ├─ keyword channel   (if query)      top-k by ts_rank_cd(search_tsv, any-term query)
  ├─ vector channel    (if embedding)  top-k by cosine distance, same dim [+ same model]
  └─ filter channel    (neither)       newest k by created_at
        ▼ union of ids (BTreeMap → deterministic order)
  load full rows with the same filters ─► rank() in Rust ─► take(limit) ─► audit ─► response
```

All channels apply the same filter set: tenant, liveness (not deleted, not expired — or
the `as_of` version predicate), visibility (non-admins see own + `tenant` memories),
and the request filters (`memory_types`, `agent_ids`, `user_id`, `source`, `metadata @>`,
`min_importance`, `min_confidence`, `created_*`, `occurred_*`, `valid_at`).

**Candidate depth:** `k = clamp(limit × 4, 50, 400)` per channel; `limit` ≤ 100 (default 10).

## 2. Signals (each normalized to [0, 1])

| Signal | Definition |
|---|---|
| keyword | `ts_rank_cd / max(ts_rank_cd over candidates)`; 0 if not matched by keyword |
| vector | `clamp(1 − cosine_distance, 0, 1)`; 0 if not in the vector channel |
| recency | `0.5 ^ (age_hours / half_life)`, age from `occurred_at` else `created_at`, reference = DB `clock_timestamp()` or `as_of`; default half-life 168 h |
| importance, confidence | stored values |

Signals for an absent query modality are excluded (their weight is not counted).

## 3. Fusion

Default weights: keyword 0.35, vector 0.45, recency 0.10, importance 0.07, confidence 0.03
(each overridable, 0..100).

**Weighted** (default):
`score = Σ wᵢ·sᵢ / Σ wᵢ` over active signals.

**RRF** (`"fusion": "rrf"`): `rrf = Σ_channels 1/(60 + rank_c)`, normalized by its
maximum `channels/(60+1)`, then
`score = ((w_kw + w_vec)·rrf + w_rec·rec + w_imp·imp + w_conf·conf) / Σ w`.

Scores are always in [0, 1] (property-tested). Each hit returns a `breakdown` with every
component so results are explainable.

**Total order:** score desc, then `created_at` desc, then `id` asc — identical inputs
give identical output order (permutation-invariance is property-tested).

## 4. Point-in-time search

With `as_of`, all channels and the row load run against `memory_versions` with
`recorded_at <= as_of < superseded_at`, live change kinds only, and expiry evaluated at
`as_of`. Keyword uses `to_tsvector` computed on the fly and vectors are compared exactly
(no indexes on history) — cost grows with the tenant's history size.

## 5. Known limitations

- **Filtered ANN recall.** HNSW is searched first and filters applied after; with
  selective filters (one agent among many) pgvector may return fewer than k candidates.
  `hnsw.iterative_scan = relaxed_order` (pgvector ≥0.8) continues scanning but is bounded
  by pgvector's scan limits. Recall under filters has not yet been measured
  (see [BENCHMARKS.md](BENCHMARKS.md); problem P1 in [COMPETITIVE_ANALYSIS.md](COMPETITIVE_ANALYSIS.md)).
- **Filter-only retrieval** considers only the newest 400 matching memories, so an old
  but important memory can be missed when the filter matches more than 400 rows.
- Keyword normalization is relative to the candidate set, so keyword scores are not
  comparable across queries.
- If a client supplies an embedding without `embedding_model`, vectors of different
  models with the same dimension are compared — meaningless similarities. Always pass
  `embedding_model`.
- The keyword channel matches documents containing ANY query term (lexemes from
  `plainto_tsquery`, OR-combined) and ranks them by `ts_rank_cd`, so documents covering
  more terms rank higher. No operator syntax (quotes, `-negation`, `OR`) is supported;
  user text is never parsed as `tsquery` syntax.
- Keyword search uses the `english` text-search configuration only.
