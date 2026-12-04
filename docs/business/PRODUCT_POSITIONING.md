# Product positioning

**Persistora DB** by Persistora Labs: *The database for autonomous intelligence.*
**Open-source, governed memory infrastructure for autonomous AI agents.**

Status: `v0.4.0-alpha.1` is the proposed first public alpha (release path B), awaiting
the maintainer's approval. It is **not tagged and nothing is published**. Alpha, not
production-ready, no external security audit. Apache-2.0, PostgreSQL ≥15 + pgvector.
Repository: <https://github.com/Persistora-Labs/persistora-db>.

Launch documents: [competitive positioning](COMPETITIVE_POSITIONING.md) ·
[business model](BUSINESS_MODEL.md) · [go-to-market](GO_TO_MARKET.md) ·
[pricing hypotheses](PRICING_HYPOTHESES.md) · [design partners](DESIGN_PARTNER_PROGRAM.md) ·
[pitch deck](PITCH_DECK.md) · [launch announcement (draft)](LAUNCH_ANNOUNCEMENT.md) ·
[3-minute demo](DEMO_SCRIPT.md).

## One paragraph

Agents that run for weeks accumulate facts that change, conflict and expire, and they
share them with other agents that should not see everything. Persistora DB is the memory
layer for that: an Apache-2.0 service on PostgreSQL + pgvector that gives every agent an
authenticated identity, keeps every memory with full bitemporal history, detects
conflicting facts with explicit rules, resolves them only with authorization, compiles
token-bounded context, and audits every change — with a REST API, TypeScript and Python
SDKs, a CLI, an MCP server (stdio and Streamable HTTP) and Persistora Studio, a browser
console for operators.

## Core alpha scope and experimental features

| Core alpha scope (`v0.4.0-alpha.1`) | **Experimental** in `v0.4.0-alpha.1` (APIs and storage may change without deprecation) |
|---|---|
| Memories with private / shared (tenant) visibility; temporal history and as-of reads; structured facts with deterministic conflict detection and supersession; hybrid retrieval; context compilation; typed memory graph; consolidation proposals; agent roles and permissions; audit; MCP (stdio + Streamable HTTP); Studio; Python and TypeScript SDKs; CLI; Helm chart | SQL query interface (read-only subset); transactional event streams (change feed); lifecycle policies; memory snapshots; writable memory branches; OIDC authentication |

## For whom

| Audience | Pain | What Persistora gives them |
|---|---|---|
| Teams building multi-agent systems | Agents overwrite or contradict each other; nobody knows which statement is current | Facts with validity time, deterministic conflict detection, transactional supersession, history |
| Platform / security engineers | Agent memory is an unaudited blob in a vector store | Per-agent keys, roles, tenant isolation enforced by PostgreSQL RLS, audit events without content |
| Operators | No way to inspect or correct what agents "know" | Persistora Studio: explorer, timelines, conflict resolution, context playground, graph, audit (plus experimental SQL, events, lifecycle, snapshot and branch screens) |
| Teams that cannot send data to a model provider | Memory products that require an external AI API | Works fully offline (`hash` or no embeddings; local embedding servers optional) |

## Differentiators (each is verifiable in this repository)

1. **Correctness over recall.** Conflicts are decided by structured facts and explicit
   rules, never by similarity scores or model output; supersession is one transaction
   with a version row, a `supersedes` edge and an audit event.
2. **Bitemporal history.** "What was true at T" and "what did we know at T" are both
   answerable after any change; history is append-only.
3. **Isolation you can test.** Unreadable resources are 404; graph traversal, context
   compilation, statistics and listings never reveal what the caller cannot read
   (negative tests in `tests/`).
4. **Boring infrastructure.** PostgreSQL does durability, backups and replication;
   Persistora adds stateless API replicas, a Helm chart and documented drills.
5. **Explainable retrieval.** Deterministic ranking with a per-result score breakdown.

## What we do not claim

- Not a new storage engine, not a distributed database, not a general-purpose database.
- Not production-ready or enterprise-certified: pre-release `v0.4.0-alpha.1` (proposed,
  not tagged), no external security audit, no SLA. Release readiness is tracked with evidence in `docs/DEVELOPMENT_STATUS.md`.
- Not a semantic model: embeddings come from a provider you choose (or none).
- No performance claims beyond `docs/BENCHMARKS.md`, which states its hardware and limits.

## Alternatives, honestly

General vector databases store and retrieve embeddings well but leave identity,
temporal validity, conflicts and audit to the application. Framework-level memory
modules are convenient inside one agent process but are not a shared, governed service.
Persistora sits between: a governed memory service that agent frameworks call. See
[COMPETITIVE_ANALYSIS.md §9](../COMPETITIVE_ANALYSIS.md#9-launch-refresh-for-v030-alpha1-2026-12-02)
for a sourced comparison, including where competitors are stronger, and
[COMPETITIVE_POSITIONING.md](COMPETITIVE_POSITIONING.md) for how to talk about it.

## Messages to avoid

"AI-native database", "replaces your database", "infinite memory", "zero data loss",
"enterprise-grade", "production-ready", any benchmark number not in `docs/BENCHMARKS.md`.
