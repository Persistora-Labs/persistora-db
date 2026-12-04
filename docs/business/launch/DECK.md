---
marp: true
theme: default
paginate: true
size: 16:9
title: Persistora v0.3.0-alpha.1
description: Open-source, governed memory infrastructure for autonomous AI agents (public alpha)
footer: "Persistora · v0.3.0-alpha.1 · alpha, not production-ready · Apache-2.0"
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
  .caveat { font-size: 18px; color: #8a4b08; }
  .small { font-size: 18px; }
  section.dense { font-size: 21px; padding: 44px 64px; }
  section.dense h1 { font-size: 36px; }
  section.dense .caveat { font-size: 16px; }
---

<!--
Source rules for this deck (keep them when editing):
- Persistora facts: README.md, docs/DEVELOPMENT_STATUS.md, docs/TEST_REPORT.md, docs/BENCHMARKS.md.
- Competitor facts: docs/COMPETITIVE_ANALYSIS.md §9 only (sources checked 2026-12-02).
- Business statements: docs/business/BUSINESS_MODEL.md, GO_TO_MARKET.md (hypotheses, not decisions).
- No revenue, customers, users, funding, adoption, SLA, market size or "faster than" claims.
The outline and evidence links for each slide are in ../PITCH_DECK.md.
Render (optional): npx @marp-team/marp-cli docs/business/launch/DECK.md --html --allow-local-files
-->

<!-- _class: lead -->
<!-- _paginate: false -->

# Persistora

## Open-source, governed memory infrastructure for autonomous AI agents

**v0.3.0-alpha.1 · public alpha · Apache-2.0 · PostgreSQL + pgvector**

Not production-ready. Every claim on these slides is backed by evidence in the repository (sources in the speaker notes).

<!--
Speaker notes (about 30 s):
- Say "alpha" in the first minute. This is an untagged alpha until the maintainer tags it.
- One sentence: Persistora is a memory service for AI agents. Each agent has its own identity,
  facts carry validity time, conflicts are decided by rules, and every change is audited.
- It runs on PostgreSQL + pgvector. It is not a new storage engine.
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
- Do not quote market numbers. We have none we have verified (PITCH_DECK.md, slide 3).
-->

---

# Product solution

| Need | What Persistora does |
|---|---|
| Identity | Every agent authenticates with its own API key and role (admin / writer / reader) |
| Facts with time | Structured facts (entity, attribute, value) with valid time and transaction time |
| Conflicts | Deterministic rules on structured facts; **no LLM call** decides |
| Resolution | Authorized supersession in **one transaction**: version row, `supersedes` edge, audit event |
| Context | Whole, current, readable memories packed into an approximate token budget |
| Access | Server checks **and** PostgreSQL row-level security; unreadable = 404 |

REST `/v1` + OpenAPI · Python, TypeScript, Rust clients · CLI · MCP server · **Studio** console

<!--
Speaker notes (about 30 s):
- Works fully offline: embedding_provider=none or the offline hash embedder (AGENTS.md invariant 10).
- SDKs are in the repository; none is published to a package registry yet (COMPETITIVE_ANALYSIS §9.6 row 7).
- Evidence: README feature table, each row has a status.
-->

---

<!-- _class: dense -->

# Live Studio demonstration

![bg right:55% fit](../../images/studio/05-conflict-assessment.png)

1. Two agents store contradictory billing facts
2. Context **flags the conflict** instead of guessing
3. The assessment names the rule that fired
4. An authorized operator supersedes; nothing is deleted
5. Timeline, as-of read, context, graph and audit all agree
6. A reader agent gets **404** for a private note

<p class="small">The same 11 steps run as a Playwright test in CI; the screenshots come from that run.</p>

<!--
Speaker notes (3 minutes if run live; otherwise 30 s on this slide):
- Live script with timings and fallbacks: LIVE_DEMO_3MIN.md in this folder.
- If the live demo fails, say so, then use the screenshots on the next slides (taken by CI,
  docs/DEMO.md). Never pretend an operation succeeded.
- All demo data is synthetic. Never show an API key on screen.
-->

---

<!-- _class: dense -->

# Temporal memory and conflict resolution

![w:470](../../images/studio/07-fact-timeline.png) ![w:470](../../images/studio/08-read-as-of.png)

- **Valid time:** monthly was true until the renewal; annual is true now
- **Transaction time:** read the old memory **as of** version 1, after the change
- Rules: same value = duplicate; no overlap = temporal change; overlap = contradiction, with `supersede_existing` only if the newer statement is at least as confident

<p class="caveat">Rules see only facts the writer supplies. Free-text contradictions, paraphrases and entity aliases are missed; LLM-based systems can catch them. Scores order results; they are not probabilities.</p>

<!--
Speaker notes (about 45 s):
- docs/MEMORY_INTELLIGENCE.md §2 has the full rule table.
- Supersession requires modify rights on the superseded memory; a writer who can read but not
  modify another agent's memory gets 403 (shown in the CLI track of the demo).
- 8-way concurrent supersession yields exactly one winner (DB test in CI).
- as_of search over history is not indexed yet (ROADMAP).
-->

---

<!-- _class: dense -->

# Agent governance and security

![bg right:40% fit](../../images/studio/11b-reader-isolation.png)

- Identity comes **only** from the API key; request bodies cannot select tenant or agent
- Tenant filter in every statement **plus** FORCEd PostgreSQL RLS; the app never runs as a superuser
- Private / tenant visibility; historical versions never leak retroactively
- Graph traversal authorized **per hop**; context, stats and listings never count unreadable records
- Governance API: disable agents, rotate / revoke keys, last-admin guard; all audited
- Audit events contain ids and outcomes, **never memory content**

<p class="caveat">No external security audit yet. Audit log is not tamper-evident against the owner role or a superuser. Rate limits are per replica. No OIDC/SSO for operators yet.</p>

<!--
Speaker notes (about 40 s):
- Evidence: docs/SECURITY_MODEL.md; negative DB tests in tests/security/; access evaluation
  (77 checks across 5 callers and 2 tenants, 0 leaks) on synthetic fixtures.
- Studio holds the key in memory only: never in browser storage, cookies, URLs or logs.
- Do not say "enterprise-grade", "compliant" or "SOC 2".
-->

---

# Architecture and Kubernetes deployment

```text
agents · apps · MCP hosts · Studio
        │  HTTPS /v1, Bearer cvx_… (one key per agent)
        ▼
persistora-server replicas (stateless, Rust / Axum)
  observe → authenticate (key → principal, rate limit) → validate → embed (optional) → store
        │  one transaction per call: SET LOCAL tenant + statement_timeout
        ▼
PostgreSQL ≥15 + pgvector (FORCEd RLS) — durability, backups, replication are PostgreSQL's
```

- **Helm chart:** migration Job (owner role; pods never migrate), restricted Pod Security, NetworkPolicy with a strict mode, optional Ingress / HPA / PDB / ServiceMonitor; Secrets referenced, never templated
- **Kind e2e in CI:** install, restart, DB outage, NetworkPolicy probes, rollback, uninstall/reinstall
- **Release drills in CI:** upgrade from v0.2, mixed versions, two replicas, HTTPS, backup/restore, PostgreSQL TLS

<p class="caveat">Single PostgreSQL primary. EKS guide not executed on AWS. Image and chart are published only when the maintainer tags the release.</p>

<!--
Speaker notes (about 40 s):
- Image: amd64 + arm64, distroless, non-root, signed with cosign in release.yml (not run yet).
- Drill data is small (150 memories, 136 KiB dump): they prove procedures, not durations at scale.
- Technical detail: TECHNICAL_OVERVIEW.md in this folder; docs/ARCHITECTURE.md.
-->

---

# Verified evaluation results

| What (CI run) | Result | Caveat |
|---|---|---|
| Test suites, final run 47032073242 | **258 passed, 0 failed** (73 PostgreSQL-backed) | CI on shared GitHub runners |
| Conflict rules, 16 well-formed cases | accuracy **1.0**; all 20 incl. 4 known limitations: **0.8** | Synthetic, hand-labelled fixtures |
| Temporal point-in-time answers | **16/16** | Synthetic fixtures |
| Access control, 77 checks, 5 callers, 2 tenants | **0 leaks** | Synthetic fixtures |
| Context at 400 tokens | **2 of 3** required facts; **no token savings** (371 vs 237) | Unfavorable; open issue F4 |
| LoCoMo, 1,982 questions | recall@10 **0.588**, hit@10 **0.644** | Retrieval only, lexical embedder, no LLM; **not comparable with QA scores** |
| Vector smoke, 10K rows, 384-d | recall@10 **1.0** clustered, **0.388** uniform | Shared-runner smoke; Qdrant faster at p50 on every workload |

<!--
Speaker notes (about 60 s):
- Every number is from docs/DEVELOPMENT_STATUS.md, docs/TEST_REPORT.md or docs/BENCHMARKS.md §5.
- Lead with the unfavorable rows: context packing found 2 of 3 facts and used more tokens than
  plain concatenation; in the same-runner smoke, Qdrant was 3.2-6.0x faster at p50 for approximate
  search. Uniform random 384-d data is a worst case for HNSW.
- Benchmark numbers are smoke runs, not benchmarks. No 100K/1M runs, no dedicated hardware.
- We have no LoCoMo or LongMemEval QA score. Vendor QA scores are not comparable with retrieval metrics.
-->

---

# Competitive positioning and limitations

| Choose another tool when you need… | Example (vendor sources, checked 2026-12-02) |
|---|---|
| LLM extraction of memories from conversations | Mem0, Graphiti, LangMem, Letta, Cognee |
| A managed service | Mem0 Platform, Zep Cloud |
| Published end-to-end QA benchmark results | Mem0, Zep, Letta, Memori (vendor claims) |
| Vector scale and filter-aware ANN | Qdrant |
| A full agent runtime | Letta |

**Persistora fits when:** facts are structured, decisions must be reproducible and audited, and per-agent access must be enforced in the self-hosted edition.

<p class="caveat">Not "the only": Cognee's open source has dataset ACLs; Graphiti has bitemporal edges. Persistora is an untagged alpha with no external users or audit to cite.</p>

<!--
Speaker notes (about 45 s):
- Never skip this slide; it builds trust.
- Source of every row: docs/COMPETITIVE_ANALYSIS.md §9.2 and §9.6; wording rules in §9.7.
- If asked for competitor benchmark numbers: they exist (§9.3), they are vendor claims with
  different setups, and Persistora has no QA score to put next to them.
- Customer-facing version: COMPARISON.md in this folder.
-->

---

# Target customer segments (hypotheses)

| Segment | Signal | Why Persistora may fit | Why it may not |
|---|---|---|---|
| **S1. Multi-agent product teams** | Several agents share changing facts about the same entities | Conflicts decided and resolved explicitly; history | May prefer LLM extraction to writing structured facts |
| **S2. Platform / security teams** | Agent data cannot leave their infrastructure | Self-hosted per-agent access and audit; works offline | Alpha; no external audit; no SSO yet |
| **S3. PostgreSQL-centric teams** | Already run PostgreSQL, avoid new data stores | Runs on their PostgreSQL; backups stay theirs | May build it themselves |

**Not a fit today:** managed service required · production SLA today · large-scale ANN first · extraction from raw conversations with no structuring step

<!--
Speaker notes (about 30 s):
- Source: docs/business/GO_TO_MARKET.md §2. These are hypotheses to test with design partners.
- No customers or users validate them yet. Say so if asked "who uses it?".
-->

---

# Open-source business model (plans, not offerings)

- **Core stays Apache-2.0, governance included** — recommended principle, maintainer decision pending
- Possible future offers, **none available today**, each tested with design partners first:

| Plan | What it would be | Status |
|---|---|---|
| Enterprise support for private deployments | Response-time commitments, upgrade help, advisories | Hypothesis H1 |
| Add-ons for regulated buyers | e.g. OIDC/SSO, external audit sinks, evidence packs | Hypothesis H2; only if 2+ partners name the blocker |
| Paid pilots and integration work | Fixed-scope help after a free phase | Hypothesis H4 |
| Managed infrastructure | Hosted Persistora | Hypothesis H3; roadmap lists a hosted cloud as a **non-goal for now** |

<p class="caveat">No revenue, no prices, no paying customers, no funding. Details: BUSINESS_MODEL.md, PRICING_HYPOTHESES.md.</p>

<!--
Speaker notes (about 40 s):
- Every row is a hypothesis with a test and a kill criterion in docs/business/BUSINESS_MODEL.md.
- Managed infrastructure: say plainly that it contradicts the current roadmap non-goal and would
  need security operations we do not have. Present it only as "under consideration".
- No telemetry exists, so nothing can be metered without a new, opt-in design.
-->

---

<!-- _class: lead -->

# Roadmap and design-partner invitation

**Next:** published evaluation results with setup · 100K benchmarks on documented hardware with a plain-pgvector baseline · freshness and decay *signals* (labelled heuristics) · lifecycle dry-run · consolidation in Studio and MCP · shared rate limiting · OIDC for operators · CI-tested framework integrations

**We are looking for design partners** running multi-agent systems on their own infrastructure:
8 weeks · self-hosted · synthetic or anonymized data · no payments either way

**github.com/Persistora-Labs/persistora-db** · security reports via GitHub private advisories

<!--
Speaker notes (about 40 s):
- Roadmap milestones are intentions, not commitments (docs/ROADMAP.md).
- Design-partner program: docs/business/DESIGN_PARTNER_PROGRAM.md and
  DESIGN_PARTNER_ONBOARDING.md in this folder. Show this invitation only after the maintainer
  has opened the program; until then, say "we are preparing a design-partner program".
- Close: "It is an alpha; here is exactly what is tested" and point at docs/DEVELOPMENT_STATUS.md.
-->
