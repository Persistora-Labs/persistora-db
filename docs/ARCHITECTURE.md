# Architecture

Status legend: **Implemented** (code exists in 0.2.0-alpha.1), **Planned** (designed, not built),
**Experimental** (exists but unvalidated).

## 1. Overview

Persistora is a stateless Rust service in front of PostgreSQL + pgvector. All state lives
in PostgreSQL; any number of server replicas can point at the same database (rate limits
are then per replica — see limitations). The Helm chart runs it on Kubernetes.

```
┌───────────────────────── Access layer ──────────────────────────┐
│ REST /v1 (Axum)  · OpenAPI · CLI · Rust client · Python SDK     │ Implemented
│ MCP stdio server (persistora-mcp → REST)                          │ Implemented
│ gRPC · SQL interface · PostgreSQL wire · TypeScript SDK         │ Planned
├──────────────────────── Request pipeline ───────────────────────┤
│ observe: request id, deadline, metrics, access log              │ Implemented
│ pre-auth failure limiter (per client IP) → authenticate:        │ Implemented
│ API key → Principal, per-agent rate limit                       │
│ validate (persistora-core) → optional embedder → storage call     │ Implemented
├──────────────────────── AI intelligence layer ──────────────────┤
│ Deterministic hybrid ranking, explainable score breakdown       │ Implemented
│ Embedding providers: none / hash (offline) / OpenAI-compatible  │ Implemented
│ NL→query, context ranking models, workload forecasting,         │ Planned
│ anomaly detection, index/resource recommendations               │ Planned (v0.3)
├──────────────────────── Data engine ────────────────────────────┤
│ Agent memory (document-like rows + JSONB metadata + vectors)    │ Implemented
│ Temporal engine (bitemporal versions, as_of)                    │ Implemented
│ Relational/SQL, graph, KV, time-series, streaming, branching    │ Planned
├──────────────────────── Transaction layer ──────────────────────┤
│ PostgreSQL transactions (RC writes, RR snapshot reads + retry),  │ Implemented
│ row/advisory locks, optimistic concurrency, idempotency keys    │
│ Native WAL/MVCC/recovery                                        │ Planned (v0.5)
├──────────────────────── Storage layer ──────────────────────────┤
│ PostgreSQL heap + GIN (FTS, JSONB) + pgvector HNSW              │ Implemented
│ Tiering, object storage, native engine                          │ Planned
├──────────────────────── Distributed / control plane ────────────┤
│ Helm chart, migration Job, metrics listener, graceful drain      │ Implemented
│ Replication, Raft, sharding, K8s operator                       │ Planned (v0.7)
└─────────────────────────────────────────────────────────────────┘
```

## 2. Crates

See the crate map in [AGENTS.md](../AGENTS.md#1-crate-map). Dependency direction:
`core` ← `auth` ← `storage` ← `server`; `core` ← `client` ← `cli`, `mcp`. `core` has no
I/O, which keeps validation and ranking unit- and property-testable.

## 3. Request lifecycle (`POST /v1/memories/search`)

1. `observe` assigns/propagates `x-request-id` (task-local, echoed in errors and audit),
   applies the request deadline (`PERSISTORA_REQUEST_TIMEOUT_MS`, default 30 s), records
   `persistora_http_requests_total` / latency histograms by route template.
2. `authenticate` parses `Authorization: Bearer cvx_<64 hex>`, looks up SHA-256(key) in
   `api_keys` joined to an enabled agent, applies the agent's token bucket, and attaches
   `Ctx { principal, request_id }`.
3. The handler validates the body (`deny_unknown_fields`, limits), optionally embeds the
   query, and calls `Store::search`.
4. `Store::search` opens a REPEATABLE READ scoped transaction (`cognivex.tenant_id`,
   `statement_timeout`), captures one `now()`, runs keyword/vector/filter candidate
   queries (vector only within the requested embedding space), loads rows, ranks them in
   Rust (`persistora_core::ranking`), writes a read-audit event and commits — all from one
   snapshot (TRANSACTION_MODEL.md §2a).

## 4. Deployment topology

- Docker Compose: `postgres` (pgvector, digest-pinned, not published to host), one-shot
  `migrate` (owner role) and `persistora` (runtime role, read-only root FS, published on
  127.0.0.1:8080). Implemented.
- Kubernetes (Helm chart, [deployment/KUBERNETES.md](deployment/KUBERNETES.md)): stateless
  Deployment + migration Job (hook or GitOps) + wait-for-schema init container, API and
  metrics ClusterIP Services, NetworkPolicy, optional Ingress/HPA/PDB/ServiceMonitor/
  PrometheusRule; PostgreSQL external, CloudNativePG or demo StatefulSet. Implemented;
  decision record [ADR 0008](adr/0008-kubernetes-deployment-model.md).
- Probes: `/health` (liveness; never touches the database), `/ready` (database,
  complete schema, not draining).
- Operator/Terraform: Planned.

## 5. Key design decisions

See ADRs: [0001](adr/0001-postgresql-pgvector-initial-storage.md),
[0002](adr/0002-rust-axum-tokio-sqlx.md),
[0003](adr/0003-api-key-auth-and-tenant-isolation-rls.md),
[0004](adr/0004-bitemporal-versioning.md),
[0005](adr/0005-deterministic-hybrid-ranking.md),
[0006](adr/0006-mcp-stdio-server-over-rest.md),
[0007](adr/0007-optional-embedding-providers.md).
Competitive context: [COMPETITIVE_ANALYSIS.md](COMPETITIVE_ANALYSIS.md).

## 6. Known architectural limitations

- Single PostgreSQL primary; HA/replication delegated to PostgreSQL tooling.
- Rate limiting (per agent and pre-auth) is in-process memory; N replicas ⇒ N× the
  configured limit.
- Every request performs an API-key lookup query (no cache; revocation is immediate).
- Vector search relies on pgvector HNSW with post-filtering (see QUERY_ENGINE.md).
