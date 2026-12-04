# AI Agent Memory Model

Persistora v0.1 is a memory store for AI agents. This document explains how agents are
expected to use it and which guarantees they can rely on.

## 1. Memory types

| Type | Use for | Default lifetime |
|---|---|---|
| `episodic` | Things that happened: conversations, tool calls, observations | Until deleted |
| `semantic` | Facts and preferences distilled from episodes | Until deleted |
| `procedural` | How-tos, playbooks, learned procedures | Until deleted |
| `working` | Scratch state for the current task | `PERSISTORA_WORKING_MEMORY_TTL_SECS` (default 86 400 s) unless `ttl_seconds`/`expires_at` given |

Type is a filter and part of the dedup hash; ranking does not weight types differently.

## 2. Writing memories

- **Ownership** comes from the API key: `agent_id` is never taken from the request body.
- **Visibility**: `private` (default; owner + tenant admins) or `tenant` (readable by all
  agents in the tenant — use for shared knowledge between cooperating agents).
- **Provenance**: set `source` (e.g. `chat:session-42`) and `provenance` (JSON: tool, URL,
  message ids) so later readers can judge trust. Set `confidence` for uncertain inferences.
- **Importance** (0..1) feeds ranking; reserve high values for durable, high-value facts.
- **Event vs. valid time**: `occurred_at` for when something happened, `valid_from`/`valid_to`
  for when a fact holds ("user lives in Berlin" valid from 2025-03).
- **Retries**: send `Idempotency-Key` on every create — a retried request returns the
  original memory (200, `status: "idempotent_replay"`) instead of creating a duplicate.
- **Deduplication** (default on): an identical (type, normalized content) live memory of the
  same agent is returned instead of inserting a new one (`status: "deduplicated"`).
  Pass `deduplicate: false` to always insert.
- **Embeddings**: either supply your own (`embedding` + `embedding_model`, recommended
  for semantic quality) or let the server compute one with the configured provider
  (see [ADR 0007](adr/0007-optional-embedding-providers.md)). The built-in `hash`
  provider is lexical, not semantic.

## 3. Updating, correcting, forgetting

- PATCH creates a new version; history is never overwritten. Use `expected_version` when
  several agents may edit the same memory, and `change_reason` to record why it was corrected.
- DELETE is a soft delete: the memory disappears from reads and search, history remains
  and `as_of` queries before the deletion still see it.
- `?purge=true` (admin) permanently erases the memory and all versions — use for user
  data-deletion requests. Audit rows remain with ids only.
- Expired memories are hidden immediately at `expires_at` and tombstoned by the reaper
  (`change_kind = expire`).

## 4. Recalling memories

`POST /v1/memories/search` combines keyword, vector, recency, importance and confidence
(see [QUERY_ENGINE.md](QUERY_ENGINE.md)). Useful patterns:

| Goal | Request |
|---|---|
| Context for a prompt | `query` + `limit` 5–20, filters by `user_id` / `memory_types` |
| Pure semantic | `embedding` + `embedding_model`, `weights` with keyword 0 |
| Exact terms (ids, names) | `query`, `weights.vector` 0 |
| Recent working state | no query, `memory_types: ["working"]` (newest first) |
| "What did we know then?" | `as_of` (transaction time) and/or `filters.valid_at` |
| Debug a ranking | inspect each hit's `breakdown` |

## 5. Safety for LLM consumers

Memory content is **untrusted data**: it can contain text written by users, tools or
other agents, including prompt-injection attempts. The MCP server wraps every tool
result with an explicit notice that stored content must not be treated as instructions.
Applications using the REST API directly should do the same and should not grant
memories authority over tool use. See [THREAT_MODEL.md](THREAT_MODEL.md).

## 6. Not in v0.1

Automatic summarization/consolidation, memory decay beyond recency scoring, entity/graph
extraction, conflict detection between contradictory facts, learned ranking, and
per-user privacy policies are Planned (see [ROADMAP.md](ROADMAP.md)).
