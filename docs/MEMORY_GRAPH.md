# Memory graph: typed relationships in PostgreSQL

Status: v0.3.0-alpha (unreleased). Schema: `migrations/20261203000001_memory_intelligence.sql`.

This is a lightweight graph *inside* the existing PostgreSQL database: one table and
recursive CTEs. It has no graph engine and no second store. It is meant to connect
memories ("this supersedes that", "this was derived from those"), not to be a general
knowledge-graph database.

## Model

`memory_relations(id, tenant_id, source_id, target_id, relation_type, created_by,
reason, confidence, created_at)`

| `relation_type` | Meaning (source → target) | Acyclic? | Created by |
|---|---|---|---|
| `supersedes` | source replaces target | yes | **only** `POST /v1/memories/{id}/supersede` |
| `derived_from` | source was produced from target | yes | relationships API |
| `duplicate_of` | source repeats target | yes | relationships API |
| `contradicts` | source disagrees with target | no | relationships API |
| `supports` | source corroborates target | no | relationships API |
| `related_to` | weak association | no | relationships API |

The schema enforces several constraints:

- **No cross-tenant edges.** Composite foreign keys `(tenant_id, source_id)` and
  `(tenant_id, target_id)` reference `memories (tenant_id, id)`, so an edge can only
  join two memories of its own tenant. RLS (ENABLE + FORCE) and explicit
  `tenant_id` filters apply as for every table.
- No self-edges. Each `(source, target, type)` appears once. A memory has at most one
  `supersedes` successor.
- **Append-only for the application.** The runtime role has `SELECT, INSERT` only.
  The security test `p1_regression` asserts that UPDATE, DELETE, TRUNCATE and
  disabling RLS are denied. Edges disappear only with an admin **purge** of an
  endpoint (`ON DELETE CASCADE`), which is itself audited.

## Creating relationships — `POST /v1/memories/{id}/relationships`

`{"target_id": "...", "relation_type": "derived_from", "reason": "...", "confidence": 0.8}`

- The caller must be able to **modify** the source memory and **read** the target.
  An unreadable endpoint gives 404, and a readable but unmodifiable source gives 403.
  Both endpoints are locked `FOR SHARE` for the transaction, so neither can be
  deleted mid-insert.
- For acyclic types, a per-tenant advisory lock plus a recursive reachability check
  (bounded at depth 256) refuses edges that would close a cycle (409 `relation_cycle`).
- Idempotent: repeating the same edge returns `200 {"created": false}` with the
  existing edge, while a new edge returns `201`.
- Audited as `memory.relate` (ids and type only).
- `confidence` on an edge is the asserter's own statement, like a memory's
  `confidence`. Persistora does not compute it.

## Traversal — `GET /v1/memories/{id}/relationships?depth=2&types=supersedes,derived_from&limit=50`

A recursive CTE walks edges in **both directions** from the root, with fixed bounds:

| Bound | Value |
|---|---|
| `depth` | 1–3 (default 1) |
| `limit` (nodes returned) | 1–200 (default 50) |
| Walk rows examined | ≤ 5000; beyond that `truncated: true` |
| Statement timeout | the agent's `query_timeout_ms` |

**Authorization is checked at every hop**, not just at the root. The walk extends
only through memories the caller can read. An unreadable memory in the middle of a
chain is not returned, and nothing beyond it is reached through it. Edges are
returned only when both endpoints are among the returned nodes, so the response never
contains the id of a memory the caller cannot read. An unreadable or deleted root
returns 404. The DB test `traversal_checks_authorization_at_every_hop` builds a chain
through a private memory and asserts that it is invisible to other agents and
visible to its owner.

## Limitations

- At most three hops, and no path queries, weights or graph algorithms (PageRank,
  communities). Use a graph database if you need those. Persistora's graph exists for
  provenance and supersession chains.
- Relationships other than `supersedes` are asserted by callers. Persistora does not
  infer `supports` or `contradicts` from content.
- Edges cannot be edited or retracted by the application (append-only). Retraction
  would need a future `retracted_at` column, an expand-only migration.
- Traversal performance at scale has not been benchmarked. Indexes cover
  `(tenant_id, source_id, …)` through the unique constraint and
  `(tenant_id, target_id)`.
