---
marp: true
theme: default
paginate: true
size: 16:9
title: Persistora DB v0.4.0-alpha.1
description: Open-source, governed memory infrastructure for autonomous AI agents (proposed first public alpha)
footer: "Persistora DB · v0.4.0-alpha.1 · alpha, not production-ready · Apache-2.0"
style: |
  section {
    font-family: "Inter", "Segoe UI", "Helvetica Neue", Arial, sans-serif;
    font-size: 26px;
    color: #1f2933;
    background: #ffffff;
    padding: 56px 72px;
  }
  h1 { color: #0b3d91; font-size: 44px; margin-bottom: 0.3em; }
  h2 { color: #0b3d91; font-size: 34px; }
  strong { color: #0b3d91; }
  table { font-size: 20px; }
  th { background: #e8eef9; }
  code { background: #f1f4f8; color: #1f2933; }
  pre { font-size: 17px; }
  footer { color: #7b8794; font-size: 14px; }
  section::after { color: #7b8794; font-size: 14px; }
  section.lead { background: #0b3d91; color: #ffffff; }
  section.lead h1, section.lead h2, section.lead strong { color: #ffffff; }
  section.lead footer, section.lead::after { color: #c9d6ee; }
  section.lead code { background: #24518f; color: #ffffff; }
  .caveat { font-size: 18px; color: #8a4b08; }
  section.lead .caveat { color: #ffd9a8; }
  .small { font-size: 18px; }
  section.dense { font-size: 21px; padding: 44px 64px; }
  section.dense h1 { font-size: 36px; }
  section.dense .caveat { font-size: 16px; }
  section.dense table { font-size: 17px; }
---

<!--
Source rules for this deck (keep them when editing):
- Persistora DB facts: README.md, docs/DEVELOPMENT_STATUS.md, docs/TEST_REPORT.md, docs/BENCHMARKS.md.
- Benchmark numbers verbatim from docs/BENCHMARKS.md §5 and docs/TEST_REPORT.md, with their
  conditions (shared GitHub runner, smoke, retrieval only) and the unfavorable comparisons.
- Competitor facts: docs/COMPETITIVE_ANALYSIS.md §9 only (sources checked 2026-12-02).
- Business statements: docs/business/BUSINESS_MODEL.md, GO_TO_MARKET.md (hypotheses, not decisions).
- No revenue, customers, users, design partners, funding, adoption, SLA, market size or "faster than" claims.
- Screenshots: genuine Persistora Studio captures from the CI Playwright run (docs/images/studio/). Never mock them.
The outline and evidence links for each slide are in ../PITCH_DECK.md.
Render: see README.md in this folder (outputs go outside the repository; never commit them).
-->

<!-- _class: lead -->
<!-- _paginate: false -->

# Persistora Labs

## Persistora DB: *The database for autonomous intelligence.*

**Open-source, governed memory infrastructure for autonomous AI agents.**

`v0.4.0-alpha.1` · proposed first public alpha · Apache-2.0 · PostgreSQL ≥15 + pgvector

github.com/Persistora-Labs/persistora-db

<p class="caveat">Alpha, not production-ready. Not tagged or published yet: awaiting maintainer approval. No external security audit. Every claim on these slides has evidence in the repository (sources in the speaker notes).</p>

<!--
Speaker notes (about 30 s):
- Say "alpha" in the first minute. v0.4.0-alpha.1 is proposed (release path B); nothing is
  tagged or published until the maintainer approves it (docs/RELEASE_CHECKLIST.md).
- One sentence: Persistora DB is a memory service for AI agents. Each agent has its own
  identity, facts carry validity time, conflicts are decided by rules, every change is audited.
- It runs on PostgreSQL + pgvector. It is not a new storage engine.
- The repository moved to the Persistora-Labs organization; old URLs redirect.
-->

---

# The AI agent memory problem

- Agents that run for weeks accumulate facts that **change**, **conflict** and **expire**
- Several agents share those facts, but **not every agent should see everything**
- When two agents disagree, a memory layer usually keeps both silently or lets a model pick
- Afterwards, nobody can answer: **"What did the agent believe on date X, and who told it?"**

<p class="caveat">Illustration: the two-agent billing scenario in docs/DEMO.md. This is not market research.</p>

<!--
Speaker notes (about 40 s):
- Tell the story: the support agent hears "monthly plan" on a call. Weeks later the billing
  agent sees a signed renewal: "annual". Which one does the next agent get?
- Then the governance question: the support agent also keeps a private note about the
  customer's CFO. Should the auditor agent be able to read it? Should it even learn it exists?
- Do not quote market numbers. We have none we have verified.
-->

---

<!-- _class: dense -->

# Persistora DB: the solution

| Need | What Persistora DB does (core alpha scope) |
|---|---|
| Identity and permissions | Every agent has its own API key and role (admin / writer / reader) |
| Shared vs private memory | Private by default, or shared with the tenant; server checks **and** PostgreSQL RLS; unreadable = 404 |
| Facts with time | Structured facts (entity, attribute, value) with valid time and transaction time; as-of reads |
| Conflicts and supersession | Deterministic rules, **no LLM call**; resolution needs modify rights and is **one transaction** (version, `supersedes` edge, audit event) |
| Retrieval and context | Hybrid keyword + vector search with score breakdown; whole, current, readable memories packed into an approximate token budget |
| Graph and proposals | Typed, append-only memory graph; read-only consolidation proposals |

REST `/v1` · Python and TypeScript SDKs · CLI · MCP (stdio + Streamable HTTP) · **Persistora Studio** · Helm chart

**Experimental in v0.4.0-alpha.1:** SQL query interface · event streams · lifecycle policies · snapshots · writable branches · OIDC

<p class="caveat">Experimental = shipped and DB-tested in CI, but APIs and storage may change without deprecation.</p>

<!--
Speaker notes (about 40 s):
- Works fully offline: embedding_provider=none or the offline hash embedder (AGENTS.md invariant 10).
- SDKs are in the repository; PyPI persistora==0.4.0a1 and npm @persistora-labs/sdk@0.4.0-alpha.1
  (dist-tag next) are prepared but not published.
- Evidence: README "What Persistora is" and "Experimental in 0.4.0-alpha.1"; docs/business/launch/PRODUCT_OVERVIEW.md.
-->

---

<!-- _class: dense -->

# Architecture

```text
agents · apps · MCP hosts (stdio / Streamable HTTP) · Persistora Studio
        │  HTTPS /v1, Bearer cvx_… (one key per agent) or OIDC JWT bound to an agent (experimental)
        ▼
persistora-server replicas (stateless, Rust / Axum)
  observe → authenticate (key → principal, rate limit) → validate → embed (optional) → store
        │  one transaction per call: SET LOCAL tenant + statement_timeout
        ▼
PostgreSQL ≥15 + pgvector (FORCEd RLS) — durability, backups, replication are PostgreSQL's
```

- **Helm chart:** migration Job (owner role; pods never migrate), restricted Pod Security, NetworkPolicy, optional Ingress / HPA / PDB / ServiceMonitor; Secrets referenced, never templated
- **CI:** Kind e2e (install, restart, DB outage, NetworkPolicy, rollback); release drills (upgrade from v0.2, mixed versions, replicas, HTTPS, backup/restore, PostgreSQL TLS)
- **Release artifacts (not published yet):** `ghcr.io/persistora-labs/persistora-db` and `persistora-studio` `0.4.0-alpha.1`, chart `oci://ghcr.io/persistora-labs/charts/persistora-db`, cosign-signed

<p class="caveat">Single PostgreSQL primary. Rate limits are per replica. EKS guide not executed on AWS. Nothing is published until the maintainer tags the release.</p>

<!--
Speaker notes (about 40 s):
- Image: amd64 + arm64, distroless, non-root; cosign keyless, identity
  ^https://github.com/Persistora-Labs/persistora-db/\.github/workflows/release\.yml@refs/tags/v
  (release.yml has not run for this version yet).
- Drill data is small (150 memories): drills prove procedures, not durations at scale.
- Details: TECHNICAL_OVERVIEW.md in this folder; docs/ARCHITECTURE.md.
-->

---

<!-- _class: dense -->

# Live demonstration

![bg right:52% fit](../../images/studio/05-conflict-assessment.png)

**A. Persistora Studio** (`scripts/quickstart.sh` + seed)
1. Two agents store contradictory billing facts
2. Context **flags the conflict** instead of guessing
3. The assessment names the rule that fired
4. An authorized operator supersedes; nothing is deleted
5. Timeline, as-of read, graph, audit agree; a reader gets **404** for a private note
6. Experimental: SQL, events, snapshot + branch, lifecycle dry run; restart

**B. Offline CLI fallback:** `persistora` CLI, no browser, `embedding_provider=none`

<p class="small">The 11 core steps run as a Playwright test in CI; the screenshots come from that run.</p>

<!--
Speaker notes (3 minutes if run live; otherwise 30 s on this slide):
- Script with exact clicks, commands and fallbacks: LIVE_DEMO_3MIN.md in this folder.
- CI evidence: jobs `quickstart` (Compose + seed + Studio) and `live clients` (Playwright
  demo/sql/events/lifecycle/branches specs; flagship five-agent example; restart). The CLI
  sequence of demo B is not run in CI as a whole; scripts/e2e.sh covers most commands.
- If the live demo fails, say so, then use the screenshots on the next slides. Never
  pretend an operation succeeded. All demo data is synthetic. Never show an API key.
-->

---

<!-- _class: dense -->

# Temporal intelligence

![h:190](../../images/studio/07-fact-timeline.png) ![h:190](../../images/studio/08-read-as-of.png) ![h:190](../../images/studio/12-branch-compare.png)

- **Valid time:** monthly was true until the renewal; annual is true now
- **Transaction time:** read the old memory **as of** version 1, after the change
- **Rules:** same value = duplicate; no overlap = temporal change; overlap = contradiction; `supersede_existing` only if the newer statement is at least as confident
- **Experimental:** snapshots pin versions; branches try a what-if and merge only by explicit, token-checked approval (right)

<p class="caveat">Rules see only facts the writer supplies. Free-text contradictions, paraphrases and entity aliases are missed; LLM-based systems can catch them. Scores order results; they are not probabilities.</p>

<!--
Speaker notes (about 45 s):
- docs/MEMORY_INTELLIGENCE.md §2 has the full rule table.
- Supersession requires modify rights on the superseded memory; a writer who can read but not
  modify another agent's memory gets 403.
- 8-way concurrent supersession yields exactly one winner (DB test in CI).
- Branch screenshot: studio/e2e/branches.spec.ts (live clients job). Authoritative reads
  never see branch rows (AGENTS.md invariant 28).
- as_of search over history is not indexed yet.
-->

---

<!-- _class: dense -->

# Agent governance

![bg right:40% fit](../../images/studio/11b-reader-isolation.png)

- Identity comes **only** from the credential; request bodies cannot select tenant or agent
- Roles admin / writer / reader; writers modify only their own memories
- Tenant filter in every statement **plus** FORCEd PostgreSQL RLS; never a superuser
- Historical versions never leak retroactively; graph traversal authorized **per hop**
- Governance API: disable agents, rotate / revoke keys, last-admin guard; all audited
- Audit events contain ids and outcomes, **never memory content**
- **Experimental OIDC:** tokens act as an agent only through an admin-created binding

<p class="caveat">No external security audit. Audit log not tamper-evident against the owner role or a superuser. Rate limits per replica. Studio signs in with an agent API key.</p>

<!--
Speaker notes (about 40 s):
- Evidence: docs/SECURITY_MODEL.md; negative DB tests in tests/security/; access evaluation
  (77 checks across 5 callers and 2 tenants, 0 leaks) on synthetic fixtures.
- Studio holds the key in memory only: never in browser storage, cookies, URLs or logs.
- OIDC: docs/AUTHENTICATION.md; Persistora is a resource server only (invariant 29).
- Do not say "enterprise-grade", "compliant" or "SOC 2".
-->

---

<!-- _class: dense -->

# Verified benchmark results

| What (CI run) | Result | Conditions |
|---|---|---|
| Test suites, run 47032073242 | **258 passed, 0 failed** (73 PostgreSQL-backed) | Stabilization run; shared GitHub runners |
| Conflict rules / temporal / access | accuracy **1.0** on 16 cases (**0.8** on all 20) · **16/16** · **0 leaks** in 77 checks | Synthetic, hand-labelled fixtures |
| Context at 400 tokens | **2 of 3** required facts; **no token savings** (371 vs 237) | Unfavorable; open issue F4 |
| LoCoMo, 1,982 questions | recall@10 **0.588** (no provider) · **0.655** (local `nomic-embed-text`) | Retrieval only, no LLM; **not comparable with QA scores** |
| 100K records, 384-d, 8 clients, run 47038585451 | QPS **518** vs pgvector **1990** vs Qdrant **1992** · approx. p50 **4.27** / 1.37 / 1.15 ms · recall@10 0.9905 / 0.9907 / 0.9998 | One shared 4-vCPU runner; **Persistora slower and larger on every throughput, latency and disk metric** but one |
| Batch ingest, 20K records, run 47123111245 | batch 100: **3,837** records/s vs **1,168.7** single-record (3.28×) | Smoke, shared runner; same per-record audit guarantees |

<p class="caveat">No benchmark on dedicated hardware, no 1M run, no QA score. Absolute numbers moved up to ~45% between runners.</p>

<!--
Speaker notes (about 60 s):
- Every number is verbatim from docs/TEST_REPORT.md §3–4 and docs/BENCHMARKS.md §5 (runs
  47038585451, 47133016318, 47123111245).
- Lead with the unfavorable rows: at 100K records on the same runner, plain pgvector and
  Qdrant reached about 3.8x the QPS (1990 and 1992 vs 518) with lower latency; Persistora used 726 MiB vs 394 MiB
  for pgvector. The one exception is approximate filtered search on uniform data.
  Persistora is measured through its HTTP API with authorization, history and audit.
- Context packing found 2 of 3 facts and used more tokens than plain concatenation.
- We have no LoCoMo or LongMemEval QA score. Vendor QA scores are not comparable with retrieval metrics.
-->

---

<!-- _class: dense -->

# Competitive differentiation

| Choose another tool when you need… | Example (vendor sources, checked 2026-12-02) |
|---|---|
| LLM extraction of memories from conversations | Mem0, Graphiti, LangMem, Letta, Cognee |
| A managed service | Mem0 Platform, Zep Cloud |
| Published end-to-end QA benchmark results | Mem0, Zep, Letta, Memori (vendor claims) |
| Vector scale, speed and filter-aware ANN | Qdrant |
| A full agent runtime | Letta |

**Persistora DB fits when:** (R1) contradictions in structured facts must be decided without a model and resolved in one audited transaction; (R2) you need bitemporal facts on PostgreSQL alone, offline; (R3) per-agent access and audit must be enforced in the database, in the edition you host.

<p class="caveat">Not "the only": Cognee's open source has dataset ACLs; Graphiti has bitemporal edges. Persistora DB is an alpha with no external users or audit to cite.</p>

<!--
Speaker notes (about 45 s):
- Never skip the left column; it builds trust.
- Sources: docs/COMPETITIVE_ANALYSIS.md §9.2, §9.5 (R1–R3) and §9.6; wording rules in §9.7.
- If asked for competitor benchmark numbers: they exist (§9.3), they are vendor claims with
  different setups, and Persistora DB has no QA score to put next to them.
- Customer-facing version: COMPARISON.md in this folder.
-->

---

<!-- _class: dense -->

# Target customers (hypotheses)

| Segment | Persona | Signal | Why Persistora DB may fit | Why it may not |
|---|---|---|---|---|
| **S1. Multi-agent product teams** | Agent / platform developer | Several agents share changing facts about the same entities | Conflicts decided and resolved explicitly; history | May prefer LLM extraction to writing structured facts |
| **S2. Platform / security teams** | Platform or security engineer | Agent data cannot leave their infrastructure | Self-hosted per-agent access and audit; works offline | Alpha; no external audit; OIDC experimental |
| **S3. PostgreSQL-centric teams** | Database / SRE owner | Already run PostgreSQL, avoid new data stores | Runs on their PostgreSQL; backups stay theirs | May build it themselves |

**Operators** inspect and correct what agents "know" in Persistora Studio.

**Not a fit today:** managed service required · production SLA today · large-scale ANN first · extraction from raw conversations with no structuring step

<!--
Speaker notes (about 30 s):
- Source: docs/business/GO_TO_MARKET.md §2 and PRODUCT_POSITIONING.md "For whom".
- These are hypotheses to test with design partners. No customers or users validate them.
  Say so if asked "who uses it?".
-->

---

<!-- _class: dense -->

# Open-source business model (hypotheses, not offerings)

- **Core stays Apache-2.0, governance included** (recommended principle; maintainer decision pending)
- Possible future offers, **none available today**, each to be tested with design partners first:

| Hypothesis | What it would be | Status |
|---|---|---|
| H1. Enterprise support for private deployments | Response-time commitments, upgrade help, advisories | Hypothesis, untested |
| H2. Add-ons for regulated buyers | e.g. Studio single sign-on, external audit sinks, evidence packs | Hypothesis; only if 2+ partners name the blocker |
| H4. Paid pilots and integration work | Fixed-scope help after a free phase | Hypothesis, untested |
| H3. Managed infrastructure | Hosted Persistora DB | Hypothesis; roadmap lists a hosted cloud as a **non-goal for now** |

<p class="caveat">No revenue, no prices, no paying customers, no funding, no design partners yet. Details: BUSINESS_MODEL.md, PRICING_HYPOTHESES.md.</p>

<!--
Speaker notes (about 40 s):
- Every row is a hypothesis with a test and a kill criterion in docs/business/BUSINESS_MODEL.md.
- Agent OIDC is already in the Apache-2.0 core (experimental), so it is not an add-on.
- Managed infrastructure: say plainly that it contradicts the current roadmap non-goal and would
  need security operations we do not have. Present it only as "under consideration".
- No telemetry exists, so nothing can be metered without a new, opt-in design.
-->

---

<!-- _class: lead -->

# Roadmap and design-partner invitation

**After the alpha (intentions, in order, not commitments):** AI-assisted knowledge extraction (proposals only) · retrieval accuracy · read throughput · historical storage deduplication · shared rate limiting · enterprise operations · native storage engine research

**We are looking for design partners** running multi-agent systems on their own infrastructure:
8 weeks · self-hosted · synthetic or anonymized data · no payments either way

**github.com/Persistora-Labs/persistora-db** · security reports via GitHub private advisories

<p class="caveat">Each item ships only with tests and evidence. PostgreSQL stays the storage layer for the foreseeable future.</p>

<!--
Speaker notes (about 40 s):
- Roadmap: docs/ROADMAP.md "Development priorities after the alpha". Extraction will produce
  untrusted proposals that agents accept explicitly (invariants 18, 22). Native engine work is
  feasibility research with gates (docs/NATIVE_ENGINE_FEASIBILITY.md).
- Design-partner program: docs/business/DESIGN_PARTNER_PROGRAM.md and
  DESIGN_PARTNER_ONBOARDING.md in this folder. Show this invitation only after the maintainer
  has opened the program; until then, say "we are preparing a design-partner program".
- Close: "It is an alpha; here is exactly what is tested" and point at docs/DEVELOPMENT_STATUS.md.
-->
