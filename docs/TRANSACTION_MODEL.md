# Transaction Model

Persistora delegates atomicity, isolation, durability and crash recovery to PostgreSQL.
It makes **no ACID or durability claims beyond what PostgreSQL provides and what the
test suite verifies** (database tests run in CI against PostgreSQL 18 + pgvector; see
DEVELOPMENT_STATUS.md for the runs).

## 1. Units of work

Every API operation is one PostgreSQL transaction opened by `Store::begin_scoped`:

```sql
BEGIN;  -- READ COMMITTED for writes; REPEATABLE READ for multi-statement reads (§2a)
SELECT set_config('cognivex.tenant_id', $tenant, true),   -- RLS scope, transaction-local
       set_config('statement_timeout', '<agent budget>ms', true);
... statements ...
COMMIT;
```

The memory row change, its `memory_versions` snapshot and its audit event commit or
roll back together. A failed statement (constraint, timeout) aborts the whole operation;
the test `failed_write_leaves_no_partial_state` checks this.

## 2. Concurrency control

| Operation | Mechanism |
|---|---|
| Update / delete / purge | `SELECT … FOR UPDATE` on the memory row serializes writers of one memory. |
| Optimistic concurrency | `expected_version` compared under the row lock → `409 version_conflict`. |
| Idempotent create | `pg_advisory_xact_lock(hashtextextended('idem:<tenant>:<agent>:<key>'))`, then lookup by key; insert uses `ON CONFLICT … DO NOTHING` as a second guard. Same key + same body ⇒ replay; different body ⇒ `409 idempotency_conflict`. |
| Deduplicated create | Advisory lock on `dedup:<tenant>:<agent>:<content_hash>`, then lookup of a live identical memory. Lock order is always key → content, so no lock cycles. |
| Expiry reaper | Tenant by tenant: one tenant-scoped transaction each (RLS applies), `FOR UPDATE SKIP LOCKED` (safe on every replica: a memory is tombstoned exactly once), batches of 500, at most 40 batches per pass. Reads already hide expired rows (`expires_at > now`) before the reaper runs. |
| Get / version list / search | One REPEATABLE READ transaction (§2a). |

## 2a. Read snapshots

`get`, `list_versions` and `search` run in a single `REPEATABLE READ` transaction
(`SET TRANSACTION ISOLATION LEVEL REPEATABLE READ` before any statement, then the tenant
scope). All of a search's statements — keyword, vector and filter channels and the final
row load — see **one snapshot**, and every time comparison (expiry, `valid_at`) uses one
`now()` captured from that snapshot and bound as a parameter. A search therefore never
mixes rows from before and after a concurrent commit (DB test
`search_channels_and_rows_share_one_snapshot`, which flips memory contents between two
states while searching and asserts every result is internally consistent).

Serialization failures (`40001`) and deadlocks (`40P01`) are retried at most 3 times with
a fixed, deterministic backoff (10 ms × attempt), then surface as `503`. Read-only
REPEATABLE READ transactions do not normally raise `40001` in PostgreSQL; the retry is a
bounded safety net, not a correctness mechanism.

## 3. Transaction-time timestamps

Version timestamps are computed in the database as
`GREATEST(clock_timestamp(), previous_version.recorded_at)` **after** the row lock is
taken. This keeps per-memory transaction time monotonic even when transactions start out
of order or the wall clock steps backwards. Within one memory, versions form a contiguous
chain: `v[i].superseded_at = v[i+1].recorded_at`.

## 4. Guarantees (each backed by a DB test)

- No lost updates per memory; versions are 1..n without gaps or duplicates
  (`concurrent_updates_produce_linear_history`).
- Exactly one memory per (tenant, agent, idempotency key)
  (`concurrent_idempotent_creates_yield_exactly_one_memory`).
- Exactly one live row for identical concurrent dedup creates (`concurrent_dedup_creates_one_row`).
- One winner among concurrent writers with the same `expected_version`.
- A search result set comes from one snapshot (`search_channels_and_rows_share_one_snapshot`).
- Expired memories are invisible immediately and tombstoned exactly once by concurrent
  reapers (`expiry_is_immediate_for_reads_and_exactly_once_under_concurrent_reapers`).
- Purge racing with updates leaves no rows, versions or partial state
  (`purge_racing_updates_leaves_nothing_behind`).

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
`PERSISTORA_REQUEST_TIMEOUT_MS` → `503 timeout`; the in-flight transaction is then
dropped and rolled back by PostgreSQL.
