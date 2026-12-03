# REST API v1

The machine-readable contract is [`openapi.json`](openapi.json) (OpenAPI 3.1, generated
from the code with `cognivex-server openapi`; CI fails if it is out of date). A running
server also serves it at `GET /openapi.json`.

## Conventions

- JSON only (`Content-Type: application/json`); unknown fields are rejected.
- Auth: `Authorization: Bearer cvx_…` (agent key) on `/v1/*`; the operator token on
  `/v1/admin/*`; optional metrics token on `/metrics`.
- Times are RFC 3339 / UTC. Ids are UUIDv7.
- Every response carries `x-request-id` (client-supplied value is propagated if valid).
- PATCH semantics: absent field = unchanged, `null` = clear (for nullable fields).

## Endpoints

| Method & path | Role | Purpose |
|---|---|---|
| `POST /v1/admin/tenants` | operator token | Create tenant + admin agent; returns `api_key` once. 404 if admin API disabled |
| `POST /v1/agents` | admin | Create agent (`name`, `role`, optional `rate_limit_per_minute`, `query_timeout_ms`); returns `api_key` once |
| `GET /v1/agents/me` | any | Authenticated agent |
| `POST /v1/memories` | writer, admin | Create. `Idempotency-Key` header (or body `idempotency_key`). 201 `created`; 200 `idempotent_replay` / `deduplicated` |
| `POST /v1/memories/batch` | writer, admin | Up to `COGNIVEX_MAX_BATCH_ITEMS` (500) creates in one request and one transaction; each item has the semantics of `POST /v1/memories` (put `idempotency_key` in the item; the header is rejected). `atomic` (default `true`): any invalid item → 400 `batch_rejected`, any idempotency conflict → 409 `idempotency_conflict`, nothing written, per-item `results`. `atomic: false`: valid items written, failures per item (200). 201 when every item was created. Charges one rate-limit token per item. See [Batch create](#batch-create) |
| `GET /v1/memories/{id}` | reader+ | Current state, or `?as_of=` past transaction time; `?include_embedding=true` |
| `PATCH /v1/memories/{id}` | owner or admin | New version; optional `expected_version`, `change_reason` |
| `DELETE /v1/memories/{id}` | owner or admin | Soft delete; `?purge=true` (admin) erases memory + history |
| `POST /v1/memories/search` | reader+ | Hybrid search; `vector_strategy` (`auto`/`exact`/`approximate`) and `ef_search` (1..1000); response `retrieval` reports the path taken (see [QUERY_ENGINE.md](../QUERY_ENGINE.md) §5) |
| `GET /v1/memories/{id}/versions` | reader+ | History; `limit` 1..100 (default 50), `after_version` cursor → `next_after_version` |
| `GET /v1/memories` | reader+ | Readable, live memories, newest first; `limit` 1..100, opaque `cursor` → `next_cursor`; filters `memory_type`, `owner` (agent id), `has_fact`, `fact_entity`, `fact_attribute` (case-insensitive, trimmed: the same fact key as search and conflicts) only narrow. No embeddings. Keyset on `(created_at, id)`: a write that commits after a client has paged past its `created_at` is not returned to that client (re-list from the start to catch up) |
| `GET /v1/stats` | reader+ | Counts in one snapshot over what the caller may read (`scope`: `tenant` for admins, `readable` otherwise). Relationship and supersession counts require both memories to be readable. `agents` is admin-only. Computed on every call (full scan of the caller's readable memories; not cached): poll sparingly on large tenants |
| `GET /v1/audit` | reader+ | Audit events, newest first: the tenant's for admins (`scope: tenant`), the caller's own otherwise (`own_agent`). Filters `action`, `outcome`, `actor`, `resource_id`; `before_id` cursor. Events hold ids, counts and codes only. Indexed per tenant, agent, action and resource (migration `20261205000001`) |
| `POST /v1/memories/conflicts`, `POST /v1/memories/consolidation` (read-only proposals), `POST /v1/memories/{id}/supersede`, `GET`/`POST /v1/memories/{id}/relationships`, `POST /v1/context/compile` | see [MEMORY_INTELLIGENCE.md](../MEMORY_INTELLIGENCE.md) | Memory intelligence (v0.3) |
| `GET /v1/agents`, `GET`/`PATCH /v1/agents/{id}`, `GET`/`POST /v1/agents/{id}/keys`, `DELETE /v1/agents/{id}/keys/{key_id}` | admin (an agent may read itself) | Agent governance and key rotation |
| `GET /health` | none | Liveness + version |
| `GET /ready` | none | DB reachable and migrations applied |
| `GET /metrics` | metrics token if configured | Prometheus metrics |
| `GET /openapi.json` | none | This contract |

## Errors

```json
{ "error": { "code": "version_conflict", "message": "…", "request_id": "…" } }
```

| HTTP | `code` |
|---|---|
| 400 | `invalid_request`, `batch_rejected` (atomic batch with invalid items) |
| 401 | `unauthorized` |
| 403 | `forbidden` (readable but not modifiable, or role too low) |
| 404 | `not_found` (also for memories you may not read) |
| 409 | `conflict`, `version_conflict`, `idempotency_conflict` |
| 413 | `payload_too_large` |
| 415 | `unsupported_media_type` |
| 429 | `rate_limited` (with `Retry-After`) |
| 502 | `embedding_provider_error` |
| 503 | `timeout` (request deadline), `unavailable` |
| 504 | `query_timeout` (statement timeout) |
| 500 | `internal` (details only in server logs, correlated by request id) |

## Batch create

`POST /v1/memories/batch` with `{"memories": [<create request>, …], "atomic": true}`.

- **Same guarantees per item as a single create.** Each item is validated, written under
  the caller's tenant scope (RLS and an explicit tenant filter), and gets one
  `memory_versions` row and one `audit_events` row (`details.batch: true`, no content)
  in the creating transaction. Idempotency keys and deduplication use the same advisory
  locks as single creates, so a batch and a single create cannot both create the same
  key or the same deduplicated content.
- **One transaction per batch.** Locks are taken in one statement in lock-id order, so
  concurrent batches do not deadlock each other. A deadlock with a concurrent single
  create is detected by PostgreSQL and the batch is retried (up to 3 attempts). The
  rows are written with one multi-row insert per table. All rows of a batch share one
  `created_at`, and ids are UUIDv7 in item order.
- **Modes.**
  - `atomic: true` (default) writes all items or none. A rejected batch answers 400 or
    409 with the usual `error` object plus `results`.
  - `atomic: false` writes the valid items and reports each failed item in `results`
    (`validation_error`, `idempotency_conflict`).
  - In both modes a database error (timeout, unavailable) fails the whole batch and
    writes nothing.
- **Response:** `created`, `idempotent_replays`, `deduplicated` and `failed`, plus
  `results[]` in request order: `index`, `status`, `id`, `error`. Memories are not
  echoed back; fetch them by id.
- **Limits:**
  - 1..`COGNIVEX_MAX_BATCH_ITEMS` items (default 500, at most 1000).
  - Body ≤ `COGNIVEX_MAX_BATCH_BODY_BYTES` (16 MiB default; this route only).
  - One rate-limit token per item, all or nothing. A batch larger than the agent's
    per-minute quota is always refused.
  - Server-side embeddings for items without one are computed one at a time within the
    request deadline.
  - Each statement runs under the agent's `statement_timeout`.
- **Clients:**
  - Rust `create_memories_batch`
  - Python `memories.create_batch`
  - TypeScript `memories.createBatch`
  - CLI `cognivex memory import FILE.jsonl --batch-size N [--partial]`

  Each client returns a rejected atomic batch as a result with `committed: false`.

## Limits

Content ≤64 KiB; metadata/provenance ≤16 KiB and depth ≤16; embedding dimension
1..4096, finite, non-zero; search `limit` ≤100; `query` ≤1024 chars; TTL ≤ ~10 years;
request body ≤`COGNIVEX_MAX_BODY_BYTES` (1 MiB default; the batch route has its own
`COGNIVEX_MAX_BATCH_BODY_BYTES`, 16 MiB); NUL bytes rejected.

## Versioning

`/v1` is the v0.x API and may change in minor releases until 1.0; changes are listed in
[CHANGELOG.md](../../CHANGELOG.md). Clients: Rust (`cognivex-client`), Python
(`sdk/python`), CLI, MCP.
