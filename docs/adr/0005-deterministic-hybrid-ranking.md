# ADR 0005: Deterministic, explainable hybrid ranking

- Status: Accepted
- Date: 2026-12-02

## Context

Agent memory retrieval needs lexical precision (names, ids), semantic recall, freshness
and importance. Opaque or non-deterministic ranking makes agents hard to debug and tests
flaky.

## Decision

- Generate candidates per channel in PostgreSQL (keyword via `ts_rank_cd`, length-normalized since Phase 5, vector via
  cosine distance, filter-only newest), `k = clamp(limit×4, 50, 400)`.
- Rank in pure Rust (`cognivex_core::ranking`): signals normalized to [0,1]; weighted sum
  over active signals (defaults kw .35, vec .45, recency .10, importance .07, confidence
  .03) or RRF (k=60) for the retrieval channels; recency half-life default 168 h.
- Return a per-hit `breakdown`; total order score desc → created_at desc → id asc.
- Property tests: scores in [0,1], permutation invariance.

## Alternatives considered

- **Pure vector search:** misses exact terms; no recency/importance.
- **Cross-encoder / LLM re-ranking:** better relevance, but slow, costly, non-deterministic;
  planned as an optional stage.
- **Ranking fully in SQL:** harder to unit-test and explain.

## Consequences

- Same inputs → same output order; easy to test and debug.
- Keyword scores are normalized per query (not comparable across queries).
- Quality depends on weights; no learned tuning in v0.1.
