# DRAFT: launch announcement for Persistora DB `v0.4.0-alpha.1`

> **DRAFT. DO NOT PUBLISH.**
>
> - `v0.4.0-alpha.1` is the **proposed** first public alpha (release path B). It awaits the maintainer's approval; it is **not tagged and nothing is published** (no images, chart, SDK packages, MCP Registry entry or website).
> - Publishing needs the maintainer to approve and tag `v0.4.0-alpha.1`, `release.yml` to succeed, the packages to be published, and the maintainer's explicit approval of this text. Agents never post it.
> - On publication day, re-check every link, every "available" statement and every competitor reference against [COMPETITIVE_ANALYSIS.md §9](../COMPETITIVE_ANALYSIS.md#9-launch-refresh-for-v030-alpha1-2026-12-02) (checked 2026-12-02). Then delete this box and the checklist at the end.

---

## Persistora DB `v0.4.0-alpha.1`: open-source, governed memory infrastructure for autonomous AI agents

*The database for autonomous intelligence. An alpha release from Persistora Labs. Not production-ready.*

Agents that run for weeks don't only need to remember. They need to remember
**correctly**:
- facts change, and two agents can disagree about the same fact;
- some agents must not see what others wrote;
- when something goes wrong, someone has to answer "what did the agent believe on
  Tuesday, and who told it?".

Today we are releasing the first public alpha of **Persistora DB**. It is an Apache-2.0
memory service for AI agents, built on PostgreSQL ≥15 and pgvector.

### What it does

- **Every agent has its own identity.** Agents authenticate with their own API keys and roles (admin, writer, reader). Every read path returns only what that agent may read. This is enforced by the server *and* by PostgreSQL row-level security. Unreadable records return 404, so their existence does not leak.
- **Shared and private memory.** A memory is private to its agent by default, or shared with the tenant.
- **Facts with time.** A memory can carry a structured fact (entity, attribute, value) with a validity period. History is bitemporal: you can ask what was true at a point in time, and what was known at a point in time.
- **Conflicts are decided by rules, not by a model.** When two statements about the same entity and attribute disagree, Persistora reports a conflict with the rule that fired and a recommended resolution. Resolving it (supersession) needs modify rights. It is one transaction: a version row, a `supersedes` relationship and an audit event, with nothing deleted.
- **Context within a budget.** `POST /v1/context/compile` packs whole, currently valid, readable memories into an approximate token budget. It lists what it left out and any unresolved contradictions, and escapes memory content in every output format.
- **Retrieval you can inspect.** Hybrid keyword + vector search with a per-result score breakdown. Vector search runs exact for small readable sets and HNSW above that, and every response says which path ran.
- **A typed memory graph and proposals, not silent merges.** Relationships are typed and append-only. Read-only consolidation proposals list duplicate statements; applying one is an explicit, authorized, audited call.
- **Audited.** Every change writes an audit event with ids and outcomes, never memory content.
- **Works offline.** No external AI service is required (`embedding_provider=none`). Embeddings are optional and can come from a local model.
- **Ways in:** REST `/v1` with OpenAPI, the Python SDK (`persistora`) and TypeScript SDK (`@persistora-labs/sdk`), a Rust client, the `persistora` CLI, an MCP server (stdio and Streamable HTTP), and **Persistora Studio**, a browser console for operators.
- **Ways to run it:** Docker Compose (a quickstart that CI runs verbatim from a clean clone), a Helm chart (migration Job, NetworkPolicy, restricted pod security), and runbooks for backup, upgrade and scaling.

### Experimental in this release

These ship in `v0.4.0-alpha.1`, are documented and are DB-tested in CI, but they are
**experimental**: their APIs, wire formats and storage may change in any later release
without a deprecation period. Try them; do not build production workflows on them.

- **SQL query interface:** one read-only `SELECT` of an allowlisted subset over virtual tables. It never runs user SQL ([SQL.md](../SQL.md)).
- **Transactional event streams:** a content-free change feed, authorized per event ([EVENTS.md](../EVENTS.md)).
- **Lifecycle policies:** read-only previews; applying is a dry run unless explicitly executed ([LIFECYCLE.md](../LIFECYCLE.md)).
- **Memory snapshots:** durable, read-only sets of memory versions, re-authorized on every read ([SNAPSHOTS.md](../SNAPSHOTS.md)).
- **Writable memory branches:** copy-on-write overlays on a snapshot, a three-way comparison and an explicit, token-checked merge ([BRANCHES.md](../BRANCHES.md)).
- **OIDC authentication:** access tokens from your identity provider, bound to agents by an admin ([AUTHENTICATION.md](../AUTHENTICATION.md)).

### Try it

```bash
git clone https://github.com/Persistora-Labs/persistora-db && cd persistora-db
bash scripts/quickstart.sh     # PostgreSQL + Persistora DB + Studio, seeded with a demo conflict
```

Open http://127.0.0.1:3000 and follow the demo:
[docs/DEMO.md](../DEMO.md). The same 11 steps run as an automated test in CI.

**[Checklist: keep the lines below only if `release.yml` and `publish-packages.yml` published them.]**

```bash
helm install persistora-db oci://ghcr.io/persistora-labs/charts/persistora-db --version 0.4.0-alpha.1
docker pull ghcr.io/persistora-labs/persistora-db:0.4.0-alpha.1
docker pull ghcr.io/persistora-labs/persistora-studio:0.4.0-alpha.1
pip install persistora==0.4.0a1
npm install @persistora-labs/sdk@next        # 0.4.0-alpha.1
```

Images and chart are signed keylessly with cosign. Verify with
`--certificate-identity-regexp '^https://github.com/Persistora-Labs/persistora-db/\.github/workflows/release\.yml@refs/tags/v'`
and `--certificate-oidc-issuer https://token.actions.githubusercontent.com`
([deployment/DOCKER.md](../deployment/DOCKER.md)). Kubernetes guide:
[deployment/KUBERNETES.md](../deployment/KUBERNETES.md).

### What "alpha" means here

We would rather you hear the limits from us:

- **No benchmarks on dedicated hardware.** All recorded runs are on shared GitHub runners and labelled as such ([BENCHMARKS.md](../BENCHMARKS.md)). At 100K records on one runner, Persistora was **slower and larger** than both plain pgvector and Qdrant on every throughput, latency and disk metric except approximate filtered search on uniform data (for example 518 QPS vs 1,990 and 1,992 with 8 clients).
- **No QA scores.** We have **no** LoCoMo or LongMemEval QA scores. A retrieval-only LoCoMo run (recall@10 0.588 with no embedding provider, keyword and filters only, no LLM) is recorded with its setup; it is not comparable with the QA scores other memory projects publish.
- **Evaluations are synthetic.** Our labelled evaluations (conflicts, temporal answers, access control, context) use small hand-written fixtures. They also record what does not work yet: context packing found 2 of 3 required facts at 400 tokens and used more tokens than plain concatenation (371 vs 237) ([DEVELOPMENT_STATUS.md](../DEVELOPMENT_STATUS.md)).
- **No extraction.** Persistora does not turn conversations into facts. Your agent, your app or a reviewed model proposal supplies them. The conflict rules only see structured facts, so contradictions in free text are invisible to them.
- **Scale is PostgreSQL's.** Vector search is pgvector. Purpose-built vector databases are stronger at large-scale filtered search.
- **Not audited, not certified.** No external security audit. The audit log is not tamper-evident against a database superuser. Rate limits are per replica. OIDC is experimental, and Studio signs in with an agent API key.
- **Durability is PostgreSQL's.** We make no claims beyond [TRANSACTION_MODEL.md](../TRANSACTION_MODEL.md).

The full verification record, including what has *not* been run, is in
[DEVELOPMENT_STATUS.md](../DEVELOPMENT_STATUS.md).

### How it relates to other memory projects

Projects like Mem0, Zep/Graphiti, Letta, LangMem and Cognee lead on extracting memories
from conversations, and several publish benchmark results. Persistora DB makes a different
trade-off. It is a deterministic, auditable store for facts that are already structured,
with access control enforced in the database, in the edition you run yourself. Our
sourced comparison, including where others are stronger, is in
[COMPETITIVE_ANALYSIS.md §9](../COMPETITIVE_ANALYSIS.md#9-launch-refresh-for-v030-alpha1-2026-12-02).

### What's next (intentions, not commitments)

- AI-assisted knowledge extraction that **proposes** facts; agents still decide.
- Retrieval accuracy and context relevance, measured on LoCoMo and LongMemEval before anything ships.
- Read throughput, and deduplicated historical storage.
- Shared (cross-replica) rate limiting and enterprise operations.
- Research into a native storage engine, adopted only with a measured advantage.

See the [roadmap](../ROADMAP.md).

### Help us

- Try the quickstart and [open an issue](https://github.com/Persistora-Labs/persistora-db/issues) when something breaks.
- If you run multi-agent systems and care about governance, we are looking for design partners ([DESIGN_PARTNER_PROGRAM.md](DESIGN_PARTNER_PROGRAM.md)). **[Checklist: only if the maintainer has opened the program.]**
- Security reports go through [GitHub Security Advisories](https://github.com/Persistora-Labs/persistora-db/security/advisories/new), never public issues.

*Persistora DB is licensed under Apache-2.0.*

---

## Short version (about 120 words)

For the GitHub release notes, a newsletter or a short post. Same rules as above: draft,
maintainer approval, re-check on the day.

> **Persistora DB `v0.4.0-alpha.1`: open-source, governed memory infrastructure for autonomous AI agents (alpha).**
> Persistora DB is an Apache-2.0 memory service on PostgreSQL + pgvector. Each agent has its
> own key and role; access is enforced by the server and by row-level security.
> Memories are private or shared and can carry structured facts with validity time and
> full version history. When facts disagree, deterministic rules flag the conflict;
> resolving it needs modify rights and is one audited transaction. It works offline and
> ships Python and TypeScript SDKs, a CLI, an MCP server, Persistora Studio and a Helm chart.
> SQL queries, event streams, lifecycle policies, snapshots, branches and OIDC are experimental.
> It is an alpha: not production-ready, no QA benchmark scores, no external security
> audit. https://github.com/Persistora-Labs/persistora-db

Social-length variants for LinkedIn, Hacker News and Reddit are in
[docs/launch/DISTRIBUTION.md](../launch/DISTRIBUTION.md).

---

## Pre-publication checklist (delete before publishing)

| Check | Done |
|---|---|
| Maintainer approved release path B; `v0.4.0-alpha.1` tagged by the maintainer; `release.yml` green; both images and the chart pullable anonymously; cosign verification with the identity above succeeds | ☐ |
| `persistora==0.4.0a1` on PyPI and `@persistora-labs/sdk@0.4.0-alpha.1` on npm (dist-tag `next`), or the install lines removed | ☐ |
| Website <https://persistora-labs.github.io/persistora-db/> redeployed from `main` after PR #42 and showing 0.4.0-alpha.1 before it is linked (first deployed 2026-12-04 from `915f342`) | ☐ |
| Every link resolves on `main` at the tag | ☐ |
| Competitor sentence re-checked against vendor pages on the day (they change) | ☐ |
| "What it does" and "Experimental" match the README at the tag | ☐ |
| No number appears that is not in BENCHMARKS.md, TEST_REPORT.md or DEVELOPMENT_STATUS.md, each with its conditions | ☐ |
| No customers, users, partners, stars or downloads mentioned | ☐ |
| Maintainer approved the final text | ☐ |
