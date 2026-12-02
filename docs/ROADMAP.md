# Roadmap

Milestones are intentions, not commitments. Each milestone ships only with tests that
demonstrate its claims; performance claims require published benchmarks
([BENCHMARKS.md](BENCHMARKS.md)). Competitive rationale: [COMPETITIVE_ANALYSIS.md](COMPETITIVE_ANALYSIS.md).

## v0.1 — Agent memory on PostgreSQL (current, unreleased)

Implemented: memory CRUD, bitemporal versions and `as_of`, deterministic hybrid search,
multi-tenant auth with RLS, audit, metrics, REST/OpenAPI, Rust client, CLI, MCP stdio
server, Python SDK, Compose, CI. Status: [DEVELOPMENT_STATUS.md](DEVELOPMENT_STATUS.md).

## v0.2 — Hardening and measurement

- CI green on all jobs; first published benchmark run.
- Filtered-ANN recall measurement and mitigation (problem P1).
- Key/agent management API (rotate, revoke, disable, list).
- Indexed or partitioned history for `as_of` search.
- Per-tenant text-search language; TypeScript SDK; MCP over Streamable HTTP.
- TLS feature tested. (Done in v0.1: startup guard against RLS-bypassing roles,
  least-privilege owner/runtime roles, no RLS bypass.)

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

- Helm chart, Kubernetes operator, Terraform examples.
- Backup/restore automation and drills, external audit sinks, OIDC for operators.

## v0.7+ — Distributed

- Sharded, consensus-replicated deployment ([DISTRIBUTED_DESIGN.md](DISTRIBUTED_DESIGN.md)),
  validated by deterministic simulation and fault-injection testing before release.

## Explicit non-goals (for now)

General-purpose OLTP/OLAP database, PostgreSQL wire-protocol compatibility, hosted
cloud service, and any feature that cannot be verified by tests in this repository.
