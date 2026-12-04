# DRAFT: launch announcement for `v0.3.0-alpha.1`

> **DRAFT. DO NOT PUBLISH.**
>
> - Publishing needs the maintainer to tag `v0.3.0-alpha.1`, `release.yml` to succeed, and the maintainer's explicit approval of this text. Agents never post it.
> - On publication day, re-check every link, every "available" statement and every competitor reference against [COMPETITIVE_ANALYSIS.md §9](../COMPETITIVE_ANALYSIS.md#9-launch-refresh-for-v030-alpha1-2026-12-02). Then delete this box and the checklist at the end.

---

## Persistora `v0.3.0-alpha.1`: open-source, governed memory infrastructure for autonomous AI agents

*An alpha release. Not production-ready.*

Agents that run for weeks don't only need to remember. They need to remember
**correctly**:
- facts change, and two agents can disagree about the same fact;
- some agents must not see what others wrote;
- when something goes wrong, someone has to answer "what did the agent believe on
  Tuesday, and who told it?".

Today we are releasing the first public alpha of **Persistora**. It is an Apache-2.0 memory
service for AI agents, built on PostgreSQL and pgvector.

### What it does

- **Every agent has its own identity.** Agents authenticate with their own API keys and roles (admin, writer, reader). Every read path returns only what that agent may read. This is enforced by the server *and* by PostgreSQL row-level security. Unreadable records return 404, so their existence does not leak.
- **Facts with time.** A memory can carry a structured fact (entity, attribute, value) with a validity period. History is bitemporal: you can ask what was true at a point in time, and what was known at a point in time.
- **Conflicts are decided by rules, not by a model.** When two statements about the same entity and attribute disagree, Persistora reports a conflict with the rule that fired and a recommended resolution. Resolving it (supersession) needs modify rights. It is one transaction: a version row, a `supersedes` relationship and an audit event, with nothing deleted.
- **Context within a budget.** `POST /v1/context/compile` packs whole, currently valid, readable memories into an approximate token budget. It lists what it left out and any unresolved contradictions, and escapes memory content in every output format.
- **Retrieval you can inspect.** Hybrid keyword + vector search with a per-result score breakdown. Vector search runs exact for small readable sets and HNSW above that, and every response says which path ran.
- **Proposals, not silent merges.** Read-only consolidation proposals list duplicate statements; applying one is an explicit, authorized, audited call.
- **Audited.** Every change writes an audit event with ids and outcomes, never memory content.
- **Works offline.** No external AI service is required. Embeddings are optional and can come from a local model.
- **Ways in:** REST `/v1` with OpenAPI, Python and TypeScript SDKs, a Rust client, a CLI, an MCP server, and **Studio**, a browser console for operators.
- **Ways to run it:** Docker Compose (a five-minute quickstart, CI-tested), a Helm chart (migration Job, NetworkPolicy, restricted pod security), and runbooks for backup, upgrade and scaling.

### Try it

```bash
git clone https://github.com/persistora-labs/persistora-db && cd PERSISTORA
bash scripts/quickstart.sh     # PostgreSQL + Persistora + Studio, seeded with a demo conflict
```

Open http://127.0.0.1:3000 and follow the demo:
[docs/DEMO.md](../DEMO.md). The same 11 steps run as an automated test in CI.

Kubernetes:
`helm install persistora-db oci://ghcr.io/persistora-labs/charts/persistora-db --version 0.3.0-alpha.1`
([guide](../deployment/KUBERNETES.md)).
**[Checklist: keep this line only if the chart and image were published by `release.yml`.]**

### What "alpha" means here

We would rather you hear the limits from us:

- **No benchmarks yet.** Only CI smoke runs exist, on shared runners, and they are labelled as such ([BENCHMARKS.md](../BENCHMARKS.md)). We have **no** LoCoMo or LongMemEval QA scores. A retrieval-only LoCoMo run (recall@10 0.588 with an offline lexical embedder, no LLM) is recorded with its setup; it is not comparable with the QA scores other memory projects publish.
- **Evaluations are synthetic.** Our labelled evaluations (conflicts, temporal answers, access control, context) use small hand-written fixtures. They also record what does not work yet: context packing found 2 of 3 required facts at 400 tokens and used more tokens than plain concatenation ([DEVELOPMENT_STATUS.md](../DEVELOPMENT_STATUS.md)).
- **No extraction.** Persistora does not turn conversations into facts. Your agent, your app or a reviewed model proposal supplies them. The conflict rules only see structured facts, so contradictions in free text are invisible to them.
- **Scale is PostgreSQL's.** Vector search is pgvector. Purpose-built vector databases are stronger at large-scale filtered search.
- **Not audited, not certified.** No external security audit. The audit log is not tamper-evident against a database superuser. Rate limits are per replica. There is no SSO for operators yet.
- **Durability is PostgreSQL's.** We make no claims beyond [TRANSACTION_MODEL.md](../TRANSACTION_MODEL.md).

The full verification record, including what has *not* been run, is in
[DEVELOPMENT_STATUS.md](../DEVELOPMENT_STATUS.md).

### How it relates to other memory projects

Projects like Mem0, Zep/Graphiti, Letta, LangMem and Cognee lead on extracting memories
from conversations, and several publish benchmark results. Persistora makes a different
trade-off. It is a deterministic, auditable store for facts that are already structured,
with access control enforced in the database, in the edition you run yourself. Our
sourced comparison, including where others are stronger, is in
[COMPETITIVE_ANALYSIS.md §9](../COMPETITIVE_ANALYSIS.md#9-launch-refresh-for-v030-alpha1-2026-12-02).

### What's next

- A QA-level evaluation with an answer model, published with its setup.
- Better context relevance for short facts, measured against LoCoMo before it ships.
- 100K-scale benchmarks on documented hardware with a plain-pgvector baseline.
- Freshness and decay signals (labelled heuristics), lifecycle dry-runs, consolidation in Studio and MCP, CI-tested framework integrations, OIDC for operators.

See the [roadmap](../ROADMAP.md).

### Help us

- Try the quickstart and [open an issue](https://github.com/persistora-labs/persistora-db/issues) when something breaks.
- If you run multi-agent systems and care about governance, we are looking for design partners ([DESIGN_PARTNER_PROGRAM.md](DESIGN_PARTNER_PROGRAM.md)). **[Checklist: only if the maintainer has opened the program.]**
- Security reports go through [GitHub Security Advisories](https://github.com/persistora-labs/persistora-db/security/advisories/new), never public issues.

*Persistora is licensed under Apache-2.0.*

---

## Short version (about 120 words)

For the GitHub release notes, a newsletter or a short post. Same rules as above: draft,
maintainer approval, re-check on the day.

> **Persistora `v0.3.0-alpha.1`: open-source, governed memory infrastructure for AI agents (alpha).**
> Persistora is an Apache-2.0 memory service on PostgreSQL + pgvector. Each agent has its
> own key and role; access is enforced by the server and by row-level security.
> Memories can carry structured facts with validity time and full version history.
> When facts disagree, deterministic rules flag the conflict; resolving it needs modify
> rights and is one audited transaction. It works offline, and ships with Python and
> TypeScript SDKs, a CLI, an MCP server, the Studio console and a Helm chart.
> It is an alpha: not production-ready, no QA benchmark scores, no external security
> audit. Try the five-minute quickstart and tell us what breaks:
> https://github.com/persistora-labs/persistora-db

Social-length variants for LinkedIn, Hacker News and Reddit are in
[docs/launch/DISTRIBUTION.md](../launch/DISTRIBUTION.md).

---

## Pre-publication checklist (delete before publishing)

| Check | Done |
|---|---|
| `v0.3.0-alpha.1` tagged by the maintainer; `release.yml` green; image and chart pullable anonymously | ☐ |
| The Kubernetes line kept only if the chart is published; Studio image availability stated correctly | ☐ |
| Every link resolves on `main` at the tag | ☐ |
| Competitor sentence re-checked against vendor pages on the day (they change) | ☐ |
| "What it does" and "What's next" match `main` at the tag (PRs #9, #10 and #12 reached `main` through #13) | ☐ |
| No number appears that is not in BENCHMARKS.md or DEVELOPMENT_STATUS.md | ☐ |
| No customers, users, partners, stars or downloads mentioned | ☐ |
| Maintainer approved the final text | ☐ |
