# ADR 0013: Transactional change feed in PostgreSQL (outbox by trigger, xid8 cursors)

- Status: Accepted (experimental API, v0.4 development)
- Date: 2026-12-03

## Context

Agents that share a tenant need to react to each other's changes (a reviewer agent
acting on what an intake agent recorded) without polling memories. Requirements:
atomic with the mutation, commit-order safe, resumable, at-least-once, per-event
authorization, content-free, retention, no external broker (no Kafka, no Redis), and it
must work while older binaries still write during a rolling upgrade (AGENTS.md
invariant 14).

## Decision

1. **Outbox written by triggers.** `memory_events` rows are inserted by AFTER triggers on
   `memory_versions` (create/update/delete/expire — every memory mutation already
   writes a version row, invariant 4), `memory_relations` (relationship created) and
   `memories` AFTER DELETE (admin purge). The event commits or rolls back with the
   change, and binaries that predate the feed emit events too. The application never
   writes events itself.
2. **Commit-order-safe positions.** Identity/sequence values are assigned at insert
   time, not at commit, so a reader paging by `seq` can skip a row whose transaction
   commits late. Each row therefore stores `txid = pg_current_xact_id()` (xid8,
   64-bit, no wraparound). A read (one REPEATABLE READ snapshot) returns only rows with
   `txid < pg_snapshot_xmin(pg_current_snapshot())` — every such transaction has
   finished — ordered by `(txid, seq)`. A cursor `(txid, seq)` can never be overtaken by
   a later commit. When a read has examined every finished row after the cursor, the
   next cursor moves to `(xmin, 0)`.
3. **Authorization at delivery**, with the REST read rules (admin; owner; peers only if
   tenant-visible when recorded and now; relationships need both endpoints readable).
   The cursor advances past unreadable events. Events are content-free, so revoking
   access never has to "recall" data already delivered.
4. **Delivery.** `GET /v1/events` (pages) and `GET /v1/events/stream` (Server-Sent
   Events: `id` = cursor, `Last-Event-ID` resume, id-only checkpoints, backpressure by
   reading only as the client consumes, per-replica stream cap, bounded stream life,
   key re-validation every 10 s). Streams poll PostgreSQL while idle.
5. **Retention.** The reaper deletes a prefix of each tenant's feed older than the
   retention period and records the highest deleted position in
   `memory_event_horizons`; a cursor below it gets 410 `cursor_expired`. A cursor above
   the snapshot's `xmax` (from another database, e.g. kept across a logical restore)
   gets the same 410.

## Alternatives considered

- **Application-written outbox rows.** Equivalent atomicity for this binary, but
  older binaries in a mixed-version rollout would write changes without events.
- **Commit timestamps / `track_commit_timestamp`.** Needs a server setting most managed
  services restrict, and timestamps are not unique.
- **Logical decoding / replication slots (wal2json, pgoutput).** Commit-ordered and
  efficient, but needs replication privileges, a slot per consumer or a relay process,
  and slot management (a forgotten slot retains WAL until the disk fills). Too much
  operational risk for an alpha; reconsider for high-volume consumers.
- **LISTEN/NOTIFY to wake streams.** Lower latency, but needs a dedicated connection per
  replica outside the pool and still requires the commit-safe read; polling every
  second is adequate now.
- **Per-tenant dense positions assigned after commit.** Would hide transaction ids in
  cursors but needs writes on the read path or a background sequencer.

## Consequences

- Delivery latency is bounded by the oldest running transaction in the cluster; a long
  open transaction delays every feed (never skips events). Operators should alert on
  long transactions.
- Cursors reveal the cluster's aggregate transaction rate (not tenant data).
- After a logical restore into a new cluster the feed must be truncated (documented in
  BACKUP_RESTORE.md); physical backups, replicas and `pg_upgrade` keep transaction ids.
- Each idle stream costs one indexed query per poll interval.
- The runtime role has INSERT/SELECT/DELETE on `memory_events` (no UPDATE): a
  compromised runtime role could delete events, which are a derived feed; the audit log
  remains the record of what happened.
