# Test report — regression and stabilization before v0.3.0-alpha.1

Date: 2026-12-03 · Branch `fix/full-regression-stabilization` · PR
[#13](https://github.com/vsakati6691/COGNIVEX/pull/13).

- **Start:** `main` at `68b7671`.
- **Code under test:** `824bd42`.

Every number below comes from a CI run linked in this file; nothing was run on a
dedicated benchmark host. Shared-runner performance figures are **smoke** results.

## 1. CI runs examined

| Run | Commit | Result |
|---|---|---|
| [47028940164](https://github.com/vsakati6691/COGNIVEX/actions/runs/47028940164) | `main` `68b7671` (push) | 16/16 jobs pass. **This workflow had no evaluation or Qdrant-comparison job, because PRs #10 and #12 were not on `main`** (finding F1) |
| [47027209694](https://github.com/vsakati6691/COGNIVEX/actions/runs/47027209694) | `bba0dff`, keyword length normalization | Evaluations failed with `context packed outdated or duplicate memories`. Root cause: F2 (the re-import was packed, the original dropped as its duplicate) |
| [47028718557](https://github.com/vsakati6691/COGNIVEX/actions/runs/47028718557) | `fdee89d` | 18/18 pass, but only because the context metric there had been changed to count by content. That commit was **not** taken into PR #13. LoCoMo recall@10 fell to 0.386 with length normalization (F4) |
| [47028576137](https://github.com/vsakati6691/COGNIVEX/actions/runs/47028576137) | `0ac86bb`, consolidation (#12 head) | 18/18 pass |
| [47030713991](https://github.com/vsakati6691/COGNIVEX/actions/runs/47030713991) | `2fe3324` (PR #13) | 17/18; Kind e2e failed in step 13 (F3) |
| [47032073242](https://github.com/vsakati6691/COGNIVEX/actions/runs/47032073242) | `824bd42` (PR #13) | **18/18 pass** |
| [47030305649](https://github.com/vsakati6691/COGNIVEX/actions/runs/47030305649) | `b894571`, release dry run | 7/7 pass: both images on amd64 and arm64, smoke tests, SBOMs and CVE gates, digest pins, `helm package`, and the Kind e2e of the packaged chart with the Studio browser suite |
| [47032073079](https://github.com/vsakati6691/COGNIVEX/actions/runs/47032073079) | `824bd42`, release dry run | **7/7 pass** |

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
| Writes/s, Cognivex clustered / uniform | 884.7 / 657.3 | 514.5 / 325.7 |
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
