# Pitch deck outline (12 slides)

Status: outline, 2026-12-02, for the `v0.3.0-alpha.1` public alpha. It is meant for
technical audiences, prospective design partners and contributors.

Rules for this deck:
- **Every slide carries its evidence link.** If a slide's claim cannot be linked to evidence in this repository or to [COMPETITIVE_ANALYSIS.md §9](../COMPETITIVE_ANALYSIS.md#9-launch-refresh-for-v030-alpha1-2026-12-02), cut the claim.
- **No invented figures:**
  - no market size;
  - no traction, users, stars or downloads;
  - no customers, logos or testimonials;
  - no revenue;
  - no benchmark results.

The deck deliberately has **no traction slide**. Add one only when there is something
real to show, with its source.

The presentable slides (Marp, with speaker notes) are [launch/DECK.md](launch/DECK.md).
They follow the rules above; where this outline says "in review" for PRs #9, #10 and
#12, those PRs have since reached `main` (PR #13), and the deck uses their recorded
results.

Related: [COMPETITIVE_POSITIONING.md](COMPETITIVE_POSITIONING.md) · [DEMO_SCRIPT.md](DEMO_SCRIPT.md) ·
[BUSINESS_MODEL.md](BUSINESS_MODEL.md) · [GO_TO_MARKET.md](GO_TO_MARKET.md).

---

### Slide 1: Title

- **Persistora**: open-source, governed memory infrastructure for autonomous AI agents.
- Apache-2.0 · runs on PostgreSQL + pgvector · `v0.3.0-alpha.1` (alpha).
- *Speaker note:* say "alpha" in the first minute.

### Slide 2: The problem

- Agents that run for weeks accumulate facts that **change**, **conflict** and **expire**.
- Several agents share those facts, but not every agent should see everything.
- When two agents disagree, most memory stacks either keep both silently or let a model pick.
- Nobody can answer "what did the agent believe on date X, and who told it?"
- *Evidence:* the scenario in [DEMO.md](../DEMO.md). Present it as an illustration, not as market research.

### Slide 3: Why now

- Agent memory has become its own product category: Mem0, Zep, Graphiti, Letta, LangMem, Cognee ([COMPETITIVE_ANALYSIS.md](../COMPETITIVE_ANALYSIS.md) §9.2).
- MCP made it easy to give agents tools, including memory tools. MCP support is now table stakes (§3).
- Agent identity is arriving in IAM (Entra Agent ID, AgentCore Identity; §2.23), so data-layer authorization has to work with real agent identities.
- *No market-size numbers.* We have none that we have verified.

### Slide 4: What Persistora is

- A memory **service** (REST `/v1`, Python/TypeScript/Rust clients, CLI, MCP server, Studio console) on PostgreSQL.
- Four memory types, hybrid retrieval with per-result score breakdown, bitemporal history.
- Structured facts, deterministic conflict detection, transactional supersession, typed relationships, token-budgeted context.
- *Evidence:* the [README](../../README.md) feature table (each row has a status).

### Slide 5: Demo (3 minutes)

- Two agents disagree → Persistora flags the conflict → an authorized operator supersedes → history, context, graph and audit all reflect it; a reader cannot see a private note.
- *Run:* [DEMO_SCRIPT.md](DEMO_SCRIPT.md), track A (CI-tested) or track B (terminal).
- *Backup:* the screenshots in [DEMO.md](../DEMO.md), taken from a CI run.

### Slide 6: How it works

- Diagram from the [README](../../README.md#architecture): clients → stateless API replicas → PostgreSQL ≥15 + pgvector with FORCEd RLS.
- Each API call is one PostgreSQL transaction. Memory change, version row and audit event commit together ([TRANSACTION_MODEL.md](../TRANSACTION_MODEL.md)).
- No external AI service required (`embedding_provider=none`).

### Slide 7: Three reasons to choose Persistora

| Reason | One-line caveat on the slide |
|---|---|
| R1. Contradictions decided without a model, resolved in one audited transaction | Only for structured facts the writer supplies |
| R2. Bitemporal facts without a graph database or a mandatory LLM | Valid times are supplied, not extracted from text |
| R3. Self-hosted, database-enforced per-agent access and audit, Helm-packaged, in open source | Cognee OSS also has dataset ACLs; no external security audit yet |

- *Evidence:* [COMPETITIVE_ANALYSIS.md §9.5](../COMPETITIVE_ANALYSIS.md#95-three-defensible-reasons-to-choose-persistora).

### Slide 8: Landscape

- A condensed version of the §9.2 table: rows Mem0 OSS, Mem0 Platform, Zep Cloud, Graphiti, Letta, LangMem, Cognee, Qdrant, pgvector, Persistora; columns: LLM required, time model, contradictions, access control, Kubernetes packaging.
- Footer: "Sources and check dates: COMPETITIVE_ANALYSIS.md §9.8. Competitor benchmark figures are vendor claims."
- *Speaker note:* do not put competitor benchmark numbers on this slide. If asked, say they exist (§9.3), are vendor claims, and Persistora has none.

### Slide 9: Where competitors are stronger

- Published QA benchmarks (Mem0, Zep, Letta, Memori; vendor claims). Persistora has none.
- LLM extraction from conversations (Mem0, Graphiti, LangMem, Letta, Cognee). Persistora has none.
- Vector scale and filtered ANN (Qdrant).
- Managed services (Mem0 Platform, Zep Cloud).
- *Evidence:* [§9.6](../COMPETITIVE_ANALYSIS.md#96-where-competitors-are-stronger-be-candid).
- *Speaker note:* this slide builds trust; never skip it.

### Slide 10: Evidence and status

- What is verified in CI:
  - DB-backed correctness, security and concurrency tests;
  - release drills (upgrade, mixed versions, replicas, HTTPS, backup/restore, PostgreSQL TLS);
  - Kind e2e;
  - the Studio demo in Playwright.
- What is not:
  - 100K/1M benchmarks;
  - QA evaluations;
  - external security audit;
  - production use.
- In review: adaptive exact/HNSW retrieval (PR #9), labelled evaluations and retrieval-only LoCoMo/LongMemEval runs (PR #10).
- *Evidence:* [DEVELOPMENT_STATUS.md](../DEVELOPMENT_STATUS.md), [BENCHMARKS.md](../BENCHMARKS.md).

### Slide 11: Model and go-to-market (hypotheses)

- Open-source core stays Apache-2.0, governance included (a recommendation awaiting the maintainer's decision).
- Hypotheses to test with design partners: support and assurance (H1), add-ons for regulated buyers (H2), paid pilots (H4). A managed service is not planned (H3).
- Motion: developer-led open source → design partners → validated offers.
- *Label every bullet "hypothesis".* Sources: [BUSINESS_MODEL.md](BUSINESS_MODEL.md), [GO_TO_MARKET.md](GO_TO_MARKET.md), [PRICING_HYPOTHESES.md](PRICING_HYPOTHESES.md).

### Slide 12: Roadmap and the ask

- Next:
  - evaluations with published results;
  - 100K benchmarks with a plain-pgvector baseline;
  - consolidation proposals;
  - OIDC for operators;
  - CI-tested framework integrations ([ROADMAP.md](../ROADMAP.md)).
- **The ask:** design partners with multi-agent workloads ([DESIGN_PARTNER_PROGRAM.md](DESIGN_PARTNER_PROGRAM.md)), contributors, and critical review of the security model.
- Close: the repository link and "it is an alpha; here is exactly what is tested."

---

## Questions to prepare for

| Question | Where the answer is |
|---|---|
| "What are your LoCoMo / LongMemEval numbers?" | None yet. See [COMPETITIVE_POSITIONING.md](COMPETITIVE_POSITIONING.md) §8 |
| "How big is the market?" | We have no verified figure and will not quote one |
| "Who uses it?" | No external users yet. It is an untagged alpha |
| "Why not build on Postgres ourselves?" | [COMPETITIVE_POSITIONING.md](COMPETITIVE_POSITIONING.md) §8 |
