# Persistora DB: product overview

**Persistora DB** by Persistora Labs. *The database for autonomous intelligence.*
**Open-source, governed memory infrastructure for autonomous AI agents.**

`v0.4.0-alpha.1` (proposed first public alpha, **not tagged, nothing published**) ·
alpha, **not production-ready** · Apache-2.0 · PostgreSQL ≥15 + pgvector ·
<https://github.com/Persistora-Labs/persistora-db>

## The problem

Agents that run for weeks accumulate facts that change, conflict and expire. Several
agents share those facts, but not every agent should see everything. When two agents
disagree, most memory stacks keep both silently or let a model pick, and nobody can
later answer "what did the agent believe on date X, and who told it?"

## What Persistora DB is

A memory **service** for AI agents, built on PostgreSQL and pgvector. Stateless API
replicas sit in front of one PostgreSQL database; durability, backups and replication
are PostgreSQL's.

### Core alpha scope

| Capability | In one line |
|---|---|
| Agent identity and permissions | Each agent has its own API key and role (admin, writer, reader); identity never comes from the request body |
| Memories | Episodic, semantic, procedural and working memories, with metadata, importance, confidence, expiry; **private** (default) or **shared** with the tenant |
| Temporal history | Optional structured fact (entity, attribute, value) with valid time; every change is a version (transaction time); `as_of` reads and searches |
| Conflicts | Deterministic rules on structured facts decide duplicate, temporal change or contradiction, and recommend a resolution. No LLM call |
| Supersession | Needs modify rights and runs in one transaction: version row, `supersedes` edge, audit event. Nothing is deleted |
| Hybrid retrieval | Keyword + vector + metadata search with a per-result score breakdown; exact or HNSW vector search chosen per query (keyword and recency only with `embedding_provider=none`) |
| Context compilation | Packs whole, current, readable memories into an approximate token budget; reports omissions and unresolved conflicts; escapes content |
| Memory graph | Typed, append-only relationships (`supersedes`, `derived_from`, `duplicate_of`, `related_to`, …), authorized per hop |
| Consolidation proposals | Read-only duplicate proposals; applying one is an explicit, authorized, audited call |
| Access | Server checks plus FORCEd PostgreSQL row-level security; unreadable resources return 404 |
| Audit | Every change writes an audit event with ids and outcomes, never memory content |
| Offline | Works with no AI provider (`embedding_provider=none` or the offline `hash` embedder); local embedding servers optional |

### Experimental in `v0.4.0-alpha.1`

Shipped, documented and DB-tested in CI, but **experimental**: APIs, wire formats and
storage may change in any later release without a deprecation period.

| Experimental feature | In one line |
|---|---|
| SQL query interface | One read-only `SELECT` of an allowlisted subset over virtual tables; never runs user SQL ([SQL.md](../../SQL.md)) |
| Transactional event streams | Content-free change feed (`GET /v1/events`, SSE), authorized per event ([EVENTS.md](../../EVENTS.md)) |
| Lifecycle policies | Read-only preview; apply is a dry run unless explicitly executed ([LIFECYCLE.md](../../LIFECYCLE.md)) |
| Memory snapshots | Durable, read-only sets of memory versions, re-authorized on every read ([SNAPSHOTS.md](../../SNAPSHOTS.md)) |
| Writable memory branches | Copy-on-write overlays on a snapshot; three-way compare; explicit, token-checked merge ([BRANCHES.md](../../BRANCHES.md)) |
| OIDC authentication | Bearer tokens from your identity provider, bound to agents by an admin ([AUTHENTICATION.md](../../AUTHENTICATION.md)) |

**Ways in:** REST `/v1` with OpenAPI 3.1 · Python SDK (`persistora`) and TypeScript SDK
(`@persistora-labs/sdk`) · Rust client · `persistora` CLI · `persistora-mcp` MCP server
(stdio and Streamable HTTP) · **Persistora Studio**, a browser console for operators
(explorer, timelines, conflict resolution, context playground, graph, audit, plus the
experimental SQL, events, lifecycle, snapshot and branch screens).

**Ways to run it:** Docker Compose five-minute quickstart (CI-tested) · Helm chart
(migration Job, restricted Pod Security, NetworkPolicy) · runbooks for backup, upgrade
and scaling.

## Who it is for (hypotheses, not validated by customers)

- **Multi-agent product teams** whose agents share changing facts about the same entities.
- **Platform and security teams** whose agent data cannot leave their infrastructure.
- **PostgreSQL-centric teams** that avoid adding a new data store.

## What is verified

Every claim here has a CI run behind it ([DEVELOPMENT_STATUS.md](../../DEVELOPMENT_STATUS.md),
[TEST_REPORT.md](../../TEST_REPORT.md)):

- 258 automated tests passed, 0 failed, in the stabilization run 47032073242 (73 of them
  against PostgreSQL), plus release drills (upgrade, mixed versions, replicas, HTTPS,
  backup/restore, PostgreSQL TLS) and a Kubernetes (Kind) end-to-end run. Later feature
  PRs record their own CI runs in DEVELOPMENT_STATUS.md.
- The 11-step Studio demo runs as a Playwright test against the real containers.
- On **synthetic, hand-labelled fixtures**: conflict rules accuracy 1.0 on 16
  well-formed cases (0.8 on all 20, including 4 known limitations); temporal answers
  16/16; 0 leaks in 77 access checks.

## What it is not (yet)

- **Not production-ready**, no external security audit, no SLA, no managed service.
- **No extraction:** Persistora does not turn conversations into facts; your agent, app
  or a reviewed model proposal supplies them. Free-text contradictions are invisible
  to the rules.
- **No QA benchmark score.** LoCoMo retrieval-only recall@10 is 0.588 with no embedding
  provider (keyword and filters only, no LLM); that is not comparable with published QA
  scores. Performance numbers come from shared GitHub runners; at 100K records Persistora
  was slower and larger than plain pgvector and Qdrant on the same runner
  ([BENCHMARKS.md](../../BENCHMARKS.md)).
- **Scale is PostgreSQL's.** Single primary; vector search is pgvector.
- **Not published yet.** The images `ghcr.io/persistora-labs/persistora-db:0.4.0-alpha.1`
  and `ghcr.io/persistora-labs/persistora-studio:0.4.0-alpha.1`, the chart
  `oci://ghcr.io/persistora-labs/charts/persistora-db` and the SDK packages appear only
  after the maintainer approves and tags the release.

## Try it

```bash
git clone https://github.com/Persistora-Labs/persistora-db && cd persistora-db
bash scripts/quickstart.sh   # PostgreSQL + Persistora DB + Studio, seeded with a demo conflict
```

Then follow [DEMO.md](../../DEMO.md). Questions, bugs and ideas: GitHub issues.
Security reports: privately, as described in [SECURITY.md](../../../SECURITY.md).
