# Design partner program (proposal)

Status: **proposal**, 2026-12-02 (re-checked 2026-12-04). Persistora Labs, for the
proposed `v0.4.0-alpha.1` alpha of Persistora DB (not tagged, nothing published).

- There are **no design partners today.**
- The program is not open. Opening it, and any agreement with a partner, needs the maintainer's approval.
- Never list a company as a partner, user or customer without its written consent.

Related: [GO_TO_MARKET.md](GO_TO_MARKET.md) · [BUSINESS_MODEL.md](BUSINESS_MODEL.md) ·
[PRICING_HYPOTHESES.md](PRICING_HYPOTHESES.md) · [COMPETITIVE_POSITIONING.md](COMPETITIVE_POSITIONING.md).

## 1. Goals

1. **Validate the ICP** and the three reasons (R1–R3): which one, if any, decides adoption.
2. **Find adoption blockers** before building commercial offers (H1/H2 tests).
3. **Get realistic workload shapes** for evaluations and benchmarks: entity and attribute counts, agent counts, visibility mix, fact churn. Only shapes and synthetic reproductions; never partner data.
4. **Turn partner integrations into CI-tested examples** in the open-source repository.

## 2. Who we are looking for

| Fit | Signals |
|---|---|
| Strong | Several agents share changing facts about the same entities; they self-host by policy; they already run PostgreSQL; someone owns agent-data governance |
| Weak | Single agent with chat-history recall only; needs managed hosting; needs production SLA now; main need is large-scale ANN |

Disqualifiers: wants to send us production data; requires contractual guarantees that
an alpha cannot honestly give.

## 3. What partners get, and what we ask

| Partners get | We ask |
|---|---|
| Direct access to the maintainers during the program | Run Persistora on their own infrastructure against synthetic or anonymized data |
| Influence on the roadmap (issues prioritized by blocker severity) | Three structured conversations (§4) and honest written feedback |
| Help integrating with their agent framework; fixes contributed upstream | Permission to turn generic findings into public issues, with no identifying details |
| Security fixes on the same terms as everyone else: [SECURITY.md](../../SECURITY.md) promises no private early access | Report security issues privately per SECURITY.md |

No payments in either direction during the initial program. Paid pilots are hypothesis H4,
tested only afterwards.

## 4. Engagement plan (8 weeks, proposed)

| Week | Step | Output |
|---|---|---|
| 0 | Intro call: their agents, data, governance needs | Fit assessment (§2); go / no-go |
| 1 | Quickstart on their machine ([QUICKSTART.md](../QUICKSTART.md)); 3-minute demo ([DEMO_SCRIPT.md](DEMO_SCRIPT.md)) | Time to first running instance; quickstart issues filed |
| 2–3 | Integration with one of their agents (SDK or MCP) | Integration notes; generic fixes upstream |
| 4 | Interview 1: does R1/R2/R3 matter, and which first? | Interview log entry |
| 5–6 | Workload-shape description; synthetic reproduction in `benchmarks/` if generic | Synthetic fixture (Apache-2.0) or nothing |
| 7 | Interview 2: blockers, support scope, add-on ranking (H1/H2) | Ranked blockers; scope response |
| 8 | Wrap-up: continue, pause or stop; pricing questions only if they evaluated it on their workload | Decision and reasons |

## 5. Data handling

- Partners run Persistora **on their own infrastructure**. We never receive their memories, keys or database dumps.
- Bug reports use synthetic reproductions. Issues must never contain keys, tokens or real content.
- Workload shapes are recorded as counts and distributions only.
- Studio and the SDKs never send data to the maintainers; the product has no telemetry.

## 6. Success criteria for the program (proposed; set before the first partner)

| Criterion | Meaning |
|---|---|
| Blockers found | We can rank the top adoption blockers with more than one independent source |
| Reason validated or rejected | At least one of R1–R3 is either cited unprompted as decisive or clearly rejected |
| Upstream improvements | Each partner integration leaves a generic, CI-tested example or fix in the repository |
| Business hypotheses tested | Each H1/H2 test in [BUSINESS_MODEL.md](BUSINESS_MODEL.md) has a recorded result |

The number of partners is set by the maintainer according to capacity. No target is
assumed here.

## 7. Interview guide (excerpt)

1. Walk us through how your agents store and share facts today. What went wrong last time?
2. When two agents disagree about a fact, what happens now? Who finds out?
3. Who must be able to answer "what did the agent know on date X"? How often?
4. Which agent data must never be visible to which other agents? How is that enforced today?
5. What would stop you from running Persistora in production? (Rank.)
6. What would you need from us beyond the open-source code? (Do not suggest answers.)

## 8. Partner log (template)

| Partner (internal code, not a name) | Segment (S1–S3) | Week | Status | Top blocker | Notes |
|---|---|---|---|---|---|
| — | — | — | No partners yet | — | — |
