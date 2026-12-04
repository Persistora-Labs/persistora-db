# Post-release engineering handover (Phase 13, 2026-12-04)

Read [HANDOVER.md](HANDOVER.md) first for build, test and "things that bit us". This page
covers what Phase 13 added on top of the release candidate, where each piece lives, the
evidence, and the 30/60/90-day plan. **Nothing here is merged, tagged or published.**
All Phase 13 work is combined on one branch, `phase13/combined` (from `main` `31fe48a`),
in one draft PR. The original per-topic PRs below are closed in its favour; their
branches stay on the remote.

## 1. Release decision (maintainer's call)

| SHA | What it is | Evidence |
|---|---|---|
| `168b6ce` | Merge of #42, the validated release candidate | push CI [47415355545](https://github.com/Persistora-Labs/persistora-db/actions/runs/47415355545) 18/18; release dry run [47415892210](https://github.com/Persistora-Labs/persistora-db/actions/runs/47415892210) 7/7; website deployed from it |
| `31fe48a` | `main` now: `168b6ce` + 6 documentation files (#43) | push CI [47422327701](https://github.com/Persistora-Labs/persistora-db/actions/runs/47422327701) **failed** in a flaky unit test (fixed by the combined PR, originally #47); no release dry run |

**Recommendation: tag `168b6ce`.** The code is identical to `31fe48a`; only `168b6ce`
has green CI and a green dry run on exactly that commit, which the pre-flight requires.
The release is still blocked by the environments: `release` needs required reviewers,
`pypi` and `npm` must be created. Exact steps:
[RELEASE_RUNBOOK_v0.4.0-alpha.1.md](RELEASE_RUNBOOK_v0.4.0-alpha.1.md) (PR #45).

## 2. Phase 13 work (combined into one draft PR; per-topic PRs kept for history)

| PR | Branch | Content | CI evidence |
|---|---|---|---|
| [#44](https://github.com/Persistora-Labs/persistora-db/pull/44) | `feat/framework-integrations` | `integrations/python`: LangGraph `BaseStore`, LangChain retriever/history/tools, OpenAI Agents SDK tools (forget needs human approval), offline scripted model; 3 runnable examples; 16 unit tests; CI job `integrations` and live examples in `live clients` | 19/19 pass |
| [#45](https://github.com/Persistora-Labs/persistora-db/pull/45) | `docs/release-runbook-v0.4.0-alpha.1` | Release-day runbook, SHA decision, rollback | 18/18 pass |
| [#46](https://github.com/Persistora-Labs/persistora-db/pull/46) | `feat/customer-demos` | Cybersecurity IR, coding assistant, enterprise knowledge demos (plus existing support and SRE), expected outputs, `docs/CUSTOMER_DEMOS.md` | 18/18 pass |
| [#47](https://github.com/Persistora-Labs/persistora-db/pull/47) | `fix/flaky-segment-excerpt-test` | Deflake the test that failed `main` CI (UUIDv7 ids can contain "567") | 18/18 pass |
| [#48](https://github.com/Persistora-Labs/persistora-db/pull/48) | `docs/commercial-readiness` | Enterprise readiness audit (E1–E14), dated competitive research, commercial strategy (public part), one-pager, design-partner proposal | 18/18 pass |
| [#49](https://github.com/Persistora-Labs/persistora-db/pull/49) | `docs/persistora-guard-design` | Persistora Guard design package (no implementation, no repository) | 18/18 pass |
| — | `docs/post-release-handover` | This handover, the 30/60/90 plan, performance and intelligence plan with new baselines | docs only |

CI column: checks on each per-topic PR head before combining. The combined branch
resolved one conflict (`.github/workflows/ci.yml`, `live-clients`: both the framework
integrations step and the extended use-case step are kept). Merge the combined PR only
after the release is tagged from `168b6ce`; it also fixes the flaky test that keeps
`main` CI red.

**Private files (not in git):** `docs/private/POTENTIAL_CUSTOMERS_2026-12.md` (50
organizations with public contact channels; nobody contacted) and the full commercial
strategy with price ranges, cost and margin scenarios, in the maintainer's local checkout
only (`docs/private/` is in `.git/info/exclude`). No customer interest is claimed.

## 3. What exists now vs what is missing

| Area | Exists (with evidence) | Missing |
|---|---|---|
| Integrations | MCP server, Python/TS SDKs; #44 adds LangGraph, LangChain, OpenAI Agents SDK (Ollama optional) | CrewAI, LlamaIndex adapters; packaging `persistora-integrations` on PyPI |
| Demos | 5 synthetic demos run against a real server in CI (#46) | Recorded video; hosted sandbox |
| Performance | 100K harness on one runner; same-run A/B with `baseline_ref` | +30% read goal not reached; p99 spikes unexplained; `auto` anomaly unexplained |
| Storage | Measurements and options (STORAGE_EFFICIENCY.md) | ADR 0017 de-duplication not implemented |
| Intelligence | Deterministic conflicts, supersession, consolidation proposals; retrieval-only LoCoMo/LongMemEval | Answer-quality harness; LoCoMo 0.75 recall goal |
| Enterprise | Readiness audit (#48) | E1–E14, notably global rate limits, quotas, SIEM export, SSO for Studio |

## 4. 30/60/90-day plan (intentions, not commitments)

**Days 1–30: release and stabilize**
- Maintainer: environments, tag `168b6ce`, packages, website (runbook).
- Review and merge the combined Phase 13 PR (it fixes `main` CI); publish integration package as `0.1.0a1` only after a release dry run covers it.
- Triage first issues within 48 h; keep `main` CI green.
- P1 of the performance plan: plans and wait events on a 100K database.
- Talk to design partners from the private list only after the maintainer approves each contact.

**Days 31–60: measured improvements**
- P2 (`auto` anomaly) and P3 (batched read audit), each with A/A and A/B runs.
- S1 (ADR 0017 vector de-duplication) with mixed-version drill; target −20% bytes per record, measured.
- I1 answer-quality harness (optional local reader), then I2 segment-aware context.
- CrewAI and LlamaIndex adapters if users ask for them.
- E1 global rate limiting and E3 SIEM audit export.

**Days 61–90: enterprise path**
- E2 quotas, E4 Studio SSO, E9 full export; DR exercise (E11).
- Design-partner pilots with the metrics in `docs/business/COMMERCIAL_STRATEGY_2026-12.md`.
- Gate 0 decision on Persistora Guard (MVP_ROADMAP.md): build, integrate with an existing gateway, or drop.
- Second alpha with only what has evidence.

## 5. Outstanding issues

1. Environments lack reviewers; `pypi`/`npm` missing (blocks release).
2. `main` CI red until the combined PR (with the #47 fix) merges.
3. GHCR packages must be made public on first release (runbook §5).
4. Persistora p99 spikes and the filtered `auto` anomaly (performance plan P1/P2).
5. LongMemEval default context coverage 0.000; LoCoMo recall below 0.75.
6. Phase 10 work on `phase10/unmerged-local-commits` still to port.

## 6. Invariants to keep in mind

AGENTS.md §2 is authoritative. Most relevant to the Phase 13 work: identity only from
credentials (1, 29), 404 for unreadable (6), audit without content (5), intelligence
proposes and never widens access (18, 22), benchmarks label conditions and publish
unfavourable results (23), agents never merge, tag or publish (§4, §6).
