# ADR 0004: Bitemporal versioning of memories

- Status: Accepted
- Date: 2026-12-02

## Context

Agents must answer "what did I know at time T?" and "what was true at time V?", audit who
changed a memory and why, and undo mistakes. Overwriting rows loses this.

## Decision

- `memories` holds the current state; `memory_versions` holds an append-only snapshot per
  change with `change_kind` (create/update/delete/expire), `changed_by`, `change_reason`.
- Transaction time: `recorded_at`/`superseded_at` computed in the database as
  `GREATEST(clock_timestamp(), previous recorded_at)` under the row lock, so each
  memory's history is a gap-free, monotonic chain with exactly one current version.
- Valid time: `valid_from`/`valid_to` supplied by the client; event time: `occurred_at`.
- `as_of` reads and searches select the version current at T; `valid_at` filters by
  valid time.
- Soft delete and expiry append tombstones; only `purge` removes history.

## Alternatives considered

- **PostgreSQL temporal tables / extensions:** not portable across managed services.
- **Event sourcing with projections:** more flexible, more moving parts than needed.
- **Storing diffs instead of snapshots:** smaller, but `as_of` reads become reconstruction.

## Consequences

- Storage grows with every change (embeddings are copied into each version).
- `as_of` search is an unindexed scan over history (to be optimized).
- Transaction time reflects the database clock.
