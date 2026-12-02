# Roadmap

Milestones are intentions, not commitments. Each milestone ships only with tests that
demonstrate its claims; performance claims require published benchmarks
([BENCHMARKS.md](BENCHMARKS.md)). Competitive rationale: [COMPETITIVE_ANALYSIS.md](COMPETITIVE_ANALYSIS.md).

## v0.1 — Agent memory on PostgreSQL (done, unreleased; merged in PR #1)

Implemented: memory CRUD, bitemporal versions and `as_of`, deterministic hybrid search,
multi-tenant auth with RLS, audit, metrics, REST/OpenAPI, Rust client, CLI, MCP stdio
server, Python SDK, Compose, CI. Status: [DEVELOPMENT_STATUS.md](DEVELOPMENT_STATUS.md).

## v0.2.0-alpha.1 — Kubernetes, security and performance hardening (current)

Done (see CHANGELOG and DEVELOPMENT_STATUS for evidence): consistent search snapshots,
embedding-space enforcement, agent/key governance API, pre-auth abuse limiter, narrowed
runtime privileges, metrics listener, graceful drain, hardened multi-arch image, Helm
chart with Kind e2e in CI, release workflow (GHCR, cosign, attestations, Helm OCI),
deployment/operations docs, 10K-record CI benchmark with EXPLAIN capture.

Remaining before a v0.2.0 stable:
- 100K/1M benchmarks on documented hardware, comparison with plain pgvector and Qdrant.
- Filtered-ANN recall measurement (single agent among many) and mitigation.
- Shared (cross-replica) rate limiting; HPA validated under load.
- Indexed or partitioned history for `as_of` search; audit retention automation.
- CNPG failover and backup/restore drills in CI; TLS serving tested end to end.
- Per-tenant text-search language; TypeScript SDK; MCP over Streamable HTTP.

## v0.3 — Memory intelligence

- Consolidation: summarize episodic memories into semantic ones, with provenance links.
- Contradiction detection between memories; confidence decay policies.
- Entity extraction and a lightweight memory graph (relations between memories).
- Learned re-ranking as an *optional* stage behind the deterministic ranker, with
  offline evaluation datasets.
- Natural-language → structured search filters (opt-in, explainable).

## v0.4 — Query surface

- SQL read interface over memories (via PostgreSQL views or a query layer).
- Event streams / change feed (webhooks or logical replication based).
- Branching/snapshots of agent memory for experiments.

## v0.5 — Storage engine evaluation

- Evaluate a Rust-native engine behind the `Store` interface (criteria in
  [STORAGE_ENGINE.md](STORAGE_ENGINE.md)); adopt only with a measured advantage.
- Tiering of cold history to object storage.

## v0.6 — Operations

- Kubernetes operator, Terraform examples (Helm chart shipped in v0.2).
- Backup/restore automation and drills, external audit sinks, OIDC for operators.

## v0.7+ — Distributed

- Sharded, consensus-replicated deployment ([DISTRIBUTED_DESIGN.md](DISTRIBUTED_DESIGN.md)),
  validated by deterministic simulation and fault-injection testing before release.

## Explicit non-goals (for now)

General-purpose OLTP/OLAP database, PostgreSQL wire-protocol compatibility, hosted
cloud service, and any feature that cannot be verified by tests in this repository.
