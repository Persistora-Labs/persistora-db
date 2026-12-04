# Pricing hypotheses

Status: **hypotheses only**, 2026-12-02 (re-checked 2026-12-04 for the proposed
`v0.4.0-alpha.1` alpha of Persistora DB; nothing is published or sold).

- **No prices exist**, and none are proposed here.
- We have **no willingness-to-pay data**, and nothing below is presented as such.
- Every price point is left open until design-partner interviews produce evidence.

Related: [BUSINESS_MODEL.md](BUSINESS_MODEL.md) (which offers might exist) ·
[DESIGN_PARTNER_PROGRAM.md](DESIGN_PARTNER_PROGRAM.md) (where the evidence will come from).

## 1. What stays free

Everything in this repository, under Apache-2.0:
- the server, SDKs, CLI, MCP server and Studio;
- the Helm chart and documentation;
- all governance features (see [BUSINESS_MODEL.md](BUSINESS_MODEL.md) §2).

Pricing applies only to the optional offers in [BUSINESS_MODEL.md](BUSINESS_MODEL.md) §3.

## 2. Candidate value metrics

What a paid offer would be priced on. Each is judged against three criteria:
- it tracks the value the customer gets;
- it can be measured **without telemetry** (Persistora has none);
- it is predictable for the buyer.

| Metric | Tracks value? | Measurable without telemetry? | Predictable? | Notes |
|---|---|---|---|---|
| **Per production deployment** (one PostgreSQL cluster + its API replicas) | Partly: one deployment may serve many agents | Yes, by contract | Yes | Simple; fits support subscriptions (H1) |
| **Per environment tier** (dev / staging / prod) | Weakly | Yes, by contract | Yes | Common for support; can feel arbitrary |
| **Per agent identity** | Yes: governance value grows with the number of governed agents | Needs self-reporting, or an export from `GET /v1/agents` by the customer | Moderately: agent counts change | Aligns with R3, but customers may consolidate agents to save cost |
| **Per memory volume or request** | Weakly: governance value does not scale with volume | **No.** It would need metering we do not have | No | Rejected for self-hosted offers |
| **Fixed scope** (pilot, integration project) | Yes, for H4 | Yes | Yes | Services, not recurring |

**Working hypothesis:** if H1 (support) is pursued, price per production deployment by
contract, with an agent-count band only if interviews show it tracks perceived value.
This is a starting point for tests, not a decision.

## 3. Packaging hypotheses (no prices)

| Package | Contents (hypothesis) | Relationship to the open-source core |
|---|---|---|
| Community | Everything in the repository; issue-tracker support on a best-effort basis | Is the core |
| Support (H1) | Response-time commitments, upgrade assistance, advisory notifications (any early notice would need a change to [SECURITY.md](../../SECURITY.md), which today promises none) | Adds service, removes nothing |
| Regulated add-ons (H2) | Only items at least two partners name as blockers (e.g. Studio single sign-on, external audit sinks, compliance evidence packs) | Outside the core; must not move existing features out (agent OIDC authentication stays in the core) |

## 4. How each hypothesis is tested

| Question | Method | Evidence that counts |
|---|---|---|
| Is the value metric right? | Ask partners how they budget for comparable infrastructure (per cluster, per seat, per environment) | Their stated budgeting unit, recorded verbatim |
| Is there willingness to pay for support at all? | Present a written support scope with no price; record accepted / rejected / modified | Written responses, not compliments |
| What range is acceptable? | Price-sensitivity questions (too cheap, cheap, expensive, too expensive) **only after** a partner has evaluated Persistora on their own workload | Answers from evaluating partners only; report the sample size with any result |
| Which add-on matters? | Rank the H2 candidates as adoption blockers | Two or more independent partners naming the same blocker |

Rules for using results:

- Always report the sample size, and that results come from design partners, not the market.
- Never extrapolate to a market size or a revenue forecast.
- Record decisions in §5 with the evidence that led to them.

## 5. Decision log

| Date | Decision | Evidence | Decided by |
|---|---|---|---|
| — | No pricing decisions yet | — | — |
