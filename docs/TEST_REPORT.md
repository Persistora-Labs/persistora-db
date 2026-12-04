# Test report — regression and stabilization before v0.3.0-alpha.1

Date: 2026-12-03 · Branch `fix/full-regression-stabilization` · PR
[#13](https://github.com/Persistora-Labs/persistora-db/pull/13).

- **Start:** `main` at `68b7671`.
- **Code under test:** `824bd42`.

Every number below comes from a CI run linked in this file; nothing was run on a
dedicated benchmark host. Shared-runner performance figures are **smoke** results.

## 1. CI runs examined

| Run | Commit | Result |
|---|---|---|
| [47028940164](https://github.com/Persistora-Labs/persistora-db/actions/runs/47028940164) | `main` `68b7671` (push) | 16/16 jobs pass. **This workflow had no evaluation or Qdrant-comparison job, because PRs #10 and #12 were not on `main`** (finding F1) |
| [47027209694](https://github.com/Persistora-Labs/persistora-db/actions/runs/47027209694) | `bba0dff`, keyword length normalization | Evaluations failed with `context packed outdated or duplicate memories`. Root cause: F2 (the re-import was packed, the original dropped as its duplicate) |
| [47028718557](https://github.com/Persistora-Labs/persistora-db/actions/runs/47028718557) | `fdee89d` | 18/18 pass, but only because the context metric there had been changed to count by content. That commit was **not** taken into PR #13. LoCoMo recall@10 fell to 0.386 with length normalization (F4) |
| [47028576137](https://github.com/Persistora-Labs/persistora-db/actions/runs/47028576137) | `0ac86bb`, consolidation (#12 head) | 18/18 pass |
| [47030713991](https://github.com/Persistora-Labs/persistora-db/actions/runs/47030713991) | `2fe3324` (PR #13) | 17/18; Kind e2e failed in step 13 (F3) |
| [47032073242](https://github.com/Persistora-Labs/persistora-db/actions/runs/47032073242) | `824bd42` (PR #13) | **18/18 pass** |
| [47030305649](https://github.com/Persistora-Labs/persistora-db/actions/runs/47030305649) | `b894571`, release dry run | 7/7 pass: both images on amd64 and arm64, smoke tests, SBOMs and CVE gates, digest pins, `helm package`, and the Kind e2e of the packaged chart with the Studio browser suite |
| [47032073079](https://github.com/Persistora-Labs/persistora-db/actions/runs/47032073079) | `824bd42`, release dry run | **7/7 pass** |

Documentation commits after `824bd42` run the same CI; the PR shows the final state.

## 2. Findings

| # | Severity | Finding | Fix | Regression test |
|---|---|---|---|---|
| F1 | **P1** | PRs #10 (evaluations, comparison smoke, warm-up/ANALYZE, invariants 21–23) and #12 (consolidation proposals) were merged into `perf/adaptive-retrieval` **after** #9 had merged that branch into `main`. `main` had no `/v1/memories/consolidation` and no evaluation CI | Merge `origin/perf/adaptive-retrieval` (`3f09b2b`, both PRs as reviewed) into `main`. One docs conflict. A pre-tag check was added to RELEASE_CHECKLIST.md | Evaluations and comparison jobs now run in CI; `consolidation_proposes_duplicates_without_writing_or_widening_access` |
| F2 | P2 | Context deduplication kept whichever identical copy ranked first. Copies tie on relevance, so the **newer** one wins the tie-break, and a later re-import displaced the original statement and its provenance | Copies of one normalized content are visited together at the best copy's position, earliest `(valid_from, created_at, id)` first. This is the same canonical rule as consolidation; items keep their own rank | `the_earliest_copy_is_kept_at_the_best_copys_position` (unit); `context_keeps_the_original_copy_of_identical_content` (DB, independent data) |
| F3 | P2 (test infrastructure) | Kind e2e step 13: `rollout status` returned while old pods were still terminating (`/ready` 503), and `helm test` reached one through the Service | Wait until no server pod has a `deletionTimestamp` before `helm test` | Kind e2e passes in run 47032073242 |
| F4 | P2, **not fixed** | Context evaluation: 2 of 3 required facts at 400 tokens. Verbose memories that repeat query terms outrank a short fact on raw `ts_rank_cd` | Tried: rank divided by memory length (flag 2). It packs 3 of 3, but LoCoMo recall@10 drops from 0.588 to 0.386. **Reverted.** The floor stays at 2, the threshold merged in PR #10 | Documented in benchmarks/evaluations/README.md and BENCHMARKS.md §5 |

No P0 was found. No evaluation threshold was lowered, and no fixture or test case was
changed.

## 3. Test totals (final run 47032073242)

| Suite | Passed | Failed | Skipped |
|---|---|---|---|
| Rust fmt and clippy `-D warnings` | pass | — | — |
| Rust unit and property tests (workspace) | 78 | 0 | 73 DB tests, run in the next row |
| PostgreSQL integration (security, correctness, concurrency, retrieval, intelligence, insights) | 73 | 0 | 0 |
| TLS feature build tests | 14 | 0 | 0 |
| Python SDK unit | 16 | 0 | 3 (live tests; run in the next row) |
| Python SDK live, `scripts/e2e.sh` (with the CLI, MCP smoke, restart persistence) | 19 | 0 | 0 |
| TypeScript SDK unit / live server | 25 / 7 | 0 | 0 |
| Studio unit | 4 | 0 | 0 |
| Studio Playwright against a real server (live clients job) / in Kind | 11 / 11 | 0 | 0 |
| **Total of individually counted tests** | **258** | **0** | **3** |

Gate-style checks, all passing:
- cargo-deny: advisories, bans, licenses and sources;
- gitleaks: no leaks found;
- server and Studio image scans and SBOMs;
- arm64 build;
- Helm lint, template, kubeconform and helm-unittest;
- Compose quickstart;
- release drills: upgrade from v0.2, mixed versions, replicas, HTTPS, backup/restore and PostgreSQL TLS;
- Kind e2e: NetworkPolicy, migrations Job, 2 replicas, restart, rollback, and uninstall that keeps the data;
- OpenAPI diff (CI).

## 4. Evaluations, before and after

| Evaluation | `main` / PR #10 (run 47016302750) | Final (run 47032073242) |
|---|---|---|
| Conflicts, 16 well-formed cases | accuracy 1.0 | 1.0 |
| Conflicts, all 20 (4 labelled limitations) | 0.8 | 0.8 |
| Temporal point-in-time | 16/16 | 16/16 |
| Access, 77 checks across 5 callers and 2 tenants | 0 leaks | 0 leaks |
| Context at 400 tokens: required facts | 2/3 | 2/3 (floor 2; F4) |
| Context: outdated / duplicate packed | none | none |
| Context tokens vs plain concatenation | 371 vs 237 | 371 vs 237 (no savings) |
| LoCoMo retrieval-only, recall@10 / hit@10 / context coverage | 0.588 / 0.644 / 0.603 | 0.588 / 0.644 / 0.603 |

## 5. Performance smoke (shared runner, 10,000 records, 384-d)

The baseline is run 47013000215 (BENCHMARKS.md §5); the final run is 47032073242.

| Workload | Baseline p50 ms | Final p50 ms |
|---|---|---|
| clustered/all `auto` | 2.90 | 3.37 |
| clustered/all `approximate` | 2.78 | 3.47 |
| clustered/all `exact` | 12.78 | 11.46 |
| uniform/all `auto`, recall@10 | 5.61, 0.388 | 7.28, 0.381 |
| Writes/s, Persistora clustered / uniform | 884.7 / 657.3 | 514.5 / 325.7 |
| Writes/s, Qdrant clustered / uniform (same runner) | 4878 / 4651 | 4134 / 2632 |

- **Read latency and recall:** the code under test does not change the write or search
  path (the context change is in-memory packing). Read p50 moved 0.5–0.7 ms in both
  directions and recall is unchanged.
- **Writes:** throughput fell 42–50%. Qdrant's uniform writes on the same runner fell 43%
  in the same run, so this points to runner variance. It is not established as a
  regression.
- **What it would take:** repeat runs, or a dedicated host, would settle it. That was out
  of scope for this session (no million-record runs).

## 6. Security scenarios

Covered by the existing automated tests, all passing in run 47032073242:
- cross-tenant access through the API, RLS and pooled connections;
- request-supplied identity, roles and visibility;
- historical visibility leaks (private-then-tenant, visibility changes, `as_of`);
- graph traversal authorized per hop;
- context and conflict detection limited to readable memories;
- revoked and rotated keys;
- SQL-injection payloads;
- trusted-proxy spoofing of the pre-auth limiter;
- concurrent failed authentications;
- the per-agent rate limit;
- oversized input and invalid vectors;
- memory content escaped in every context format (prompt-injection framing);
- consolidation that never writes and proposes only `can_apply` where the caller may
  modify;
- runtime-role privileges and RLS bypass attempts;
- the access evaluation: 77 checks, 0 leaks.

Zero unauthorized disclosures in the tested scenarios.

Not separately tested in this session:
- **Stored XSS in Studio.** Studio renders memory content as React text. There is no
  `dangerouslySetInnerHTML` in `studio/src`, but no dedicated XSS test exists.
- **Database outage mid-request**, beyond `pool_recovers_after_backends_are_terminated`
  and the drills.
- **TLS certificate verification failures**, beyond the HTTPS and PostgreSQL TLS drills.

## 7. Release dry run (no publishing)

- **Run 47030305649 (`b894571`):** 7/7 pass.
- **Run 47032073079 (`824bd42`):** **7/7 pass**. Its only differences from `b894571` are
  the context packing, the reverted search constant and the Kind rollback wait.

Nothing was tagged, published or pushed to a registry.

## 8. Remaining issues

| Severity | Issue |
|---|---|
| P2 | Context relevance: a short fact can lose to verbose memories on keyword rank (F4). Candidates: index fact attribute and value text for keyword search, or budget-aware packing. Both are behaviour changes for the next phase, to be measured against LoCoMo |
| P2 | Compiled context costs more tokens than plain concatenation on the synthetic fixture (371 vs 237) |
| P3 | Write-throughput variance on shared runners; no dedicated-host baseline |
| P3 | No dedicated Studio XSS test |

## 9. Alpha readiness

**GO for `v0.3.0-alpha.1` once PR #13 is merged.** Its code commit `824bd42` passed
CI (18/18) and the release dry run (7/7). The maintainer then re-runs the release dry
run on `main` and follows RELEASE_CHECKLIST.md, including
the new stranded-branch check. Before #13 is merged, the answer is **NO-GO**: `main`
lacks PRs #10 and #12.

## 10. Phase 6 addendum (2026-12-03, draft PRs #14–#20)

Baseline `main` `d2bd008` (PR #13 merged). `main` CI
[47034643128](https://github.com/Persistora-Labs/persistora-db/actions/runs/47034643128): pass.
All merged PR heads #1–#13 are ancestors of `main`.

### CI runs at each PR head

| PR | Head | CI | Other runs |
|---|---|---|---|
| #14 release readiness | `9c3d480` | [47036788208](https://github.com/Persistora-Labs/persistora-db/actions/runs/47036788208) 18/18 | Release dry run [47036788177](https://github.com/Persistora-Labs/persistora-db/actions/runs/47036788177) 7/7; SDK publish dry run [47036800509](https://github.com/Persistora-Labs/persistora-db/actions/runs/47036800509) |
| #15 demos | `b652248` | [47039067184](https://github.com/Persistora-Labs/persistora-db/actions/runs/47039067184) 18/18 | Demos run in `live clients` with a server restart |
| #16 retrieval | `1f36369` | [47044268000](https://github.com/Persistora-Labs/persistora-db/actions/runs/47044268000) 18/18 | Earlier head: [47036931004](https://github.com/Persistora-Labs/persistora-db/actions/runs/47036931004) 18/18 (BM25 latency defect) |
| #17 launch kit | `671865b` | [47038163286](https://github.com/Persistora-Labs/persistora-db/actions/runs/47038163286) 18/18 | — |
| #18 website | `5318f50` | [47038284287](https://github.com/Persistora-Labs/persistora-db/actions/runs/47038284287) 18/18 | Website build [47038284412](https://github.com/Persistora-Labs/persistora-db/actions/runs/47038284412) |
| #19 scale benchmarks | `c991f66` | [47044379135](https://github.com/Persistora-Labs/persistora-db/actions/runs/47044379135) 18/18 | Scale run [47038585451](https://github.com/Persistora-Labs/persistora-db/actions/runs/47038585451) |
| #20 security tests | `56daf68` | [47042496119](https://github.com/Persistora-Labs/persistora-db/actions/runs/47042496119) 18/18 | 81 DB tests; 12/12 Playwright |

The PRs were tested separately. Their combination has not been run on one commit yet. Re-run CI on `main` after the merges.

### Findings

| # | Severity | Finding | Status |
|---|---|---|---|
| G1 | P2 | BM25 keyword ranking ran at p50 216 ms (p95 699 ms) on LoCoMo. The tsquery was computed inside a CTE, so the planner had no constants | Fixed in `1f36369`: p50 6.4 ms, recall identical |
| G2 | P3 | A terminated database backend surfaced as HTTP 500 | Fixed in PR #20: 503, with a DB test |
| G3 | P3 | VT/FF/FS/GS/RS and U+0085/U+2028/U+2029 in memory content were not escaped in compiled context | Fixed in PR #20 (`56daf68`): `context_framing_escapes_every_unicode_line_break` |
| G4 | P2 | Filtered `auto` vector search at 100K rows took 58 ms p50, against 4.3 ms for `exact` on the same filter. It reproduced on a second runner: 39.8 ms against 6.3 ms | **Open.** Results are correct; cause not diagnosed |
| G5 | Info | A key revoked while a request is in flight does not stop that request; the key is checked once, before the transaction | Documented and tested in PR #20 |
| F4 (§2) | P2 | 2/3 required facts at 400 tokens | Resolved **opt-in**: `compact` strategies pack 3/3 at 356 tokens. The default still packs 2/3 |

No P0 or P1 was found. No threshold was lowered, and no label, fixture case or test was removed.

### Evaluations, before and after (CI run 47044268000, no embedding provider; first labelled "hash embedder", corrected in Phase 7)

| Metric | Before (default) | After (best opt-in) |
|---|---|---|
| LoCoMo recall@10 (dev / held-out) | 0.588 (0.591 / 0.586) | 0.649 (0.648 / 0.650), `bm25` |
| LoCoMo MRR@10 / nDCG@10 | 0.430 / 0.455 | 0.489 / 0.512, `bm25` |
| LoCoMo context coverage @1000 tokens | 0.603 | 0.686, `utility` + `compact` + `bm25` |
| LongMemEval-S (50 q) recall@10 / MRR | 0.98 / 0.798 | 1.0 / 0.957, `bm25` |
| Synthetic context, 400 tokens | 2/3 facts, 371 tokens | 3/3 facts, 356 tokens, `compact` |
| Outdated / duplicate memories in context | 0 / 0 | 0 / 0 (every strategy) |
| Unauthorized disclosures (access eval) | 0 of 127 checks | 0 of 127 checks |
| Temporal correctness | 16/16 | 16/16 |

### Alpha readiness (Phase 6)

**NO-GO until the maintainer completes the setup in RELEASE_CHECKLIST.md (PR #14):**
- environments with reviewers;
- the PyPI pending publisher;
- the npm org and its first publish;
- merging the PRs, then the pre-flight and dry run on the exact `main` commit.

No code blocker is known.

## 11. Phase 7 addendum (2026-12-03, one combined PR)

The baseline is `main` `6c22a22` (CI
[47117851672](https://github.com/Persistora-Labs/persistora-db/actions/runs/47117851672): pass).
Phase 7 is delivered as one PR from `phase7/combined`. The per-piece draft PRs #23–#28
were each run through CI.

### CI and tests

| Piece | CI | Notes |
|---|---|---|
| #23 search fix | 18/18 | DB test `search_statements_are_always_planned_for_their_parameters` |
| #24 batch | [47123111245](https://github.com/Persistora-Labs/persistora-db/actions/runs/47123111245) 18/18 | 5 DB tests in `tests/integration/batch.rs`: history and audit, idempotency, dedup, tenant isolation and roles, size and rate limits |
| #25 segmentation | [47127794151](https://github.com/Persistora-Labs/persistora-db/actions/runs/47127794151) 18/18 | 97 DB tests passed, including 7 segment tests |
| #26 reads | [47132666894](https://github.com/Persistora-Labs/persistora-db/actions/runs/47132666894) pass | `async_read_audit_keeps_reads_audited_and_writes_synchronous` |
| #27 evaluations | [47133016516](https://github.com/Persistora-Labs/persistora-db/actions/runs/47133016516) pass | Semantic workflow [47133016318](https://github.com/Persistora-Labs/persistora-db/actions/runs/47133016318) pass (results below) |
| #28 MCP HTTP | [47134569889](https://github.com/Persistora-Labs/persistora-db/actions/runs/47134569889) pass | 3 router tests; HTTP leg in `tests/e2e/mcp_smoke.py` |

On the combined branch, run locally on Windows:

- `cargo fmt --check`: clean.
- `cargo clippy --workspace --all-targets -D warnings`: clean.
- `cargo test --workspace`: 102 passed, 0 failed. The 99 DB tests are ignored without
  PostgreSQL.
- The OpenAPI document regenerates identically.

The combined PR's CI is the run of record.

### Findings

| ID | Severity | Finding | Status |
|---|---|---|---|
| H1 | P2 | The scale workflow's baseline-vs-candidate mode measured the baseline binary twice: the candidate build was a no-op in a shared target dir. The gate's exit status was also lost in a pipe | Fixed in the combined PR. Earlier Phase 7 comparisons are A/A runs (DEVELOPMENT_STATUS.md, Phase 7) |
| H2 | P3 | CI evaluation figures were labelled "hash embedder", but the job sets no embedding provider | Labels corrected |
| G4 | P2 | Filtered `auto` latency (open since Phase 6) | Fixed. Cause measured with auto_explain. The cross-run excess fell from 53.5 ms to 1.0 ms. On PR #29's own scale run ([47143912245](https://github.com/Persistora-Labs/persistora-db/actions/runs/47143912245)), the same-binary gate passed: 11.26 vs 10.34 ms |
| H3 | P3 | The scale reset failed once `memory_segments` existed (FK to `memories`); found on PR #29 | Fixed: the reset truncates the table when present |
| H4 | P3 | `context_keeps_the_original_copy_of_identical_content` failed when its two calls straddled a second boundary (CI 47143079959) | Fixed: the test pins `valid_at` |

No threshold was lowered, and no test, label or fixture was removed.

### Evaluations: no provider vs local embedding model ([47133016318](https://github.com/Persistora-Labs/persistora-db/actions/runs/47133016318), `7d929db`)

| Metric (retrieval only, no LLM) | No provider | `nomic-embed-text:v1.5` |
|---|---|---|
| LoCoMo recall@10, default search (1,982 questions) | 0.588 | 0.655 |
| LoCoMo recall@10, `bm25` (best configuration) | 0.649 | 0.675 |
| LoCoMo MRR@10, default search | 0.430 | 0.492 |
| LoCoMo context coverage, default / `utility_compact` | 0.603 / 0.639 | 0.693 / 0.693 |
| LongMemEval-S recall@10, default / `segments` search (30 questions) | 1.000 / 0.967 | 1.000 / 0.967 |
| LongMemEval-S context coverage, default context | 0.000 | 0.000 |
| LongMemEval-S context coverage, `segments` context | 0.567 | 0.433 |
| LongMemEval-S answer-turn coverage, `segments` context | 0.250 | 0.283 |

The LoCoMo target of 0.75 is not met (best 0.675 recall@10, 0.693 context coverage).
LongMemEval-S coverage is above 0 with segments only. Details: BENCHMARKS.md §5.
Reproduced on this PR's head `6639cd2` ([47154381712](https://github.com/Persistora-Labs/persistora-db/actions/runs/47154381712)): every recall and coverage figure is
identical; MRR@10 and mean context tokens differ in the fourth decimal.

## 12. Phase 8 addendum (2026-12-03, one combined PR)

Baseline: `main` at `79906f0`, CI
[47199393798](https://github.com/Persistora-Labs/persistora-db/actions/runs/47199393798) pass.

| Run | Commit | Result |
|---|---|---|
| [47200905756](https://github.com/Persistora-Labs/persistora-db/actions/runs/47200905756) | `94350ff` Studio Phase 7 (#30) | 18/18 |
| [47207490169](https://github.com/Persistora-Labs/persistora-db/actions/runs/47207490169) | SQL interface (#31) after the segment-fixture fix | integration pass (the earlier failure was the test fixture, P3) |
| [47208937406](https://github.com/Persistora-Labs/persistora-db/actions/runs/47208937406) | `385f149` SQL interface (#31) | 18/18; 105 DB tests incl. 6 query tests |
| [47208937303](https://github.com/Persistora-Labs/persistora-db/actions/runs/47208937303) | `385f149`, release dry run | 7/7 |
| [47208860037](https://github.com/Persistora-Labs/persistora-db/actions/runs/47208860037) | `1374559` change feed (#32) | 18/18; 105 DB tests incl. 6 event tests; Playwright 13 passed incl. `events.spec`; `event_feed_two_agents.py` passed |
| [47208860200](https://github.com/Persistora-Labs/persistora-db/actions/runs/47208860200) | `1374559`, release dry run | 7/7 |

### Security-relevant tests added in Phase 8 (all DB-backed unless noted)

- **SQL interface:**
  - Refused statements and injection attempts change nothing.
  - Tenant visibility and liveness hold.
  - History follows `can_read_version` and revocation.
  - Relationships, segments, agents and audit are scoped.
  - Core parser unit and property tests.
- **Change feed:**
  - Events are content-free.
  - Per-event authorization, including revocation and purge.
  - A late commit is never skipped and a rollback is never seen.
  - Concurrent writers are delivered exactly once, in order.
  - Retention returns 410; a foreign or post-restore cursor returns 410.
  - SSE ends when the agent is disabled.
- **Lifecycle:**
  - Policies: admin-only (403) and tenant-closed (404, and `policy_not_found` on apply
    across tenants).
  - Preview: never shows another agent's private memory; content-free; deterministic;
    read-only.
  - Apply re-checks per item: `forbidden`, `not_found`, `version_conflict`,
    `no_longer_matches`, `policy_disabled`.
  - Apply is a dry run by default.
  - Audit rows carry no content.
  - Expiry is never postponed.
  - Supersession-based delete keeps history.
  - Unknown request fields (e.g. `content` in criteria, `agent_id` in apply) are
    rejected (unit tests).

The combined PR's own CI result is recorded in DEVELOPMENT_STATUS.md "Phase 8" after
it has run.


## 13. Repository migration addendum (2026-12-04)

Branch `chore/repository-migration-prep` from `main` at `20fd39a`. Local runs on Windows
(`stable-x86_64-pc-windows-gnu`, no Docker or PostgreSQL); everything that needs a
database, Docker, Kind or a browser ran in CI only. CI on this branch is in its PR's checks.

| Check | Where | Result |
|---|---|---|
| `cargo fmt --all -- --check` | local | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | local | pass |
| `cargo test --workspace` (unit, property, legacy env with the real binaries; DB tests ignored) | local | 180 passed, 0 failed, 130 ignored (DB tests) in 37 suites |
| Python SDK `unittest` (includes the `cognivex` alias tests) | local | 36 run, pass, 3 skipped (live) |
| Flagship example offline tests | local | 14 pass |
| Website `npm ci && npm run build` (Astro build + `check-site.mjs`) | local | pass: 21 pages under `/persistora-db/`, canonical `https://persistora-labs.github.io/persistora-db/`, sitemap, `robots.txt`, favicon, Open Graph, Pagefind index |
| `bash -n` on the changed and new scripts; workflow YAML parses | local | pass (shellcheck is not installed locally; CI does not run it either) |
| `scripts/verify-transfer.sh --before` against `vsakati6691/COGNIVEX` | GitHub API | pass: id `1480315911`, 45 branches, 39 PRs, 360 runs, the five required checks, no bypass actors |
| `scripts/ci/release-scope.sh 79906f0 79906f0` / `79906f0 20fd39a` | local git | pass / **fails as intended** (25 API paths, 5 migrations added on `main`) |
| Rebrand trial on `79906f0` (`git apply -3` of `cd9658e..e7b9bfc`, throwaway worktree, discarded) | local git | 252 clean, 39 conflicts, 59 v0.4-only files, 1 manual port |
| Quickstart refuses a pre-rebrand `cognivex_pgdata` volume | CI `quickstart` (new step) | in this branch's PR checks |

Earlier evidence that this branch does not change: `main` CI 47388900205 18/18; rebrand
PR CI 47384201253 18/18; release dry run 47384201366 7/7; scale benchmarks 47384201237
success. Not run anywhere yet: the release dry run on `main`'s merge commit, CI on any
rebranded `v0.3` candidate (none exists), and the deployed website (not deployed).

## 14. Post-transfer and v0.4.0-alpha.1 readiness addendum (2026-12-04)

PR #41 (`6dbcb77`, merged as `2db1b0b`) and the launch-materials PR. Local runs on Windows
(`stable-x86_64-pc-windows-gnu`, no Docker or PostgreSQL); database, Docker, Kind and
browser tests ran in CI only.

| Check | Where | Result |
|---|---|---|
| `bash scripts/verify-transfer.sh` | GitHub API | `transfer verified` (after fixing two case-sensitive comparisons): id `1480315911`, redirects, 46 branches, 40+ PRs, 369+ runs, five required checks, no bypass actors, CODEOWNERS, read-only token |
| `bash scripts/test.sh quick` | local | pass: fmt, clippy `-D warnings`, Rust 180 passed / 0 failed / 130 ignored (DB) in 37 suites, Python SDK 36 OK (3 live skipped), flagship example 14 OK |
| `bash scripts/check-versions.sh` | local | `0.4.0-alpha.1` |
| OpenAPI regenerated | local | only `info.version` changed |
| Website `npm ci && npm run build` (+ `check-site.mjs`) | local | pass: 21 pages, base `/persistora-db/`, canonical URLs, sitemap (20 URLs), robots, favicon, absolute OG image, Pagefind, viewport and `lang` on 21/21 pages, alt text on 38/38 images |
| Deck render (Marp, HTML + PDF via Edge) | local | 12 slides each; not committed |
| CI on `915f342` (re-dispatched) | CI [47404121108](https://github.com/Persistora-Labs/persistora-db/actions/runs/47404121108) | 17/18: gitleaks-action license failure under the organization (fixed in #41) |
| Release dry run on `915f342` | [47404126518](https://github.com/Persistora-Labs/persistora-db/actions/runs/47404126518) | 7/7 |
| CI on PR #41 head `6dbcb77` | [47406211721](https://github.com/Persistora-Labs/persistora-db/actions/runs/47406211721) | **18/18**, including the gitleaks CLI step, Playwright (Studio), Kind e2e, release drills, quickstart, evaluations |
| Release dry run on `6dbcb77` | [47406211687](https://github.com/Persistora-Labs/persistora-db/actions/runs/47406211687) | **7/7** |
| Studio screenshots | CI artifact `studio-e2e` of 47406211721 | 12 demo steps + branch comparison, server `0.4.0-alpha.1`; copied unchanged |
| Live website | HTTP | `https://persistora-labs.github.io/persistora-db/` and 6 representative paths → 200 (build of `915f342`) |
| CI on `main` `2db1b0b` (merge of #41) | CI [47409897288](https://github.com/Persistora-Labs/persistora-db/actions/runs/47409897288) | **18/18** |
| Release dry run on `main` `2db1b0b` | [47412976801](https://github.com/Persistora-Labs/persistora-db/actions/runs/47412976801) | **7/7** |
| CLI demo B end to end (`scripts/demo-cli.sh`, `embedding_provider=none`, restart) | CI [47413272572](https://github.com/Persistora-Labs/persistora-db/actions/runs/47413272572), job `quickstart`, on `c5913c8` | Every beat asserted; `demo-cli: all beats passed` |
| CI on the release candidate `168b6ce` (merge of #42) | CI [47415355545](https://github.com/Persistora-Labs/persistora-db/actions/runs/47415355545) | **18/18** |
| Release dry run on `168b6ce` | [47415892210](https://github.com/Persistora-Labs/persistora-db/actions/runs/47415892210) | **7/7** |
| Release pre-flight on `168b6ce` (local; a minimal stand-in for the two `jq -e` filters) | `scripts/ci/release-preflight.sh` | On `main`, CI and dry run OK; **4 environment failures** (`release`, `github-pages` without reviewers; `pypi`, `npm` missing) |
| Website from `168b6ce` | Website [47415863576](https://github.com/Persistora-Labs/persistora-db/actions/runs/47415863576) | 9 paths → 200; shows `0.4.0-alpha.1` |

Not run anywhere yet: anything after a tag (publishing, anonymous pulls, signature
verification of real artifacts, installs of published packages).
