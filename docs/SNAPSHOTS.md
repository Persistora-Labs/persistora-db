# Memory snapshots (experimental, v0.4)

A snapshot is a durable, named record of which memory versions an agent could see at
one moment. Use it to reproduce the exact context an agent had, to evaluate retrieval
against a fixed corpus, to audit what was known before a change, or as the base of an
experiment. Design and alternatives: [ADR 0015](adr/0015-memory-snapshots-and-branches.md).

Status: **experimental**. The API may change before v0.4. Writable branches, private
copy-on-write overlays on a snapshot with an explicit three-way merge, are documented in
[BRANCHES.md](BRANCHES.md). A snapshot that branches use cannot be deleted
(`409 snapshot_has_branches`).

## Guarantees

| Property | How |
|---|---|
| **Immutable content** | Items reference `memory_versions (memory_id, version)` rows, which are immutable. Later updates, deletes and creates never change what a snapshot returns. No content is copied. |
| **Consistent membership** | Capture is one SQL statement, so membership is one MVCC snapshot. A write committed after capture is never included, even when its timestamp is earlier (tested: `capture_is_one_mvcc_snapshot_not_a_timestamp`). `created_at` is a label, not the definition. |
| **Never restores access** | Every read checks each item **now** with the history rule `can_read_version`. Owners and admins read every item. Other agents read an item only if the captured version was tenant-visible **and** the memory is tenant-visible now. Making a memory private hides it from peers in every snapshot. A disabled agent or revoked key cannot read at all. |
| **Purge wins** | Items cascade from `memories` and `memory_versions`. Purging a memory removes it from every snapshot. The creator and admins see `purged_count`; the purged ids are not reported. |
| **Tenant-closed** | A composite FK `(tenant_id, memory_id) → memories (tenant_id, id)` makes a cross-tenant item impossible, plus FORCE RLS and explicit tenant filters. |
| **Immutable record** | The runtime role has no `UPDATE` on snapshots and no `UPDATE`/`DELETE`/`TRUNCATE` on items (tested with production roles). |
| **Bounded** | `PERSISTORA_MAX_SNAPSHOTS_PER_TENANT` (default 100) and `PERSISTORA_MAX_SNAPSHOT_ITEMS` (default 10,000). Creates are serialized per tenant, so the quota holds under concurrency (tested with 8 concurrent creates). |
| **Audited** | `snapshot.create` and `snapshot.delete` always. Reads (`snapshot.read`, `snapshot.list_memories`, `snapshot.get_memory`, `snapshot.diff`, and searches with `snapshot_id`) are audited with read auditing on. Audit records hold ids and counts only. |

## Who can do what

| Action | Who |
|---|---|
| Create | Writers and admins (readers write nothing) |
| Open (inspect, list items, search, context, diff) | The creator, tenant admins, and every agent of the tenant when `visibility: tenant`. Otherwise `404`. |
| Read an item | Per item, `can_read_version` at read time (above) |
| Delete | The creator or an admin. `403` if you can open it but not delete it; `404` if you cannot open it. |

## API

| Method and path | Purpose |
|---|---|
| `POST /v1/snapshots` | `{name, description?, visibility?: private\|tenant, filters?: {memory_types, agent_ids, user_id, metadata, entity}}` → `201 Snapshot`. Errors: `400 snapshot_too_large`, `409 snapshot_name_taken` (names are unique per creator), `409 snapshot_quota_exceeded` |
| `GET /v1/snapshots` | Snapshots you can open, newest first |
| `GET /v1/snapshots/{id}` | Inspect. `readable_count` is what you may read now. `captured_count` and `purged_count` are shown only to the creator and admins. |
| `GET /v1/snapshots/{id}/memories?limit&cursor` | Captured versions you may read now, keyset by memory id. Each has a `status` (`unchanged`, `changed`, `deleted`, `expired`) and `current_version`. Embeddings are never returned. |
| `GET /v1/snapshots/{id}/memories/{memory_id}` | One memory as captured |
| `POST /v1/snapshots/{id}/search` | The `/v1/memories/search` body. Runs hybrid retrieval over the captured versions. The ranking reference time is the capture time. The vector channel is exact and limited to one embedding space. `as_of` and `granularity: segment` are rejected. |
| `POST /v1/snapshots/{id}/context` | The `/v1/context/compile` body. `valid_at` defaults to the capture time. |
| `GET /v1/snapshots/{id}/diff?limit` | Content-free entries: `removed` (deleted or expired since), `changed`, `added` (readable live memories matching the capture filters that are not in the snapshot). Includes `truncated`. |
| `DELETE /v1/snapshots/{id}` | `204`. Memories are never touched. |

SDKs: TypeScript `client.snapshots.*`, Python `db.snapshots.*`, Rust `Client::*_snapshot*`.
MCP: `snapshot_create`, `snapshot_list`, `snapshot_get`, `snapshot_search`, `snapshot_context`, `snapshot_diff` (see [INTEGRATIONS.md](INTEGRATIONS.md)).

```bash
curl -sX POST "$CVX/v1/snapshots" -H "authorization: Bearer $KEY" \
  -H 'content-type: application/json' \
  -d '{"name":"before-billing-migration","filters":{"entity":"customer:acme"}}'
curl -sX POST "$CVX/v1/snapshots/$SNAP/context" -H "authorization: Bearer $KEY" \
  -H 'content-type: application/json' -d '{"query":"billing","max_tokens":800}'
```

## Limitations

- Capture records the caller's readable **live** memories at capture time. It cannot
  capture a past point in time. For timestamp views use `as_of`, which is not durable
  (see ADR 0015).
- Snapshot search does not use the HNSW index: every captured version in the query's
  embedding space is compared exactly. Cost is bounded by the item quota.
- No segment-level search inside snapshots (segments index live memories).
- Snapshots are not in the change feed or the SQL interface yet.
- A snapshot is immutable: to change its visibility or filters, create a new one.
