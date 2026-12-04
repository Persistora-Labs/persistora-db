# Competitive research: agent-memory market, December 2026

Prepared 2026-12-04 for the Persistora DB `v0.4.0-alpha.1` launch (planned 2026-12-05).
Internal research note. Before quoting any fact externally, check it again at its source.

---

## 1. Method, date and caveats

**Method.**
- Every external fact comes from a primary source fetched on **2026-12-04**: an official
  site, pricing page, documentation page, GitHub repository, arXiv abstract or vendor
  blog. A few facts come from reputable press, and their source entries say so.
- Each fact carries a `[n]` reference to §7, which gives the URL and either the access date
  or the publication date.
- GitHub star counts were read from each repository page on 2026-12-04. They are
  approximate and change daily.
- Persistora facts come from the caller's capability summary and from this repository
  (`docs/DEVELOPMENT_STATUS.md`, `crates/persistora-core/src/api.rs`) [46].

**Caveats.**
1. **Benchmark claims are vendor claims.** I did not run any of them. LoCoMo [45] and
   LongMemEval [44] figures from different vendors use different models, judges, prompts
   and category subsets, so they are **not comparable across vendors**. At least one public
   dispute (Zep vs Mem0, §2.2) shows the same product scoring between 58.44% and 84%
   depending on who ran it and how.
2. **Security and compliance items are what each vendor claims** on its own pages. I
   did not see any audit reports.
3. **"not verified"** means I could not confirm the fact from a primary source today. It
   does not mean the feature is absent.
4. **Pricing changes often.** Third-party aggregators disagreed with Cognee's live pricing
   page, so I used only the vendor's own page [25].
5. **Scope.** Not checked: the Persistora repository's current star count, customer counts
   for any vendor beyond what it publishes, and the full text of papers beyond their
   abstracts (except where a vendor blog or GitHub thread quotes the figures).
6. Some agent-memory products changed status in 2026, and this research reflects that:
   - Weaviate Engram is being **sunset**; existing projects keep working until 2026-12-31 [32].
   - Redis's open-source Agent Memory Server is **deprecated** in favour of Redis Agent
     Memory, part of Redis Iris [42][43].
   - Letta's self-hosted Docker server is marked **no longer actively maintained** [19].
   - Zep Community Edition has been **unmaintained** since 2025-04 [14].

---

## 2. Competitors

### 2.1 Mem0 (mem0ai)

**License and self-hosting**
- **License:** Apache-2.0 for the open-source SDK and server. GitHub stars: **~70.1k** on
  2026-12-04 [1].
- **Self-hosting:** Mem0 ships a self-hosted Docker server that defaults to Postgres +
  pgvector. The library defaults to local Qdrant [1][6].
- **Enterprise deployment:** The site offers deployment in "your own cloud account" (VPC)
  and on-prem [3]. On the pricing page, on-prem appears only under the Custom plan [2].

**Memory model and conflicts**
- **Retrieval:** Extracted "memories" are retrieved with semantic search, BM25 and entity
  matching. Entities are linked across memories for retrieval boosting [1].
- **LLM dependency:** The defaults assume an LLM (OpenAI `gpt-5-mini`) [6].
- **Graph memory:** On the Platform, graph memory is native and built in. The earlier
  external graph-store integration (Neo4j, Memgraph, Kuzu, Apache AGE, Neptune) "has been
  replaced by native, built-in Graph Memory" [7]. Connections are inferred from
  co-occurrence, not typed relations [7].
- **Temporal:** A per-memory history endpoint records ADD/UPDATE/DELETE events with
  `created_at` [8]. I found no validity-interval or bi-temporal model in the sources I
  read (**not verified**).
- **Conflict resolution:** It is LLM-driven memory updating per the Mem0 paper [4]. The
  current OSS mechanism is **not verified** today.

**Governance and security**
- **OSS server:** It offers "per-user API keys" and a request audit log [6].
- **Platform claims** [3]:
  - every search is filtered by user, agent, app and session;
  - SOC 2 **Type I**, with a penetration test and a DPA on request;
  - HIPAA workloads supported, BAA on request;
  - BYOK and SSO appear as badges.
- **Pricing page:** SSO, audit logs and SLA appear only under Custom [2].

**Snapshots and branches:** None found in the sources read (**not verified**).

**Developer experience**
- Python and npm SDKs, a CLI, LangGraph and CrewAI demos, a browser extension, and agent
  skills for Claude Code, Codex and Cursor [1].
- AWS's Agent SDK named Mem0 its "exclusive memory provider" (TechCrunch, 2025-10-28) [5].

**Pricing** (pricing page, 2026-12-04) [2]
- **Free:** 10,000 adds and 1,000 retrievals per month for the first 30 days with model
  calls on Mem0, or 50,000 adds and 10,000 retrievals per month with your own LLM key.
  Usage past the limits is billed with a cap you set.
- **Custom:** contract pricing. Adds graph memory, "Dream" consolidation, SSO, audit logs,
  SLA and on-prem.
- No mid-tier list price is shown.

**Adoption**
- **Funding:** $24M in total, made up of $3.9M seed (led by Kindred) and a $20M Series A
  (led by Basis Set), with Peak XV, GitHub Fund and YC participating [5].
- **Company-reported usage:** 186M API calls in Q3 2025, 80,000+ cloud sign-ups, and a team
  of 4 at the time of the raise [5].
- **Homepage:** claims "200,000+ developers" but names no customer companies in its text [3].

**Benchmarks** (all self-reported)
- **Paper, arXiv 2504.19413 (2025-04-28)** [4]:
  - LoCoMo: +26% relative LLM-as-judge improvement over OpenAI memory.
  - 91% lower p95 latency and >90% token savings compared with full context.
  - The graph variant scores about 2% higher than base.
  - Zep's blog cites the paper's scores as Mem0 Graph 68.44%, Mem0 Base 66.88% and
    full-context 72.90% [12].
- **Current README and homepage (2026)** [1][3]:
  - LoCoMo **71.4 → 92.5**; LongMemEval **67.8 → 94.4**; BEAM 1M 64.1; BEAM 10M 48.6.
  - The README says these scores reflect "the managed platform", which "includes
    proprietary optimizations not available in the open-source SDK" [1].
- **Disputes:**
  - Letta could not reproduce how Mem0 ran MemGPT on LoCoMo and calls those numbers
    "controversial" [21].
  - See §2.2 for the dispute with Zep.

### 2.2 Zep (Zep Cloud) and Graphiti

**License, self-hosting and deployment**
- **Zep Cloud** is a commercial managed service.
- **Zep Community Edition** has been unmaintained since **2025-04-02**. The repository
  stays Apache-2.0, but it gets no updates [14].
- **Self-hosting today** means Graphiti (open source) or Zep **BYOC** inside your VPC,
  which is Enterprise only [9][10].
- **Graphiti** is Apache-2.0, with ~**33.3k** stars on 2026-12-04 [15].
  - Backends: Neo4j 5.26, FalkorDB, Amazon Neptune, and an embedded "Relate" option [15].
  - It needs an LLM to build the graph (per its design; Zep paper [11]).

**Memory model and conflicts**
- **Model:** A temporal knowledge graph ("temporal context graph") of episodes, entities
  and fact edges [10][11].
- **Temporal:** Graphiti offers "explicit bi-temporal tracking with automatic fact
  invalidation". Each fact has a validity window; superseded facts are invalidated, not
  deleted [15]. It also supports point-in-time and historical queries [16].
- **Conflict resolution:** "temporal edge invalidation" [16]. Whether an LLM decides each
  invalidation is **not verified** from the docs read today.

**Governance and security**
- **Zep Cloud**, homepage claims [10]:
  - attribute-based access control, with "policies control what each user and agent can
    read";
  - retention policies with legal hold;
  - audit and API logs of every request and access decision.
- **Pricing page** [9]:
  - SOC 2 Type II, HIPAA BAA, SSO + SCIM, audit logs, BYOK and BYOC are all Enterprise only.
  - RBAC is not mentioned.
- **Graphiti MCP server:** it is "not production deployments", with no authentication,
  authorization or prompt-injection protection [15].

**Snapshots and branches:** Point-in-time queries over facts come from the bi-temporal
model (partial). Writable branches: none found (**not verified**).

**Developer experience**
- Zep Cloud: SDKs, plus a "Context MCP" with per-plan seats [9].
- Graphiti: Python, with a reference MCP server [15].
- Zep has repositioned as "the enterprise context layer for reliable agents". It now
  includes a "Context Lake" and "Agent Skills" [10].

**Pricing** (pricing page, 2026-12-04; annual billing saves 17%) [9]
- **Free:** 10,000 credits/month.
- **Flex:** **$125/month**, 50,000 credits, $25 per extra 10,000 credits.
- **Flex Plus:** **$375/month**, 200,000 credits.
- **Enterprise:** custom.
- **Credits:** 1 credit per Episode of up to 350 bytes. Retrieval and storage cost 0 credits.

**Adoption**
- **Named customer logos** [10]: Twin Health, Praktika.ai, Thrive AI Health, AGI Inc,
  Zscaler, Quorum, Samsung, Aurasell and HoneyBook.
- **Funding:** **not verified**. Aggregators conflict and I found no primary announcement.

**Benchmarks**
- **Zep paper, arXiv 2501.13956 (2025-01-20)** [11]:
  - DMR: **94.8%** compared with MemGPT's 93.4%.
  - LongMemEval: accuracy up to **+18.5%** over baselines, with 90% lower latency.
  - These are self-reported.
- **Zep vs Mem0 LoCoMo dispute:**
  - **2025-05-06:** Zep's blog said Mem0 misconfigured Zep: both speakers as "user",
    timestamps put in message text rather than `created_at`, and sequential searches [12].
  - **2025-05-08:** Mem0's CTO opened `getzep/zep-papers#5`. He argued Zep's **84%**
    counted adversarial Category-5 answers in the numerator but not the denominator, and
    reported **58.44% ± 0.20** on a re-run [13].
  - **2025-05-12:** Zep conceded the calculation error and corrected its score to
    **75.14% ± 0.17**, "~10% over Mem0". It rejected the other criticisms [13].
  - **2025-05-19:** The issue was closed as inactive [13].
  - Zep's blog banner now cites "80% at under 200ms" (not verified) [12].
  - **Takeaway:** the same product has public LoCoMo figures of 58.44%, 75.14%, 80% and
    84%, which shows why LoCoMo numbers from vendors should not be compared.

### 2.3 Letta (formerly MemGPT)

**License and self-hosting**
- **License:** Apache-2.0. Stars: ~**25.6k** on 2026-12-04 [17].
- **Repository status:** Active development has moved to `letta-ai/letta-code`. The
  retired "Letta V1 API server" lives on an `archive` branch [17].
- **Self-hosting:**
  - The Docker image `letta/letta` (Postgres + pgvector, `LETTA_PG_URI`) is documented
    under "V1 SDK (legacy)/Deprecated" and is "no longer an actively maintained or supported
    Letta product surface" [19].
  - Today Letta recommends local mode in the app or CLI, or the Letta App Server [17][19].
  - Self-hosted auth is a single server password used as a bearer token (`SECURE=true`) [19].

**Memory model and branching**
- **Positioning:** Letta presents itself as a research lab building "machines that learn",
  and Letta Code as its flagship product [23].
- **Context Repositories (MemFS), 2026-02-12** [20]:
  - Memory is stored as git-backed files: "every change to memory is automatically
    versioned".
  - Subagents work in **git worktrees** and merge back through git conflict resolution.
    Reflection merges back automatically.
  - Shared memory repositories exist only for cloud agents.
  - There is no vector index by default.
  - **This is the closest public analogue to Persistora's branches.** However, it versions
    files for coding agents, has no access-control or audit statements, and auto-merges
    reflection output.
- **Temporal:** no validity-interval model found (**not verified**).

**Governance and security**
- Teams Pro adds access control; Enterprise adds RBAC and SAML/OIDC SSO [18].
- No SOC 2 or HIPAA claims on the homepage or pricing page [18][23].

**Pricing** (Letta Code pricing, 2026-12-04) [18]
- **Free:** $0, up to 3 stateful agents, 5 MiB memory per repository.
- **Pro:** **$20/month**, up to 20 agents, 50 MiB, $20 in credits.
- **Teams Pro:** $20 per seat.
- **Enterprise:** custom.
- **Sandboxes:** $0.24–$0.70 per running hour.

**Adoption**
- **Funding:** $10M seed led by Felicis, at a reported $70M post-money valuation
  (2024-09-23) [22].
- **Case studies:** Bilt, 11x, Kognitos and Hunt Club [23].

**Benchmarks**
- **2025-08-12:** A Letta agent storing history in plain files scored **74.0%** on LoCoMo
  with gpt-4o-mini, above Mem0's reported 68.5%. This was self-run [21].
- Letta argues that memory benchmarks may not be very meaningful [21].
- DMR originated in the MemGPT work. Zep compares against MemGPT's 93.4% [11].

### 2.4 Cognee (topoteretes)

**License and self-hosting**
- **License:** Apache-2.0. Stars: ~**33.8k** on 2026-12-04. Latest release: v1.6.1,
  2026-09-24 [24].
- **Self-hosting:** open source and self-hostable [24]. **Cognee Cloud** is the managed
  offering; Enterprise is a fixed-scope BYOC engagement [25].

**Memory model and conflicts**
- **Model:** A knowledge graph plus vectors built from documents, code and conversations,
  with remember / recall / improve / forget operations [24].
- **No-key mode:** Without an LLM key it uses local GLiNER and local embeddings [24].
- **Postgres-only stack:** Postgres (relational + pgvector + graph) is offered, but
  Postgres as a graph store "is currently released as a demo feature". A production
  Postgres graph store is a licensed product [24].
- **Temporal:** none described in the README (**not verified**).
- **Conflicts:** **not verified**.

**Governance and security**
- Scoped agent keys (read-only and write) on Standard [25].
- Business adds per-user dataset access, SAML/OIDC SSO, MFA, a DPA and EU residency [25].
- SOC 2 is not mentioned on the pricing page [25].

**Developer experience:** Python + CLI, a TypeScript SDK, Rust (`cognee-rs`), a REST API, an
MCP server, and plugins for Claude Code, Codex and OpenClaw [24].

**Pricing** (official page, 2026-12-04) [25]
- **Standard:** $0/month + $0.10 per 1M tokens, 100M tokens included.
- **Premium:** **$99/month**.
- **Business:** **$499/month**, 20 workspaces.
- **Enterprise:** BYOC, contact the company.
- Third-party listings of a "$35 Developer" or "$200 Team" tier are outdated.

**Adoption:** $7.5M seed led by Pebblebed, announced 2026-02-19 [26].

**Benchmarks:** BEAM only, and self-reported: 0.79 at 100K tokens and 0.67 at 10M. The
README itself warns these are not comparable with other systems [24]. No LoCoMo or
LongMemEval claim in the README.

### 2.5 Qdrant

**License, self-hosting and features**
- **License:** Apache-2.0. Stars: ~**35.9k** on 2026-12-04 [27].
- **Self-hosting:** full self-hosting, plus Hybrid Cloud and Private Cloud [28].
- **Memory model:** none. It is a vector database. Mem0 uses it as a default store [1].
- **Multitenancy:** a highlighted feature [27].
- **Snapshots:** snapshot/restore is mentioned (Edge) [27]. These are backup-style
  snapshots, not memory time travel.
- **Default security:** the default Docker run is "an insecure deployment without
  authentication" [27].

**Security claims:** SOC 2 and HIPAA badges, plus Enterprise SSO on Premium [28]. RBAC is
not mentioned on the pricing page [28].

**Pricing** [28]
- **Free:** 0.5 vCPU, 1 GB RAM, 4 GB disk.
- **Standard:** usage-based, with no list prices shown.
- **Premium:** minimum spend, amount not shown.
- **Hybrid and Private Cloud:** contact sales.

**Adoption:** $28M Series A led by Spark Capital (2024-01-23) [29]. A 2026 Series B is
reported by aggregators but **not verified** from a primary source.

### 2.6 Weaviate (and Engram)

**License and database**
- **License:** BSD-3-Clause core. Files under `wl/` are commercially licensed, and
  enterprise features need a license key. Stars: ~**17.0k** on 2026-12-04 [30].
- **Features:** multi-tenancy, RBAC and hybrid (BM25 + vector) search [30].

**Engram (memory service)**
- A managed memory service that extracts facts, deduplicates them and merges them with
  existing memories. Memory is scoped by project, user and custom properties [32].
- **Being sunset:** "Existing projects will continue to work until December 31, 2026", and
  new projects cannot be created [32].
- **Takeaway:** a well-funded vector-database vendor tried a memory product and withdrew it.

**Security claims:** SOC 2 Type II (via Drata), HIPAA on Premium Dedicated (AWS), RBAC on
all plans, and SSO/SAML on Premium [31].

**Pricing** [31]
- **Free:** $0 (100k objects, 1 collection).
- **Flex:** from **$45/month**.
- **Premium:** from $400/month (per the FAQ).
- **Per 1M vector dimensions:** from $0.00465 (Flex).

**Adoption:** funding **not verified** from a primary source today.

### 2.7 Pinecone

**License and self-hosting**
- **License:** proprietary, managed service.
- **Self-hosting:** no. **BYOC** ("Pinecone runs in your own cloud account",
  "zero-access operations") is contact-sales only [33].
- **Memory model:** none; it is a vector database. Pinecone Assistant is a separate
  RAG product, priced per token [33].

**Security claims** [33]
- **All plans:** SOC 2, plus encryption at rest and in transit.
- **Standard:** RBAC and SSO; HIPAA as a $190/month add-on.
- **Enterprise:** audit logs, CMEK, private endpoints and SCIM.

**Pricing** [33]
- **Starter:** free.
- **Builder:** **$20/month** flat.
- **Standard:** **$50/month** minimum.
- **Enterprise:** **$500/month** minimum.
- **BYOC:** contact sales.

**Adoption:** funding and customers **not verified** from a primary source today.

### 2.8 PostgreSQL + pgvector (plain, do-it-yourself)

**License and features**
- **License:** the PostgreSQL License [34a]. Stars: ~**23.9k**. Version 0.8.7 [34].
- **Indexes:** HNSW and IVFFlat. Iterative index scans since 0.8.0 help with filtered
  queries [34].
- **Index dimension limits:** **2,000** dimensions for `vector`; **4,000** for `halfvec` [34].

**Memory capabilities**
- Memory model, conflicts, audit and history: none built in. You build them yourself.
  Row-level security exists in PostgreSQL itself.
- **Branching:** Neon offers copy-on-write **database** branches and point-in-time branch
  creation. The docs read today describe no merge-back [35].

**Why it matters:** this is Persistora's real baseline. Any team with Postgres can
approximate per-agent RLS and a versions table in a few weeks. Persistora's value has to be
everything a team would otherwise build on top: invariants, merge semantics, the change
feed, tests and the MCP server.

### 2.9 Supermemory

**License and self-hosting**
- **License:** MIT. Stars: ~**32.1k** on 2026-12-04 [36].
- **Self-hosting:** a local single server. URL ingestion uses a hosted reader service, so it
  is not fully offline [36].
- **Pricing-page claims** [37]:
  - a free self-hosted binary for up to 10,000 documents;
  - self-hosting in your cloud on Scale;
  - an air-gapped deployment option on Enterprise.

**Memory model:** fact extraction, "tracks changes over time", resolves contradictions,
removes expired information, user profiles and hybrid search [36]. The mechanism is
**not verified**.

**Governance and security:** per-tag access on Scale and SSO on Enterprise. SOC 2, HIPAA and
GDPR are claimed "on every plan" [37].

**Developer experience:** npm and PyPI SDKs, an MCP server, plugins for Claude Code, Cursor
and Codex, and wrappers for the Vercel AI SDK, LangChain, LangGraph, OpenAI Agents SDK,
Mastra, Agno and n8n [36].

**Pricing** [37]
- **Free:** $0.
- **Pro:** **$19/month**.
- **Max:** **$100/month**.
- **Scale:** **$399/month**.
- **Enterprise:** custom.

**Adoption:** a $3M round per the company, or $2.6M seed per TechCrunch (2025-10-06), led by
Susa Ventures, Browder Capital and SF1.vc [38].

**Benchmarks:** claims first place on LongMemEval, LoCoMo and ConvoMem, and "95%
Recall@15" on LongMemEval. All self-reported [36]. Recall@15 is a retrieval metric, not
answer accuracy.

### 2.10 MemOS (MemTensor)

**License and self-hosting**
- **License:** Apache-2.0. Stars: ~**12.6k** on 2026-12-04 [39].
- **Self-hosting:** Docker Compose (API + Neo4j + Qdrant). MemOS Cloud is a hosted API [39].

**Memory model:** graph-structured memory with "MemCubes" for composable knowledge bases [39].

**Benchmarks:** LoCoMo **88.83** and LongMemEval **89.20**, measured with the vendor's own
OmniMemEval harness (self-run) [39].

Governance, temporal model and pricing: **not verified**.

### 2.11 Memobase

**License and self-hosting**
- **License:** Apache-2.0. Stars: ~**3.0k** on 2026-12-04 [40].
- **Self-hosting:** FastAPI + Postgres + Redis, Docker. Memobase Cloud has a free tier [40].

**Memory model:** user profiles (topic and sub-topic) plus a per-user event timeline for
time questions [40].

**Developer experience:** SDKs for Python, Node and Go, plus MCP [40].

**Benchmarks:** claims "SOTA" on LoCoMo (self-reported). No numbers on the README [40].

### 2.12 LangMem (LangChain)

- **License:** MIT. Stars: ~**1.8k** on 2026-12-04 [41].
- **Form:** a **library**, not a server. It provides hot-path memory tools and a background
  memory manager [41].
- **Storage:** native integration with LangGraph's store. `AsyncPostgresStore` is
  recommended for production [41].
- **Governance:** none of its own.
- **Benchmarks:** none.
- **Relevance:** it sets the default for LangGraph users, so it is distribution, not a
  feature competitor.

### 2.13 Redis (Agent Memory Server, then Redis Iris Agent Memory)

**Open-source Agent Memory Server**
- **License:** Apache-2.0. Stars: ~**329** on 2026-12-04 [42].
- **Status:** now "deprecated and is not the supported production path" [42].
- **Model:** two tiers (working and long-term). Includes MCP over stdio or SSE [42].

**Redis Iris (commercial)**
- Redis Iris is a "context engine" that combines Context Retriever, **Agent Memory**,
  LangCache and Search [43].
- Agent Memory entered preview in **May 2026** [43]. Press reports say it reached general
  availability in November 2026 (secondary sources, **not verified** at a primary page).
- **Relevance:** incumbent database vendors (Redis, Weaviate, Pinecone) are adding or
  testing memory as a feature of their data platforms.

---

## 3. Comparison matrix

**What each column asks** (each cell answers `yes / partial / no / not verified`, with a
short qualifier):

- **Accuracy:** is there a published LoCoMo, LongMemEval or DMR *answer-quality* claim?
  All such claims are vendor self-reports.
- **Temporal:** are there validity intervals or a bi-temporal model?
- **KG:** is there a first-class graph of entities or relations?
- **Governance:** per-agent identity + access control + audit, *in the self-hostable
  product*.
- **Conflict:** explicit handling of contradictory facts.
- **Self-host:** a supported self-hosted product today.
- **Snapshots:** point-in-time capture or reads of memory.
- **Branches:** writable branches with merge.
- **Security:** SSO, RBAC, or a compliance attestation claimed.
- **Deploy simple:** a low-effort deployment path.
- **DX:** SDKs plus framework integrations.
- **Pricing public:** self-serve list prices are published.
- **Adoption:** public funding plus named customers or large community.

| | Accuracy | Temporal | KG | Governance | Conflict | Self-host | Snapshots | Branches | Security | Deploy simple | DX | Pricing public | Adoption |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| **Persistora** [46] | no (retrieval recall only) | yes (valid_from/to + version history) | partial (typed relations, no extraction) | yes | yes (deterministic, structured facts) | yes | yes | yes (3-way, token-checked) | partial (OIDC, RLS, audit; no attestation) | partial (PG + roles + Helm) | partial (Py/TS SDK, MCP, CLI; no framework adapters) | n/a (free OSS, no paid tier) | no |
| **Mem0** [1-8] | yes (self-run; disputed) | partial (change history only) | partial (Platform native graph) | partial (OSS: per-user keys + request log) | partial (LLM-driven) | yes | not verified | not verified | yes (SOC 2 Type I, HIPAA BAA claimed) | yes | yes | partial (Free only; Custom) | yes ($24M, 70.1k stars) |
| **Zep Cloud** [9-14] | yes (DMR 94.8, LME +18.5%, LoCoMo 75.14; disputed) | yes (bi-temporal) | yes | yes (ABAC, audit; Cloud/BYOC) | yes (edge invalidation) | partial (BYOC Enterprise only; CE unmaintained) | partial (point-in-time queries) | not verified | yes (SOC 2 Type II, HIPAA, SSO/SCIM, BYOK) | yes (managed) | yes | yes ($125 / $375) | partial (named logos; funding not verified) |
| **Graphiti** [15][16] | partial (via Zep paper) | yes (bi-temporal) | yes | no (MCP server has no authN/authZ) | yes (edge invalidation) | yes | partial (point-in-time queries) | no | no | partial (graph DB + LLM) | partial (Python, MCP) | n/a (free) | partial (33.3k stars) |
| **Letta** [17-23] | partial (LoCoMo 74.0% self-run) | not verified | no | partial (RBAC/SSO in Teams/Enterprise cloud; self-host = one password) | partial (git merge) | partial (Docker server deprecated) | partial (git history) | partial (git worktrees, auto-merge; files) | partial (SSO Enterprise; no SOC 2 claim found) | yes (local mode) | yes | yes ($20 Pro) | yes ($10M seed; case studies) |
| **Cognee** [24-26] | no (BEAM only) | not verified | yes | partial (scoped keys; per-user datasets on Business) | not verified | yes | not verified | not verified | partial (SSO on Business; no SOC 2 claim) | partial | yes | yes ($0 / $99 / $499) | yes ($7.5M seed, 33.8k stars) |
| **Qdrant** [27-29] | no (not a memory system) | no | no | partial (multitenancy) | no | yes | partial (backup snapshots) | no | yes (SOC 2, HIPAA badges; SSO) | yes | yes | partial (usage-based, no list price) | yes ($28M A, 35.9k stars) |
| **Weaviate** [30-32] | no (Engram sunset) | no | no | partial (RBAC, multi-tenancy) | partial (Engram dedup/merge, sunset) | yes | not verified | no | yes (SOC 2 Type II, HIPAA, SSO) | yes | yes | yes (Flex $45+) | partial (17.0k stars; funding not verified) |
| **Pinecone** [33] | no | no | no | partial (RBAC, audit logs Enterprise) | no | partial (BYOC only) | not verified | no | yes (SOC 2, HIPAA, CMEK, SSO) | yes (managed) | yes | yes ($20 / $50 / $500) | not verified |
| **pgvector (plain)** [34][35] | no | no (DIY) | no | partial (PG RLS, DIY) | no | yes | partial (PITR; Neon branches) | partial (Neon DB branches, no merge) | partial (PG features; DIY) | yes | partial | n/a (free) | yes (23.9k stars, ubiquitous) |
| **Supermemory** [36-38] | yes (self-reported; R@15 retrieval) | partial ("tracks changes", expiry) | not verified | partial (per-tag access on Scale) | partial (mechanism not stated) | partial (local binary ≤10k docs; Scale) | not verified | not verified | yes (SOC 2, HIPAA claimed) | yes | yes (many integrations) | yes ($19–$399) | yes ($2.6–3M, 32.1k stars) |
| **MemOS** [39] | yes (LoCoMo 88.83, LME 89.20, self-run) | not verified | yes | not verified | not verified | yes (Neo4j + Qdrant) | not verified | not verified | not verified | partial | partial | not verified | partial (12.6k stars) |
| **Memobase** [40] | partial ("SOTA" claim, no number) | partial (event timeline) | no | not verified | not verified | yes | not verified | not verified | not verified | yes | partial | not verified | partial (3.0k stars) |
| **LangMem** [41] | no | no | no | no (library) | partial (LLM consolidation) | yes (library) | no | no | no | yes | partial (LangGraph) | n/a (free) | partial (1.8k stars; LangChain distribution) |
| **Redis AMS / Iris** [42][43] | no | not verified | no | not verified | not verified | partial (OSS deprecated) | not verified | not verified | not verified (Redis platform features) | yes | partial | not verified | yes (Redis incumbent) |

**Reading the matrix**
- **Benchmarks:** Persistora is the **only** row with yes on both snapshots and writable
  branches **for an authoritative, access-controlled memory store**. It is also one of the few
  memory-specific products with no published answer-quality claim (with Cognee and LangMem).
- **Temporal and graph:** Zep and Graphiti dominate.
- **Governance:**
  - Zep Cloud is the strongest governance competitor, but only as a hosted or BYOC
    Enterprise service.
  - Mem0's OSS server has started adding per-user keys and request audit [6].

---

## 4. Three strongest defensible Persistora differentiators

### D1. Governance enforced in the database, in the self-hosted open-source product

**What Persistora has**
- Per-agent API keys, and OIDC tokens bound to agents through admin-created bindings.
- Tenant isolation through PostgreSQL RLS plus explicit filters.
- Visibility and roles, with 404-not-403 for unreadable resources.
- Append-only versions and content-free audit in the same transaction.
- No mandatory model [46].

**Against the matrix**
- **Zep:** It has comparable or stronger governance (ABAC, audit, SOC 2 Type II, SCIM), but
  only in **Zep Cloud or Enterprise BYOC** [9][10]. The open-source Graphiti MCP server has
  **no** authentication or authorization [15].
- **Mem0:** The OSS server offers per-user keys and a request audit log [6]. SSO and audit
  logs are on the Custom plan [2].
- **Letta:** Self-hosted is one shared password, and that server is deprecated [19].
- **Cognee:** scoped keys and per-user datasets [25], with depth **not verified**.
- **Vector databases:** they offer RBAC, but at the collection or database level, not the
  agent-memory level.

**How long it stays defensible:** roughly **6–12 months** as a clear gap.
- **Mem0** is the most likely to copy it. Its server already runs on Postgres + pgvector
  with per-user keys [6].
- **Zep** could copy it if it chose to re-open self-hosting.
- **Moat:** not the features, which are copyable. It is the tested invariants (e.g.
  invariants 1–6, 29 in `AGENTS.md`), Apache-2.0 licensing, and the absence of an
  enterprise paywall on governance.
- **Risk:** this only holds if Persistora keeps governance free and verifiable.

### D2. Snapshots and writable branches over an authoritative, access-controlled memory store

**What Persistora has**
- Point-in-time snapshots that reference rows and re-check access on every read.
- Writable branch overlays with three-way compare and **token-checked, explicit** merge,
  applied through the versioned, audited path. No auto-merge [46].

**Against the matrix**
- **Letta Context Repositories:** the closest analogue. Memory is git-versioned with
  worktrees and merges [20]. However:
  - it versions Markdown files for coding agents;
  - reflection **auto-merges**;
  - it makes no access-control or audit statements;
  - shared repositories need Letta Cloud.
- **Zep/Graphiti:** point-in-time *reads* of facts, not writable branches [15][16].
- **Neon:** whole-database branches with no merge-back [35].
- **Others:** no vendor in this set documents memory branches with governed merge.

**How long it stays defensible:** roughly **6–18 months**.
- **Letta** is the most able to extend git semantics toward governed multi-agent merges.
- **Zep** could add "what-if" overlays on its bi-temporal graph.
- **Dolt or Neon-based builders** could approximate it at the database level.
- The hard part to copy is **merge correctness under concurrent writes and access
  re-checks**, not the API.
- **Weakness:** no customer has yet asked for branches. Value is hypothesised (see W1).

### D3. Deterministic, model-free memory decisions on plain PostgreSQL

**What Persistora has**
- Conflicts are decided from structured facts by deterministic rules.
- Supersession is explicit and authorised.
- Validity intervals (`valid_from` / `valid_to`) plus append-only version history.
- Consolidation and lifecycle only *propose* (dry run by default).
- Ranking is deterministic.
- Works with `embedding_provider=none` [46].

**Against the matrix**
- **Mem0:** defaults assume an LLM (`gpt-5-mini`) [6].
- **Graphiti/Zep:** build and invalidate facts from LLM-processed episodes [11][15].
- **Engram:** used an LLM pipeline to "deduplicate and merge" [32].
- **Supermemory:** "resolves contradictions" by an unstated mechanism [36].
- **Persistora:** gives the same answer on every run and can be audited without trusting
  a model.
- **Why buyers might care:** regulated buyers and multi-agent systems that must reproduce
  *why* a fact won.

**How long it stays defensible:** roughly **6–12 months**, as positioning more than technology.
- Any vendor could add a "deterministic mode".
- **Graphiti** is closest, because its edge validity windows already exist.
- **Moat:** Persistora's commitment, enforced in invariants 9, 18 and 22, that
  intelligence proposes and agents decide.
- **Caveat:** this is also a weakness (W2). Determinism needs structured input, which
  competitors generate automatically.

---

## 5. Five biggest Persistora competitive weaknesses (blunt)

### W1. No answer-quality benchmark results, and the retrieval numbers miss its own target

**The gap**
- Persistora has only **retrieval-only** figures [46]:
  - LoCoMo recall@10 of **0.588** (no provider) to **0.675** (best, bm25 + local model);
  - this is **below its own 0.75 target**;
  - LongMemEval-S measured on only **30 questions**.
- Competitors market LoCoMo/LongMemEval *answer accuracy* in the 74–94% range [1][21][39].
  Those numbers are disputed and not comparable, but buyers and launch threads will still
  ask "what's your LoCoMo?".
- Without an answer, Persistora is filtered out of comparison posts on day one.

**Mitigation**
- Publish an end-to-end LoCoMo and LongMemEval run before or soon after launch:
  - pinned open model and judge, full question set, multiple seeds;
  - conditions labelled per invariant 23;
  - unfavourable results published too.
- Frame Persistora as the **store** that an extractor writes into, not a competitor on
  extraction scores.
- Cite the Zep/Mem0 dispute [12][13] to explain why it publishes harness and seeds.

### W2. No automatic memory formation: callers must write structured facts

**The gap**
- Mem0, Zep/Graphiti, Supermemory, Cognee and MemOS turn raw conversations or documents
  into memories automatically [1][15][24][36][39].
- Persistora's deterministic conflict detection only works on structured facts the caller
  supplies. It has no extraction pipeline.
- Its temporal reasoning over *unstructured* text is therefore weaker than Graphiti's
  bi-temporal graph.
- **Effect on developers:** more integration work for the developer, which is the
  opposite of "add memory in 3 lines".

**Mitigation**
- Ship an **optional** extractor adapter whose output is an untrusted proposal (fits
  invariants 18 and 22). Bring-your-own model, off by default.
- Publish recipes that use Mem0 or LangMem as the extractor and Persistora as the
  governed store.
- Position as complementary, not as a replacement.

### W3. Alpha, single maintainer, zero customers, no managed cloud, no compliance attestation

**The gap**
- **Persistora today:** no paying customers, no named users, alpha maturity, one
  maintainer.
- **Competitors:**
  - Mem0 has $24M and a team [5].
  - Letta has $10M [22].
  - Cognee has $7.5M [26].
  - Zep shows named enterprise logos [10].
- **Compliance:** Mem0, Zep, Supermemory, Pinecone, Qdrant and Weaviate all claim SOC 2
  (Type I or II) and HIPAA paths [3][9][28][31][33][37]. Persistora has none.
- **Procurement:**
  - The bus factor of 1 is disqualifying for many teams.
  - "No managed option" removes every buyer who will not run PostgreSQL themselves.

**Mitigation**
- Recruit 3–5 design partners who *require* self-hosting.
- Recruit a second maintainer, and publish governance plus a security-response policy.
- Publish the threat model, SBOM, signed images and test evidence as compliance substitutes.
- Defer the managed cloud until design partners ask for it and will pay for it.

### W4. Ecosystem and developer-experience gap

**The gap**
- **Persistora today:** Python and TypeScript SDKs, a CLI, MCP and a Helm chart. **No**
  LangChain, LangGraph, CrewAI, LlamaIndex, Vercel AI SDK, OpenAI Agents SDK, Mastra or
  Claude Code/Cursor integration.
- **Competitors:**
  - Supermemory lists more than ten integrations [36].
  - Mem0 is AWS Agent SDK's exclusive memory provider [5].
  - LangMem is the LangGraph default [41].
- **Community:**
  - Mem0 ~70.1k stars; Cognee 33.8k; Graphiti 33.3k; Supermemory 32.1k [1][15][24][36].
  - Persistora's community is small (current count not verified here).

**Mitigation**
- Build the three highest-leverage adapters first: a LangGraph `BaseStore`, an OpenAI
  Agents SDK memory tool, and the Vercel AI SDK.
- List the MCP server in public registries.
- Write one "migrate from Mem0 OSS" guide.
- Keep the adapters thin, so they don't add maintenance load for one maintainer.

### W5. PostgreSQL/pgvector scale ceiling and operational weight

**The gap**
- **Index limits:** pgvector indexes only up to **2,000-d** (`vector`) or **4,000-d**
  (`halfvec`) [34].
- **Write scaling:** single-primary PostgreSQL limits write throughput.
- **Compute contention:** RLS, versioning, audit rows and triggers add write
  amplification, and everything competes for the same buffer pool.
- **Operational weight:** the least-privilege role setup and migration Job are more work
  than `docker run` of Supermemory, or local Letta mode [19][37].
- **Scale:** at billions of vectors, Qdrant, Pinecone and Weaviate are purpose-built for
  this [28][31][33].
- **Evidence:** Persistora's own measured QPS gains missed target (+4.2% / +8.9% against
  +30–50%) [46].

**Mitigation**
- State the supported envelope honestly, with published scale-benchmark conditions.
- Keep vectors optional: governance value does not depend on billion-scale ANN.
- Document a partition-by-tenant pattern, and offer a one-command dev compose.
- Do **not** chase vector-database scale (see §6).

---

## 6. Where Persistora loses outright and should not compete

1. **Large-scale vector search.**
   - At hundreds of millions or billions of vectors, managed ANN, or high-QPS similarity
     search, Qdrant, Pinecone and Weaviate win on scale, operations and compliance
     [28][31][33].
   - Persistora should *integrate* (pgvector is enough for its envelope), not compete.
2. **"Add memory in three lines" personalisation for consumer chat apps.**
   - Mem0 and Supermemory extract automatically, ship framework wrappers and offer free
     tiers [1][2][36][37].
   - Persistora's structured-fact model is overhead there.
3. **Managed, compliance-attested enterprise context platforms.**
   - Zep Cloud (SOC 2 Type II, HIPAA BAA, SCIM, BYOK, ABAC) [9][10] and Mem0 Custom [2][3]
     win any RFP that requires a SaaS vendor with audit reports.
   - Persistora has neither a cloud nor an attestation.
4. **Coding-agent memory.**
   - Letta Code's git-backed MemFS [20], plus the Mem0, Supermemory and Cognee plugins for
     Claude Code and Cursor [1][24][36], own this niche.
5. **Document-to-knowledge-graph (GraphRAG-style) construction.**
   - Graphiti and Cognee build entity graphs from text with an LLM [15][24].
   - Persistora's relations graph is typed and caller-written, with no extraction.
6. **The benchmark leaderboard race.**
   - Vendor LoCoMo claims range from 58.44% to 92.5% and are disputed [1][13][21].
   - Persistora should publish reproducible runs with full conditions (W1) and refuse to
     fight on headline numbers.

**Where Persistora should compete:** self-hosted, multi-agent systems in organisations that
must show *who knew what, since when, who could see it, and why a fact won*. That means
regulated and internal-platform teams that will run PostgreSQL but will not send memory to
a SaaS vendor, and that need governance without an enterprise contract.

---

## 7. Sources

Accessed 2026-12-04 unless a publication date is given.

1. Mem0 GitHub repository (README, license, stars, benchmark table) — https://github.com/mem0ai/mem0 — accessed 2026-12-04
2. Mem0 pricing — https://mem0.ai/pricing — accessed 2026-12-04
3. Mem0 homepage (compliance, deployment, usage claims, benchmark scores) — https://mem0.ai/ — accessed 2026-12-04
4. Mem0 authors, "Mem0: Building Production-Ready AI Agents with Scalable Long-Term Memory", arXiv:2504.19413 — https://arxiv.org/abs/2504.19413 — published 2025-04-28 (abstract read 2026-12-04)
5. TechCrunch, "Mem0 raises $24M from YC, Peak XV and Basis Set…" — https://techcrunch.com/2025/10/28/mem0-raises-24m-from-yc-peak-xv-and-basis-set-to-build-the-memory-layer-for-ai-apps/ — published 2025-10-28
6. Mem0 open-source overview — https://docs.mem0.ai/open-source/overview — accessed 2026-12-04
7. Mem0 graph memory docs — https://docs.mem0.ai/open-source/features/graph-memory — accessed 2026-12-04
8. Mem0 API reference, memory history — https://docs.mem0.ai/api-reference/memory/history-memory — accessed 2026-12-04 (event types confirmed via search snippet of the official page; full page not read)
9. Zep pricing — https://www.getzep.com/pricing — accessed 2026-12-04
10. Zep homepage (positioning, governance, compliance, customer logos) — https://www.getzep.com/ — accessed 2026-12-04
11. Rasmussen et al., "Zep: A Temporal Knowledge Graph Architecture for Agent Memory", arXiv:2501.13956 — https://arxiv.org/abs/2501.13956 — published 2025-01-20
12. Zep blog, "Lies, Damn Lies, & Statistics: Is Mem0 Really SOTA in Agent Memory?" — https://www.getzep.com/blog/lies-damn-lies-statistics-is-mem0-really-sota-in-agent-memory/ — published 2025-05-06 (corrected later; accessed 2026-12-04)
13. getzep/zep-papers issue #5, "Revisiting Zep's 84% LoCoMo Claim: Corrected Evaluation & 58.44% Accuracy" — https://github.com/getzep/zep-papers/issues/5 — opened 2025-05-08, Zep reply 2025-05-12, closed 2025-05-19
14. Zep blog, "Announcing a new direction for Zep's open source strategy" — https://www.getzep.com/blog/announcing-a-new-direction-for-zeps-open-source-strategy/ — published 2025-04-02
15. Graphiti GitHub repository — https://github.com/getzep/graphiti — accessed 2026-12-04
16. Graphiti overview docs — https://help.getzep.com/graphiti/getting-started/overview — accessed 2026-12-04
17. Letta GitHub repository — https://github.com/letta-ai/letta — accessed 2026-12-04
18. Letta Code pricing — https://docs.letta.com/letta-code/pricing — accessed 2026-12-04 (redirected from letta.com/pricing)
19. Letta self-hosting docs (legacy/deprecated section) — https://docs.letta.com/guides/selfhosting — accessed 2026-12-04
20. Letta blog, "Context Repositories" — https://www.letta.com/blog/context-repositories — published 2026-02-12
21. Letta blog, "Benchmarking AI Agent Memory: Is a Filesystem All You Need?" — https://www.letta.com/blog/benchmarking-ai-agent-memory — published 2025-08-12
22. PR Newswire, "Berkeley AI Research Lab Spinout Letta Raises $10M Seed…" — https://prnewswire.com/news-releases/berkeley-ai-research-lab-spinout-letta-raises-10m-seed-financing-led-by-felicis-to-build-ai-with-memory-302257004.html — and TechCrunch — https://techcrunch.com/2024/09/23/letta-one-of-uc-berkeleys-most-anticipated-ai-startups-has-just-come-out-of-stealth — published 2024-09-23 (valuation per TechCrunch, via search summary)
23. Letta homepage — https://www.letta.com/ — accessed 2026-12-04
24. Cognee GitHub repository — https://github.com/topoteretes/cognee — accessed 2026-12-04
25. Cognee pricing — https://www.cognee.ai/pricing — accessed 2026-12-04
26. Cognee, "Cognee Raises $7.5M Seed to Build Memory for AI Agents" — https://www.cognee.ai/cognee-raises-seven-million-five-hundred-thousand-dollars-seed — published 2026-02-19 (via search summary)
27. Qdrant GitHub repository — https://github.com/qdrant/qdrant — accessed 2026-12-04
28. Qdrant pricing — https://qdrant.tech/pricing/ — accessed 2026-12-04
29. TechCrunch, Qdrant $28M Series A — https://techcrunch.com/2024/01/23/qdrant-open-source-vector-database/ — published 2024-01-23 (via search summary)
30. Weaviate GitHub repository — https://github.com/weaviate/weaviate — accessed 2026-12-04
31. Weaviate pricing — https://weaviate.io/pricing — accessed 2026-12-04
32. Weaviate Engram docs (sunset notice) — https://docs.weaviate.io/engram — accessed 2026-12-04
33. Pinecone pricing — https://www.pinecone.io/pricing/ — accessed 2026-12-04
34. pgvector GitHub repository — https://github.com/pgvector/pgvector — accessed 2026-12-04
34a. pgvector LICENSE — https://raw.githubusercontent.com/pgvector/pgvector/master/LICENSE — accessed 2026-12-04
35. Neon docs, branching — https://neon.com/docs/introduction/branching — accessed 2026-12-04
36. Supermemory GitHub repository — https://github.com/supermemoryai/supermemory — accessed 2026-12-04
37. Supermemory pricing — https://supermemory.ai/pricing — accessed 2026-12-04
38. TechCrunch, Supermemory funding — https://techcrunch.com/2025/10/06/a-19-year-old-nabs-backing-from-google-execs-for-his-ai-memory-startup-supermemory/ — published 2025-10-06; company post — https://supermemory.ai/blog/supermemory-raises-3-million-and-building-the-best-memory-engine-for-llms (via search summary)
39. MemOS GitHub repository — https://github.com/MemTensor/MemOS — accessed 2026-12-04
40. Memobase GitHub repository — https://github.com/memodb-io/memobase — accessed 2026-12-04
41. LangMem GitHub repository — https://github.com/langchain-ai/langmem — accessed 2026-12-04
42. Redis Agent Memory Server GitHub repository (deprecation notice) — https://github.com/redis/agent-memory-server — accessed 2026-12-04
43. Redis blog, "What's new in two: May 2026 edition" (Redis Iris, Agent Memory preview) — https://redis.io/blog/whats-new-in-two-may-2026-edition/ — published 2026-05-29, updated 2026-11-13. November 2026 GA reported by secondary press (e.g. https://www.hpcwire.com/bigdatawire/this-just-in/redis-expands-iris-with-memory-context-and-messaging-tools-for-ai-agents/ — returned 403, not read)
44. Wu et al., "LongMemEval: Benchmarking Chat Assistants on Long-Term Interactive Memory", ICLR 2025, arXiv:2410.10813 — https://arxiv.org/abs/2410.10813 — v1 2024-10-14, v2 2025-03-04
45. "Evaluating Very Long-Term Conversational Memory of LLM Agents" (LoCoMo), arXiv:2402.17753 — https://arxiv.org/abs/2402.17753 — published 2024-02-27
46. Persistora DB repository: `docs/DEVELOPMENT_STATUS.md` (semantic evaluation table, CI workflow 47133016318; Phase 7 "not done" list) and `crates/persistora-core/src/api.rs` (`valid_from`/`valid_to`); `AGENTS.md` invariants — read 2026-12-04
