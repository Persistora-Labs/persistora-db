# Product positioning

**Cognivex: open-source memory infrastructure for autonomous AI agents.**

## One paragraph

Agents that run for weeks accumulate facts that change, conflict and expire, and they
share them with other agents that should not see everything. Cognivex is the memory
layer for that: an Apache-2.0 service on PostgreSQL + pgvector that gives every agent an
authenticated identity, keeps every memory with full bitemporal history, detects
conflicting facts with explicit rules, resolves them only with authorization, compiles
token-bounded context, and audits every change — with a REST API, TypeScript and Python
SDKs, a CLI, an MCP server and Studio, a browser console for operators.

## For whom

| Audience | Pain | What Cognivex gives them |
|---|---|---|
| Teams building multi-agent systems | Agents overwrite or contradict each other; nobody knows which statement is current | Facts with validity time, deterministic conflict detection, transactional supersession, history |
| Platform / security engineers | Agent memory is an unaudited blob in a vector store | Per-agent keys, roles, tenant isolation enforced by PostgreSQL RLS, audit events without content |
| Operators | No way to inspect or correct what agents "know" | Studio: explorer, timelines, conflict resolution, context playground, graph, audit |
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
   Cognivex adds stateless API replicas, a Helm chart and documented drills.
5. **Explainable retrieval.** Deterministic ranking with a per-result score breakdown.

## What we do not claim

- Not a new storage engine, not a distributed database, not a general-purpose database.
- Not production-ready or enterprise-certified: pre-release 0.x, no external security
  audit, no SLA. Release readiness is tracked with evidence in `docs/DEVELOPMENT_STATUS.md`.
- Not a semantic model: embeddings come from a provider you choose (or none).
- No performance claims beyond `docs/BENCHMARKS.md`, which states its hardware and limits.

## Alternatives, honestly

General vector databases store and retrieve embeddings well but leave identity,
temporal validity, conflicts and audit to the application. Framework-level memory
modules are convenient inside one agent process but are not a shared, governed service.
Cognivex sits between: a governed memory service that agent frameworks call. See
`docs/COMPETITIVE_ANALYSIS.md` for a feature comparison with its assumptions.

## Messages to avoid

"AI-native database", "replaces your database", "infinite memory", "zero data loss",
"enterprise-grade", "production-ready", any benchmark number not in `docs/BENCHMARKS.md`.
