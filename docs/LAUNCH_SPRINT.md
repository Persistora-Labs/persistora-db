# Launch sprint: 2026-12-02 to 2026-12-10

The target is a **public alpha**, now **`v0.4.0-alpha.1` on 2026-12-05** (release path B,
REBRANDING.md §5; status in FINAL_STATUS_2026-12-05.md). It is not a stable or production
release. (The sprint started with `v0.2.0-alpha.1`, then `v0.3.0-alpha.1`, as the target;
neither was tagged. The rebranded `main` ships the v0.4 features as experimental.)

Every item below is backed by a merged change and a CI run, or it is marked open. Do not
mark an item done without the evidence named in its row. Evidence goes in
[DEVELOPMENT_STATUS.md](DEVELOPMENT_STATUS.md).

## Rules for the sprint

These rules are restated from [AGENTS.md](../AGENTS.md) and the launch brief:

- **The maintainer decides releases and merges.** Agents never merge, tag, publish
  packages or releases, change package visibility, or edit rulesets. Promotional content is
  never posted automatically.
- **Storage is honest.** Persistora runs on PostgreSQL + pgvector. It is not an independent
  storage engine. This sprint has no custom engine, no Raft and no distributed
  transactions.
- **Claims need evidence.** Never claim customers, revenue, funding, SOC 2, production
  readiness, zero data loss, logos or testimonials without evidence. Benchmarks are
  published with their hardware and their unfavorable results.
- **AI stays optional.** Every AI feature is optional and works offline with
  `embedding_provider=none`. AI output never bypasses authorization, validation or
  transactions.
- **No credentials in the browser.** Studio never stores operator credentials in bundles
  or persistent browser storage.

Status values used below: `done` (merged, with evidence), `in review` (PR open),
`open`, `blocked (maintainer)`, and `deferred` (after Dec 10).

## P0: release blockers for the alpha

| # | Item | Status | Evidence / next action |
|---|---|---|---|
| 0.1 | PR #2 review fixes: trusted proxies, pre-auth race, last-admin race, schema readiness, NetworkPolicy strict mode, Kind e2e steps 1–14 | done | Merged as `de75741`; CI [run 46934938827](https://github.com/Persistora-Labs/persistora-db/actions/runs/46934938827) |
| 0.2 | Release dry run: native amd64/arm64 builds, smoke tests, SBOM, CVE gate, digest pin, `helm package`, Kind e2e of the **packaged** chart; draft-release asset fix | done | PR #3 merged as `a22988a`; dry run [46949932671](https://github.com/Persistora-Labs/persistora-db/actions/runs/46949932671) green. Re-runs on `fix/alpha-release-readiness` at 0.3.0-alpha.1 |
| 0.3 | Ineffective negated CI guards (`! cmd` under `set -e`) | done | PR #3; `main` CI [46970575183](https://github.com/Persistora-Labs/persistora-db/actions/runs/46970575183) green with explicit guards |
| 0.4 | v0.3 review: P1 mixed-version fact-history loss, P1 backup role, P2 superseded validity, P3 graph truncation; version sync | done | PR #5 merged as `cf1aec4`; `main` CI [47001159494](https://github.com/Persistora-Labs/persistora-db/actions/runs/47001159494) |
| 0.4a | Studio in the release (image + chart component) and in the Kind e2e; SDK publish workflow (dry run); single maintainer release checklist | done | PR #8 merged as `398f89c` |
| 0.4b | Fail-closed release pre-flight, chart provenance, npm guards, checklist for PyPI `0.3.0a1` / npm `0.3.0-alpha.1` | done | PR #14 merged as `35c09b8`: CI 18/18, release dry run [47036788177](https://github.com/Persistora-Labs/persistora-db/actions/runs/47036788177) 7/7 |
| 0.5 | Tag `v0.3.0-alpha.1` and run `release.yml` (push, attest, sign, chart OCI, anonymous pull) | blocked (maintainer) | After 0.4 is green and merged. Then make the GHCR packages public and re-run `verify` ([RELEASE_PROCESS.md](RELEASE_PROCESS.md)) |
| 0.6 | Fresh install of the published chart from `oci://ghcr.io/persistora-labs/charts/persistora-db` with the published image | open | After 0.5: `CHART=oci://… bash scripts/k8s-e2e.sh` with the registry image |

## P1: correctness and operations

| # | Item | Status | Plan / evidence |
|---|---|---|---|
| 1.1 | Real version-to-version upgrade with populated data | done (PR #5) | Drill 1 (v0.2 binary `de75741` → HEAD) + drill 2 (both versions on one database) |
| 1.2 | Backup/restore drill into a fresh database | done (PR #5) | Drill 5 (backup role, fresh cluster, per-table checksums, API verify) |
| 1.3 | Database TLS: `verify-full` connects; wrong CA, host mismatch, plaintext rejected | done (PR #5) | Drill 6 |
| 1.4 | HTTPS serving end to end (`--features tls`) | done (PR #5) | Drill 4 |
| 1.5 | Migration NetworkPolicy enforcement probe in Kind | done (PR #5) | `k8s-e2e.sh` step 12b |
| 1.6 | Multi-replica correctness | done (PR #5) | Drill 3 (OCC, idempotency, supersession, disable/revoke across replicas) |
| 1.7 | GitOps Job mode and external PostgreSQL in Kind; EKS | deferred | No AWS resources authorized |

## P2: intelligent memory engine

| # | Item | Status |
|---|---|---|
| 2.1–2.6 | ADR 0009, supersession and validity, provenance, deterministic conflicts, explainable scoring, token-budget context | done (PR #4, `1ce3f22`) |
| 2.7 | Consolidation proposals (read-only, approval by an explicit `duplicate_of` link) | done (PR #12, on `main` via PR #13) |
| 2.7b | Confidence decay, freshness-aware retrieval, lifecycle policies with dry-run | deferred |
| 2.8 | Adaptive retrieval (exact/HNSW/filtered fallback) with diagnostics; conflict candidates without the newest-500 limit | done (PR #9) |
| 2.9 | Context formats (text/JSON/messages) with content escaping and token estimators | done (PR #9) |
| 2.10 | Labelled evaluations (conflicts, temporal, access, context) and retrieval-only LoCoMo/LongMemEval | done (PR #10, on `main` via PR #13) |
| 2.11 | Opt-in BM25, utility context selection, compact format; A/B evaluations with dev/held-out splits | done (PR #16 merged as `d9956b1`; defaults unchanged) |

## P3: developer experience

| # | Item | Status |
|---|---|---|
| 3.1 | TypeScript SDK with live-server tests in CI | done in PR #6 (CI green); not published |
| 3.2 | Python SDK v0.3 coverage, typed models, packaging build (no publishing) | done in PR #7: listing/stats/audit + live tests, `py.typed`, build + `twine check` job. Typed response models: not done (responses stay dicts) |
| 3.3 | Docker Compose five-minute quickstart, verified by CI | done in PR #7 (`scripts/quickstart.sh`, CI job `quickstart`) |
| 3.4 | Integrations: MCP hosts, LangGraph, OpenAI-compatible, Ollama (one fully offline) | partly done in PR #7: offline agent example tested in CI; MCP (e2e-tested), Ollama/OpenAI-compatible and LangGraph documented as recipes, **not** CI-tested (docs/INTEGRATIONS.md). PR #9: the OpenAI-compatible embedding protocol is unit-tested against a stub, and the recipes keep memories in a user turn (`format="messages"`) |

## P4: Studio

| # | Item | Status |
|---|---|---|
| 4.1 | React/TS Studio on the real `/v1` API via the TypeScript SDK; keys in memory only | done in PR #7: 8 screens, threat model in docs/STUDIO.md |
| 4.2 | Playwright e2e against a live server in CI; accessibility checks | done in PR #7: security, explorer, axe WCAG 2 A/AA (light + dark), 11-step demo, run against the Studio container |
| 4.3 | Studio image (multi-arch, non-root, read-only) and optional Helm component | done in PR #7 (job `studio-container`; 8 helm-unittest cases); release workflow and Kind e2e (with Playwright) in PR #8; image not published |

## P5: evidence and outreach

| # | Item | Status |
|---|---|---|
| 5.1 | 100K benchmarks on documented hardware; plain pgvector baseline; unfavorable results included | in review (PR #19: 100K vs plain pgvector and Qdrant on one shared runner; Persistora slower; dedicated hardware still open). Earlier CI smoke: strategy comparison (run 47007386550) and Persistora vs Qdrant on one runner (runs 47010965927, 47013000215; Qdrant faster; recorded with caveats in BENCHMARKS.md §5) |
| 5.2 | Competitive analysis refresh, sourced and dated | done (PR #4; launch refresh §9 in PR #11) |
| 5.3 | Static site (deploying it needs maintainer approval) | in review (PR #18: 21 pages, build green; not deployed) |
| 5.6 | Three use-case demos (synthetic, offline, tested) | done (PR #15 merged as `1b16d99`) |
| 5.7 | Launch kit and distribution drafts (nothing posted) | in review (PR #17) |
| 5.4 | `docs/business/*` drafts with no invented figures | done (PR #11): COMPETITIVE_POSITIONING, BUSINESS_MODEL, GO_TO_MARKET, PRICING_HYPOTHESES, DESIGN_PARTNER_PROGRAM, PITCH_DECK, LAUNCH_ANNOUNCEMENT (draft), 3-minute demo tracks A/B; earlier: PRODUCT_POSITIONING.md, DEMO_SCRIPT.md (PR #7) |
| 5.5 | README refresh for launch with real screenshots | done in PR #7 (positioning, Studio screenshot from the CI demo run) |

## Progress log

- **2026-12-03 (Phase 6, PRs #14–#21; #14–#16 merged, #17–#21 combined in one PR):**
  - Baseline `main` `d2bd008` is green, and no merged PR is stranded.
  - #16: opt-in BM25, utility selection and compact context.
    - LoCoMo recall@10 0.588 → 0.649.
    - The synthetic fixture packs 3/3 facts at 400 tokens with `compact`.
    - Defaults are unchanged.
    - The 0.75 target is not reached.
  - #19: 100K scale benchmark, Persistora vs plain pgvector vs Qdrant, all on one runner. Persistora is slower; filtered `auto` has an open latency anomaly.
  - #20: adversarial security tests and two P3 fixes.
  - #15: demos. #17: launch kit. #18: website (not deployed).
  - #14: release pre-flight and provenance. **Release is NO-GO until maintainer setup** (RELEASE_CHECKLIST.md).
  - Item status changes once the PRs merge:
    - 5.1: CI smoke at 100K with a pgvector baseline. Not on dedicated hardware.
    - 5.3: site built, not deployed.

- **2026-12-03 (stabilization, PR #13):**
  - PRs #8–#12 merged on GitHub; #10 and #12 had landed on `perf/adaptive-retrieval`
    after it was merged, so they were missing from `main`. PR #13 lands them.
  - Context dedup now keeps the original copy; Kind rollback race fixed.
  - Length-normalized keyword rank tried and reverted (LoCoMo recall@10 0.588 → 0.386).
  - Verification results: [TEST_REPORT.md](TEST_REPORT.md).
- **2026-12-03:**
  - PRs #5, #6 and #7 merged by the maintainer (`main` at `02cbec7`, CI green).
  - Phase 5 PRs opened: #8 (release integration), #9 (adaptive retrieval, conflict
    candidates, context formats), #10 (evaluations, comparison smoke), #11 (competitive
    and business docs), #12 (consolidation proposals).
  - Defects found by new tests and evaluations, then fixed:
    - context dedup dropped content;
    - memory content could forge context structure;
    - estimator wire names did not match the docs;
    - a stale port-forward in the Kind e2e;
    - a gitleaks false positive on generated types.

- **2026-12-02:**
  - PR #2 merged (`de75741`), PR #3 merged (`a22988a`), PR #4 merged (`1ce3f22`); `main`
    CI green on all 9 jobs.
  - Release dry run green (packaged chart installs in Kind).
  - Phase 4 started: v0.3 review (one P1 fixed), release drills, version sync.
  - PR #5 green incl. drills 1–6 (run 46981212908) and the release dry run; drill 6
    exposed that connection failures lost their cause (fixed).
  - PR #6 (TypeScript SDK) green. PR #7: read endpoints for Studio, Studio, container,
    Helm component, quickstart, Python SDK additions, offline integration, docs. Defects
    found by the new tests and fixed: a fixable critical CVE in the nginx base image,
    ambiguous UUIDv7 short ids, unfocusable scroll regions (axe), a vanishing
    resolution confirmation, "valid now" truncated to whole seconds, an order-dependent live test.
