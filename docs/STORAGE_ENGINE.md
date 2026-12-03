# Storage Engine

## 1. v0.1: PostgreSQL + pgvector (Implemented)

Cognivex stores everything in PostgreSQL (≥15; Compose and CI use 18) with the pgvector
extension (0.8.7 in Compose/CI; ≥0.8 recommended). Rationale and alternatives:
[ADR 0001](adr/0001-postgresql-pgvector-initial-storage.md).

| Need | PostgreSQL feature used |
|---|---|
| Durable rows, WAL, crash recovery, MVCC | Core PostgreSQL |
| Keyword search | Generated `tsvector` column + GIN index, `plainto_tsquery('english', …)` lexemes OR-combined (any term matches), `ts_rank_cd` normalized by document length (flag 2) |
| Metadata filters | JSONB + GIN `jsonb_path_ops` (`metadata @> filter`) |
| Vector similarity | pgvector `vector`, cosine distance `<=>`, HNSW |
| Tenant isolation | Row-level security (FORCE) |
| Schema evolution | sqlx migrations embedded in the binary (`_sqlx_migrations`) |

### Vector layout

The `embedding` column is an **untyped `vector`** so one table can hold embeddings from
several models and dimensions. HNSW needs a fixed dimension, so the migration creates
**partial expression indexes** per common size:

```sql
CREATE INDEX memories_hnsw_384 ON memories
  USING hnsw ((embedding::vector(384)) vector_cosine_ops) WHERE embedding_dim = 384;
-- likewise 768, 1024, 1536
```

Queries for those sizes use the same expression and predicate so the planner can use the
index; other dimensions (1..4096) are searched exactly within the tenant's filtered rows.
Before vector queries the transaction sets `hnsw.iterative_scan = relaxed_order` and
`hnsw.ef_search = max(40, k)` (ignored by pgvector < 0.8).

History (`memory_versions`) has no vector or full-text index; `as_of` searches scan the
tenant's matching versions exactly.

## 2. Limitations

- HNSW is approximate and filters are applied after the index scan; iterative scans
  mitigate but do not eliminate low recall under highly selective filters. Not yet measured.
- Index build cost and memory are PostgreSQL's; large HNSW builds need `maintenance_work_mem`.
- Embeddings are duplicated into every version row.
- Single primary; scale-out is PostgreSQL's (read replicas, partitioning) — not automated.

## 3. Future native engine (Planned, v0.5 — only if justified)

A Rust-native engine would sit behind the existing `Store` interface. It will only
replace PostgreSQL if benchmarks show a material, reproducible advantage. Evaluation
criteria for candidates (RocksDB via `rust-rocksdb`, `fjall`, `redb`, LMDB/`heed`,
custom LSM):

1. Correctness: crash-consistency under fault injection, WAL replay, torn-write handling.
2. MVCC/snapshot support or the cost of building it; compaction behavior under versioned data.
3. Vector index integration (filter-aware ANN, e.g. ACORN-style or per-partition graphs).
4. Write amplification, space amplification, p99 latency under mixed load.
5. Operational maturity: backups, online compaction, observability, Windows/Linux/ARM support.
6. License compatibility with Apache-2.0 and supply-chain health.
7. Tiering to object storage (S3-compatible) for cold history.

Any switch requires a new ADR, a migration path, and the full correctness test suite
(plus new deterministic-simulation and crash tests) passing on both engines.
