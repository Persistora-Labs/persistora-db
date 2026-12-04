# Design-partner proposal (template)

**Template for the maintainer to adapt and send only after approval.** It makes no
claims beyond what exists. Program rules: [DESIGN_PARTNER_PROGRAM.md](DESIGN_PARTNER_PROGRAM.md).
Never list a company as a partner without its written consent.

---

**To:** {organisation}, via {their public professional channel}
**From:** Persistora Labs (maintainer)
**Re:** A 6-week design partnership on governed agent memory

## Why we are writing

{One or two sentences, specific to their product and a memory problem they have
described publicly. Take it from the prospect research entry; do not guess.}

## What Persistora is today

An Apache-2.0 alpha database for agent memory on PostgreSQL + pgvector: per-agent
identity and audit, version history and "as of" reads, deterministic conflict detection,
token-bounded context, snapshots and writable branches, an MCP server and SDKs. It has one
maintainer, no external security audit and no customers yet. We are not selling anything.

## What we propose

| Week | Activity | Output |
|---|---|---|
| 0 | 45-minute discovery call (COMMERCIAL_STRATEGY_2026-12.md §5) | Agreed problem statement and success metrics (COMMERCIAL_STRATEGY_2026-12.md §6) |
| 1 | Install on your infrastructure (Docker or Helm); we pair on integration | Running instance; no data leaves your environment |
| 2–4 | Your team integrates one agent workflow; we fix blockers in the open-source repo | Integration in your stack; issues/PRs in the public repo |
| 5 | Evaluation on your labelled questions, run by you | Retrieval/answer metrics and latency, with conditions |
| 6 | Review | Continue / stop decision, written; optional public case study only with your written consent |

## What you get

- Direct maintainer time (target response within one business day during the pilot).
- Priority on blockers you name (e.g. ENTERPRISE_READINESS.md gaps E1–E6).
- Influence on roadmap and on any future support offer; no cost during the pilot.

## What we ask

- One engineer, about 3–5 days across the six weeks.
- Workload *shapes* (counts, churn, agent mix), never your data.
- Honest feedback, including "this is not useful".

## What we will not do

Access your data or systems; publish your name or results without written consent;
promise SLAs, compliance certifications or production readiness that an alpha cannot
honestly provide.
