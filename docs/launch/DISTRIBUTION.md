# Open-source distribution kit (`v0.4.0-alpha.1`)

Status: drafts for the maintainer, 2026-12-02, updated 2026-12-04 for the proposed first
public alpha **`v0.4.0-alpha.1`** of Persistora DB (Persistora Labs; release path B, awaiting
the maintainer's approval; **not tagged, nothing published**). The repository transfer to
<https://github.com/Persistora-Labs/persistora-db> is complete (repository id 1480315911
unchanged; old `vsakati6691/COGNIVEX` URLs redirect). **Nothing here has been posted,
submitted or changed on GitHub.** Every outward action is a manual maintainer step
(§8), taken only after the release is tagged and the text is approved.

Related: [GOOD_FIRST_ISSUES.md](GOOD_FIRST_ISSUES.md) (issues ready to paste) ·
[REGISTRIES.md](REGISTRIES.md) (Artifact Hub and MCP Registry) ·
[commercial launch kit](../business/launch/README.md) ·
[launch announcement](../business/LAUNCH_ANNOUNCEMENT.md).

Claim rules for every text below: say "alpha" and "not production-ready"; no users,
stars, downloads, customers, partners, funding or "faster than"; numbers only from
[DEVELOPMENT_STATUS.md](../DEVELOPMENT_STATUS.md), [TEST_REPORT.md](../TEST_REPORT.md)
and [BENCHMARKS.md](../BENCHMARKS.md), with their caveats; competitor facts only from
[COMPETITIVE_ANALYSIS.md §9](../COMPETITIVE_ANALYSIS.md#9-launch-refresh-for-v030-alpha1-2026-12-02).

---

## 1. GitHub repository description and topics

State on 2026-12-04 (after the transfer): description, homepage
(<https://persistora-labs.github.io/persistora-db/>, deployed) and 12 topics are **set**.
Discussions off. Two suggested topics are still missing: `model-context-protocol`,
`vector-search` (command in FINAL_STATUS_2026-12-05.md §4).

**Description** (GitHub allows up to 350 characters; this is 179):

> Open-source, governed memory infrastructure for AI agents: per-agent access control, bitemporal facts, deterministic conflict resolution and audit on PostgreSQL + pgvector. Alpha.

Tagline for profiles and the organization page: *The database for autonomous intelligence.*

**Topics** (GitHub rules, [docs](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/customizing-your-repository/classifying-your-repository-with-topics),
checked 2026-12-02: at most 20; lowercase letters, numbers and hyphens; at most 50
characters each). Twenty, in priority order:

`ai-agents` · `agent-memory` · `llm-memory` · `memory` · `postgresql` · `pgvector` ·
`rust` · `mcp` · `model-context-protocol` · `mcp-server` · `bitemporal` ·
`temporal-data` · `row-level-security` · `multi-tenant` · `audit-log` ·
`ai-governance` · `hybrid-search` · `vector-search` · `kubernetes` · `helm-chart`

Apply (maintainer):

```bash
gh repo edit Persistora-Labs/persistora-db \
  --description "Open-source, governed memory infrastructure for AI agents: per-agent access control, bitemporal facts, deterministic conflict resolution and audit on PostgreSQL + pgvector. Alpha." \
  --add-topic ai-agents,agent-memory,llm-memory,memory,postgresql,pgvector,rust,mcp,model-context-protocol,mcp-server \
  --add-topic bitemporal,temporal-data,row-level-security,multi-tenant,audit-log,ai-governance,hybrid-search,vector-search,kubernetes,helm-chart
```

Optional: a social preview image (Settings → General → Social preview), for example a
crop of `docs/images/studio/05-conflict-assessment.png` at 1280×640.

---

## 2. README launch improvements (proposed patch, not applied)

`README.md` is owned by other work and was **not** edited. Each item below is a
self-contained change with the proposed text; apply them in one PR after the tag.

### 2.1 Stale-statement fixes (superseded)

The table of fixes drafted on 2026-12-02 for PRs #6–#13 is superseded: on branch
`chore/v0.4-alpha-release-readiness` the README carries the `0.4.0-alpha.1` status line
and an "Experimental in 0.4.0-alpha.1" section. Before launch, re-check only that the
README's feature table, verification table and experimental list match `main` at the tag.

### 2.2 Above-the-fold block (proposed text)

Replace the first two paragraphs under the title with:

```markdown
# Persistora DB

*The database for autonomous intelligence.* **Open-source, governed memory
infrastructure for autonomous AI agents.**

[![CI](https://github.com/Persistora-Labs/persistora-db/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Persistora-Labs/persistora-db/actions/workflows/ci.yml)
[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

Agents that run for weeks accumulate facts that change, conflict and expire, and they
share them with agents that should not see everything. Persistora is a memory service on
PostgreSQL + pgvector that:

- gives **every agent its own identity**, with access enforced by the server and by
  PostgreSQL row-level security;
- keeps **facts with time**: what was true at T, and what was known at T;
- **decides conflicts with explicit rules, not a model**, and resolves them only with
  authorization, in one audited transaction.

![Conflict resolution in Studio](docs/images/studio/05-conflict-assessment.png)

> **Status: `v0.4.0-alpha.1`, alpha.** Not production-ready. No external security audit
> and no QA benchmark scores yet. SQL queries, event streams, lifecycle policies,
> snapshots, branches and OIDC are [experimental](#experimental-in-040-alpha1).
> [What is and is not verified](#verification-status).

**Try it in five minutes:** `bash scripts/quickstart.sh`, then open Studio at
http://127.0.0.1:3000 and follow [the demo](docs/DEMO.md).
```

The CI badge shows the state of `main`; use no star, download or "users" badges.

### 2.3 New section before "License" (proposed text)

```markdown
## Community

- **Questions and bugs:** [GitHub issues](https://github.com/Persistora-Labs/persistora-db/issues/new/choose).
  Never paste API keys, tokens or real memory content.
- **First contribution:** issues labelled
  [`good first issue`](https://github.com/Persistora-Labs/persistora-db/labels/good%20first%20issue);
  read [CONTRIBUTING.md](CONTRIBUTING.md) and [AGENTS.md](AGENTS.md) first.
- **Security:** report privately, as described in [SECURITY.md](SECURITY.md).
- **How it compares:** [a fair comparison](docs/business/launch/COMPARISON.md), including
  where other projects are stronger.
```

### 2.4 After the release is tagged

- Change the status line from "proposed … not tagged or published" to the
  `v0.4.0-alpha.1` release link, and keep "alpha, not production-ready" and the
  experimental list.
- In "Kubernetes", drop "Until the first release is tagged, build the image yourself".
- In "MCP", add the Docker-based host configuration
  (`ghcr.io/persistora-labs/persistora-db:0.4.0-alpha.1` with entrypoint
  `persistora-mcp`, [REGISTRIES.md §2](REGISTRIES.md#2-mcp-registry-submission-for-persistora-mcp)).
- Add the install lines `pip install persistora==0.4.0a1` and
  `npm install @persistora-labs/sdk@next` only after `publish-packages.yml` (PyPI) and the
  first manual npm publish succeeded.
- Add the Artifact Hub badge only after the listing exists
  ([REGISTRIES.md §1](REGISTRIES.md#1-artifact-hub-listing-for-the-helm-chart)).

---

## 3. Show HN

### 3.1 Rules that apply (checked 2026-12-02)

From [Show HN guidelines](https://news.ycombinator.com/showhn.html) and
[HN guidelines](https://news.ycombinator.com/newsguidelines.html):

- Show HN is for something people can **run and try**; title starts with "Show HN";
  no sign-up walls; not for blog posts or landing pages.
- "Please don't put generated text in HN posts", and comments must not be generated or
  AI-edited. **This page was drafted by an AI agent, so it is a fact sheet and outline
  only. The maintainer must write the post and every comment in their own words.**
- Don't ask anyone to upvote or comment; don't use HN primarily for promotion.
- Post only after the tag, when `git clone` + `bash scripts/quickstart.sh` works from a
  clean machine.

### 3.2 Title options (pick one, edit freely)

- `Show HN: Persistora – memory for AI agents with per-agent access control (alpha)`
- `Show HN: Persistora – bitemporal, audited agent memory on PostgreSQL`
- `Show HN: Persistora – agent memory that flags conflicting facts instead of guessing`

URL: the repository. Text: the author's own words, built from the outline below.

### 3.3 Outline and fact sheet for the author

1. **Why you built it** (your story, in first person): agents sharing facts that change;
   two agents disagreeing; "what did the agent believe on date X?"
2. **What it is:** Rust service on PostgreSQL + pgvector; per-agent keys; facts with
   valid and transaction time; deterministic conflict rules; supersession in one
   transaction; context packing into a token budget; content-free audit; works offline;
   REST, Python/TypeScript SDKs, CLI, MCP server, Studio console, Helm chart.
   Experimental: SQL subset, change feed, lifecycle policies, snapshots, writable
   branches, OIDC.
3. **Deliberate trade-offs:** no extraction (the writer supplies structured facts), so
   free-text contradictions are invisible; durability, scale and HA are PostgreSQL's.
4. **What is verified** (with links): 258 tests in the stabilization CI run 47032073242; release drills;
   Kind e2e; the Studio demo as a Playwright test; synthetic evaluations
   ([DEVELOPMENT_STATUS.md](../DEVELOPMENT_STATUS.md)).
5. **What is not:** alpha; no QA benchmark score; LoCoMo is retrieval-only (recall@10
   0.588 with no embedding provider, keyword and filters only; not comparable); only
   shared-runner benchmark runs, where at 100K records Persistora was slower and larger
   than plain pgvector and Qdrant on every throughput, latency and disk metric except
   approximate filtered search on uniform data ([BENCHMARKS.md](../BENCHMARKS.md) §5);
   no external security audit.
6. **What you want from readers:** try the quickstart, critique the security model and
   the conflict rules, report what breaks.

Prepare (in your own words) answers for: "why not just pgvector?", "how is this
different from Mem0/Zep/Graphiti?" ([COMPARISON.md](../business/launch/COMPARISON.md)),
"what are your LoCoMo numbers?" (none for QA), "is it production-ready?" (no).

---

## 4. LinkedIn draft

LinkedIn has no rule against drafted text, but the maintainer should still edit it into
their own voice. About 1,000 characters:

> Today I'm sharing the first public alpha of **Persistora DB** (`v0.4.0-alpha.1`) from
> Persistora Labs, an open-source (Apache-2.0) memory service for AI agents, built on
> PostgreSQL and pgvector.
>
> The problem I kept running into: agents that run for weeks accumulate facts that change
> and conflict, several agents share them, and afterwards nobody can say what an agent
> believed on a given day, or who told it.
>
> Persistora gives every agent its own identity and permissions (enforced by PostgreSQL
> row-level security), keeps facts with full history, flags contradictions with explicit
> rules instead of letting a model pick, and audits every change. It works offline and
> ships with SDKs, a CLI, an MCP server, a browser console and a Helm chart. SQL queries,
> event streams, lifecycle policies, snapshots, branches and OIDC are experimental.
>
> It is an alpha: not production-ready, no external security audit, no QA benchmark
> scores, and our own benchmark runs show plain pgvector and Qdrant faster on the same
> runner. Everything that is tested is listed in the repository, including what doesn't
> work well yet.
>
> If you run multi-agent systems, I'd value your critique: https://github.com/Persistora-Labs/persistora-db
>
> #AIagents #PostgreSQL #OpenSource #MCP

Do not tag people or companies who have not agreed to it.

---

## 5. Reddit technical introduction

### 5.1 Subreddits and their rules (verification status)

Reddit blocks automated reading of its pages, so the live rules **could not be read
directly** on 2026-12-02. The table records what secondary sources say; the maintainer
must read each subreddit's sidebar and wiki before posting. Never post the same text to
several subreddits on the same day.

| Subreddit | Fit | Self-promotion and AI rules (as reported, unverified) | Source checked 2026-12-02 |
|---|---|---|---|
| r/rust | Rust implementation, Axum/sqlx design, RLS from Rust | Self-promotion allowed within limits; commercial promotion gets extra scrutiny; ask the moderators when unsure. Rust community venues increasingly expect AI-generated content to be disclosed | Search-result summary of the r/rust rules wiki; [Rust users forum thread](https://users.rust-lang.org/t/update-forum-guidelines-rules-to-prohibit-posting-unmarked-ai-generated-post-content/143205) |
| r/PostgreSQL | RLS-enforced multi-tenancy, bitemporal rows, pgvector | No official rule found; community comments discourage ad-like posts | Search only; no rules page found |
| r/LocalLLaMA | Works fully offline; local embedding servers | Self-promotion roughly 1 in 10 of your posts (guideline); disclose affiliation; karma minimums; **completely or primarily LLM-generated copy is not allowed** | Third-party mirror of the subreddit wiki; [news coverage of the 2026 rules](https://ai-radar.it/article/qualita-e-controllo-le-nuove-regole-di-r-localllama-migliorano-il-dibattito?lang=en) |
| r/selfhosted | Self-hosted, Docker Compose quickstart | New projects go into a weekly **New Project Megathread** (Fridays), not top-level posts; be transparent about AI involvement | Search-result summary of the subreddit's April 2026 mod post |
| r/kubernetes | Helm chart, restricted PSS, NetworkPolicy | Not verified | — |
| r/mcp | MCP server | Not verified | — |
| ~~r/opensource~~ | — | **Do not post:** its late-2025 rules ban AI-focused projects | [Tom's Hardware report](https://tomshardware.com/tech-industry/artificial-intelligence/reddits-r-opensource-bans-ai-made-and-ai-focused-projects-also-bans-non-english-speakers-sweeping-new-rules-spark-backlash-over-linux-kernel-contributions-and-solo-developers) |

Because several communities prohibit or require disclosure of AI-generated text, treat
the draft below as **notes to rewrite**, and disclose AI assistance where a subreddit
asks for it.

### 5.2 Draft notes (r/rust or r/PostgreSQL angle; rewrite before posting)

**Title idea:** "Per-agent row-level security and bitemporal history for AI agent memory
in Rust + PostgreSQL (alpha, looking for critique)"

Points to cover, in this order:

1. **The design question**, not the product: how do you let many AI agents share
   memory when each must see only what it may read, and when facts change over time?
2. **Isolation:** identity only from the API key; every statement filters by tenant
   *and* runs under FORCEd RLS keyed on a transaction-local setting; DML-only runtime
   role, never a superuser; 404 instead of 403 so existence does not leak; graph
   traversal checked per hop. Link [SECURITY_MODEL.md](../SECURITY_MODEL.md).
3. **Time:** valid time on the row, transaction time as an append-only version table;
   `as_of` reads; why supersession is one transaction with a version row, an edge and
   an audit event (advisory lock + row locks in id order; one successor; cycle check).
   Link [TRANSACTION_MODEL.md](../TRANSACTION_MODEL.md).
4. **Conflicts without a model:** structured facts and a small rule table; scores are
   for ordering, not probabilities; the cost is that free text is invisible.
5. **What did not work** (readers value this): context packing found 2 of 3 facts at
   400 tokens and used more tokens than plain concatenation; a keyword-rank change that
   fixed it cut LoCoMo retrieval recall@10 from 0.588 to 0.386, so it was reverted
   ([TEST_REPORT.md](../TEST_REPORT.md) F4).
6. **Status:** alpha; CI evidence linked; no performance claims.
7. **Ask:** critique of the RLS approach and the rule table. Link to the repository.

---

## 6. Short version of the announcement

See [LAUNCH_ANNOUNCEMENT.md](../business/LAUNCH_ANNOUNCEMENT.md#short-version-about-120-words).

---

## 7. Labels to create before opening good first issues

`good first issue`, `help wanted`, and area labels used in
[GOOD_FIRST_ISSUES.md](GOOD_FIRST_ISSUES.md): `cli`, `mcp`, `studio`, `sdk/python`,
`docs`, `security`, `governance`, `intelligence`. The issue forms in
`.github/ISSUE_TEMPLATE/` apply `bug` and `enhancement`, which GitHub creates by default.

---

## 8. Manual maintainer actions (in order)

| # | Action | Why |
|---|---|---|
| 1 | **Enable private vulnerability reporting** (Settings → Advanced Security → Private vulnerability reporting → Enable). On 2026-12-02 the API reported it **disabled**, so the reporting link in SECURITY.md does not offer the form | SECURITY.md relies on it |
| 2 | Review and merge the PR that adds this kit (agents never merge) | — |
| 3 | Approve release path B; tag `v0.4.0-alpha.1`; let `release.yml` publish `ghcr.io/persistora-labs/persistora-db:0.4.0-alpha.1`, `ghcr.io/persistora-labs/persistora-studio:0.4.0-alpha.1` and `oci://ghcr.io/persistora-labs/charts/persistora-db` `0.4.0-alpha.1`; make the GHCR packages public; re-run `verify`; publish `persistora==0.4.0a1` (PyPI) and `@persistora-labs/sdk@0.4.0-alpha.1` (npm, dist-tag `next`) | Everything below links to published artifacts |
| 3a | Redeploy the website <https://persistora-labs.github.io/persistora-db/> from `main` after PR #42 (first deployed 2026-12-04 from `915f342`) | Homepage link (§1) |
| 4 | ~~Set the description and topics (§1)~~ done 2026-12-04; add the two missing topics | Discoverability |
| 5 | Create the labels (§7), then the good first issues ([GOOD_FIRST_ISSUES.md](GOOD_FIRST_ISSUES.md)) after re-checking them against `main` | Contributor on-ramp |
| 6 | Apply the README patch (§2) in a reviewed PR | First impression |
| 7 | Artifact Hub listing ([REGISTRIES.md §1](REGISTRIES.md#1-artifact-hub-listing-for-the-helm-chart)) | Chart discoverability |
| 8 | MCP Registry listing `io.github.persistora-labs/persistora-db` once the published image carries the ownership label ([REGISTRIES.md §2](REGISTRIES.md#2-mcp-registry-submission-for-persistora-mcp)) | MCP discoverability |
| 9 | Publish the announcement, then (days apart) Show HN, LinkedIn, Reddit, each in your own words and after re-reading the community rules | Launch |
