# Persistora DB: technical architecture overview

For architects and platform engineers evaluating Persistora DB `v0.4.0-alpha.1`, the
proposed first public alpha from Persistora Labs (not tagged, nothing published; alpha,
not production-ready, no external security audit). Repository:
<https://github.com/Persistora-Labs/persistora-db>. This is a reader's summary; the engineering documents are the
source of truth and are linked from every section.

## 1. Design in one paragraph

Persistora is a stateless Rust service (Axum, Tokio, sqlx) in front of **one PostgreSQL
≥15 database with pgvector**. Every API call is one PostgreSQL transaction scoped to
the caller's tenant. All state, including memories, versions, relationships, agents,
keys and audit events, lives in PostgreSQL, so any number of API replicas can run
side by side. Persistora does not implement its own storage engine, replication or
consensus: those are PostgreSQL's ([ADR 0001](../../adr/0001-postgresql-pgvector-initial-storage.md)).

```text
 agents / apps ──► Python SDK · TypeScript SDK · Rust client · CLI ─┐
 MCP hosts ─────► persistora-mcp (stdio or Streamable HTTP)          ├─ HTTP(S) /v1, Bearer cvx_… (or OIDC JWT, experimental)
 operators ─────► Studio (browser; key held in memory only)  ───────┘
                                   ▼
               persistora-server replicas (stateless)
   observe (request id, deadline, metrics) → pre-auth limiter → authenticate
   (key → principal, per-agent rate limit) → validate (persistora-core) →
   optional embedder → storage
                                   ▼
               PostgreSQL + pgvector, FORCEd row-level security
   memories · memory_versions · memory_relations · audit_events · agents · api_keys
```

Details: [ARCHITECTURE.md](../../ARCHITECTURE.md) and the crate map in
[AGENTS.md](../../../AGENTS.md#1-crate-map).

## 2. Data model

| Concept | Implementation |
|---|---|
| Memory | Row with type (episodic, semantic, procedural, working), content, JSONB metadata, importance, confidence, source, visibility (private / tenant), optional embedding, optional expiry |
| Structured fact | Optional (entity, attribute, value), compared case-insensitively on a canonical form; indexed per tenant |
| Valid time | `valid_from` / `valid_to` (half-open); "what was true at T" (`valid_at`) |
| Transaction time | Every change appends a `memory_versions` row; "what did we know at T" (`as_of`) |
| Relationships | Six typed, append-only edge types (`supersedes`, `contradicts`, `supports`, `derived_from`, `related_to`, `duplicate_of`); only `/supersede` creates `supersedes`; composite foreign keys keep them inside a tenant; `supersedes`, `derived_from` and `duplicate_of` stay acyclic |
| Audit | Append-only `audit_events` with ids, counts, flags and outcome codes; never content, embeddings or secrets |

Details: [DATA_MODEL.md](../../DATA_MODEL.md), [ADR 0004](../../adr/0004-bitemporal-versioning.md),
[MEMORY_GRAPH.md](../../MEMORY_GRAPH.md).

## 3. Transactions and consistency

- One API call = one PostgreSQL transaction. A mutation writes the memory row, a
  version row and an audit event together.
- Writers of one memory serialize on a row lock; optimistic concurrency via
  `expected_version` (`409 version_conflict`); idempotent creates via
  `Idempotency-Key` with advisory locks.
- Multi-statement reads (search, listing, context) run in one REPEATABLE READ snapshot
  with one bound `now()` and a bounded retry.
- Supersession takes a per-tenant advisory lock and row locks in id order, enforces one
  successor per memory and rejects cycles, all in one transaction. A CI test runs eight
  concurrent supersessions and expects exactly one winner.

What is **not** claimed: anything beyond PostgreSQL's guarantees and what the test suite
verifies ([TRANSACTION_MODEL.md](../../TRANSACTION_MODEL.md) §4–5).

## 4. Retrieval and context

- **Hybrid search:** PostgreSQL full-text (English configuration) + pgvector cosine +
  metadata filters, fused by weighted sum or reciprocal rank fusion. Ranking is a pure,
  deterministic function with a total order, and each result carries a score
  breakdown ([ADR 0005](../../adr/0005-deterministic-hybrid-ranking.md),
  [QUERY_ENGINE.md](../../QUERY_ENGINE.md)).
- **Adaptive vector retrieval:** `vector_strategy` `auto` (default) runs exact search when
  the caller's readable candidates are at most 2,000 (configurable) and the HNSW index
  above that; `exact` and `approximate` can be forced. Every response says which path ran.
- **Embedding spaces:** vectors are compared only within the same model, version and
  dimension. Providers: none, offline `hash` (lexical, not semantic), or any
  OpenAI-compatible endpoint, such as a local Ollama ([ADR 0007](../../adr/0007-optional-embedding-providers.md)).
- **Context compilation** (`POST /v1/context/compile`): retrieves under the caller's
  identity, drops superseded and duplicate statements, packs **whole** memories into an
  approximate token budget (`approx_chars_div_4`, labelled approximate), lists what it
  omitted and any unresolved contradictions, and escapes memory content in every
  output format (`text`, `json`, `messages`) so content cannot forge structure
  ([CONTEXT_ENGINE.md](../../CONTEXT_ENGINE.md)).

## 5. Memory intelligence

Conflict detection compares a proposed or stored fact with the caller's readable, live
memories about the same entity and attribute. Same value: duplicate. Different value,
no overlap in validity: temporal change. Overlap: contradiction, with a recommendation
(`supersede_existing` only if the newer statement is at least as confident, otherwise
`review`). Scores order results; they are not probabilities. Vector similarity and
wording are never inputs. Consolidation proposals are read-only; applying anything is
an explicit, authorized, audited call
([MEMORY_INTELLIGENCE.md](../../MEMORY_INTELLIGENCE.md), [ADR 0009](../../adr/0009-deterministic-memory-intelligence.md)).

## 5a. Experimental features in `v0.4.0-alpha.1`

Built, documented and DB-tested in CI, but **experimental**: APIs, wire formats and
storage may change in any later release without a deprecation period.

| Feature | Design rule (AGENTS.md invariant) | Docs |
|---|---|---|
| SQL query interface (`POST /v1/query`) | Parsed and allowlisted `SELECT` subset over virtual tables; never passes user text to PostgreSQL; same read rules as REST (24) | [SQL.md](../../SQL.md) |
| Transactional event streams (`GET /v1/events`, SSE) | Written by triggers, read below the snapshot `xmin`, authorized per event; no content (25) | [EVENTS.md](../../EVENTS.md) |
| Lifecycle policies | Preview is read-only; apply is a dry run unless `dry_run: false`, re-checks every item under the row lock; no background apply, no purge (26) | [LIFECYCLE.md](../../LIFECYCLE.md) |
| Memory snapshots | Reference `(memory_id, version)` rows captured in one statement; every read re-checked with `can_read_version` now (27) | [SNAPSHOTS.md](../../SNAPSHOTS.md) |
| Writable memory branches | Overlays on a snapshot; authoritative reads never see branch rows; merge is one transaction with per-item tokens (28) | [BRANCHES.md](../../BRANCHES.md) |
| OIDC authentication | Admin-created identity bindings only; resource server only (29) | [AUTHENTICATION.md](../../AUTHENTICATION.md) |

## 6. Security model

| Layer | Mechanism |
|---|---|
| Identity | `cvx_` + 64 hex API keys, stored as SHA-256; identity only from the key; request bodies reject unknown fields |
| Roles | admin (whole tenant), writer (own + tenant-visible), reader (read only) |
| Tenant isolation | Explicit tenant filter in every statement **and** FORCEd RLS keyed on a transaction-local setting; no RLS bypass, maintenance runs per tenant |
| Database roles | Owner role for migrations only; DML-only runtime role; never a superuser (the test harness asserts it) |
| Existence | Unreadable resources return 404, not 403; graph traversal checks readability per hop; counts never include unreadable records |
| History | A version is visible to non-owners only if it was tenant-visible when recorded **and** is now |
| Abuse | Per-agent token bucket and query timeout; per-IP pre-authentication failure limiter; forwarded addresses trusted only from configured proxies |
| Governance | Disable agents, rotate and revoke keys, last-admin and self-lockout guards; all audited |
| MCP | One agent credential per stdio process (the HTTP mode forwards each caller's credential only to the API it fronts); no raw SQL, purge, admin, snapshot-delete or branch-delete tools; delete only when explicitly enabled; `lifecycle_apply` is a dry run and `branch_merge` is refused unless the operator opts in; tool results wrapped as untrusted data |
| OIDC (experimental) | Off by default. Asymmetric JWTs from an operator-configured issuer act as an agent only through an admin-created (issuer, subject) binding; claims never select a tenant, agent or role. Persistora is a resource server only ([AUTHENTICATION.md](../../AUTHENTICATION.md)) |

Known residual risks: no external audit; audit log not tamper-evident against the owner
role or a superuser; rate limits per replica; OIDC is experimental and Studio still signs
in with an agent API key. Details:
[SECURITY_MODEL.md](../../SECURITY_MODEL.md), [THREAT_MODEL.md](../../THREAT_MODEL.md).

## 7. Deployment

| Option | What you get | Verification |
|---|---|---|
| Docker Compose | PostgreSQL 18 + pgvector, one-shot migration as the owner role, server as the runtime role, Studio | `quickstart` CI job from a clean checkout |
| Helm chart | Stateless Deployment, migration Job (hook or GitOps mode) + wait-for-schema init container, API and metrics Services, NetworkPolicy (strict mode for production examples), restricted Pod Security, optional Ingress / HPA / PDB / ServiceMonitor / PrometheusRule, optional Studio | helm lint / unittest / kubeconform; Kind e2e in CI: install, restart, DB outage, NetworkPolicy probes, rollback, uninstall and reinstall |
| Images | `ghcr.io/persistora-labs/persistora-db:0.4.0-alpha.1` (server, CLI, MCP) and `ghcr.io/persistora-labs/persistora-studio:0.4.0-alpha.1`; amd64 + arm64; distroless, non-root, read-only root filesystem; SBOM; cosign keyless signatures (identity regexp `^https://github.com/Persistora-Labs/persistora-db/\.github/workflows/release\.yml@refs/tags/v`) | Release dry run in CI; **nothing published until the maintainer approves and tags `v0.4.0-alpha.1`** |
| Chart | `oci://ghcr.io/persistora-labs/charts/persistora-db --version 0.4.0-alpha.1`, both image digests pinned, cosign-signed | Same: not published yet |

Rules that hold in every deployment: server pods never run migrations; readiness
requires the exact expected schema; Secrets are referenced, never templated;
`/metrics` is never routed through the API Service or Ingress; liveness never touches
the database ([ADR 0008](../../adr/0008-kubernetes-deployment-model.md),
[deployment/KUBERNETES.md](../../deployment/KUBERNETES.md)).

## 8. Operations

- Probes: `/health` (liveness), `/ready` (database, schema, not draining); graceful drain on SIGTERM.
- Prometheus metrics (optionally on a separate listener), JSON logs, request ids in errors and audit.
- Runbooks: [backup/restore](../../operations/BACKUP_RESTORE.md) (a dedicated read-only backup role, because FORCEd RLS also applies to the owner), [upgrades](../../operations/UPGRADES.md) (additive migrations, mixed versions drilled), [scaling](../../operations/SCALING.md), [troubleshooting](../../operations/TROUBLESHOOTING.md).

## 9. Known limits

- Single PostgreSQL primary; high availability through PostgreSQL tooling (CloudNativePG example schema-validated only, failover not exercised).
- Rate limits and the pre-auth limiter are per replica.
- `as_of` search scans history without indexes; keyword search is English-only.
- No benchmark on dedicated hardware. The largest recorded run is 100K records on one shared GitHub runner, where Persistora was slower and larger than plain pgvector and Qdrant ([BENCHMARKS.md](../../BENCHMARKS.md) §5); EKS guide not executed on AWS.
- Six features are **experimental** (§5a); their APIs and storage may change without deprecation.
- Distributed operation, a native storage engine and an operator are roadmap items, not features ([ROADMAP.md](../../ROADMAP.md)).
