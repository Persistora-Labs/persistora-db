# How Persistora DB compares (customer-facing)

Status: draft for `v0.4.0-alpha.1` (the proposed first public alpha; not tagged, nothing
published), updated 2026-12-04; competitor facts checked 2026-12-02. Persistora DB is an
**alpha** and is not production-ready.

How to read this page:

- Every statement about another product comes from
  [COMPETITIVE_ANALYSIS.md §9](../../COMPETITIVE_ANALYSIS.md#9-launch-refresh-for-v030-alpha1-2026-12-02),
  where each one has its official source. All sources were checked on **2026-12-02**.
  Products change quickly: re-check them before you rely on this page.
- "Not found" means we did not find it in the product's documentation, not that it
  cannot be done.
- The only performance comparison we cite is our own: Persistora, plain pgvector and
  Qdrant on the same shared CI runner, which is **unfavorable** to Persistora
  ([BENCHMARKS.md §5](../../BENCHMARKS.md#5-recorded-runs)). Vendor benchmark figures are
  the vendors' own claims, made with different setups, and are not repeated here.

## Summary

Persistora is a governed, self-hosted store for facts that are **already structured**. It
decides conflicts between them with deterministic rules, keeps bitemporal history, and
enforces per-agent access in PostgreSQL. It does **not** extract memories from
conversations. Many teams will want an extraction layer **and** a governed store; the
two are complementary.

## Side by side

| | Persistora | Mem0 (OSS / Platform) | Zep Cloud / Graphiti | Letta | LangMem | Cognee | Qdrant |
|---|---|---|---|---|---|---|---|
| What it is | Memory service on PostgreSQL + pgvector | Memory library and server / managed platform | Managed temporal graph / open-source graph engine | Agent runtime with memory | Memory library for LangGraph | Graph + vector knowledge engine | Vector database |
| License, how you run it | Apache-2.0, self-hosted | Apache-2.0 / proprietary managed | Proprietary managed / Apache-2.0 library on Neo4j, FalkorDB or Neptune | Apache-2.0; self-hosted (Docker Compose, Railway, Fly) | MIT library | Apache-2.0 | Apache-2.0, self-hosted |
| LLM needed to store memories | **No** | Yes in OSS default pipeline (raw-text mode exists) / yes | Yes, for extraction | Needs a model provider | Yes | Not mandatory (local extraction option) | No |
| Extracts facts from conversations | **No** | Yes | Yes | Yes (consolidation) | Yes | Yes | No |
| Time model | Valid time + transaction time per memory; `as_of` reads and searches | OSS: no temporal parameters / Platform: timestamps | Bi-temporal edges | Memory history (git-backed) | Not found | Timestamp nodes | None |
| How contradictions are decided | Deterministic rules on structured facts; authorized, transactional supersession | OSS keeps both facts / Platform "Supersede", method undocumented | An LLM judges; the new edge wins | Not found | The LLM updates memories | Not researched | — |
| Access control and audit in the self-hosted edition | Per-agent keys and roles, PostgreSQL RLS, 404 for unreadable, content-free audit | Id scoping, no RBAC (OSS); roles and audit on the Platform | Graphiti servers: no auth (per its README); Zep Cloud: RBAC, ABAC, audit | Single token for the self-hosted server | Not found | **Dataset ACLs with users, tenants and roles** | API keys, JWT RBAC per collection, opt-in audit |
| Kubernetes packaging | Helm chart (Kind e2e in CI) | Docker Compose | Managed / not found | Docker Compose, Railway, Fly | Library | Not found | Official Helm chart |
| Published QA benchmark | **None** | Yes (vendor claims) | Yes (vendor claims) | Yes (vendor claims) | Not found | Yes, with caveats | — |
| Maturity | **Alpha, not yet tagged** (`v0.4.0-alpha.1` proposed; six features experimental) | Released | Released | Released | Released | Released | Released |

## Where others are stronger

Be the first to say this:

1. **Extraction from conversations.** Mem0, Graphiti, LangMem, Letta and Cognee turn
   unstructured text into memories. Persistora stores what it is given; a writer must
   supply the structured fact.
2. **Free-text contradictions, paraphrases and entity aliases.** LLM-based systems can
   catch "Acme Corp" vs "ACME" or a contradiction phrased in prose. Persistora's rules
   cannot. On our own synthetic set, the four cases labelled as these limitations all
   fail, as expected.
3. **Published end-to-end QA results.** Mem0, Zep, Letta and Memori publish LoCoMo or
   LongMemEval scores. Persistora has none; its LoCoMo run measures retrieval only and is
   not comparable.
4. **Vector scale, speed and filtered ANN.** Qdrant is purpose-built for it. In our
   100K-record run on one shared GitHub runner (not authoritative, run 47038585451),
   Persistora was slower and larger than both plain pgvector and Qdrant on every
   throughput, latency and disk metric except approximate filtered search on uniform
   data: approximate top-10 p50 4.27 ms vs 1.37 ms (pgvector) vs 1.15 ms (Qdrant);
   518 vs 1990 vs 1992 QPS with 8 clients. Persistora was measured through its HTTP API
   (with authorization, version history and audit); plain pgvector through SQL.
5. **Managed service.** Mem0 Platform and Zep Cloud are managed. Persistora is self-hosted only.
6. **Knowledge graphs built from text.** Graphiti, Zep and Cognee build entity graphs.
   Persistora has typed relationships between memories, asserted by callers.
7. **Distribution and maturity.** Other projects publish SDKs to package registries and
   ship tagged releases. Persistora's SDKs are not published yet, and it has no external
   users or security audit to point to.
8. **Agent runtime.** Letta is a full runtime. Persistora is only a memory service that
   runtimes call.

## Where Persistora fits

Each point comes with its limit.

| Persistora fits when you need… | Limit to keep in mind |
|---|---|
| Conflicts between structured facts decided **without a model**, reproducibly, and resolved in **one audited transaction** | Only facts the writer supplies; no precision/recall on real-world data yet (synthetic fixtures only) |
| **Bitemporal history** on PostgreSQL alone, working offline | Graphiti also has bitemporal edges (with a graph database and an LLM); valid times are supplied, not extracted; `as_of` search is not indexed yet |
| **Per-agent access control and audit enforced in the database**, in the open-source edition you host yourself, with a Helm chart | Not the only one: Cognee OSS has dataset ACLs. No external audit; OIDC is experimental and Studio signs in with API keys only; per-replica rate limits |
| A memory store that **stays in your PostgreSQL** | You can build it yourself on PostgreSQL + pgvector; Persistora packages and tests those pieces |

## Questions to ask any memory vendor, including us

1. Does storing a memory require an LLM call? Which provider sees the data?
2. When two statements disagree, who decides, and can I reproduce the decision?
3. Can I ask what was true at a past time and what the system knew at that time?
4. Can one agent learn that another agent's private memory exists, for example from a
   count, an error code or a graph edge?
5. Is every change audited, and does the audit log contain memory content?
6. Which benchmark setup produced the published numbers, and can I re-run it?

## Sources

[COMPETITIVE_ANALYSIS.md §9.8](../../COMPETITIVE_ANALYSIS.md#98-sources-for-9-all-checked-2026-12-02)
lists every source URL (S1–S27). Persistora evidence: [DEVELOPMENT_STATUS.md](../../DEVELOPMENT_STATUS.md),
[TEST_REPORT.md](../../TEST_REPORT.md), [BENCHMARKS.md](../../BENCHMARKS.md).
