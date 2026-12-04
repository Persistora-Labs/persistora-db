# Go-to-market plan (draft)

Status: draft for the proposed first public alpha **`v0.4.0-alpha.1`** of Persistora DB
(Persistora Labs), updated 2026-12-04. The release is **not tagged and nothing is
published**; it awaits the maintainer's approval (release path B,
[RELEASE_CHECKLIST.md](../RELEASE_CHECKLIST.md)).

- **Pre-launch.** There are no users, customers or design partners yet.
- **The maintainer decides** releases, announcements and every external post.
- Agents never post promotional content ([LAUNCH_SPRINT.md](../LAUNCH_SPRINT.md)).

Related: [COMPETITIVE_POSITIONING.md](COMPETITIVE_POSITIONING.md) ·
[BUSINESS_MODEL.md](BUSINESS_MODEL.md) · [DESIGN_PARTNER_PROGRAM.md](DESIGN_PARTNER_PROGRAM.md) ·
[LAUNCH_ANNOUNCEMENT.md](LAUNCH_ANNOUNCEMENT.md) · [DEMO_SCRIPT.md](DEMO_SCRIPT.md).

## 1. Motion

1. **Developer-led open source first.** People try Persistora DB from <https://github.com/Persistora-Labs/persistora-db>, the README and the five-minute quickstart, with no sales contact.
2. **Design partners.** A small number of teams run it on their own (synthetic or anonymized) workloads and tell us what blocks adoption ([DESIGN_PARTNER_PROGRAM.md](DESIGN_PARTNER_PROGRAM.md)).
3. **Commercial offers, if validated.** Only after the business-model hypotheses pass their tests ([BUSINESS_MODEL.md](BUSINESS_MODEL.md)).

## 2. Ideal customer profile (hypotheses)

| Segment | Qualifying signals | Why Persistora may fit | Why it may not |
|---|---|---|---|
| **S1. Multi-agent product teams** | Several agents share facts about the same entities (customers, tickets, accounts); facts change over time | R1 (conflicts decided and resolved explicitly), R2 (history) | They may prefer LLM extraction (Mem0, Graphiti) to writing structured facts |
| **S2. Platform / security teams in regulated or data-sensitive organizations** | Agent data cannot leave their infrastructure; they need per-agent access and an audit trail | R3 (self-hosted governance), works offline | Alpha status; no external audit; OIDC agent authentication is **experimental**; Studio signs in with API keys only |
| **S3. PostgreSQL-centric teams** | Already run PostgreSQL in production and avoid new data stores | Runs on their PostgreSQL; durability and backups stay theirs | They may build it themselves (see the objection in [COMPETITIVE_POSITIONING.md](COMPETITIVE_POSITIONING.md) §8) |

**Disqualifiers for now:**
- needs a managed service;
- needs a production SLA today;
- the main need is ANN throughput at large scale;
- wants extraction from raw conversations with no structuring step.

## 3. Launch prerequisites (from [LAUNCH_SPRINT.md](../LAUNCH_SPRINT.md))

| Prerequisite | Owner | Status on 2026-12-04 |
|---|---|---|
| Repository at `Persistora-Labs/persistora-db` | maintainer | **done**: transfer complete (repository id 1480315911 unchanged; old `vsakati6691/COGNIVEX` URLs redirect) |
| Approve release path B (`v0.4.0-alpha.1` from `main`) | **maintainer only** | awaiting approval ([RELEASE_CHECKLIST.md](../RELEASE_CHECKLIST.md)) |
| Tag `v0.4.0-alpha.1`; `release.yml` publishes `ghcr.io/persistora-labs/persistora-db:0.4.0-alpha.1`, `ghcr.io/persistora-labs/persistora-studio:0.4.0-alpha.1` and `oci://ghcr.io/persistora-labs/charts/persistora-db` `0.4.0-alpha.1` | **maintainer only** | not tagged |
| SDKs: PyPI `persistora==0.4.0a1`, npm `@persistora-labs/sdk@0.4.0-alpha.1` (dist-tag `next`) | **maintainer only** | not published |
| Fresh install from the published chart verified (the `verify` job of `release.yml`) | maintainer / CI | open (needs the tag) |
| Website <https://persistora-labs.github.io/persistora-db/> | maintainer | deployed by the maintainer from `915f342` on 2026-12-04 (HTTP 200); redeploy from `main` after PR #42 so it shows 0.4.0-alpha.1 |
| Every link and claim in [LAUNCH_ANNOUNCEMENT.md](LAUNCH_ANNOUNCEMENT.md) re-checked on launch day | whoever publishes | — |

## 4. Channels

| Channel | Content | Depends on (evidence) |
|---|---|---|
| GitHub repository | README, quickstart, demo GIF or screenshots from CI | CI demo run ([DEMO.md](../DEMO.md)) |
| Launch post | [LAUNCH_ANNOUNCEMENT.md](LAUNCH_ANNOUNCEMENT.md) | The tag and the published artifacts |
| 3-minute demo video | [DEMO_SCRIPT.md](DEMO_SCRIPT.md), track A or B | Rehearsed on the tagged build |
| Technical posts | (1) deterministic conflict rules and their limits; (2) bitemporal memory on PostgreSQL; (3) per-agent RLS and 404-not-403; (4) honest benchmark post | (1)–(3): the docs in this repository. (4): **only after** real runs with published hardware ([BENCHMARKS.md](../BENCHMARKS.md)) |
| MCP hosts | Setup recipe for `persistora-mcp` | [INTEGRATIONS.md](../INTEGRATIONS.md); the MCP path is e2e-tested |
| Agent frameworks | LangGraph, OpenAI-compatible, Ollama recipes | Recipes are **not** CI-tested yet; make them CI-tested before promoting them |
| PostgreSQL community | Talks or posts on RLS and bitemporal modelling for agents | Same docs; no performance claims |

## 5. Sequence

| Phase | When | Activities |
|---|---|---|
| Pre-launch | Before the tag | Finish prerequisites (§3); rehearse the demo; prepare the announcement; line up design-partner conversations (no commitments claimed) |
| Launch | Tag day, maintainer-approved | Publish the announcement; pin the quickstart; respond to issues |
| First 30 days | After the tag | Triage issues within a stated response window (set by the maintainer); run design-partner interviews; collect feedback on the six **experimental** features before deciding which to stabilize |
| Next | After evidence | Decide on H1/H2 tests ([BUSINESS_MODEL.md](BUSINESS_MODEL.md)); benchmarks on documented dedicated hardware (today only shared-runner CI runs exist) |

## 6. What we measure

There is no telemetry, and none will be added without an explicit, opt-in design.
Measures come from public signals and conversations:

| Measure | Source |
|---|---|
| Quickstart failures reported | GitHub issues labelled by the maintainer |
| Time from first contact to a running evaluation | Design-partner log |
| Adoption blockers, ranked | Interview log |
| Which reason (R1/R2/R3) prospects cite first | Interview log |

We do not quote stars, downloads or user counts in any material.

## 7. Risks

| Risk | Mitigation |
|---|---|
| Launching before artifacts are published (broken install path) | Gate the announcement on the §3 prerequisites |
| Over-claiming against competitors | Use only [COMPETITIVE_ANALYSIS.md](../COMPETITIVE_ANALYSIS.md) §9 facts and the §9.7 wording rules |
| Benchmark questions with no answer | Quote only [BENCHMARKS.md](../BENCHMARKS.md) with its conditions (shared CI runner, retrieval only, unfavorable results included); otherwise say "none yet"; never improvise numbers |
| Design-partner data exposure | Partners self-host; we never receive their data ([DESIGN_PARTNER_PROGRAM.md](DESIGN_PARTNER_PROGRAM.md) §5) |
