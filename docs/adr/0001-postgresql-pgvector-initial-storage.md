# ADR 0001: PostgreSQL + pgvector as the initial storage engine

- Status: Accepted
- Date: 2026-12-02

## Context

Persistora needs durable, transactional storage with full-text search, JSON filtering,
vector similarity, row-level isolation and point-in-time history. Building a correct
storage engine (WAL, MVCC, recovery, compaction, vector indexes) is a multi-year effort,
and v0.1's value is the agent-memory model, not the engine.

## Decision

Use PostgreSQL (≥15; 18 in Compose/CI) with pgvector (≥0.8; 0.8.7 in Compose/CI) for all
state. Keep all database access inside `persistora-storage` behind the `Store` type so a
different engine can be evaluated later. Use an untyped `vector` column with partial HNSW
indexes per common dimension (384/768/1024/1536).

## Alternatives considered

- **Native Rust engine (RocksDB/fjall/redb + custom vector index):** maximum control, but
  correctness risk and time-to-value are unacceptable for v0.1.
- **SQLite + sqlite-vec:** simple embedded option, weaker concurrency and no RLS.
- **Dedicated vector DB + separate OLTP store:** two systems, no atomic writes across them.

## Consequences

- Durability, crash recovery and MVCC are PostgreSQL's (well understood, operable).
- Filtered ANN quality is bounded by pgvector (post-filtering; iterative scans in ≥0.8).
- Operators need PostgreSQL skills; backup/HA use PostgreSQL tooling.
- Any future engine switch requires a new ADR and benchmarks ([STORAGE_ENGINE.md](../STORAGE_ENGINE.md)).
