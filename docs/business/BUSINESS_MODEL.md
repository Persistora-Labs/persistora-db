# Business model: hypotheses

Status: **hypotheses only**, 2026-12-02 (facts re-checked 2026-12-04 for the proposed
`v0.4.0-alpha.1` alpha; not tagged, nothing published).

Today, Persistora Labs and Persistora DB have:
- no revenue and no customers;
- no paid offering and no pricing;
- no design partners, investors or company commitments.

Everything below is a hypothesis to validate, with its reasoning and how it would be tested.
Nothing here is a plan the maintainer has approved.

Related: [PRICING_HYPOTHESES.md](PRICING_HYPOTHESES.md) ·
[GO_TO_MARKET.md](GO_TO_MARKET.md) · [DESIGN_PARTNER_PROGRAM.md](DESIGN_PARTNER_PROGRAM.md) ·
[COMPETITIVE_POSITIONING.md](COMPETITIVE_POSITIONING.md).

## 1. Fixed starting points (facts, not hypotheses)

| Fact | Source |
|---|---|
| The code is Apache-2.0, including governance features (per-agent access, RLS, audit, Helm chart). | [LICENSE](../../LICENSE), [README](../../README.md) |
| A hosted cloud service is an explicit non-goal "for now". | [ROADMAP.md](../ROADMAP.md) |
| The product has no telemetry, so usage cannot be metered without a new, opt-in mechanism. | No telemetry or analytics code in `crates/`, `sdk/` or `studio/src/` (searched 2026-12-02) |
| It is an alpha with no external security audit. `v0.4.0-alpha.1` is proposed and awaits the maintainer's approval; nothing is published. | [DEVELOPMENT_STATUS.md](../DEVELOPMENT_STATUS.md), [RELEASE_CHECKLIST.md](../RELEASE_CHECKLIST.md) |
| OIDC agent authentication (experimental in `v0.4.0-alpha.1`) is part of the Apache-2.0 core, not an add-on. | [AUTHENTICATION.md](../AUTHENTICATION.md) |

## 2. Recommended principle (for the maintainer to decide)

**Keep governance in the open-source core.** Reason R3 in
[COMPETITIVE_POSITIONING.md](COMPETITIVE_POSITIONING.md) is "governance in the edition you run yourself".
Moving per-agent access control or audit behind a paywall would remove the main
difference from Mem0 OSS and Graphiti (their governance is either managed-only or absent).
Revenue would come from **assurance, operations and integration around the core**, not
from withholding the core.

## 3. Revenue hypotheses

Each hypothesis has:
- **who pays**;
- **why we think so** (reasoning, not data);
- **the test**;
- **the kill criterion**, set before testing.

### H1. Support and assurance subscriptions for self-hosted deployments

| | |
|---|---|
| Who pays | Organizations that self-host Persistora because data cannot leave their infrastructure (the R3 audience). |
| Why we think so | Self-hosting teams take on upgrade, backup and incident risk. Persistora already invests in exactly that: release drills, upgrade and backup runbooks, a Helm chart. Paid assurance would cover response times, upgrade help and security advisories. |
| Risks | Alpha software is hard to sell support for. Support revenue scales with people, not software. |
| Test | Ask every design partner which operational help they would pay for, and which they would refuse to pay for. Offer a written support scope (no price) and record whether it is accepted, rejected or modified. |
| Kill criterion | Fewer than half of the design partners that reach production evaluation say they would budget for support. Set the exact threshold with the maintainer before the first interview. |

### H2. Commercial add-ons for regulated buyers (outside the core)

| | |
|---|---|
| Candidates | Each is a roadmap gap today: single sign-on for Studio operators (Studio signs in with an agent API key; OIDC for agents is already in the open-source core, experimental), external or tamper-evident audit sinks, compliance evidence packs (control mappings with test links), a Kubernetes operator. |
| Why we think so | Regulated buyers often need these before adoption. They add assurance and do not remove anything from the core. |
| Risks | Open-core tension: the community may expect these in the core. Building them takes effort away from correctness work. Identity features are arguably core (agent OIDC already is). |
| Test | Rank the candidates in design-partner interviews ("which would block your adoption?"). Build nothing commercial until at least two partners independently name the same blocker. |
| Kill criterion | No add-on is named as a blocker by more than one partner. |

### H3. Managed Persistora (later, if ever)

| | |
|---|---|
| Who pays | Teams that want governed memory but not the operations. |
| Why it is only a hypothesis | It contradicts the current roadmap non-goal. Mem0 Platform and Zep Cloud already occupy this space with mature services ([COMPETITIVE_ANALYSIS.md](../COMPETITIVE_ANALYSIS.md) §9.6). It also needs security operations we do not have. |
| Test | Track how often design partners ask for a hosted option without being prompted. Do not build anything. |
| Kill criterion | Default is no. Reconsider only if the maintainer changes the roadmap. |

### H4. Paid design-partner pilots and integration work

| | |
|---|---|
| Who pays | Early adopters who want help integrating Persistora with their agent framework. |
| Why we think so | It funds work that also produces evidence (integrations tested in CI, real workload shapes for evaluations). |
| Risks | It is services revenue, does not scale, and can pull the roadmap toward one customer. |
| Test | Offer it only after a free design-partner phase. Record which requests generalize into the open-source repository. |
| Kill criterion | Pilot work would mostly produce private, customer-specific code. |

## 4. Costs (qualitative; no figures)

| Cost | Driver |
|---|---|
| Engineering | Correctness, security fixes, evaluations, integrations |
| CI | Database tests, Kind e2e, drills, multi-arch images (currently on GitHub-hosted runners) |
| Security | External audit before any paid assurance offer (H1) can be credible |
| Support | Scales with people, if H1 is pursued |

## 5. What we would track (definitions only, no targets yet)

There is no telemetry, so every metric comes from public signals or partner reports.

| Metric | Definition | Source |
|---|---|---|
| Qualified conversations | Conversations with teams that match the ICP in [GO_TO_MARKET.md](GO_TO_MARKET.md) §2 | Interview log |
| Partners reaching evaluation | Partners running Persistora on their own workload (synthetic or anonymized) | Partner check-ins |
| Named blockers | Distinct adoption blockers, ranked | Interview log |
| Support-scope acceptance | Accepted, rejected or modified written scopes (H1) | Interview log |

Targets will be set by the maintainer after the first interviews, not before.

## 6. Open questions for the maintainer

1. Confirm or reject the principle in §2 (governance stays in the open-source core).
2. Who would sign a support agreement? There is no legal entity information in this repository.
3. When does an external security audit become a prerequisite (before H1, before H2)?
4. Is H3 permanently out, or only "for now"?
