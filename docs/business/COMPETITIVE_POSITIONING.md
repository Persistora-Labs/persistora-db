# Competitive positioning

**Persistora DB** (Persistora Labs): open-source, governed memory infrastructure for autonomous AI agents.

Status: launch draft for `v0.4.0-alpha.1`, the proposed first public alpha (not tagged,
nothing published), updated 2026-12-04. Competitor facts were last checked 2026-12-02;
re-check them on the day of use.

Every competitor fact here comes from
[COMPETITIVE_ANALYSIS.md §9](../COMPETITIVE_ANALYSIS.md#9-launch-refresh-for-v030-alpha1-2026-12-02),
which gives the source URL and the date it was checked. If a fact is not there, do not use it.

Related: [PRODUCT_POSITIONING.md](PRODUCT_POSITIONING.md) (the product in one page) ·
[PITCH_DECK.md](PITCH_DECK.md) · [GO_TO_MARKET.md](GO_TO_MARKET.md).

## 1. Positioning statement

> For **teams running long-lived or multi-agent AI systems on their own infrastructure**,
> who need to know which facts their agents hold, since when, from whom, and who may see
> them, **Persistora DB** is an **open-source memory service on PostgreSQL**. It
> decides conflicts between structured facts with deterministic rules, keeps bitemporal
> history, and enforces per-agent access in the database.
> **Unlike** memory layers that rely on an LLM to decide what is true, or that leave
> authorization to the application, Persistora makes those decisions explicit,
> transactional and auditable. It does not replace extraction: it is the governed store
> that extraction writes into.

The "who" is a **hypothesis**, to be tested with design partners
([DESIGN_PARTNER_PROGRAM.md](DESIGN_PARTNER_PROGRAM.md)). No customers or users validate it yet.

## 2. Category

"Governed memory infrastructure" means a memory service where governance is part of
the product, not an add-on. Governance here covers:
- identity and per-agent access;
- validity time and history;
- explicit conflict resolution;
- audit.

Retrieval quality matters but is table stakes. Vector search is commoditized
([COMPETITIVE_ANALYSIS.md](../COMPETITIVE_ANALYSIS.md) §3).

## 3. The alternatives a buyer actually weighs

| Alternative | It is the better choice when… | Persistora fits better when… |
|---|---|---|
| **Mem0** (OSS or Platform) | You want LLM extraction from conversations out of the box, or a managed service with published benchmark claims. | You need decisions without a model, and per-agent access control in the self-hosted edition. Mem0 OSS scopes by ids with no RBAC; its governance is documented for the Platform. |
| **Zep Cloud** | You want a managed temporal knowledge graph with RBAC/ABAC and audit, and can send data to a hosted service. | You must self-host. Zep Community Edition was discontinued in 2025-04. |
| **Graphiti** | You want an open-source bi-temporal knowledge graph built by an LLM from text, and can run Neo4j, FalkorDB or Neptune. | You want bitemporal facts on PostgreSQL alone, without a mandatory LLM, with server-enforced authorization. Graphiti's README says its servers have none. |
| **Letta** | You want a full agent runtime with its own memory (MemFS, compaction). | You need a shared memory service that several runtimes call, with per-agent permissions. |
| **LangMem / LangGraph store** | You are inside LangGraph and want memory in-process with minimal setup. | Memory must be a separate service shared across agents, with audit and access control. |
| **Cognee** | You want graph + vector knowledge extraction (including local GLiNER) with dataset-level ACLs in open source. | You want memory-level visibility, fact validity time, deterministic conflict rules and a Helm-packaged service. |
| **Qdrant** | Vector scale and filtered ANN are the main requirement. | You need memory semantics (facts, validity, history, conflicts, audit) more than ANN throughput. |
| **PostgreSQL + pgvector yourself** | You have the team to build RLS, history, conflict rules and audit, and want no extra service. | You would rather adopt those pieces tested and packaged. Persistora runs on the same PostgreSQL. |

## 4. Three defensible reasons to choose Persistora

Full claims, evidence, contrasts and caveats: [COMPETITIVE_ANALYSIS.md §9.5](../COMPETITIVE_ANALYSIS.md#95-three-defensible-reasons-to-choose-persistora).
Always say the caveat with the claim.

| # | Reason | Caveat to say out loud |
|---|---|---|
| R1 | **Contradictions are decided without a model and resolved in one audited transaction.** Deterministic rules on structured facts; supersession writes a version row, a `supersedes` edge and an audit event together. | It only sees facts the writer supplies. Free-text contradictions, paraphrases and entity aliases are missed; LLM-based systems can catch them. No precision/recall evaluation has been run yet. |
| R2 | **Bitemporal facts without a graph database or a mandatory LLM.** "What was true at T" and "what did we know at T", on PostgreSQL alone, offline. | Graphiti also has bitemporal edges (it needs a graph DB and an LLM). Persistora does not extract valid times from text. `as_of` search over history is not indexed yet. |
| R3 | **Self-hosted, database-enforced per-agent access control and audit, packaged for Kubernetes, in the open-source edition.** | Cognee's open source has dataset ACLs, so never say "only". Zep Cloud and Mem0 Platform offer governance as managed services. No external security audit; the audit log is not tamper-evident against a superuser; OIDC agent authentication is experimental and Studio signs in with API keys only. |

## 5. Where we lose today

Be the first to say it. Details: [COMPETITIVE_ANALYSIS.md §9.6](../COMPETITIVE_ANALYSIS.md#96-where-competitors-are-stronger-be-candid).

- **No QA benchmark results.** Mem0, Zep, Letta and Memori publish LoCoMo or LongMemEval scores (vendor claims). Persistora has none. It has only retrieval-only runs with no LLM reader or judge (LoCoMo recall@10 0.588 with no embedding provider, [BENCHMARKS.md §5](../BENCHMARKS.md#5-recorded-runs)), which are not comparable with QA scores.
- **No extraction.** Persistora does not turn conversations into facts. Mem0, Graphiti, LangMem, Letta and Cognee do.
- **Scale and speed.** Qdrant's filter-aware HNSW is purpose-built. In the 100K-record CI run on one shared runner (not authoritative), Persistora was slower and larger than both plain pgvector and Qdrant on every throughput, latency and disk metric, with one exception (approximate filtered search on uniform data): for example 582 vs 1297 vs 1328 writes/s and 518 vs 1990 vs 1992 QPS ([BENCHMARKS.md §5](../BENCHMARKS.md#5-recorded-runs), run 47038585451).
- **No managed service** and no package-registry releases yet (`v0.4.0-alpha.1` is proposed, not published).
- **Maturity.** Alpha, not yet tagged, with no external users or audit to cite. Six features are **experimental** in `v0.4.0-alpha.1` (SQL query interface, event streams, lifecycle policies, snapshots, writable branches, OIDC).

## 6. Proof we can show today, and proof we cannot

| We can show (with evidence) | We cannot show yet |
|---|---|
| The conflict → supersede → history → audit flow, CI-tested end to end in Studio ([DEMO.md](../DEMO.md)) | Any production deployment, customer, user count or testimonial |
| Negative security tests (cross-tenant, role, 404-not-403, per-hop graph authorization) in CI ([DEVELOPMENT_STATUS.md](../DEVELOPMENT_STATUS.md)) | An external security audit or certification |
| Release drills: upgrade, mixed versions, replicas, HTTPS, backup/restore, PostgreSQL TLS | Production-scale durations (drill data is small) |
| Helm chart with Kind e2e in CI | A published image or chart (`v0.4.0-alpha.1` awaits the maintainer's approval and tag) |
| CI smoke runs and one 100K-record shared-runner comparison with plain pgvector and Qdrant, labelled as such and including unfavorable results ([BENCHMARKS.md](../BENCHMARKS.md)) | Benchmarks on documented dedicated hardware, 1M runs, QA scores |

## 7. Message house

**Headline:** Open-source, governed memory infrastructure for autonomous AI agents.

| Pillar | Message | Proof point |
|---|---|---|
| Correct | "Agents don't get a coin flip when facts disagree: they get the conflict, and an authorized resolution." | R1; demo steps 4–6 |
| Accountable | "Every fact has a validity period, a version history and an audit trail without content." | R2; demo steps 7–8, 11 |
| Contained | "Each agent sees only what it may read, enforced by PostgreSQL, in the edition you run yourself." | R3; `tests/security/` |
| Boring underneath | "PostgreSQL does durability and backups. Persistora adds stateless replicas and a Helm chart." | [TRANSACTION_MODEL.md](../TRANSACTION_MODEL.md), drills |

Words to avoid are listed in [PRODUCT_POSITIONING.md](PRODUCT_POSITIONING.md#messages-to-avoid)
and [COMPETITIVE_ANALYSIS.md §9.7](../COMPETITIVE_ANALYSIS.md#97-wording-rules-for-launch-material).

## 8. Objection handling

| Objection | Honest answer |
|---|---|
| "Why not just PostgreSQL + pgvector?" | You can, and Persistora runs on exactly that. What you would build yourself: per-agent keys and roles, forced RLS plus tenant filters, versioned bitemporal rows, conflict rules, transactional supersession, a content-free audit log, a Helm chart. Persistora packages these and tests them in CI. If you have the team for it, building it yourself is a reasonable choice. |
| "Mem0 / Zep publish LoCoMo scores. What's yours?" | We have none. Those are QA scores from the vendors' own setups, not reproduced, and they measure extraction plus answering, which Persistora does not do. We have retrieval-only runs (no LLM reader or judge), published with their setup in [BENCHMARKS.md](../BENCHMARKS.md); they are not comparable with QA scores. |
| "Without an LLM, how do you find contradictions?" | Only from structured facts that the writer (an agent, an app, or a reviewed model proposal) supplies. That is the trade: decisions are reproducible and auditable, but free text is invisible to the rules. |
| "Is it production-ready?" | No. It is an alpha. [DEVELOPMENT_STATUS.md](../DEVELOPMENT_STATUS.md) lists what is tested and what is not. |
| "Is it ACID?" | Each API call is one PostgreSQL transaction. Guarantees and non-guarantees are listed in [TRANSACTION_MODEL.md](../TRANSACTION_MODEL.md). We claim nothing beyond that. |
| "Does it scale?" | Not shown yet. The largest recorded run is 100K records on one shared CI runner, where Persistora was slower than plain pgvector and Qdrant ([BENCHMARKS.md §5](../BENCHMARKS.md#5-recorded-runs)). API replicas are stateless; PostgreSQL is the limit. |
| "What does it cost?" | The software is Apache-2.0 and free. Commercial offers are hypotheses ([PRICING_HYPOTHESES.md](PRICING_HYPOTHESES.md)). |
