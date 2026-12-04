# ADR 0015: Memory snapshots as version references; branches as bounded overlays

- Status: Accepted for snapshots (experimental API, v0.4 development). Writable branches:
  design accepted, implementation staged after snapshots (§5).
- Date: 2026-12-03

## Context

Agents want to reason about "the knowledge as it was" (reproducible context, audits,
evaluations) and to try alternative knowledge without changing authoritative memory.
Cognivex already keeps an append-only bitemporal history (ADR 0004): every mutation
writes an immutable `memory_versions` row, and `as_of` search reads that history.

The obvious design, "a snapshot is a timestamp and reads use `as_of`", is not durable:

- **Delayed commits.** `recorded_at` is taken inside the writing transaction. A
  transaction that started before T and commits after a reader looked at T makes the
  answer for T change after the fact. A timestamp names no MVCC snapshot.
- **Retention and purge.** Admin purge deletes a memory's history. A timestamp cannot say
  "this memory was in the snapshot but has since been erased".
- **Filters.** A snapshot of "the billing facts readable by agent A" is a set, not a time.

## Decision

### 1. A snapshot is a materialized set of references to immutable versions

`memory_snapshots` (tenant-scoped, FORCE RLS) holds the snapshot's name, description,
visibility (`private` | `tenant`), creator, capture time, the validated capture filters
and `captured_count`. `memory_snapshot_items (tenant_id, snapshot_id, memory_id,
version)` lists the captured versions. No content, embedding or metadata is copied:
items point at `memory_versions` rows, which are immutable (invariant 4), so storage per
item is four fixed-size columns.

- **Capture is one SQL statement** (a data-modifying CTE that selects, counts, inserts the
  snapshot row and its items). Membership is therefore exactly one MVCC snapshot: a
  write that commits after the statement started is never included, whatever its
  `recorded_at`. `created_at` is `statement_timestamp()`, a label for display and the
  reference time of ranking; it never defines membership.
- **What is captured:** the creator's readable live memories at capture time (not
  deleted, not expired at the capture time; non-admins: own or tenant-visible),
  narrowed by optional filters (memory types, user, owning agents, metadata
  containment, fact entity). Each item is the memory's current version.
- **Quotas.** At most `COGNIVEX_MAX_SNAPSHOTS_PER_TENANT` (default 100) snapshots per
  tenant and `COGNIVEX_MAX_SNAPSHOT_ITEMS` (default 10,000) items per snapshot. Creates
  for one tenant are serialized by a transaction-scoped advisory lock, so concurrent
  creates cannot exceed the quota. A capture above the item limit fails with
  `400 snapshot_too_large` and writes nothing. Narrow it with filters.
- **Who may create:** writers and admins. Readers write nothing (not even snapshots).

### 2. Tenant closure and purge are enforced by the schema

- `(tenant_id, memory_id) → memories(tenant_id, id) ON DELETE CASCADE` makes a
  cross-tenant item impossible (the referenced memory must belong to the same tenant)
  and makes **purge win**: erasing a memory removes it from every snapshot.
- `(memory_id, version) → memory_versions ON DELETE CASCADE` guarantees each item points
  at an existing immutable version.
- `(tenant_id, snapshot_id) → memory_snapshots` and `(tenant_id, created_by) → agents`.
- The runtime role has `SELECT, INSERT` on items (no `UPDATE`, `DELETE`, `TRUNCATE`;
  cascades run as the table owner) and `SELECT, INSERT, DELETE` on snapshots (no
  `UPDATE`: snapshots are immutable).
- `captured_count` is stored at capture. Owners and admins see
  `purged = captured_count − remaining items`. The purged memories are not named, because
  purge is erasure.

### 3. Every read is authorized now, per item (snapshots never restore access)

- **The snapshot object** is readable by its creator, tenant admins, and, when
  `visibility = tenant`, every agent of the tenant. Otherwise it is `404` (invariant 6).
  Deleting needs the creator or an admin. A reader who can see the snapshot but cannot
  delete it gets `403`.
- **Each item** is returned only if `Principal::can_read_version(owner,
  version_visibility, current_visibility)` holds **at read time**:
  - an owner or admin can read it;
  - any other agent can read it only if the captured version was tenant-visible *and*
    the memory is tenant-visible now.

  Making a memory private after capture hides it from peers. Purge removes it. A
  disabled agent or revoked key cannot authenticate. A snapshot created by an admin and
  shared with the tenant never exposes another agent's private memory to a peer.
- **Status of each item** relative to authoritative memory, computed at read time:
  `unchanged`, `changed` (newer version exists), `deleted`, `expired`. Status is shown
  only for items the caller can read, and their current state is already readable to
  that caller.
- Counts shown to non-owners are counts of what they can read.

### 4. Snapshot reads reuse the history read path

- **Get and list items:** keyset pagination by memory id. Each item is the captured
  version (embedding omitted) plus its status and current version.
- **Search:** the hybrid search pipeline over `memory_versions`, restricted to the
  snapshot's items, with the history visibility predicate. The vector channel is exact
  (no ANN index over history) and stays within one embedding space (invariant 13). BM25
  statistics are computed over the caller's readable snapshot items. The ranking
  reference time is the snapshot's capture time, so results are reproducible.
  `as_of` and `granularity: segment` are rejected (segments index live memories only).
- **Context compilation:** the same packing as `/v1/context/compile` over snapshot
  search results; `valid_at` defaults to the capture time. Content stays data
  (invariant 21).
- **Diff against authoritative memory:** content-free entries `changed`, `removed`
  (deleted or expired since), `added` (readable live memories matching the capture
  filters that are not in the snapshot), bounded with a `truncated` flag, all in one
  `REPEATABLE READ` snapshot.
- All reads run in one `REPEATABLE READ` transaction with one reference time
  (invariant 12) and are read-audited like other reads (ids and counts only).

### 5. Writable branches (staged)

A branch is a named overlay on one snapshot, private to its creator (admins can read
it). The base is immutable, so a branch never changes authoritative memory:

- `memory_branch_changes` rows (bounded per branch, default 1,000) of kind `add`
  (content and fact of a new memory), `override_fact` (a new fact value for a captured
  memory) or `hide` (exclude a captured memory). Every change row stores the
  `base_version` it was made against.
- **Branch state** = (readable snapshot items − hidden) with overrides applied ∪ added
  memories. It is computed per read under the same per-item authorization.
- **Merge proposals** are computed, never stored or applied. For each change they compare
  `base_version` with the memory's current version:
  - a different version means `stale` (concurrent change), and the proposal cannot be
    approved;
  - otherwise the proposal is the exact existing API call that would apply it: create,
    update with `expected_version`, or supersede.
- **Approval** is an explicit, authorized call per selected proposal. It runs through
  the existing versioned, audited write path with `expected_version`, so a concurrent
  change between proposal and approval fails with `version_conflict`. There is no bulk
  auto-merge (invariant 22).

Snapshots ship first because they are useful on their own (reproducible context,
evaluations, audits) and because branches depend on their authorization model.

## Alternatives considered

- **Timestamp-only snapshots via `as_of`.** Not durable (delayed commits), cannot report
  purges, cannot capture filtered sets.
- **Copying content into snapshot tables.** Doubles storage, and an erasure (purge) would
  have to chase copies. References plus cascade make erasure complete by construction.
- **PostgreSQL exported snapshots (`pg_export_snapshot`).** Only live while the exporting
  transaction is open. Not durable.
- **Storing the creator's authorization in the snapshot.** It would restore revoked access.
  Rejected: authorization is evaluated at read time only.
- **A unique index `(tenant_id, memory_id, version)` on `memory_versions` for a single
  composite FK.** It works, but adds an index on the largest table. The two FKs above give
  the same closure using existing keys.

## Consequences

- New additive migration. Older binaries never read the tables. Their purges cascade
  correctly at the database level.
- Snapshot search costs an exact scan of the snapshot's items, bounded by the item quota.
- `memory_versions` rows referenced by snapshots are already retained forever (history
  is append-only), so snapshots add no retention obligation. The only deletion path is
  purge, and purge wins.
- Snapshots are not change-feed events (the feed is about memories). Create and delete
  are audited.
- Not wire-visible in the SQL interface yet (no `snapshot_items` virtual table).
