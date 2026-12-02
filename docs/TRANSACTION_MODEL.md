# Transaction Model

Cognivex v0.1 delegates atomicity, isolation, durability and crash recovery to
PostgreSQL. It makes **no ACID or durability claims beyond what PostgreSQL provides and
what the test suite verifies** (database tests are pending CI at the time of writing).

## 1. Units of work

Every API operation is one PostgreSQL transaction opened by `Store::begin_scoped`:

```sql
BEGIN;  -- READ COMMITTED (PostgreSQL default)
SELECT set_config('cognivex.tenant_id', $tenant, true),   -- RLS scope, transaction-local
       set_config('statement_timeout', '<agent budget>ms', true);
... statements ...
COMMIT;
```

The memory row change, its `memory_versions` snapshot and its audit event commit or
roll back together. A failed statement (constraint, timeout) aborts the whole operation;
the test `failed_write_leaves_no_partial_state` checks this (pending CI).

## 2. Concurrency control

| Operation | Mechanism |
|---|---|
| Update / delete / purge | `SELECT … FOR UPDATE` on the memory row serializes writers of one memory. |
| Optimistic concurrency | `expected_version` compared under the row lock → `409 version_conflict`. |
| Idempotent create | `pg_advisory_xact_lock(hashtextextended('idem:<tenant>:<agent>:<key>'))`, then lookup by key; insert uses `ON CONFLICT … DO NOTHING` as a second guard. Same key + same body ⇒ replay; different body ⇒ `409 idempotency_conflict`. |
| Deduplicated create | Advisory lock on `dedup:<tenant>:<agent>:<content_hash>`, then lookup of a live identical memory. Lock order is always key → content, so no lock cycles. |
| Expiry reaper | Tenant by tenant: one tenant-scoped transaction each (RLS applies), `FOR UPDATE SKIP LOCKED`, up to 500 memories per run in total. |
| Reads / search | Plain READ COMMITTED snapshot per statement. A search's channels may observe commits that happen between its statements; results are re-filtered when rows are loaded. |

## 3. Transaction-time timestamps

Version timestamps are computed in the database as
`GREATEST(clock_timestamp(), previous_version.recorded_at)` **after** the row lock is
taken. This keeps per-memory transaction time monotonic even when transactions start out
of order or the wall clock steps backwards. Within one memory, versions form a contiguous
chain: `v[i].superseded_at = v[i+1].recorded_at`.

## 4. Guarantees (intended; verification pending CI)

- No lost updates per memory; versions are 1..n without gaps or duplicates
  (`concurrent_updates_produce_linear_history`).
- Exactly one memory per (tenant, agent, idempotency key)
  (`concurrent_idempotent_creates_yield_exactly_one_memory`).
- Exactly one live row for identical concurrent dedup creates (`concurrent_dedup_creates_one_row`).
- One winner among concurrent writers with the same `expected_version`.

## 5. Not guaranteed

- Serializability across different memories (e.g. invariants spanning several memories).
- Multi-operation client transactions — each API call is its own transaction.
- Exactly-once semantics without an idempotency key (dedup is content-based, not request-based).
- Durability beyond the PostgreSQL configuration (`fsync`, `synchronous_commit`,
  replication). Operators own backup/PITR (see the runbook).
- Clock accuracy: transaction time is the database server's clock.

## 6. Timeouts

`statement_timeout` = min(agent `query_timeout_ms`, 30 s server cap) per statement →
`504 query_timeout`. The whole HTTP request is also bounded by
`COGNIVEX_REQUEST_TIMEOUT_MS` → `503 timeout`; the in-flight transaction is then
dropped and rolled back by PostgreSQL.
