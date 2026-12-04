# Persistora: product overview

**Open-source, governed memory infrastructure for autonomous AI agents.**
`v0.3.0-alpha.1` · public alpha, **not production-ready** · Apache-2.0 ·
<https://github.com/Persistora-Labs/persistora-db>

## The problem

Agents that run for weeks accumulate facts that change, conflict and expire. Several
agents share those facts, but not every agent should see everything. When two agents
disagree, most memory stacks keep both silently or let a model pick, and nobody can
later answer "what did the agent believe on date X, and who told it?"

## What Persistora is

A memory **service** for AI agents, built on PostgreSQL and pgvector. Stateless API
replicas sit in front of one PostgreSQL database; durability, backups and replication
are PostgreSQL's.

| Capability | In one line |
|---|---|
| Agent identity | Each agent has its own API key and role (admin, writer, reader); identity never comes from the request body |
| Memories | Episodic, semantic, procedural and working memories, with metadata, importance, confidence, expiry |
| Facts with time | Optional structured fact (entity, attribute, value) with valid time; every change is a version (transaction time); `as_of` reads and searches |
| Conflicts | Deterministic rules on structured facts decide duplicate, temporal change or contradiction, and recommend a resolution. No LLM call |
| Resolution | Supersession needs modify rights and runs in one transaction: version row, `supersedes` edge, audit event. Nothing is deleted |
| Retrieval | Hybrid keyword + vector + metadata search with a per-result score breakdown; exact or HNSW vector search chosen per query |
| Context | Packs whole, current, readable memories into an approximate token budget; reports omissions and unresolved conflicts; escapes content |
| Access | Private or tenant visibility; server checks plus FORCEd PostgreSQL row-level security; unreadable resources return 404 |
| Audit | Every change writes an audit event with ids and outcomes, never memory content |
| Offline | Works with no AI provider (`embedding_provider=none` or the offline `hash` embedder); local embedding servers optional |

**Ways in:** REST `/v1` with OpenAPI 3.1 · Python and TypeScript SDKs · Rust client ·
`persistora` CLI · `persistora-mcp` MCP server · **Studio**, a browser console for
operators (explorer, timelines, conflict resolution, context playground, graph, audit).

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

- 258 automated tests passed, 0 failed, in the final stabilization run (73 of them
  against PostgreSQL), plus release drills (upgrade, mixed versions, replicas, HTTPS,
  backup/restore, PostgreSQL TLS) and a Kubernetes (Kind) end-to-end run.
- The 11-step Studio demo runs as a Playwright test against the real containers.
- On **synthetic, hand-labelled fixtures**: conflict rules accuracy 1.0 on 16
  well-formed cases (0.8 on all 20, including 4 known limitations); temporal answers
  16/16; 0 leaks in 77 access checks.

## What it is not (yet)

- **Not production-ready**, no external security audit, no SLA, no managed service.
- **No extraction:** Persistora does not turn conversations into facts; your agent, app
  or a reviewed model proposal supplies them. Free-text contradictions are invisible
  to the rules.
- **No QA benchmark score.** LoCoMo retrieval-only recall@10 is 0.588 with a lexical
  embedder; that is not comparable with published QA scores. Performance numbers are
  shared-runner smoke tests only ([BENCHMARKS.md](../../BENCHMARKS.md)).
- **Scale is PostgreSQL's.** Single primary; vector search is pgvector.
- **Not published yet.** Images, chart and SDK packages appear only after the
  maintainer tags the release.

## Try it

```bash
git clone https://github.com/Persistora-Labs/persistora-db && cd PERSISTORA
bash scripts/quickstart.sh   # PostgreSQL + Persistora + Studio, seeded with a demo conflict
```

Then follow [DEMO.md](../../DEMO.md). Questions, bugs and ideas: GitHub issues.
Security reports: privately, as described in [SECURITY.md](../../../SECURITY.md).
