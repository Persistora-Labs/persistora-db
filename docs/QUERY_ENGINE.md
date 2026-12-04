# Query Engine: Hybrid Retrieval

Code: `crates/persistora-storage/src/search.rs` (candidate generation) and
`crates/persistora-core/src/ranking.rs` (fusion). Decision record:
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

### Keyword ranking (`keyword_ranking`)

Both options match the same memories (English stemming, ANY query term); only the raw
keyword score, and so the order, differs.

| Value | Raw keyword score |
|---|---|
| `cover_density` (default) | `ts_rank_cd` (occurrences and proximity of query terms; no term weighting) |
| `bm25` | Okapi BM25, k1 = 1.2, b = 0.75: Σ over query lexemes of `idf · tf·(k1+1) / (tf + k1·(1 − b + b·dl/avgdl))`, `idf = ln(1 + (N − df + 0.5)/(df + 0.5))` |

BM25 statistics are computed in the same statement and snapshot, **only over memories
the caller can read** with the request's filters: `df` is exact over that set (every
readable memory containing a query lexeme matches), `N` is the count of readable
memories (capped at 100,000 rows, deterministic), `dl` is the number of distinct lexemes
of a memory and `avgdl` its mean over the matching memories. Another agent's private
memories or another tenant's memories therefore never change a caller's scores
(DB test `bm25_uses_only_readable_memories_for_term_statistics`). Scores are rounded to
1e-9 before ordering so that floating-point summation order cannot reorder ties. Cost
grows with the number of matching memories, like `ts_rank_cd`; it is bounded by the
agent's statement timeout. Evaluation results: docs/BENCHMARKS.md §5.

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

## 5. Adaptive vector retrieval

The vector channel runs one of two query shapes on the same filters and the same
embedding space:

- **exact**: distance to every readable candidate (`m.embedding <=> q`), recall 1.0;
- **approximate**: the partial HNSW expression index for the dimension
  (`(m.embedding::vector(dim)) <=> q`, dims 384/768/1024/1536) with
  `hnsw.iterative_scan = relaxed_order`, `hnsw.ef_search = max(k, ef_search)` and an
  exact re-sort of the candidates.

`SearchRequest.vector_strategy` picks one: `auto` (default), `exact` or `approximate`;
`ef_search` (1..1000) overrides the server default (`PERSISTORA_HNSW_EF_SEARCH`, 100) for
approximate scans. `auto` decides in this order:

| # | Condition | Path | `reason` |
|---|---|---|---|
| 1 | `as_of` (history has no vector index) | exact | `history` |
| 2 | dimension without an HNSW index | exact | `unindexed_dimension` |
| 3 | `vector_strategy` is `exact` / `approximate` | as requested | `requested` |
| 4 | `PERSISTORA_EXACT_SEARCH_MAX_ROWS = 0` | approximate | `exact_disabled` |
| 5 | this caller, space and filter set under-filled within 10 min | exact | `recent_underfill` |
| 6 | readable candidates ≤ threshold (default 2 000) | exact | `small_candidate_set` |
| 7 | index returned ≥ k rows | approximate | `large_candidate_set` |
| 8 | index under-filled, filtered set ≤ 4 × threshold | approximate, then exact | `underfilled` |
| 9 | index under-filled, filtered set larger | approximate (kept) | `underfilled_large_candidate_set` |

**No full count per request.** The estimate is
`SELECT count(*) FROM (SELECT 1 … LIMIT threshold + 1)` with the request's own tenant,
visibility, liveness, space and filters, so it stops at the threshold. Requests without
selective filters (`memory_types`, `agent_ids`, `user_id`, `source`, `metadata`,
`entity`, `attribute`, `created_*`, `occurred_*`) share a cached estimate per caller and
space for 60 s; filtered requests estimate their own filter set. Under-fills are
remembered for 10 min per caller, space and filter-set digest. The caches are
per replica, bounded (10 000 entries) and only change which correct path runs.

**Authorization and diagnostics.** Both shapes apply the same predicates (tenant,
visibility, liveness, filters, embedding space), so the strategy never changes what a
caller can see. The estimate counts only rows the caller can read, so
`estimated_candidates` reveals nothing about other agents' private memories or other
tenants. Every response carries `retrieval`:

```json
"retrieval": {"vector_strategy": "auto", "vector_path": "exact", "reason": "small_candidate_set",
              "estimated_candidates": 842, "exact_threshold": 2000, "ef_search": null}
```

The audit event records `vector_path`, and the Prometheus counter
`persistora_search_vector_path_total{path,reason}` counts decisions per replica.

**Determinism.** Each path is deterministic (distance, then id). `auto` can choose
differently over time (cache expiry, growth past the threshold, another replica), and
approximate results can differ from exact ones; pass `"vector_strategy": "exact"` when a
result must be reproducible. Ranking itself (§3) is unchanged.

**Why 2 000 by default.** CI smoke run 47007386550 (shared runner, 384-d, 10 000 rows,
HTTP p50; not a benchmark): exact search cost ≈ 2.8 ms at 200 rows and 13.5 ms at
10 000 rows, the HNSW path 3.4 ms. On the representative `clustered` data HNSW already
had recall@10 = 1.0, so exact at 10 000 rows only added latency; on the `uniform` worst
case HNSW recall was 0.356 and exact 1.0. 2 000 rows keeps the exact path close to the
index's latency while guaranteeing recall 1.0 for small tenants and selective filters.

**Tuning.** `PERSISTORA_EXACT_SEARCH_MAX_ROWS` (Helm `config.exactSearchMaxRows`,
0..1 000 000): raise it when your embeddings index poorly (measure recall@k with
`benchmarks/run_bench.py --strategies approximate,exact` on your own vectors) and exact
scans are cheap enough; lower it when p95 latency matters more; 0 restores the
pre-adaptive behaviour (always the index). `scripts/explain-plans.sh` captures the exact
(E1), estimate (E2) and index (V1–V4) plans and an ef_search recall sweep (R1).

## 6. Known limitations

- **Filtered ANN recall on large sets.** When more than 4 × threshold readable rows
  match a selective filter and the HNSW scan under-fills, the index result is kept
  (`underfilled_large_candidate_set`): fewer than k vector candidates. Raise
  `ef_search`, narrow the filter, or request `exact`. Measured recall is in
  [BENCHMARKS.md](BENCHMARKS.md) only where a run is recorded.
- **Exact cost.** An exact scan reads every readable row in the space (up to the
  threshold, or 4 × threshold after an under-fill): with 1536-d vectors and the default
  threshold that is up to ~12 MB (~48 MB after an under-fill) per query. Measure before raising the threshold.
- **Filter-only retrieval** considers only the newest 400 matching memories, so an old
  but important memory can be missed when the filter matches more than 400 rows.
- Keyword normalization is relative to the candidate set, so keyword scores are not
  comparable across queries.
- A client-supplied embedding must name its `embedding_model` (400 otherwise);
  vectors are compared only within one model, version and dimension.
- The keyword channel matches documents containing ANY query term (lexemes from
  `plainto_tsquery`, OR-combined) and ranks them by `ts_rank_cd`, so documents covering
  more terms rank higher. No operator syntax (quotes, `-negation`, `OR`) is supported;
  user text is never parsed as `tsquery` syntax.
- Keyword search uses the `english` text-search configuration only.
