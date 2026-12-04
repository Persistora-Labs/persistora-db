# Commercial strategy: product portfolio and hypotheses (2026-12-04)

**Status: planning document. Nothing here is for sale.** Persistora Labs has no revenue,
no customers, no design partners and no prices ([BUSINESS_MODEL.md](BUSINESS_MODEL.md)). The only product
that exists is **Persistora Community** (Apache-2.0, self-hosted, alpha). Enterprise and
Cloud are *planned offers* to be validated with design partners; no managed service is
built or provisioned. All numbers below are labelled assumptions or dated third-party
list prices, never forecasts.

Builds on [BUSINESS_MODEL.md](BUSINESS_MODEL.md), [PRICING_HYPOTHESES.md](PRICING_HYPOTHESES.md),
[DESIGN_PARTNER_PROGRAM.md](DESIGN_PARTNER_PROGRAM.md), and the research in
[research/COMPETITIVE_RESEARCH_2026-12.md](research/COMPETITIVE_RESEARCH_2026-12.md) .
The ranked list of 50 potential design partners is kept privately by the maintainer.

## 1. Portfolio

| Offer | Status | What it is | What it is not |
|---|---|---|---|
| **Persistora Community** | **Available** (alpha, `v0.4.0-alpha.1`) | The whole database: server, governance (per-agent identity, RLS, audit, OIDC), snapshots, branches, MCP server, SDKs, Studio, Helm chart. Apache-2.0. Community support on GitHub | Not supported under any SLA; no security audit; experimental features labelled |
| **Persistora Enterprise** | **Planned** (hypothesis H1/H2) | A support subscription and services around the same open-source core: response-time commitments, upgrade assistance, deployment reviews (EKS/AKS/GKE), integration help, and add-ons that at least two partners name as blockers (candidates: Studio SSO, SIEM audit sink, global rate limits/quotas, Terraform modules — ENTERPRISE_READINESS.md E1–E6) | Not a different database; governance never moves behind a paywall |
| **Persistora Cloud** | **Planned, not built** | A managed Persistora (one isolated PostgreSQL per customer or per tier) operated by Persistora Labs | Not provisioned; no compliance programme exists; would need SOC 2 readiness before regulated customers |

Principle (recommended in BUSINESS_MODEL.md §2): **keep governance in the open-source
core**. It is differentiator D1 in the competitive research; charging for it would erase
the main difference from Mem0 OSS and Graphiti.

## 2. Target customer profiles (to validate)

| ICP | Who | Pain Persistora addresses | Why now | Disqualifiers |
|---|---|---|---|---|
| **A. Open-source agent platforms** (self-hosted) | Projects like kagent, LibreChat, AnythingLLM, goose (examples from the maintainer's private prospect list) | Need a memory backend they can ship to users without a SaaS dependency, with per-user/agent isolation | MCP adoption; users demand self-hosting | Already committed to a memory vendor's hosted API |
| **B. Regulated-industry agent teams** (fin-services, health-adjacent, public sector) | Platform teams building internal agents | Must show who stored/changed what, isolate tenants, run on their own PostgreSQL | Agent pilots moving to production need audit | Need SOC 2 from the vendor *now* (we cannot provide it) |
| **C. Security & SRE automation vendors** | Startups building SOC/SRE agents (Tracecat, HolmesGPT-style tools) | Incident memory with provenance, controlled access, history | Agentic SOC/SRE products are proliferating | Billion-vector scale needs |
| **D. Multi-agent SaaS builders** (support, sales) | Startups running many agents per customer | Cross-agent conflicts, per-customer tenants, what-if changes (branches) | Contradicting agents are a visible failure | Want "memory in three lines" with an LLM extracting everything |

Lead ICP for the first 90 days: **A and C** (open-source, self-hosting, technical buyers,
reachable on GitHub). B is the eventual paying ICP but needs E1–E4 and E13 first.

## 3. Pricing, cost and margin

Price ranges to test, Cloud infrastructure cost assumptions and gross-margin scenarios
are kept in the maintainer's private notes, not in this public repository, consistent
with [PRICING_HYPOTHESES.md](PRICING_HYPOTHESES.md) ("no prices exist"). The public
conclusion: on conservative assumptions a managed Cloud on dedicated per-customer
PostgreSQL is margin-negative at today's competitor price points, so Cloud waits for
design-partner demand **and** shared-tenancy controls (ENTERPRISE_READINESS.md E1, E2).

## 4. Customer acquisition strategy (no outreach without maintainer approval)

1. **Developer-led, open source first.** Ship the framework integrations (PR #44) and
   five demos (PR #46); publish a LangGraph store page and an MCP listing. Success is
   measured in installs and issues opened, not stars.
2. **Integrations as distribution.** Contribute docs/examples upstream where projects
   accept them (kagent, LibreChat, goose, CrewAI); each is a reviewed PR on their terms.
3. **Design partners (5) from ICP A/C**, from the maintainer's private ranked list, tier A
   first; outreach is personalised, approved by the maintainer and makes no claims beyond facts.
4. **Proof over claims.** Publish LoCoMo/LongMemEval *retrieval and answer quality*
   separately with conditions (invariant 23), including unfavourable results.
5. **Content.** Technical posts on deterministic conflict decisions, branches for agents,
   and governed memory on plain PostgreSQL.

## 5. Customer discovery questionnaire

Ask; do not pitch. Record answers verbatim.

1. What agents do you run today, and how many are in production?
2. Where does agent memory live now (vector DB, Postgres table, framework store, vendor API)?
3. Tell me about the last time an agent remembered something wrong or stale. What happened?
4. When two agents disagree about a fact, how do you find out, and who decides?
5. Who must be able to answer "who stored or changed this, and when"? Has anyone asked?
6. Are agents isolated from each other's data? How is that enforced today?
7. Do you need to answer "what did the agent know on date X"? How do you do it now?
8. Would you test a change to agent knowledge (a what-if) before rolling it out? How?
9. Self-hosted or managed: which is required, which is preferred, and why?
10. Which IdP do you use, and must agent identities come from it?
11. What would block you from putting an alpha database in a pilot (security review, SOC 2, support)?
12. How do you budget for infrastructure like this: per cluster, per environment, per seat?
13. What would make a 6-week pilot a success for you? Who signs off?
14. What did you try before, and why did you stop?

## 6. Pilot success metrics (agreed with the partner before starting)

| Metric | Target (example; set per pilot) | How measured |
|---|---|---|
| Time to first governed memory in their stack | ≤ 1 day | Partner log |
| Integration effort | ≤ 5 engineer-days | Partner estimate after the fact |
| Cross-agent conflicts surfaced that they did not know about | ≥ 1 real case | Conflict endpoint / Studio |
| Retrieval quality on *their* labelled questions | Recall@k agreed upfront; report actual | `benchmarks/evaluations` harness on their data, run by them |
| p95 search latency at their scale | Agreed threshold; report actual | Their environment |
| Security review outcome | Pass, or a written list of blockers | Their reviewer |
| Incidents caused by Persistora | 0 data-loss incidents; all others recorded | Partner log |
| Decision | Continue / expand / stop, with reasons | Written at pilot end |

## 7. Enterprise evaluation checklist

See [ENTERPRISE_READINESS.md §4](ENTERPRISE_READINESS.md#4-enterprise-evaluation-checklist-what-a-buyer-can-verify-today).
