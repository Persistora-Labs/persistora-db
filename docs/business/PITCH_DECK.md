# Pitch deck outline (12 slides)

Status: outline, 2026-12-02, updated 2026-12-04 for Persistora DB **`v0.4.0-alpha.1`**,
the proposed first public alpha (not tagged, nothing published). It is meant for
technical audiences, prospective design partners and contributors.

Rules for this deck:
- **Every slide carries its evidence link.** If a slide's claim cannot be linked to evidence in this repository or to [COMPETITIVE_ANALYSIS.md §9](../COMPETITIVE_ANALYSIS.md#9-launch-refresh-for-v030-alpha1-2026-12-02), cut the claim.
- **No invented figures:**
  - no market size;
  - no traction, users, stars or downloads;
  - no customers, design partners, logos or testimonials;
  - no revenue or funding;
  - benchmark numbers only verbatim from [BENCHMARKS.md](../BENCHMARKS.md), [TEST_REPORT.md](../TEST_REPORT.md) or [DEVELOPMENT_STATUS.md](../DEVELOPMENT_STATUS.md), with their conditions and the unfavorable comparisons.
- **Label the experimental features** (SQL query interface, event streams, lifecycle policies, snapshots, writable branches, OIDC) wherever they appear.

The deck deliberately has **no traction slide**. Add one only when there is something
real to show, with its source.

The presentable slides (Marp, with speaker notes) are [launch/DECK.md](launch/DECK.md),
footer `Persistora DB · v0.4.0-alpha.1 · alpha, not production-ready · Apache-2.0`.

Related: [COMPETITIVE_POSITIONING.md](COMPETITIVE_POSITIONING.md) · [launch/LIVE_DEMO_3MIN.md](launch/LIVE_DEMO_3MIN.md) ·
[BUSINESS_MODEL.md](BUSINESS_MODEL.md) · [GO_TO_MARKET.md](GO_TO_MARKET.md).

---

### Slide 1: Persistora Labs

- Persistora Labs; product **Persistora DB**, *The database for autonomous intelligence.*
- Open-source, governed memory infrastructure for autonomous AI agents. Apache-2.0 · PostgreSQL ≥15 + pgvector · `v0.4.0-alpha.1` proposed, not tagged.
- <https://github.com/Persistora-Labs/persistora-db>.
- *Speaker note:* say "alpha" in the first minute.

### Slide 2: The AI agent memory problem

- Agents that run for weeks accumulate facts that **change**, **conflict** and **expire**; several agents share them, but not every agent should see everything.
- When two agents disagree, most memory stacks keep both silently or let a model pick; nobody can answer "what did the agent believe on date X, and who told it?"
- *Evidence:* the scenario in [DEMO.md](../DEMO.md). An illustration, not market research.

### Slide 3: Persistora DB solution

- Core alpha scope: identity and roles, shared vs private memory, facts with valid and transaction time, deterministic conflicts and transactional supersession, hybrid retrieval, context compilation, typed graph, consolidation proposals, audit; REST, SDKs, CLI, MCP (stdio + Streamable HTTP), Persistora Studio, Helm chart.
- Experimental line listing the six experimental features.
- *Evidence:* README "What Persistora is" and "Experimental in 0.4.0-alpha.1"; [launch/PRODUCT_OVERVIEW.md](launch/PRODUCT_OVERVIEW.md).

### Slide 4: Architecture

- Clients → stateless API replicas → PostgreSQL ≥15 + pgvector with FORCEd RLS; one transaction per call; OIDC bearer tokens (experimental).
- Helm chart, Kind e2e and release drills in CI; release artifacts named but not published.
- *Evidence:* [README](../../README.md#architecture), [TRANSACTION_MODEL.md](../TRANSACTION_MODEL.md), [launch/TECHNICAL_OVERVIEW.md](launch/TECHNICAL_OVERVIEW.md).

### Slide 5: Live demonstration

- Demo A, Persistora Studio (CI-tested 11 steps plus the experimental screens); demo B, offline CLI fallback with `embedding_provider=none`.
- *Run:* [launch/LIVE_DEMO_3MIN.md](launch/LIVE_DEMO_3MIN.md). *Backup:* the CI screenshots in [DEMO.md](../DEMO.md).

### Slide 6: Temporal intelligence

- Valid time and transaction time; as-of read of version 1; the conflict rule table; experimental snapshots and branches.
- Screenshots `07-fact-timeline.png`, `08-read-as-of.png`, `12-branch-compare.png`.
- *Evidence:* [MEMORY_INTELLIGENCE.md](../MEMORY_INTELLIGENCE.md) §2, [BRANCHES.md](../BRANCHES.md).

### Slide 7: Agent governance

- Identity from credentials only; roles; tenant filter plus FORCEd RLS; 404 not 403; per-hop graph authorization; content-free audit; experimental OIDC bindings.
- Screenshot `11b-reader-isolation.png`. Caveats: no external audit; audit log not tamper-evident against the owner role.
- *Evidence:* [SECURITY_MODEL.md](../SECURITY_MODEL.md), [AUTHENTICATION.md](../AUTHENTICATION.md), `tests/security/`.

### Slide 8: Verified benchmark results

- Test totals (run 47032073242), synthetic evaluations, context (unfavorable), LoCoMo retrieval-only, 100K comparison with plain pgvector and Qdrant on one shared runner (unfavorable), batch ingestion smoke.
- *Evidence:* [TEST_REPORT.md](../TEST_REPORT.md) §3–4, [BENCHMARKS.md](../BENCHMARKS.md) §5. Lead with the unfavorable rows.

### Slide 9: Competitive differentiation

- Where others are stronger (extraction, managed service, QA scores, vector scale, runtime), then R1–R3 with caveats.
- *Evidence:* [COMPETITIVE_ANALYSIS.md §9.5–9.6](../COMPETITIVE_ANALYSIS.md#95-three-defensible-reasons-to-choose-persistora).

### Slide 10: Target customers

- Segments S1–S3 with personas, plus operators; disqualifiers. Hypotheses only; no named customers.
- *Evidence:* [GO_TO_MARKET.md](GO_TO_MARKET.md) §2, [PRODUCT_POSITIONING.md](PRODUCT_POSITIONING.md).

### Slide 11: Open-source business model

- Core stays Apache-2.0 (recommendation); H1–H4, each labelled **hypothesis**; no revenue, prices, customers or funding.
- *Evidence:* [BUSINESS_MODEL.md](BUSINESS_MODEL.md), [PRICING_HYPOTHESES.md](PRICING_HYPOTHESES.md).

### Slide 12: Roadmap and design-partner invitation

- Intentions, in order: AI-assisted knowledge extraction (proposals only), retrieval accuracy, read throughput, historical storage deduplication, shared rate limiting, enterprise operations, native storage engine research ([ROADMAP.md](../ROADMAP.md)).
- **The ask:** design partners with multi-agent workloads ([DESIGN_PARTNER_PROGRAM.md](DESIGN_PARTNER_PROGRAM.md); only once the maintainer opens it), contributors, critical review of the security model.
- Close: the repository link and "it is an alpha; here is exactly what is tested."

---

## Questions to prepare for

| Question | Where the answer is |
|---|---|
| "What are your LoCoMo / LongMemEval numbers?" | No QA scores. Retrieval-only runs only (BENCHMARKS.md §5); see [COMPETITIVE_POSITIONING.md](COMPETITIVE_POSITIONING.md) §8 |
| "Is it faster than X?" | No. On one shared runner at 100K records, plain pgvector and Qdrant were faster (BENCHMARKS.md §5) |
| "How big is the market?" | We have no verified figure and will not quote one |
| "Who uses it?" | No external users yet. `v0.4.0-alpha.1` is not even tagged |
| "Which features are stable?" | The core alpha scope; six features are experimental (README) |
| "Why not build on Postgres ourselves?" | [COMPETITIVE_POSITIONING.md](COMPETITIVE_POSITIONING.md) §8 |
