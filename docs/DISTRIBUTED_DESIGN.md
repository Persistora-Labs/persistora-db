# Distributed Design

**Status: Planned.** Nothing in this document is implemented in v0.1. v0.1 runs as one or
more stateless API processes against a single PostgreSQL primary.

## 1. What works today

- Horizontal scaling of the API tier: processes share no state except PostgreSQL.
  Caveat: rate limits are per process.
- High availability and replication via standard PostgreSQL tooling (streaming
  replication, Patroni, managed services). Persistora has no replica-aware routing; all
  queries go to the configured URL.
- Backups/PITR via PostgreSQL (see the [runbook](operations/RUNBOOK.md)).

## 2. Goals for a native distributed mode (v0.7+)

1. Tenant-scoped sharding: a tenant's memories live in one shard group by default, so
   most operations stay single-shard and transactional.
2. Consensus-replicated shards (Raft) with linearizable writes per shard and
   bounded-staleness follower reads for search.
3. Online shard split/move with no lost or duplicated versions.
4. Deterministic simulation testing and Jepsen-style fault injection **before** any
   consistency claim is published.

## 3. Sketch

```
          ┌──────── control plane (metadata, placement, membership) ───────┐
clients → │ stateless routers (auth, tenant → shard lookup, fan-out search) │
          └────────────────────────────────┬────────────────────────────────┘
                     ┌─────────────────────┼─────────────────────┐
                 shard group A        shard group B         shard group C
                 (Raft: 3 replicas)   (Raft: 3 replicas)    (Raft: 3 replicas)
```

- Cross-tenant fan-out is never needed (tenants are isolation units).
- Large tenants may be split by hash of memory id; search then fans out and merges with
  the same deterministic ranking (scores are per-candidate, so merging is exact except
  for keyword normalization, which would need a global max — open question).
- History (`memory_versions`) can be tiered to object storage.

## 4. Open questions

- Raft library choice (`openraft` vs. custom) and storage engine underneath (see
  [STORAGE_ENGINE.md](STORAGE_ENGINE.md)).
- Distributed ANN with filters (per-shard HNSW + merge vs. a global index).
- Cross-shard transactions: likely not offered; idempotency keys + per-memory
  serialization cover the agent-memory workload.
- Global rate limiting (shared token buckets vs. approximate local budgets).

No distributed feature will be described as available until it ships with tests that
demonstrate its stated guarantees.
