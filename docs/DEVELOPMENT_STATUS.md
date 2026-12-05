# Development Status

Last updated: 2026-12-05 (Phase 5 pilot readiness review, branch `codex/phase5-pilot-readiness`, PR #57) · Version: **0.4.0-alpha.1**, the
proposed first public alpha (untagged; no release or package has been published). Launch backlog and progress:
[LAUNCH_SPRINT.md](LAUNCH_SPRINT.md).

This file is the single source of truth for what is done and what has been verified.
Update it in the same change as the code. Never mark an item verified without a run that
proves it.

## Phase 5: pilot readiness review (2026-12-05, branch `codex/phase5-pilot-readiness`, PR #57)

**Decision: GO — supervised self-hosted staging pilot**, for candidate `420ae9c`, inside
the envelope and prerequisites of [PILOT_READINESS.md](PILOT_READINESS.md) (the full
record: evidence matrix, security re-review, envelope, blockers, decisions, revalidation
triggers). Not production readiness, a security certification, a release authorization
or approval to accept customer data. Unsupervised: **no** (no independent evaluator).

| Item | Verified state |
|---|---|
| Candidate | `420ae9c914a0d6242f3567dc84b4c82c3a4288f7` (`main`, merge of PR #56), tree `a87905edd1e977addfe7f384cef24fdfeea0ad36` |
| CI on the candidate tree | `main` push CI [47562013971](https://github.com/Persistora-Labs/persistora-db/actions/runs/47562013971) on `420ae9c`: **21/21**. PR #56 CI [47543024933](https://github.com/Persistora-Labs/persistora-db/actions/runs/47543024933) on `c6ae0b7` (identical tree): **21/21**. Release dry run [47543025000](https://github.com/Persistora-Labs/persistora-db/actions/runs/47543025000) on `c6ae0b7`: **7/7** |
| DB tests on the candidate (`integration`, PostgreSQL 18.7 + pgvector 0.8.7, runtime role) | **135 passed, 0 failed, 0 ignored** in 20 suites (run 47562013971); end-to-end step and OpenAPI diff passed |
| Phase prerequisites | Phases 1, 2 and 4: records complete (below). Phase 3: CI evidence complete, record missing; reconstructed here from the candidate's drill output |
| Open PRs before this review | None. Local tree clean; work on a new branch from `main` |

### Phase 3 evidence, reconstructed from the candidate's CI

Phase 3 (PR #55, `7e10414`) never wrote its acceptance matrix. These are the drill
results on the candidate (`main` push CI 47562013971), job by job. The acceptance
criteria are inferred from PR #55's description and the drills' checks.

| Criterion | Drill line (verbatim summary) | Result |
|---|---|---|
| Upgrade on populated data | `upgrade v0.2 (de75741) -> 420ae9c: migrations 4 -> 13, 150 memories, histories, visibility, v0.3 features on old data` | Pass |
| Mixed versions | `v0.2 stays ready on the new schema; its writes keep fact history` | Pass |
| Replicas | `OCC, idempotency, supersession, disable/revoke visible across replicas` | Pass |
| HTTPS | `trusted CA OK; no CA / wrong CA / host mismatch / plaintext rejected; full API verify over TLS` | Pass |
| API crash | `every acknowledged write of the seeded state is intact after restart` | Pass |
| Graceful drain | `/ready 503 with /health 200 and the API serving during the delay; a 500-item batch sent before SIGTERM committed` | Pass |
| API-tier rollback | `v0.2 (de75741) ready on the 13-migration schema with current data, its data intact; the new binary then serves every surface unchanged` | Pass |
| Change feed after a logical restore | `with deploy/sql/reset-event-feed.sql the pre-restore cursor gets 410 cursor_expired even after the target's transaction ids pass it` | Pass |
| Backup and restore of every durable surface | `17 tables (4819 rows, database 16 MB), dump 0.2s as cognivex_backup (332K), restore 0.5s into a fresh cluster; rows of every table and 479 schema objects … equal; current-state API views and access rules re-verified` | Pass |
| PostgreSQL TLS | `verify-full connects (2 TLS server connections, 0 plaintext); wrong CA, host mismatch and plaintext rejected` | Pass |
| Compose build identity | images labelled `420ae9c…`, logged at startup; PostgreSQL 18.7 + pgvector 0.8.7 from the pinned digest | Pass |
| Compose roles | runtime and owner NOSUPERUSER NOBYPASSRLS; runtime cannot CREATE; server connects as `cognivex`; 13 migrations by the one-shot service before the API started; `synchronous_commit` on | Pass |
| Compose secrets | no placeholder, `.env` mode 600, no secret or key in any container log | Pass |
| Compose API crash, PostgreSQL outage, PostgreSQL crash, graceful stop | 25 writes intact after SIGKILL; outage: `/ready` 503, `/health` 200, write refused, recovery without API restart, one idempotent retry; WAL crash recovery with 50 writes intact; exit 0 after draining | Pass |
| Install time (cold, CI runner) | `quickstart`: ready in 265 s; `onboarding`: ready in 284 s; warm restart 9 s | Measured (conditions in QUICKSTART.md) |

Not tested by Phase 3 or since: PITR, physical backups, managed snapshots, a full Compose
recovery into a new volume, multi-node failover, disk full, network partition.

### Security re-review (summary; details in PILOT_READINESS.md §4)

| Finding | In the candidate | Class | Handling |
|---|---|---|---|
| P2-9 private-successor id | Present; violates invariant 6 on that path | B | Gate blocked pending owner decision D1; pilot restriction R1 (one trust domain per tenant) |
| P2-13 tenant filters | Present (8 `memory_versions` references: 4 named in Phase 2, 4 joins found by the new guard) | C | **Fixed on PR #57** (`b9073e1`), static guard test |
| P2-13 `delete_branch` | Present (invariant 28) | C | **Fixed on PR #57** (`215321d`), DB test |
| P2-8 MCP HTTP shared budget | Present | B | R3; non-loopback bind refused by default |
| P2-10 stream revocation | Present (re-check every 10 s) | C | Exit procedure states it |
| Per-replica limits, Studio agent keys, runtime DB trust | Present (by design) | C in the envelope, B beyond | R2, R4, R5 |

### Changes on this branch

| Commit | Change | Regression evidence |
|---|---|---|
| `b9073e1` | `security(storage)`: explicit tenant filters on version snapshots and snapshot items | `tenant_filter_guard` (2 unit tests): **fails on the previous code** at 8 statements (run locally with the fix stashed), passes now |
| `215321d` | `fix(branches)`: deleting a branch re-opens its snapshot | DB test `branches::deleting_a_branch_rechecks_its_snapshot` |
| `3313a23` | `test(compose)`: `scripts/drills/compose-backup.sh` (backup role, dump, restore check with table and schema comparison, feed reset, `schema-status`, cleanup, `drill.py pilot-exit`) in the `quickstart` job; BACKUP_RESTORE.md "Compose pilot stack"; RUNBOOK §9 | The drill itself, in CI |
| docs | PILOT_READINESS.md (new); this section; HANDOVER.md; SECURITY_MODEL.md §8 (P2-9 marked open against invariant 6) | — |

Local (Windows 11, `stable-x86_64-pc-windows-gnu`, rustc 1.100.1; no PostgreSQL, no
Docker): `cargo fmt --all -- --check` pass; `cargo clippy --workspace --all-targets -- -D
warnings` pass; `cargo test --workspace` **195 passed, 0 failed, 136 ignored** (DB tests,
one of them new) in 38 suites; `bash -n` and `python -m py_compile` on the drill scripts.
No route or wire type changed, so the OpenAPI document is unchanged. DB tests and the
Compose drill ran in CI only.

CI on the PR head `3313a23` (the three commits above; run
[47563727776](https://github.com/Persistora-Labs/persistora-db/actions/runs/47563727776),
`pull_request`, completed 2026-12-05): **21/21 jobs success**. No other workflow ran on
that head (no release dry run). From the job logs:

- `integration`: **136 passed, 0 failed, 0 ignored** in 20 suites (135 on the
  candidate plus the new `deleting_a_branch_rechecks_its_snapshot ... ok`).
- `fmt / clippy / unit tests`: 195 passed, 0 failed, 136 ignored (the DB tests, which
  ran in `integration`), including both `tenant_filter_guard` tests.
- `quickstart`: every `compose-ops.sh` check passed on images labelled `f606811…` (CI's merge
  of `3313a23` into `420ae9c`), then the new drill printed `ALL COMPOSE BACKUP AND EXIT CHECKS
  PASSED`. Backup role refused writes; dump of 17 tables, 482 rows. The restore check
  into a disposable database of the same cluster matched the counts and checksums of
  all rows and 479 schema objects; feed reset; `schema-status` ready as the runtime
  role; cleanup left the pilot database untouched. Revoked key and disabled agent got
  401 at once; the last admin's DELETE and PATCH got `409 self_lockout`. Verbatim
  lines: PILOT_READINESS.md §10.
- Every other job passed, including the release drills, the onboarding run and Kind e2e.

The docs-only commit that records this runs CI again; its run is linked from PR #57,
not here (recording it here would change the commit again).

### Evidence gaps

- No independent first-time evaluator (unchanged from Phase 4). Blocks unsupervised use.
- Support owner, customer contact and escalation path are not named anywhere
  (administrative prerequisite P1).
- Full Compose recovery into a new volume: documented, not executed (FT2).
- Nothing in this review is independently evaluated.

## Phase 4: customer onboarding and usability (2026-12-05, branch `codex/phase4-onboarding`)

> **Partly superseded by Phase 5 (above):** PR #56 merged as `420ae9c`, and Phase 3's
> evidence record is reconstructed there. The text below is unchanged.

**Status: technically verified by an agent-run rehearsal in CI; not validated by a human
evaluator; the progression gate is not satisfied** (Phase 3's evidence record is
incomplete, below). Nothing here is a production-readiness claim.

### Prerequisites (Phases 1–3), checked from executed evidence

| Phase | Merged | CI evidence | Record | Verdict |
|---|---|---|---|---|
| 1 Core correctness | PR #52, `2606901` | main CI on `2606901`: success | Phase 1 section below (acceptance matrix) | Complete |
| 2 Security review | PR #54, `f1bbe51` | main CI on `f1bbe51`: success | Phase 2 section below (surface matrix, findings) | Complete |
| 3 Operations | PR #55, `7e10414` (2026-12-05 15:30 UTC) | PR CI on `948ce16`: 20/20 jobs (run 47533700306); main push CI on `7e10414`: 20/20 (run 47536615794) | **Missing.** The PR body still reads "draft, in progress … the acceptance matrix and the evidence will replace this text once CI has run"; this file has no Phase 3 section; HANDOVER.md called it a draft PR | **Incomplete**: code and CI evidence exist, the acceptance matrix and evidence record do not |

What remains for Phase 3: write its acceptance matrix and evidence (drill 5 and the
Compose operations drill results from the runs above, what was and was not tested) into
this file and the PR #55 description. This branch does not write it: the Phase 3 author
decides what its acceptance criteria were.

### Method

1. **Before: the published instructions, literally.** A temporary workflow
   (`onboarding-before`, commits `0797c75` and `b015d3d` on this branch, removed before
   review) ran every published path from `git clone` of the published repository on a
   fresh GitHub-hosted runner, typing what the docs say and logging every substitution it
   had to make. Run [47538401071](https://github.com/Persistora-Labs/persistora-db/actions/runs/47538401071)
   (main at `7e10414`): Ubuntu 26.04.1, 4 vCPU AMD EPYC 7763, 15 GiB RAM, Docker 29.4.2,
   Compose 5.1.3, git 2.56.1, curl 8.18.0, Python 3.14.4. Stock `ubuntu:24.04` and
   `ubuntu:26.04` containers checked the distribution Python. An earlier run
   (47537722190) stopped early on a harness bug and gave a second cold build time.
2. **Locally on Windows 11** (this machine, no Docker, no WSL): `bash scripts/quickstart.sh`
   in Git Bash stops at once with "Docker is required"; `python3` is the Microsoft Store
   stub. Nothing Windows-native is claimed.
3. **After: the new canonical guide, executed.** CI job `onboarding` clones the commit
   under test and runs every marked block of [QUICKSTART.md](QUICKSTART.md) verbatim, in
   one shell session, checking each documented "Expected output"
   (`scripts/drills/onboarding.py`). It then runs the guide's CLI commands, the Studio
   first-run journey (`studio/e2e/onboarding.spec.ts`, Playwright against the evaluator's
   own Compose stack) and warm timings. The website page's commands must match the guide
   (`onboarding.py check-sync`, in the `check` job).

### Before and after

| Step of the journey | Before (published docs, run 47538401071) | After |
|---|---|---|
| Prerequisites and limits | Requirements line only; no platform statement; "about five minutes" in README, landing page, docs index, quickstart page | Tested platform (Linux + Docker), macOS untested, Windows not native (WSL 2 untested); disk, ports, versions; alpha and Experimental disclosures; measured times with conditions |
| Install | `scripts/quickstart.sh` worked: ready in 271 s cold (233 s in run 47537722190) | Same script, one canonical guide; README and website point to it |
| Credentials | Operator token vs agent key not explained; docs `export PERSISTORA_API_KEY=cvx_...` (shell history) | Credential table; keys kept in shell variables or read without echo; lost-key recovery |
| Compose by hand | Tenant creation literally returned **401**: the token is in `.env`, not the shell | Token read from `.env`; executed in CI |
| Studio sign-in | Worked | Same; API-down and timeout errors now explained (below) |
| Store/retrieve a fact | Terminal: generic memory, no fact; Studio: possible | Terminal and Studio walkthrough with `customer:globex · support_tier`, executed and checked |
| Conflict + authorized correction | **No terminal steps published**; Studio only (demo page) | Terminal: contradiction, a writer's **403**, admin supersedes; Studio: disabled button explains why; both executed |
| History and audit | Not in the quickstart | Versions, `valid_to`, compiled context, `memory.supersede` success and denied events, checked |
| CLI | `persistora: command not found` (**exit 127**); after a local build, **409** on the reused tenant name `acme` | CLI run inside the API container with the key passed through the environment; executed in CI |
| Python SDK / adapters | `pip install` outside a venv; fails on stock Ubuntu 24.04 and 26.04 (`externally-managed-environment`); `python` does not exist there | venv, `python3` only, SDK and adapters in one pip command; dependency-confusion warning |
| Agent integration | The adapters README path worked (venv, pinned frameworks, LangGraph example) | Same path in the guide, executed and checked |
| Failures | Studio showed nginx's raw `504 Gateway Time-out` page after ~60 s when the API was down; no Compose troubleshooting | Plain-language message with the next step; troubleshooting table; ops page links to it |

### Confirmed defects and fixes

| # | Defect (evidence) | Fix | Regression test |
|---|---|---|---|
| 1 | Compose-by-hand tenant creation returns 401: `$PERSISTORA_ADMIN_TOKEN` is not in the shell (run 47538401071, step a2) | [QUICKSTART.md](QUICKSTART.md) reads it from `.env`; README and website no longer duplicate the steps | `onboarding` job, steps `helpers`/`keys` |
| 2 | CLI section: binary not on `PATH` (exit 127); key exported into shell history (step c1) | CLI inside the API image via `docker compose exec -e PERSISTORA_API_KEY`; `read -rs` | `onboarding` job, CLI step |
| 3 | Duplicate tenant name `acme` across sections: 409 (step c3) | Unique names (`walkthrough-<epoch>`); troubleshooting row | `onboarding` job |
| 4 | `python` (not `python3`) and `pip install` outside a venv fail on stock Ubuntu 24.04/26.04; `venv` needs `python3-venv` (step x1) | `python3` everywhere in the guide, venv, prerequisite named | `onboarding` job, step `integration` |
| 5 | No terminal path for the conflict workflow (notes of run 47538401071) | Terminal walkthrough: fact, conflict, 403, supersede, state, history, audit | `onboarding` job, steps `fact`…`state` |
| 6 | Studio: API down → nginx's raw HTML 504 page as the error after ~60 s (step b5) | `errorMessage` explains proxy 502/503/504, no answer, timeout ([ui.tsx](../studio/src/components/ui.tsx)) | `studio/src/screens/onboarding.test.tsx` (fails on the old code) |
| 7 | Studio: a partly filled structured fact was dropped silently (`fact: undefined`), so the memory was invisible to conflict detection | The form refuses and names the missing fields; `aria-invalid` | `onboarding.test.tsx`, `e2e/onboarding.spec.ts` |
| 8 | Studio: a writer saw a disabled **Supersede** without a reason | Note: only the owner or a tenant admin may supersede; the server refuses others (403) | `e2e/onboarding.spec.ts` |
| 9 | Studio: a new tenant's Memory Explorer said "No memories match." | Role-aware empty state | `e2e/onboarding.spec.ts` |
| 10 | "About five minutes" without conditions; measured 233–271 s cold to ready on a 4 vCPU runner, before any reading or typing | Claims removed; measured times with conditions in the guide | — |
| 11 | Four quickstarts disagreed (README, landing page, website page, docs) | One canonical guide; others link to it | `check-sync` (website), `onboarding` job (guide) |
| 12 | `pip install persistora` shown as "after release"; the PyPI and npm names are unregistered (404), so a third party could publish them | Warnings in the guide, python-sdk page, SDK and adapter READMEs | — |
| 13 | No test of Studio's 15-minute idle lock | — (behavior correct) | `session.test.tsx` "idle lock" (fails if input does not restart the clock) |

Not a source defect: the live website's API reference overflows on phones; the fix
(`website/src/pages/api.astro`) is on `main` and awaits a website deployment, which this
phase does not do.

### Measured times (agent-run, CI)

| Milestone (from `git clone`) | Before, run 47538401071 | After, `onboarding` job |
|---|---|---|
| API and Studio ready, demo seeded (cold: no images, no build cache) | 271 s (233 s in run 47537722190) | 210 s (run 47541496823, Intel Xeon 6975P-C runner) |
| First authenticated memory stored and retrieved | 274 s (seeded key, generic memory) | 210 s (terminal walkthrough; the agent types instantly once ready) |
| Conflict resolved with authorization; state, history and audit checked | not documented for the terminal | 210 s |
| LangGraph example passed | ~20 s of venv + pip + example after the stack (546 s mark, including a second stack start) | 226 s (16 s for venv, pinned frameworks and the example) |
| Warm: stopped → ready | 8 s (`down`, then `--no-seed`) | 9 s |
| Warm: second clone → ready and seeded (images and build cache present) | 3 s (rerun in the same checkout) | 7 s (a second clone, data reset) |

Disk after the cold build: images 101 MB (API), 114 MB (Studio), 657 MB (PostgreSQL +
pgvector); build cache 3.6 GB.

### Acceptance matrix

| Requirement | Evidence | Result |
|---|---|---|
| Prerequisites and limitations understandable | QUICKSTART.md "Before you start", alpha notice, credential table | Done (docs) |
| Install the supported self-hosted stack | `onboarding` job, step `install` | Pass (run 47541496823) |
| Obtain credentials securely | Keys printed once; the guide keeps keys in shell variables (never printed, never in history); the harness redacts key-shaped strings from its logs and artifact; CI masks the keys it creates | Pass (run 47541496823) |
| Sign in to Studio; invalid key | `e2e/onboarding.spec.ts`; `security.spec.ts` (bad key, lock) | Pass (run 47541496823) |
| Reader vs writer vs admin | `e2e/onboarding.spec.ts` (reader badge, writer cannot supersede, admin can); terminal 403 | Pass (run 47541496823) |
| Empty states | `e2e/onboarding.spec.ts` | Pass (run 47541496823) |
| Store and retrieve a structured fact | guide steps `fact`; Studio spec | Pass (run 47541496823) |
| Conflict review and explicit, confirmed supersession | guide steps `conflict`, `correction`; Studio spec (confirmation dialog) | Pass (run 47541496823) |
| Current state, history, audit | guide step `state`; Studio spec (timeline, version list, audit filter) | Pass (run 47541496823) |
| Loading, error, timeout, retry | `onboarding.test.tsx` (proxy 502/504, no answer, timeout); SDK retries 429/502/503/504 for safe requests (SDK tests) | Pass locally (27/27 Studio unit tests) |
| Revoked credentials, idle lock | `security.spec.ts` (revoked key locks); `session.test.tsx` (idle lock, 401 from the event stream) | Pass locally |
| One-time key display, self-rotation | `session.test.tsx` "self-rotation" | Pass locally |
| One agent integration from a clean environment | guide step `integration` (venv, pinned LangGraph, example checks its own output) | Pass (run 47541496823) |
| Adapter failure codes | run 47538401071 step f2: server down → `unavailable`, bad key → `unauthenticated`, no key → `missing_credential`; messages contain no key | Pass (before run; unchanged code) |
| Recover from common failures | Troubleshooting table; API-down message | Done (docs, unit test) |

### Responsive and accessibility

- `e2e/onboarding.spec.ts` (phone, 390 × 844): sign-in, a reader's explorer and the
  new-memory dialog do not scroll sideways; every fact field is on screen; Escape closes
  the dialog. The fact fieldset stacks to one column below `sm`.
- Error notices use `role="alert"`; the partial-fact message is an alert and the fields
  get `aria-invalid`. Existing `a11y.spec.ts` (axe, light and dark), `responsive.spec.ts`
  (every screen at 390 px) still run in `live-clients`.
- No screenshot tests were added.

### Evidence gaps

- **No first-time human evaluator has completed the workflow.** Everything above is an
  agent-run rehearsal on a CI runner: it proves the commands and outputs, not that a
  person understands them, finds the keys, or finishes in the times shown. This is not
  customer validation.
- macOS (Docker Desktop) and Windows (WSL 2) are untested.
- The website is not redeployed by this phase; the live site shows the old quickstart
  until a maintainer deploys.

Short checklist for a first-time evaluator (record the answers, the machine and the
times in this file):

1. Machine, OS, Docker version; whether images were already present.
2. Following only [QUICKSTART.md](QUICKSTART.md): time to "Ready", and to the first
   Studio sign-in.
3. Studio §4 steps 1–5 completed without help? Where did you hesitate?
4. Could you tell the operator token from an agent key? Where did you keep the keys?
5. Terminal walkthrough: did every "Expected output" match?
6. LangGraph step: passed? Time?
7. One failure you met (or forced, e.g. `docker compose stop persistora`): did the
   message and the troubleshooting table get you out?
8. Anything that looked like a guarantee you would not rely on.

## Phase 2: security and data protection review (2026-12-05, branch `codex/phase2-security`, PR #54)

Scope: whether the existing controls support **a bounded, self-hosted staging pilot**.
This is an internal engineering review with executed tests, **not** an independent
penetration test or a security certification, and not a production-readiness claim.
Clean scanner results are not proof that no vulnerabilities exist. Base: `main` at
`2606901`. The branch's first commit, `3438de7`, records the Phase 1 evidence (next
section). It was first opened as PR #53, which was combined into
[#54](https://github.com/Persistora-Labs/persistora-db/pull/54) so that both phases land together.

| Item | Verified state |
|---|---|
| Phase 1 prerequisite | PR [#52](https://github.com/Persistora-Labs/persistora-db/pull/52) merged as `2606901`; push CI on `main` [47485889056](https://github.com/Persistora-Labs/persistora-db/actions/runs/47485889056) 20/20 success. The evidence docs (`3438de7`) are part of PR #54 (not merged) |
| Code commits tested | `b103541` governance re-check, `1e7fb40` Studio, `0abfdee` lifecycle policy lock, `c284167` MCP pre-check cache, `c6b52c5` JWKS ranges, `59f964d` embedding URL, `4af7d8a` negative tests, on top of `3438de7`; then `0ac8745` (docs) and `2bd5d8c` (CI script: the Studio container smoke test piped `docker logs` into `grep -q` under `pipefail`, which failed depending on timing). Later commits change docs only |
| CI on `2bd5d8c` | CI [47489584690](https://github.com/Persistora-Labs/persistora-db/actions/runs/47489584690): **20/20 jobs success**. Release dry run [47489584693](https://github.com/Persistora-Labs/persistora-db/actions/runs/47489584693): **7/7 success** (including Kind e2e of the packaged chart). The earlier runs on `0ac8745` were cancelled by the push of `2bd5d8c` |
| DB tests (CI `integration`, PostgreSQL 18.7 + pgvector 0.8.7, runtime role, no superuser) | **135 passed, 0 failed, 0 ignored** in 20 suites (131 before Phase 2, plus the 4 new tests): `governance_mutations_recheck_a_caller_disabled_or_demoted_after_authentication`, `apply_waits_for_and_honours_a_concurrent_policy_disable`, `operator_and_agent_credentials_are_not_interchangeable` and `query_parameters_and_headers_never_select_identity` each passed. The job's end-to-end step (demo across restart, CLI, MCP, Python SDK live) and the OpenAPI diff passed |
| Dependencies and secrets (CI `licenses / advisories / secrets`) | `cargo deny check advisories licenses bans sources --all-features` (cargo-deny 0.22.2): advisories, bans, licenses and sources **ok**; two warnings for unused license allowances (`BSD-2-Clause`, `OpenSSL`). gitleaks over the full history: 237 commits scanned, **no leaks found** |
| Result | No unresolved critical or high finding within the reviewed scope, and executed evidence for the key boundaries (above). The controls support a bounded, self-hosted staging pilot under the restrictions at the end of this section; this is not a production-readiness claim |
| Local (Windows 11, `stable-x86_64-pc-windows-gnu`, rustc 1.100.1, Python 3.12.10, Node 26.13.0; no PostgreSQL) | `cargo fmt --all -- --check` pass; `cargo clippy --workspace --all-targets -- -D warnings` pass; `cargo test --workspace` **193 passed, 0 failed, 135 ignored** (DB tests, 4 of them new) in 38 suites; `python -m unittest discover -s sdk/python/tests` 37 run, 0 failed, 3 skipped (live tests); TypeScript SDK lint, typecheck, 39 unit tests and `check:generated` pass; Studio lint, typecheck, 20 tests (4 new), build and bundle check pass. Red checks on the code before each fix: the Studio session tests (4/4 failed), the MCP cache test (failed), the JWKS address test (the new addresses were allowed). No route or wire type changed, so the OpenAPI document is unchanged |
| Not run locally | DB tests (no PostgreSQL on this machine), `cargo deny`, gitleaks (not installed): CI only (results above) |

### Method

Read the security-relevant code of every surface (auth middleware, OIDC, storage
authorization, SQL subset, change feed, lifecycle, snapshots, branches, MCP, Studio,
SDKs, migrations and grants, Helm), compared it with the stated contracts (AGENTS.md
invariants, SECURITY_MODEL.md, AUTHENTICATION.md, STUDIO.md), reused the existing
negative tests, and added tests only for uncovered risks and confirmed defects. Every
fixed defect has a regression test that **fails on the code before the fix** (run
locally for the unit and Studio tests; DB tests in CI). Hostile inputs and remote
providers were exercised with local stubs only (fetch stubs, a scripted local HTTP
server, synthetic tenants). No third-party infrastructure was probed and no paid AI
service was called.

### Surface matrix

| Surface | Identity source | Authorization rule | Data exposed | Negative tests (existing + new) | Gap found |
|---|---|---|---|---|---|
| `/v1` agent routes | API key hash lookup per request, or OIDC token via an admin-created binding (no cache) | Role + `can_read`/`can_modify`; unreadable 404, readable-not-modifiable 403 | Memories, versions, relations, facts | `security::authentication_required_and_validated`, `cross_tenant_isolation_via_api`, `role_and_visibility_enforcement`, `request_supplied_identity_is_rejected`; **new** `operator_and_agent_credentials_are_not_interchangeable`, `query_parameters_and_headers_never_select_identity` | Operator-token-as-agent and query-parameter identity were untested (now covered; no defect) |
| `/v1/admin/tenants` | Operator token (constant-time compare) | Operator only | New tenant + first admin key (once) | `authentication_required_and_validated`; **new** agent key on `/v1/admin` → 401 | — |
| Agent governance (create, update, keys, identity bindings) | API key | Tenant admin; last-admin and self-lockout rules under the admin lock | Agent metadata, key prefixes | `governance::*` (10 tests); **new** `governance_mutations_recheck_a_caller_disabled_or_demoted_after_authentication` | **P2-1** (fixed) |
| History, `as_of`, versions | API key | `can_read_version` (tenant-visible when recorded and now, unless owner/admin) | Earlier states | `security::history_*`, `making_a_memory_private_revokes_historical_access`, `regression::visibility_round_trip_*`, `adversarial::visibility_flips_*` | **P2-9** (successor id, documented) |
| Search, list, stats, audit | API key | Readability applied in SQL before `LIMIT`; counts per readable scope | Memories, aggregate counts, content-free audit | `security::*`, `integration::audit_log_records_writes_without_content`, `insights` suite | — |
| Context, graph, conflicts, consolidation, segments | API key | Readable candidates only; per-hop graph checks; content escaped as data | Compiled context | `intelligence` suite, `segments` suite, workflow §18 | — |
| SQL subset `/v1/query` | API key | Parser + allowlist, rewritten with bound values, tenant filter and REST read rules | Virtual tables | `query` suite (injection, allowlist, history rules) | — |
| Change feed (list + SSE) | API key, re-checked every 10 s on a stream | Per-event authorization at delivery; revocation hides earlier events | Content-free events | `events` suite; **new** Studio stream-401 tests | **P2-3** (Studio, fixed); SSE page note (documented) |
| Lifecycle | API key | Preview read-only; apply dry run unless asked; per-item re-check under row lock | Recommendations (content-free) | `lifecycle` suite; **new** `apply_waits_for_and_honours_a_concurrent_policy_disable` | **P2-4** (fixed) |
| Snapshots, branches, merge | API key | Re-open per call; `can_read_version` now; token-checked merge | Captured versions, overlays | `snapshots`, `branches` suites | — |
| OIDC / JWKS | Bound (issuer, subject) | Asymmetric algorithms only; operator-configured JWKS; SSRF guards | — | `oidc` suite, `persistora-auth` unit tests | **P2-6** (fixed) |
| MCP stdio / HTTP | Caller's key or token, forwarded to the API it fronts | The API re-authorizes every tool call; opt-ins for lifecycle apply and branch merge | Tool results | `persistora-mcp` unit tests, `tests/e2e/mcp_smoke.py` | **P2-5** (fixed), **P2-8** (documented restriction) |
| Studio | Agent key in React state only | Server-side; locks on idle and on any 401 | Whatever the agent may read | `xss.test.tsx`, **new** `session.test.tsx`, Playwright (CI) | **P2-2**, **P2-3** (fixed) |
| Database roles | Runtime role (DML only, no superuser, no BYPASSRLS) | RLS on tenant tables + explicit filters | — | `regression::database_role_privileges_are_least_privilege`, `security::runtime_role_cannot_bypass_or_alter_rls` | RLS-free tables and history privileges undocumented (now in SECURITY_MODEL §8) |
| Secrets, logs, manifests | — | Hash-only key storage; no secrets in audit; Secret references only | — | `governance_actions_are_audited_without_secrets`, bundle check, helm-unittest, gitleaks (CI) | **P2-7** (hardening) |

### Findings

Severity is for a self-hosted staging pilot. No critical or high finding was found in
the reviewed scope.

| ID | Severity | Finding | Status |
|---|---|---|---|
| P2-1 | Medium | Four governance mutations (`create_agent`, `rotate_api_key`, `create_agent_identity`, `revoke_agent_identity`) did not re-check the caller under the admin lock, contrary to SECURITY_MODEL §2. An admin key whose agent was disabled or demoted after the request authenticated could still complete them, for example create a new admin agent and keep access. Prerequisite: an admin key in flight while it is being disabled or demoted. | **Fixed**: `lock_admins` first in all four (`persistora-storage/src/identity.rs`); DB regression test in `tests/security/governance.rs` (B disabled, C demoted, six mutations each → 403, nothing changed, no success audit) |
| P2-2 | Medium | Studio: rotating the signed-in agent's own keys revoked the session key; the follow-up refetch got 401 and locked the session, unmounting the dialog that held the only copy of the new key. A sole admin could lose every usable key for the tenant. | **Fixed**: lock at once and show the new key once on the lock screen ("Sign in with the new key"); React state only, discarded when used or dismissed (`studio/src/lib/session.tsx`, `screens/Agents.tsx`, `screens/SignIn.tsx`, `components/OneTimeKey.tsx`). Tests in `studio/src/screens/session.test.tsx`: fail on the old code (key never shown), pass now |
| P2-3 | Low | Studio Event Monitor showed a 401 from the stream as an error instead of locking, contrary to STUDIO.md ("locks immediately on any 401"); cached data stayed on screen with a revoked key. | **Fixed** (`screens/EventMonitor.tsx`); tests for an HTTP 401 and an SSE `unauthorized` error: fail on the old code, pass now |
| P2-4 | Low | Lifecycle apply re-checked "policy enabled" without a lock on the policy row (AGENTS.md invariant 26 says "under the row lock"): a disable committed while an item was being applied did not stop it. | **Fixed**: `FOR SHARE` on the policy row for a real apply (`persistora-storage/src/lifecycle.rs`); DB test holds an uncommitted disable and asserts the apply waits for it, then skips with `policy_disabled` |
| P2-5 | Low | MCP OAuth mode cached a `429` from the API as an accepted credential for 30 s; the API's pre-authentication limiter answers `429` before checking the credential, so an invalid token could pass the pre-check (no `401` challenge; tool calls were still refused by the API). | **Fixed**: only a successful check is cached (`persistora-mcp/src/http.rs`); unit tests with a scripted local API: fails on the old code, passes now |
| P2-6 | Low | The JWKS SSRF filter let through IPv4 wrapped by 6to4 (`2002::/16`) and Teredo (`2001::/32`) and some special-purpose IPv6 blocks, although it states that wrapped IPv4 is refused. Prerequisite: control over DNS of the operator-configured JWKS host and a 6to4/Teredo route. | **Fixed** (`persistora-auth/src/oidc.rs`); unit test extended with 12 refused and 2 allowed addresses |
| P2-7 | Info | `PERSISTORA_EMBEDDING_URL` was printed by `--help` like a non-secret (an URL can carry credentials). | **Hardened**: `hide_env_values` |
| P2-8 | Medium (availability) | MCP over HTTP: the API sees all users of one adapter as one client address, so they share the pre-authentication failure budget; one client sending invalid keys makes the API answer `429` to the others for up to a minute. Without OAuth mode, `initialize` and `tools/list` answer any bearer (no data). | **Documented pilot restriction** (AUTHENTICATION.md, INTEGRATIONS.md, SECURITY_MODEL §8): one trust domain per adapter, loopback or private network only |
| P2-9 | Low | Supersession records `superseded by <id>`, and `409 already_superseded` names the successor: a reader of the superseded memory can learn the id (not the content) of a private successor the owner or an admin linked. | **Documented** (SECURITY_MODEL §8); changing it needs an API/format decision |
| P2-10 | Low | A streaming client can still receive the rest of one already-authorized, content-free page after its key is revoked (the key is re-checked between pages, every 10 s). | Documented here |
| P2-11 | Info | History is append-only by application code (the runtime role has UPDATE/DELETE on `memory_versions`); `audit_events` and `agent_identities` have no RLS. | **Documented** (SECURITY_MODEL §8) |
| P2-12 | Info | `persistora-client` (Rust) follows same-origin redirects; reqwest 0.13.5 drops `Authorization` on any change of host, port or scheme, so no credential leak. The SDKs refuse redirects. | No change |
| P2-13 | Info | Three statements key on globally unique ids already checked against the tenant in the same transaction, without an explicit `tenant_id` filter (`memories.rs` `snapshot()`, `rows.rs` `SNAPSHOT_SQL`, the snapshot item join); RLS applies. `delete_branch` does not re-open the snapshot (a snapshot with branches cannot be deleted). Four query structs ignore unknown parameters (new test: they never select identity). | Defense-in-depth deviations; no change in Phase 2 |
| P2-14 | Info | Playwright traces keep request headers on failure; in CI they hold throwaway credentials of a temporary server. | Documented (STUDIO.md) |

Hypotheses not confirmed (no evidence of impact, not tested further): approximate
counts from the shared HNSW index as a cross-tenant side channel; a `LIKE` pattern
ending in a backslash returning 500; the cost of a full pre-authentication map scan;
browser password managers offering to save the key field (`autocomplete="off"`,
`type=password`).

### Verified without findings

API keys are looked up by hash on every request (no cache); the operator token compare
is constant-time and the metrics token is compared by hash; no request body, query parameter or header selects a
tenant, agent or role; OIDC checks (asymmetric algorithms, issuer, audience, expiry,
binding) and JWKS fetching (pinned addresses, no redirects or proxies, size and time
limits, fail closed); the SQL subset (allowlist, bound values, per-table read rules);
per-event feed authorization; snapshot and branch re-checks and merge tokens; MCP tool
set and opt-ins; Studio keeps the key out of storage, URLs, logs and the bundle (lint,
bundle check, Playwright); manifests reference Secrets only.

Credential search: CI runs gitleaks over the full history (`fetch-depth: 0`). A local
search of all history for API-key-shaped strings (`cvx_` + 64 hex), private-key headers
and common cloud and GitHub token formats found one key-shaped string: a synthetic,
low-entropy fixture in `crates/persistora-cli/tests/legacy_env.rs` and
`crates/persistora-mcp/tests/legacy_env.rs` (used against a closed local port to prove
secrets are never printed), not an issued key. No real credential was found.

### Remaining limitations and pilot restrictions

- Documented limitations, unchanged by design: per-replica rate and pre-authentication
  limits, Studio signs in with an agent key (no SSO), coarse ACLs (private/tenant), no
  external audit sink, RLS trusts the runtime role's session setting.
- Pilot restrictions: MCP over HTTP only on loopback or a private network, one trust
  domain per adapter (P2-8); a gateway with global limits in front of anything reachable
  from untrusted networks; TLS at the ingress; least-privilege agents for routine Studio
  use.
- P2-9 needs a product decision (refuse a less visible successor, or redact the id).
- DB tests ran in CI only; no local PostgreSQL run.

## Phase 1: core product correctness (2026-12-05, PR #52, merged as `2606901`)

Scope: one bounded workflow on the supported stack (two agents record conflicting
structured facts about one synthetic customer; the tenant operator resolves the
conflict), plus readiness on an unsupported pgvector (D4). This is the verified
correctness of that workflow only, **not** a production-readiness claim. Base: `main` at
`65b3e12`. PR: [#52](https://github.com/Persistora-Labs/persistora-db/pull/52), merged by the
maintainer at 05:50Z as `2606901`, whose tree is identical to `04abcfe`'s.

| Item | Verified state |
|---|---|
| Code commits tested | `76a0272` (tree `b6b35c2`): `cdea369` D4 fix, `b2f87b9` segment-context fix, `76a0272` workflow test, on top of `952d3d8` (drill); then `04abcfe8646398de5008a09e9dbe8ae0d5b2796b` (tree `206dd0c5728ad2be23e4b3f0113a135b9f93b363`) = `76a0272` + `04abcfe` (workflow test fix) |
| D4 before the fix | CI [47482551697](https://github.com/Persistora-Labs/persistora-db/actions/runs/47482551697) on `952d3d8` (drill added, server unchanged): pgvector 0.7.4 → `migrate` exit 0, `schema-status` exit 0 with `"ready": true`, `/ready` **200**, approximate search **`[500, 500, 500]`**; 0.8.0 → `/ready` 200, search `[200, 200, 200]`. The drill job failed with 13 unmet expectations, as intended; the other 19 jobs passed |
| D4 after the fix | CI [47484768988](https://github.com/Persistora-Labs/persistora-db/actions/runs/47484768988) on `76a0272`, job `pgvector compatibility`: **passed** (26 expectations). pgvector 0.7.4 → `migrate` exit 0 and logs the remedy, `schema-status` **exit 1** with `"ready": false` and `pgvector.status: "unsupported"`, `/health` 200, `/ready` **503**, approximate search still `[500, 500, 500]` (the failure readiness now reports); 0.8.0 → `schema-status` exit 0, `/ready` 200, search `[200, 200, 200]`; no password or token in any output. Passed again in run [47485036628](https://github.com/Persistora-Labs/persistora-db/actions/runs/47485036628) on `04abcfe`. |
| Segment-context defect | `segment_context_of_a_memory_larger_than_the_budget_keeps_its_best_segments` failed on the unchanged code (the memory's only item omitted, `estimated_tokens: 512` at `max_tokens: 200`) and passes after `b2f87b9` |
| DB tests (CI `integration`, PostgreSQL 18 + pgvector 0.8.7, runtime role, no superuser) | Run [47484768988](https://github.com/Persistora-Labs/persistora-db/actions/runs/47484768988) on `76a0272`: 130 passed, **1 failed** in 20 suites. The failure was in the new workflow test (step 19 took B's refused `memory.supersede` audit row, outcome `denied`, instead of the successful one): a test bug, fixed in `04abcfe` without loosening it (exactly one successful supersede event, on m1, with `superseded_by`, `version` 3, `validity_ended`). Steps 1–18 and the per-memory audit and version counts had passed. Run [47485036628](https://github.com/Persistora-Labs/persistora-db/actions/runs/47485036628) on `04abcfe`: **131 passed, 0 failed, 0 ignored**, including `workflow::two_agents_conflict_operator_resolves_and_history_audit_and_restart_hold`; the job's end-to-end step (demo across restart, CLI, MCP, Python SDK live) and the OpenAPI diff passed. |
| Full CI on `04abcfe` | CI [47485036628](https://github.com/Persistora-Labs/persistora-db/actions/runs/47485036628): **20/20 jobs success** (fmt/clippy/unit, integration + e2e + OpenAPI diff, pgvector compatibility, release readiness drills, Kind e2e, quickstart, images and scans, SDKs, Studio, benchmarks and evaluations smoke). Release dry run [47485036414](https://github.com/Persistora-Labs/persistora-db/actions/runs/47485036414): **7/7 success** (including Kind e2e of the packaged chart) |
| `main` after the merge | `2606901` (tree identical to `04abcfe`): push CI [47485889056](https://github.com/Persistora-Labs/persistora-db/actions/runs/47485889056) **20/20 jobs success** |
| Local (Windows 11, `stable-x86_64-pc-windows-gnu`, rustc 1.100.1, Python 3.12.10, Node 26.13.0; no PostgreSQL) | `cargo fmt --all -- --check` pass; `cargo clippy --workspace --all-targets -- -D warnings` pass; `cargo test --workspace` **191 passed, 0 failed, 131 ignored** (DB tests) in 38 suites; `python -m unittest discover -s sdk/python/tests` pass; TypeScript SDK lint, typecheck, 39 unit tests and `check:generated` pass; Studio lint, typecheck, 16 tests, build and bundle check pass; `cargo run -p persistora-server -- openapi` regenerated (only the `/ready` summary changed) and `src/generated/openapi.ts` regenerated. Local PostgreSQL was **unavailable** (none on this machine; installing one was not permitted in this session), so DB tests, the workflow test and the drill ran in CI only |

### Acceptance matrix

Evidence is the test that proves the criterion; `workflow §n` is step n of
`tests/workflow/customer_conflict.rs` (one sequential DB test, synthetic data). Existing
tests were reused where they already prove a criterion; the workflow test adds the
end-to-end path and the two gaps (16, 17).

| # | Criterion | Evidence | Result on `04abcfe` (CI run 47485036628) |
|---|---|---|---|
| 1 | A supported installation reaches readiness; pgvector < 0.8.0 does not | `integration::health_ready_metrics_openapi` (pgvector status, `Store::ready`, `persistora_schema_ready 1`, `persistora_pgvector_supported 1`); drill `pgvector-compat.sh` (0.7.4 → 503 + remedy, 0.8.0 → 200); workflow §1 | **pass** |
| 2 | Agent A records a structured fact | workflow §2; `intelligence::conflicts_are_detected_on_structured_facts_only` | **pass** |
| 3 | Agent B retrieves the shared fact | workflow §3; `security::role_and_visibility_enforcement` | **pass** |
| 4 | B's conflicting value is detected on the structured fact; context reports it unresolved | workflow §4; `intelligence::conflicts_are_detected_on_structured_facts_only`, `conflict_detection_never_reveals_unreadable_memories` | **pass** |
| 5 | Free text is never compared as proof (400 without a fact; a contradicting free-text memory stays context, no conflict) | workflow §5, §9; MEMORY_INTELLIGENCE.md §6 | **pass** |
| 6 | The operator resolves through supersession in one transaction (version, `supersedes` edge, audit) | workflow §6; `intelligence::supersession_is_transactional_and_preserves_history` | **pass** |
| 7 | Only the owner or an admin modifies: readable-but-not-modifiable 403, unreadable 404 | workflow §7; `intelligence::only_authorized_agents_can_supersede` | **pass** |
| 8 | Current retrieval at valid time "now" returns only the resolved value | workflow §8; `intelligence::supersession_is_transactional_and_preserves_history` | **pass** |
| 9 | Compiled context holds the resolved state, no conflict, superseded memory not a candidate | workflow §9; `intelligence::context_compilation_is_authorized_current_and_within_budget` | **pass** |
| 10 | History keeps the earlier state (valid time, version list with actor and reason, transaction time) | workflow §10; `intelligence::supersession_is_transactional_and_preserves_history` | **pass** |
| 11 | History never restores revoked visibility | workflow §11; `security::making_a_memory_private_revokes_historical_access`, `history_does_not_disclose_versions_recorded_while_private`; `regression::visibility_round_trip_controls_every_historical_read_path` | **pass** |
| 12 | A private memory stays private to its owner (and admin) | workflow §12; `security::role_and_visibility_enforcement` | **pass** |
| 13 | Another tenant sees nothing (404) | workflow §7/§13; `regression::cross_tenant_history_is_unreachable` | **pass** |
| 14 | A stale `expected_version` is refused (409 `version_conflict`) and writes nothing | workflow §14; `intelligence::supersession_rejects_self_cycles_competitors_and_stale_versions` | **pass** |
| 15 | Replays and retries are idempotent (same memory; supersede retry `already_applied`, no new rows) | workflow §2, §6, §20; `integration::idempotency_and_dedup`; `correctness::concurrent_idempotent_creates_yield_exactly_one_memory` | **pass** |
| 16 | A memory longer than the budget is omitted with `token_budget`, never truncated | **gap before Phase 1** (core unit test `packing_respects_the_budget_and_never_truncates_content` only): workflow §16 | **pass** |
| 17 | Segment context returns the evidence within the same approximate budget | **gap and defect**: new core unit tests `segment_context_of_a_memory_larger_than_the_budget_keeps_its_best_segments`, `segment_excerpts_drop_overlapping_segments_that_cannot_merge` (local: pass); workflow §16–17 | **pass** |
| 18 | Content is data in every format (no forged lines, delimiter or system role) | workflow §18; `intelligence::context_formats_keep_memory_content_as_data`, `context_framing_holds_in_every_format_against_forged_structure` | **pass** |
| 19 | Every mutation writes exactly one version and one content-free audit event; replays, retries and refusals write neither | workflow §19; `integration::audit_log_records_writes_without_content` | **pass** |
| 20 | Committed state survives a server restart | workflow §20; `integration::state_persists_across_server_restart` | **pass** |

### Defects fixed

- **D4 (P2): unsupported pgvector passed readiness.** `persistora-storage::pgvector_compat`
  reads `pg_extension.extversion` (bound SQL), parses `MAJOR.MINOR[.PATCH]` numerically
  (ASCII digits, `u32`, fail closed; never a string comparison), and for a supported
  version checks `pg_settings` for `hnsw.iterative_scan` after a `vector` literal loads
  the library. `/ready` requires schema **and** pgvector; `schema-status` adds a
  `pgvector` object and exits 1; `migrate`/`serve` log the remedy (versions only, no
  connection details); new gauge `persistora_pgvector_supported`. Migrations, checksums,
  the superuser refusal and `PERSISTORA_AUTO_MIGRATE` semantics are unchanged. Unit
  tests: 9 in `pgvector_compat.rs`.
- **Segment context dropped all evidence of a memory longer than the budget.** Spans
  merge best first, only while the excerpt fits `max_tokens` on its own (same
  accounting as `pack`); an overlapping span that cannot merge is dropped (no repeated
  text), a touching one stays a separate excerpt. ADR 0010 amended; API reference
  updated.

### Remaining limitations

- Search without `filters.valid_at` does not filter validity, so a plain search still
  returns a superseded memory (with `valid_to` set). This is documented behaviour,
  asserted as such in workflow §8; callers wanting the current state pass `valid_at`
  or use context compilation.
- Free-text contradictions are not detected (by design: structured facts only).
- The pgvector check reads the catalog version, then probes the loaded library. If the library was upgraded but `ALTER EXTENSION vector UPDATE` was not run, readiness fails closed and the remedy names that command. There is no Prometheus alert on
  `persistora_pgvector_supported` yet: pods stay unready, but `PersistoraSchemaNotReady` watches the schema gauge only.
- DB tests, the workflow test and the drill ran in CI only; no local PostgreSQL run.
- Compose, the Kind demo database, `scripts/test.sh` and the release drills pin pgvector
  0.8.7. The CNPG example (`deploy/kubernetes/cnpg-cluster.yaml`, schema-checked but not
  installed in CI) uses the pgvector bundled in CNPG's `standard` image, whose version is
  not checked; if it is older than 0.8.0, `/ready` now stays 503 with the remedy.
- One synthetic workflow on one tenant; no load, scale, upgrade or multi-replica claim.

## Pre-release E2E audit (2026-12-04 evening, branch `fix/pre-release-e2e-validation`)

Full report: [E2E_TEST_REPORT_2026-12-04.md](E2E_TEST_REPORT_2026-12-04.md), PR [#51](https://github.com/Persistora-Labs/persistora-db/pull/51). Decision:
**CONDITIONAL GO** for `168b6ce` (no P0/P1). Evidence:

| Item | Verified state |
|---|---|
| RC `168b6ce` CI rerun | [47415355545](https://github.com/Persistora-Labs/persistora-db/actions/runs/47415355545) attempt 2: **18/18**; release dry run [47415892210](https://github.com/Persistora-Labs/persistora-db/actions/runs/47415892210) attempt 2: **7/7** |
| Local (Windows, PG 16 + pgvector 0.6.2) | unit 180/180; DB tests 121/130, the 9 failures all need pgvector ≥ 0.8 (`hnsw.iterative_scan`), which CI has; e2e.sh, MCP 3/3, Python 36, TS 39 + 7 live, demos 9/9, flagship, integrations 16 + 3 |
| Studio Playwright (Edge, real server) | 26/26 incl. new `responsive.spec.ts` |
| Defects fixed in the PR | D1 Studio phone layout (P2), D2 `cd PERSISTORA` in QUICKSTART and use-case README (P2), D3 website `/api/` phone layout (P3) |
| Open | D4 no startup check for pgvector < 0.8 (P2; fixed on `main` by PR #52, see Phase 1 above); D5 e2e.sh MCP step on Windows (P3); environments lack required reviewers; semantic evals run [47461143817](https://github.com/Persistora-Labs/persistora-db/actions/runs/47461143817) pending |

## Phase 13: post-release work (2026-12-04, branch `phase13/combined`, not merged)

Handover: [POST_RELEASE_HANDOVER_2026-12.md](POST_RELEASE_HANDOVER_2026-12.md). The release
candidate stays `168b6ce`; nothing here is tagged or published.

| Item | Verified state |
|---|---|
| `main` `31fe48a` push CI | [47422327701](https://github.com/Persistora-Labs/persistora-db/actions/runs/47422327701) **failed**: flaky `segment_excerpts_merge_overlaps_and_never_repeat_text` (UUIDv7 ids can contain the asserted digits); fix: `fix/flaky-segment-excerpt-test`, 300 local runs 0 failures |
| Framework integrations (`integrations/python`) | 16 unit tests pass locally with the pinned frameworks; three examples passed against a real server in `live clients` of CI run [47425510559](https://github.com/Persistora-Labs/persistora-db/actions/runs/47425510559) |
| Customer demos (5) | all passed against a real server in `live clients` of CI run [47426174301](https://github.com/Persistora-Labs/persistora-db/actions/runs/47426174301); outputs in `examples/use-cases/expected/` |
| Scale A/A noise, `31fe48a` | [47427722412](https://github.com/Persistora-Labs/persistora-db/actions/runs/47427722412): QPS 705.8 → 686.5 (−2.7%) on identical binaries |
| Async read-audit commit | [47427728195](https://github.com/Persistora-Labs/persistora-db/actions/runs/47427728195): QPS 464.0 → 489.4 (+5.5%), p50 −3…−5%, recall unchanged; opt-in only |
| Filtered `auto` anomaly | not reproduced at `31fe48a` (gate passed in both runs) |
| Answer quality on LoCoMo/LongMemEval | **not measured** (retrieval only) |

## Post-transfer verification and v0.4.0-alpha.1 readiness (2026-12-04, PR #41 and the launch-materials PR)

Summary and maintainer steps: [FINAL_STATUS_2026-12-05.md](FINAL_STATUS_2026-12-05.md).

| Item | Verified state |
|---|---|
| Repository | `Persistora-Labs/persistora-db`, id `1480315911` unchanged; `scripts/verify-transfer.sh` → `transfer verified` |
| Cancelled `main` CI 47402509200 (`915f342`) | caused by the transfer (5 in-flight jobs cancelled 12 s after it); re-dispatched |
| `main` `915f342` re-run | CI [47404121108](https://github.com/Persistora-Labs/persistora-db/actions/runs/47404121108) 17/18: `licenses / advisories / secrets` **failed** (gitleaks-action needs a paid license for organizations); release dry run [47404126518](https://github.com/Persistora-Labs/persistora-db/actions/runs/47404126518) **7/7** |
| PR [#41](https://github.com/Persistora-Labs/persistora-db/pull/41) head `6dbcb77` (gitleaks CLI, case-correct signing/publishing guards, version 0.4.0-alpha.1) | CI [47406211721](https://github.com/Persistora-Labs/persistora-db/actions/runs/47406211721) **18/18**; release dry run [47406211687](https://github.com/Persistora-Labs/persistora-db/actions/runs/47406211687) **7/7**; website build [47406211736](https://github.com/Persistora-Labs/persistora-db/actions/runs/47406211736) success |
| `main` after #41 | `2db1b0b` (merged by the maintainer 19:35Z); push CI [47409897288](https://github.com/Persistora-Labs/persistora-db/actions/runs/47409897288) **18/18 success**; release dry run on it: [47412976801](https://github.com/Persistora-Labs/persistora-db/actions/runs/47412976801) **7/7 success** |
| **Release candidate** (merge of #42) | `168b6ce984654fea58bfd3fc2d6c406f2621d08e`: push CI [47415355545](https://github.com/Persistora-Labs/persistora-db/actions/runs/47415355545) **18/18**, release dry run [47415892210](https://github.com/Persistora-Labs/persistora-db/actions/runs/47415892210) **7/7**, check-versions `0.4.0-alpha.1`, website deployed from it; pre-flight fails only on environment reviewers (`release`, `github-pages`) and the missing `pypi`/`npm` environments |
| Website | Pages enabled by the maintainer; deployed from `915f342` (run 47405288289); `https://persistora-labs.github.io/persistora-db/` → HTTP 200; stale (0.3.0-alpha.1) until redeployed after the launch-materials PR |
| Environments | `release` (tag `v*`) and `github-pages` (branch `main`) exist **without required reviewers**; `pypi`, `npm` missing; the release pre-flight fails closed until fixed |
| Tags, releases, packages | none |

Local evidence on the PR #41 tree (Windows, `stable-x86_64-pc-windows-gnu`, no Docker or
PostgreSQL): `bash scripts/test.sh quick` **passed** (fmt, clippy `-D warnings`, 180 Rust
tests passed / 0 failed / 130 DB tests ignored in 37 suites, Python SDK 36 OK with 3 live
tests skipped, flagship example 14 OK); `scripts/check-versions.sh` → `0.4.0-alpha.1`;
`cargo run -p persistora-server -- openapi` matches `docs/api/openapi.json`. Website
`npm ci && npm run build`: pass, 21 pages, `check-site.mjs` clean.

## Repository migration and alpha preparation (2026-12-04; branch `chore/repository-migration-prep`)

Read [FINAL_STATUS_2026-12-05.md](FINAL_STATUS_2026-12-05.md) first. State verified
through the GitHub API on 2026-12-04:

| Item | Verified state |
|---|---|
| Repository | still `vsakati6691/COGNIVEX`, id `1480315911`; **not transferred** |
| Organization `persistora-labs` | **does not exist** (`gh api users/persistora-labs` → 404) |
| `main` | `20fd39a` (PR #39 merged after #37 and #38); CI [47388900205](https://github.com/vsakati6691/COGNIVEX/actions/runs/47388900205) **18/18 success** |
| Rebrand PR head `e7b9bfc` | CI [47384201253](https://github.com/vsakati6691/COGNIVEX/actions/runs/47384201253) 18/18, release dry run [47384201366](https://github.com/vsakati6691/COGNIVEX/actions/runs/47384201366) 7/7, scale benchmarks [47384201237](https://github.com/vsakati6691/COGNIVEX/actions/runs/47384201237) success, website [47384201337](https://github.com/vsakati6691/COGNIVEX/actions/runs/47384201337) success; semantic evaluations [47384201257](https://github.com/vsakati6691/COGNIVEX/actions/runs/47384201257) still running at the time of writing |
| Website build on `main` | [47388900361](https://github.com/vsakati6691/COGNIVEX/actions/runs/47388900361) success (build only; Pages is not enabled, nothing deployed) |
| Tags, releases, packages, environments | none |
| Phase 10 on `main` | writable branches (#37) and OIDC (#38) are on `main`. Two later local commits, ADR 0017 (`fdc590c`) and the flagship planner's branch what-if (`4968658`), never reached `main`; they are preserved on `phase10/unmerged-local-commits` (pre-rebrand names; port them in their own PR) |

Changes on this branch: README transfer note and released/experimental split;
REBRANDING.md (actual merge order, recorded baseline, Compose volume migration §3.1,
GitHub App access, evidence-based release paths §5); website "Experimental (v0.4)"
status for features that were wrongly listed as planned; `scripts/verify-transfer.sh`
(read-only transfer check); `scripts/ci/release-scope.sh` (fails if a candidate adds API
paths or migrations over the baseline); `scripts/quickstart.sh` refuses to start next to a
pre-rebrand `cognivex_pgdata` volume (CI job `quickstart` proves it);
`publish-packages.yml` refuses to publish outside `persistora-labs/persistora-db`.
Local evidence: [TEST_REPORT.md §13](TEST_REPORT.md#13-repository-migration-addendum-2026-12-04).

## Rebrand to Persistora DB (2026-12-04; branch `chore/persistora-rebranding`, one PR)

Cut from `main` at `cd9658e` (includes Phase 10, PR #38). Details: [REBRANDING.md](REBRANDING.md).
Nothing has been transferred, tagged or published, and the website is not deployed.

Local evidence (Windows, stable-x86_64-pc-windows-gnu, no Docker or PostgreSQL), 2026-12-04:

| Check | Result |
|---|---|
| `cargo fmt --all -- --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| `cargo test --workspace` | 180 passed, 0 failed, 130 ignored (DB tests) in 37 suites |
| Legacy env compat: `persistora-core` compat unit tests + `crates/persistora-{cli,server,mcp}/tests/legacy_env.rs` (real binaries) | 6 + 9 pass |
| `cargo run -p persistora-server -- openapi` vs `docs/api/openapi.json`; `npm run check:generated` | identical |
| Python SDK `unittest` (includes the `cognivex` alias tests) | 36 pass, 3 skipped (live) |
| Flagship example offline tests | 14 pass |
| TypeScript SDK lint, typecheck, unit tests (includes the `Cognivex*` alias test) | pass, 39 tests |
| TypeScript SDK `pack:check` | `publint` and `npm pack` pass. `pack-smoke.mjs` fails locally only because Git Bash `tar` reads `C:` as a remote host; CI runs it on Linux |
| Studio lint, typecheck, tests, build, bundle check | pass, 16 tests |
| Website build + `check-site.mjs` | pass, 21 pages under `/persistora-db/`, canonical `https://persistora-labs.github.io/persistora-db/` |
| `scripts/check-versions.sh` | `0.3.0-alpha.1` everywhere |

CI only (not run locally): PostgreSQL integration and security tests, e2e, Compose
quickstart (including the new legacy `.env` check), images (amd64/arm64), Studio image
smoke (including `COGNIVEX_API_UPSTREAM`), Helm unittest/lint, Kind e2e, release drills
(including the v0.2 → new upgrade), deny/gitleaks, benchmarks, and the release dry run.
See the PR's checks for those results.

## Where `main` is (reconciled 2026-12-02)

| PR | Content | Merged as | CI of record |
|---|---|---|---|
| [#1](https://github.com/Persistora-Labs/persistora-db/pull/1) | v0.1 bootstrap | merge on `main` | [46917779365](https://github.com/Persistora-Labs/persistora-db/actions/runs/46917779365) (push to `main`): pass |
| [#2](https://github.com/Persistora-Labs/persistora-db/pull/2) | v0.2 Kubernetes / security / performance hardening | `de75741` | [46947020738](https://github.com/Persistora-Labs/persistora-db/actions/runs/46947020738): pass |
| [#3](https://github.com/Persistora-Labs/persistora-db/pull/3) | Release dry run + CI guard fixes | `a22988a` | CI [46967970770](https://github.com/Persistora-Labs/persistora-db/actions/runs/46967970770): pass; **release dry run [46949932671](https://github.com/Persistora-Labs/persistora-db/actions/runs/46949932671) at `c672301`: pass** (native amd64/arm64 builds + smoke, SBOM, CVE gate, digest pin, `helm package`, Kind e2e of the packaged chart) |
| [#5](https://github.com/Persistora-Labs/persistora-db/pull/5) | Release readiness: mixed-version fact history (P1), backup role, release drills, version sync | `cf1aec4` | push to `main` [47001159494](https://github.com/Persistora-Labs/persistora-db/actions/runs/47001159494): pass |
| [#6](https://github.com/Persistora-Labs/persistora-db/pull/6) | TypeScript SDK | `c79fbc8` | (merged with #7) |
| [#7](https://github.com/Persistora-Labs/persistora-db/pull/7) | Studio, quickstart, developer experience | `02cbec7` | push to `main` [47002554279](https://github.com/Persistora-Labs/persistora-db/actions/runs/47002554279): pass |
| [#4](https://github.com/Persistora-Labs/persistora-db/pull/4) | v0.3 memory intelligence | `1ce3f22` | [46970575183](https://github.com/Persistora-Labs/persistora-db/actions/runs/46970575183) (push to `main`): **all 9 jobs pass** (fmt/clippy/unit, DB integration incl. 11 intelligence tests, deny/gitleaks, amd64 image/SBOM/scan, arm64 image, TLS feature, helm, benchmark smoke, Kind e2e) |

| [#8](https://github.com/Persistora-Labs/persistora-db/pull/8) | Public alpha release integration (Studio image, packaged-chart Kind + browser tests, release checklist) | `398f89c` | PR head `5b7a58a`: all jobs pass |
| [#9](https://github.com/Persistora-Labs/persistora-db/pull/9) | Adaptive retrieval, conflict candidates, context formats | `a376629` | PR head `1a1b729`: all jobs pass |
| [#11](https://github.com/Persistora-Labs/persistora-db/pull/11) | Competitive analysis §9, business docs | `68b7671` | push to `main` [47028940164](https://github.com/Persistora-Labs/persistora-db/actions/runs/47028940164) |
| [#29](https://github.com/Persistora-Labs/persistora-db/pull/29) | Phase 7 (one combined PR) | `79906f0` | push to `main` [47199393798](https://github.com/Persistora-Labs/persistora-db/actions/runs/47199393798): pass |
| [#10](https://github.com/Persistora-Labs/persistora-db/pull/10), [#12](https://github.com/Persistora-Labs/persistora-db/pull/12) | Evaluations; consolidation proposals | merged into `perf/adaptive-retrieval` (`4782b9f`, `3f09b2b`) **after** #9 had merged that branch, so **not on `main` at `68b7671`**. Landed on `main` by the stabilization PR [#13](https://github.com/Persistora-Labs/persistora-db/pull/13) | see [TEST_REPORT.md](TEST_REPORT.md) |

`main` was at `68b7671` (PRs #1–#12 merged on GitHub; #10 and #12 stranded on
`perf/adaptive-retrieval`, see above) when the stabilization PR #13 started. Its
verification results are in [TEST_REPORT.md](TEST_REPORT.md). The branch names in older
sections below (`feat/v0.3-memory-intelligence`, `ci/release-dry-run`, `fix/alpha-release-readiness`,
"in progress") are historical: those PRs are merged. Nothing is
tagged; `0.2.0-alpha.1` was never released and the next tag proposed to the maintainer is
`v0.3.0-alpha.1`.

## Phase 9 — snapshots, MCP tools, flagship example, export (2026-12-03; one combined PR)

Baseline: `main` at `f938229` (PR #33, Phase 8). CI is green there:
[47257193118](https://github.com/Persistora-Labs/persistora-db/actions/runs/47257193118), all
jobs including Kind e2e. PRs #30–#32 are ancestors of `main`. Nothing is tagged. The
`v0.3.0-alpha.1` decision (recommended `79906f0`) is in RELEASE_CHECKLIST §0.

All Phase 9 work lands as one PR, [#36](https://github.com/Persistora-Labs/persistora-db/pull/36),
from `phase9/combined`. The step PRs exist for CI and review only.

| Piece | Branch (PR) | Evidence |
|---|---|---|
| Read-only memory snapshots (ADR 0015) | `feat/branchable-memory` (#34) | CI [47261714397](https://github.com/Persistora-Labs/persistora-db/actions/runs/47261714397) all jobs pass, including 6 snapshot DB tests. Release dry run [47261714364](https://github.com/Persistora-Labs/persistora-db/actions/runs/47261714364) passes. The first run, [47260638636](https://github.com/Persistora-Labs/persistora-db/actions/runs/47260638636), failed 2 snapshot tests that wrongly assumed keyword-only search; the assertions were fixed in `1865adf` (hybrid search ranks other captured items) |
| MCP tools (14) over existing capabilities | `feat/mcp-enterprise-integration` (#35) | CI [47261735343](https://github.com/Persistora-Labs/persistora-db/actions/runs/47261735343) 18/18. MCP smoke over stdio and HTTP drives batch, query, events, snapshot create/search/diff and the refused non-dry-run apply |
| Flagship five-agent platform | `feat/agent-platform` | First combined run [47263385414](https://github.com/Persistora-Labs/persistora-db/actions/runs/47263385414): every outcome matched except `transcript_segmented` (the default budget packed 7 short turns into 1 segment). Fixed with `max_tokens: 32` in `b56c1ff`, and passes in the combined run below |
| JSONL export, CLI `memory export` | `feat/data-import-export` | Same combined run, `integration` job: 121 DB tests pass, 0 fail. e2e "export/import round trip: ok (5 memories)": a second import creates 0, and the re-export equals the original |
| CLI snapshot commands, roadmap | `feat/cli-snapshots` | e2e "cli snapshots: ok" in the combined run below |

Local (Windows, no PostgreSQL): `bash scripts/test.sh quick` passes (fmt, clippy
`-D warnings`, 142+ Rust unit and property tests, Python SDK 31 passed and 3 skipped,
flagship decision tests 14). TypeScript SDK: 36 tests pass.

**Combined PR at `880a16b`:** CI
[47264853793](https://github.com/Persistora-Labs/persistora-db/actions/runs/47264853793) 18/18,
and release dry run
[47264853697](https://github.com/Persistora-Labs/persistora-db/actions/runs/47264853697) 7/7.

- `integration`: 121 DB tests, 0 failed. e2e lines: "export/import round trip: ok
  (5 memories)", "cli snapshots: ok", and MCP smoke over stdio and Streamable HTTP.
- `live clients`: the flagship prints "transcript in 5 turn segments" and "every
  outcome matches EXPECTED".
- Later commits on the branch are docs-only.

### Guarantees and limits

- **Snapshots** store references to immutable versions, captured in one MVCC
  statement. Items are authorized per read (`can_read_version`), so a snapshot never
  restores access. Purge removes memories from every snapshot. Quotas are serialized
  per tenant. The runtime role cannot rewrite snapshots. Writable branches are designed
  but **not implemented**.
- **MCP:** no raw SQL, purge, admin or snapshot-delete tools. `lifecycle_apply` is a dry
  run unless the operator sets `PERSISTORA_MCP_ALLOW_LIFECYCLE_APPLY=true` **and** the
  call passes `dry_run: false`. OAuth/JWT for remote MCP is **not implemented**.
- **Export** writes current versions only (no history, relations, segments or
  embeddings).
- Not done this phase: Studio snapshot views, knowledge extraction, retrieval
  experiments, read-throughput and history-storage work, enterprise operations. No new
  benchmarks or evaluations were run beyond the CI smoke jobs.

## Phase 8 — SQL interface, change feed, lifecycle, Studio (2026-12-03; one combined PR)

Baseline: `main` at `79906f0` (Phase 7, PR #29). CI there passed:
[47199393798](https://github.com/Persistora-Labs/persistora-db/actions/runs/47199393798). The
`v0.3.0-alpha.1` candidate is unchanged by this phase: nothing is tagged or published,
and Phase 8 is v0.4 development on `phase8/combined`.

All Phase 8 work is one PR from `phase8/combined`, with a merge commit per piece. The
per-piece draft PRs were used for CI only and are superseded by it.

| Piece | Branch (draft PR) | CI at the piece's head |
|---|---|---|
| Studio for Phase 7 (import, segments, retrieval diagnostics, consolidation) | `feat/studio-phase7` (#30) | [47200905756](https://github.com/Persistora-Labs/persistora-db/actions/runs/47200905756) 18/18 |
| `POST /v1/query`: parsed, allowlisted SQL read interface (ADR 0012) | `feat/sql-query-interface` (#31) | [47208937406](https://github.com/Persistora-Labs/persistora-db/actions/runs/47208937406) 18/18 (105 DB tests incl. 6 query tests); release dry run [47208937303](https://github.com/Persistora-Labs/persistora-db/actions/runs/47208937303) 7/7 |
| Transactional change feed `GET /v1/events` + SSE (ADR 0013) | `feat/memory-change-streams` (#32) | [47208860037](https://github.com/Persistora-Labs/persistora-db/actions/runs/47208860037) 18/18 (105 DB tests incl. 6 event tests; Playwright `events.spec`; two-agent demo); release dry run [47208860200](https://github.com/Persistora-Labs/persistora-db/actions/runs/47208860200) 7/7 |
| Memory lifecycle: policies, preview, apply (ADR 0014) | `feat/autonomous-memory-lifecycle` (no draft PR: built on `phase8/combined` after the SQL and event milestones passed; CI on the combined PR) | see "Combined PR" below |

Order followed the brief: lifecycle work started only after the SQL and event DB
tests had passed in CI (runs above).

### What each piece guarantees (tested)

- **SQL interface.** Its own lexer and recursive-descent parser (`persistora-core::query`, no new dependency) plus an allowlist: one `SELECT` over
  virtual tables, rewritten into bound, tenant-filtered SQL. User SQL is never sent
  to PostgreSQL. It applies the REST read rules, including `can_read_version` for
  history and revocation. It is read-only with row, time and size limits. It is not
  PostgreSQL wire-compatible. Tests: refused statements and injection attempts change
  nothing; history follows revocation; pagination is total and stable.
- **Change feed.**
  - *Atomic:* events are written by triggers in the mutating transaction, so rollbacks
    are never seen; binaries that predate the feed emit events too.
  - *Commit-order safe:* reads return `txid < snapshot xmin`, ordered by
    `(txid, seq)`. Tests: a held-open transaction is never skipped; 8 concurrent
    writers are delivered exactly once, in order.
  - *Authorization and content:* events are content-free and authorized per event
    when delivered, so a revoked memory's history disappears.
  - *Retention:* deletes a prefix; old cursors get 410.
  - *SSE:* resume, backpressure, a stream cap, key re-validation every 10 s.
- **Lifecycle.**
  - *Policies:* admin-managed tenant configuration (403 for others, 404 across
    tenants).
  - *Preview:* read-only, single-snapshot and deterministic; one reason per criterion;
    content-free; sees only readable memories and marks `can_apply`.
  - *Apply:* a dry run unless `dry_run: false`. It re-checks each item under its row
    lock (readable, modifiable, expected version, still matching, policy enabled). It
    writes version, audit and event atomically.
  - *Server-side automation:* none, by design (invariant 22).
  - *Tests:* 4 DB tests, unit and property tests of `evaluate`, Playwright
    `lifecycle.spec`, and `examples/use-cases/lifecycle_janitor.py` in CI.

### Defects found and fixed during the phase

| Severity | Defect | Fix |
|---|---|---|
| P2 | Event retention test assumed no concurrent transaction, which made it flaky under the shared CI database | Retry loop around prune; cursors checked against the recorded horizon |
| P2 | A cursor from before a logical restore (new cluster, lower transaction ids) would have waited forever | Cursor `txid` above the snapshot `xmax` → 410 `cursor_expired`; restore runbook truncates the feed (tested) |
| P3 | `events.stream` opened with `after=now` was not read-audited | Audited like other opens |
| P3 | SQL DB test fixture produced a single segment, so the "several segments" assertion could not hold | Longer fixture |
| P3 | Python SDK lifecycle paths: `urllib.parse.quote` leaves `/` unescaped (found by a new unit test) | `safe=""` for the new path segments. The same pattern in older memory/agent paths only receives server-generated UUIDs; left as is and noted |

### Local verification on the combined tree

- Passed: `cargo fmt --check`; `cargo clippy --workspace --all-targets -D warnings`;
  `cargo test --workspace` without the DB crate (core 103, including the new lifecycle
  tests); Python SDK (30 tests, 3 live-only skipped); TypeScript SDK (lint, types,
  35 tests); Studio (lint, types, 15 tests, build and bundle check); OpenAPI
  regenerated and in sync.
- DB tests, Playwright and the demos need PostgreSQL + pgvector, which this Windows
  workstation does not have (no Docker), so they are verified in CI only.
- The workstation's disk filled up during linking (`ld` exit 1 with 84 KB free). That
  was an environment failure, not a code defect; space was freed from `target/`.

### Combined PR

CI of the combined head is recorded in the PR and below once it has run. Until then,
nothing in this section claims that the combined tree passes CI.

### Not done in Phase 8 (lower priority in the brief)

- **Snapshots.** Point-in-time restore of memory sets must never restore access that
  was revoked later; design not started.
- **Retrieval and performance:** no ≥30% improvement was attempted or claimed.
- **Dedup across agents** (never across tenants).
- **OIDC and MCP auth.** Remote MCP stays disabled by default; API keys are unchanged.
- **K8s operations** additions.
- **The flagship `examples/persistora-agent-platform/`.**
- **Native engine gate.** The Phase 7 feasibility note stands: stay on PostgreSQL.
- **Events:** MCP tools for the feed, and LISTEN/NOTIFY wake-ups. **Lifecycle:** MCP
  tools, a preview cursor, and access tracking (so "unused" means "unchanged").

## Phase 7 — performance, ingestion, segmentation, MCP over HTTP (2026-12-03; one combined PR)

Baseline: `main` at `6c22a22` (PR #22). CI there passed:
[47117851672](https://github.com/Persistora-Labs/persistora-db/actions/runs/47117851672). Release
dry run [47114628982](https://github.com/Persistora-Labs/persistora-db/actions/runs/47114628982)
passed on `8682697` (same tree).

All Phase 7 work is delivered as one PR from `phase7/combined`, with a merge commit per
piece. The per-piece draft PRs #23–#28 were used for CI only and are superseded by it.

| Piece | Branch (draft PR) | CI at the piece's head |
|---|---|---|
| Filtered `auto` latency fix | `perf/adaptive-search-optimization` (#23) | 18/18 |
| `POST /v1/memories/batch` | `feat/batch-ingestion` (#24) | [47123111245](https://github.com/Persistora-Labs/persistora-db/actions/runs/47123111245) 18/18 |
| Memory segmentation (ADR 0010) | `feat/memory-segmentation` (#25) | [47127794151](https://github.com/Persistora-Labs/persistora-db/actions/runs/47127794151) 18/18, 97 DB tests (7 segment tests) |
| One-round-trip snapshot reads; opt-in async commit of read-audit transactions | `perf/concurrent-reads` (#26) | [47132666894](https://github.com/Persistora-Labs/persistora-db/actions/runs/47132666894) pass |
| Semantic evaluation profile (local open-weights model) | `eval/semantic-profile` (#27) | [47133016516](https://github.com/Persistora-Labs/persistora-db/actions/runs/47133016516) pass |
| MCP Streamable HTTP (ADR 0011) | `feat/mcp-streamable-http` (#28) | [47134569889](https://github.com/Persistora-Labs/persistora-db/actions/runs/47134569889) pass |

### Defect found in the benchmark harness (P2, fixed in the combined PR)

The scale workflow's baseline-vs-candidate mode was added this phase. It built the
baseline server in the workspace target dir from a second checkout. Cargo then judged the
candidate build fresh: it finished in 0.09–0.14 s in every run, and the "candidate"
binary *was* the baseline binary. As a result:

- Every Phase 7 baseline-vs-candidate scale run measured one build twice: runs
  [47120857344](https://github.com/Persistora-Labs/persistora-db/actions/runs/47120857344),
  [47132588666](https://github.com/Persistora-Labs/persistora-db/actions/runs/47132588666),
  [47132653324](https://github.com/Persistora-Labs/persistora-db/actions/runs/47132653324) and
  [47132667361](https://github.com/Persistora-Labs/persistora-db/actions/runs/47132667361).
- The "FAIL" verdicts on #23 measured `main`'s code.
- The "no gain" verdict on #26's opt-in async commit measured #23's code.
- The gate's failure was also lost in `| tee`, because the step had no `pipefail`.

The fix:

- The baseline now builds in its own target dir.
- The job fails if the two binaries are identical while their sources differ.
- The gate step sets `pipefail`.

These runs are still useful as **A/A runs**: the same binary, measured twice on one
runner. Between the two passes:

| Measure | Spread between passes of the same binary |
|---|---|
| writes/s | up to 11% |
| Concurrent QPS | up to 2% |
| Single latency cell p50 | −29% to +99% |

Across runners, the same binary's concurrent QPS ranged from 464 to 674. A single-cell
or cross-run difference of that size is noise.

### Filtered `auto` latency (G4): what is measured

**Cause (measured).** auto_explain logged 585 candidate-estimate statements over 30 ms in
run 47132588666. Every one used a sequential scan whose filter still held `$1…$6`, which
is a cached generic plan. With `diagnose_plans.py` on the loaded data, the estimate took
49–51 ms with a forced generic plan and 0.7–1.0 ms with a forced custom plan.

**Fix (#23).** Every search transaction sets `plan_cache_mode = force_custom_plan`. A DB
test checks `pg_prepared_statements` for generic plans.

The tables below take the binary that each A/A run really measured. Data: 100K
clustered, 384-d, admin reader, `agent_ids` filter, p50 ms.

| Binary | Run | filtered `exact` | filtered `auto` | auto − exact |
|---|---|---|---|---|
| `main` 6c22a22 | 47120857344 | 7.12 / 7.57 | 64.30 / 65.09 | 57.2 / 57.5 |
| `main` 6c22a22 | 47132588666 | 4.69 / 4.33 | 53.06 / 55.32 | 48.4 / 51.0 |
| #23 52f60b0 | 47132653324 | 4.41 / 4.58 | 5.51 / 5.25 | 1.10 / 0.67 |
| #23 52f60b0 | 47132667361 | 4.59 / 4.60 | 5.66 / 5.79 | 1.07 / 1.19 |

| Binary | Mean excess of `auto` over `exact` |
|---|---|
| `main` | 53.5 ms |
| #23 | 1.0 ms |

That is a **98% reduction** against the ≥80% target. Recall@k was 1.0 for both strategies
in every run. These are cross-run figures: each binary ran on a different runner. The
combined PR's scale run applies the gate within one binary (auto p50 ≤ 1.5 × exact p50 +
2 ms). On that run (PR #29, run
[47143912245](https://github.com/Persistora-Labs/persistora-db/actions/runs/47143912245), merge
commit `d985829`), filtered `auto` was 11.26 ms against `exact` 10.34 ms p50, an excess
of 0.9 ms. Recall was 1.0, and the gate **passes**. That runner was slower overall
(`all/exact` 171 ms).

### Batch ingestion (#24)

Measured as a CI smoke on a shared runner (BENCHMARKS.md §5): 20,000 records per mode,
8 client threads, every row verified in all three tables.

| Batch size | Speedup without keys | Speedup with idempotency keys and dedup |
|---|---|---|
| 10 | 2.88× | 4.15× |
| 50 | 3.32× | 6.33× |
| 100 | 3.28× | 7.30× |
| 500 | 3.60× | 5.62× |

The ≥2× target is met. Batches of 500 with keys are slower than batches of 100. This was
not investigated, so 50–100 is the recommended size.

### Concurrent reads (#26): +4% by default, +9% with the opt-in; target not met

**Default change.** A read transaction now sets up REPEATABLE READ, tenant, timeout, plan
mode and `now()` in one statement. Before, this took two or three round trips.

**Opt-in setting.** `PERSISTORA_READ_AUDIT_ASYNC_COMMIT=true` (default false) commits
read-audit-only transactions with `synchronous_commit = off`:

- Reads stay audited. A crash can lose the last few hundred ms of *read* audit rows.
- Writes are unaffected.
- A DB test asserts both properties.

**Measurement.** Each run compares `fd8b06c` (the combined branch) with `27447ec`
(#23–#25, same migrations) on one runner: 100K clustered records, 8 concurrent clients,
read audit on. The two binaries were verified to differ.

| Run | Candidate settings | Concurrent QPS | writes/s | filtered `auto` p50 | `all/auto` p50 |
|---|---|---|---|---|---|
| [47143894806](https://github.com/Persistora-Labs/persistora-db/actions/runs/47143894806) | defaults | 453.0 → 471.9 (**+4.2%**) | −1.1% | 12.51 → 11.90 ms | 5.98 → 5.71 ms |
| [47143910042](https://github.com/Persistora-Labs/persistora-db/actions/runs/47143910042) | `PERSISTORA_READ_AUDIT_ASYNC_COMMIT=true` | 669.4 → 729.1 (**+8.9%**) | −0.4% | 8.36 → 7.89 ms | 4.33 → 3.88 ms |

The A/A runs above show the same binary varying about 2% in QPS. The +4.2% with defaults
is therefore only just above noise, and the +8.9% with the opt-in is a real but modest
gain. The **+30–50% target is not met**.

The remaining cost per read is fixed per request: an API-key lookup and an audit insert
(each about 0.08 ms of execution in `pg_stat_statements`, one call per request), JSON encoding of full
memories, and HTTP. Neither change touches those. Profiling them is the next step,
before any further change; caching key lookups across requests needs a revocation
design.

### Segmentation (#25), MCP over HTTP (#28), semantic evaluations (#27)

- **Segmentation.** Opt-in `sentence`, `paragraph` or `turn` segments are derived rows.
  They are readable only through their parent, so they inherit its access and lifecycle.
  Segment retrieval and excerpt context are covered by 7 DB tests. The additive migration
  is `20261206000001`.
- **MCP over HTTP.** `persistora-mcp --http ADDR` serves stateless Streamable HTTP
  (`POST /mcp`) with these protections:
  - each request's own bearer key;
  - an Origin allow-list;
  - loopback only unless `PERSISTORA_MCP_ALLOW_NON_LOOPBACK=true`;
  - 4 MiB body limit.
  It is covered by 3 router tests and an HTTP leg in `tests/e2e/mcp_smoke.py`.
- **Semantic evaluations.** LoCoMo and LongMemEval-S (30 questions, `turn:256:0`
  segments) run with no provider and with `nomic-embed-text:v1.5` served by a pinned
  Ollama container (digest `0a109f422b47`, 768-d), on the same runner. Workflow
  [47133016318](https://github.com/Persistora-Labs/persistora-db/actions/runs/47133016318) on
  `7d929db` (the #27 branch), pass:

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

  - The local model raises LoCoMo recall@10 by +0.067 (default search) and context
    coverage by +0.09. The 0.75 target is **not met**: the best measured figures are
    0.675 recall@10 and 0.693 context coverage.
  - LongMemEval-S coverage is above 0 only with segments. Retrieval finds every
    evidence session (recall 1.0), but those sessions do not fit the 1,000-token budget
    whole and context never truncates a memory; segments let it pack excerpts.
  - With the model, segment context coverage falls (0.567 → 0.433) while answer-turn
    coverage rises (0.250 → 0.283). 30 questions is a small sample; neither change is
    a basis for new defaults yet.
  - Reproduced on this PR's head `6639cd2` ([47154381712](https://github.com/Persistora-Labs/persistora-db/actions/runs/47154381712)): every recall and coverage figure is
    identical; MRR@10 and mean context tokens differ in the fourth decimal.
- **Labelling correction.** The CI `evaluations` job sets no embedding provider. The
  Phase 5/6 LoCoMo figures (0.588 / 0.649) are keyword + filter retrieval, not "hash
  embedder" as first recorded. The labels are corrected throughout.

### Not done in Phase 7

- Lifecycle features.
- Studio views for segments and batches.
- Concurrent-read QPS target: +4.2% / +8.9% measured, against +30–50%.
- LoCoMo 0.75: best measured 0.675 recall@10 and 0.693 context coverage with the local
  model (see the semantic evaluations above).

The EKS example already existed (`charts/persistora-db/examples/values-eks.yaml`,
`docs/deployment/EKS.md`), so no AWS resources were provisioned. Analyses written this
phase: STORAGE_EFFICIENCY.md and NATIVE_ENGINE_FEASIBILITY.md (stay on PostgreSQL).

## Phase 6 — retrieval quality and public alpha launch (2026-12-03; #14–#16 merged, #17–#21 combined in one PR)

Baseline: `main` at `d2bd008` (PR #13). Every merged PR head (#1–#13) is an ancestor of
`origin/main` (`git merge-base --is-ancestor`), so no PR is stranded again. `main` CI
[47034643128](https://github.com/Persistora-Labs/persistora-db/actions/runs/47034643128): pass.
Each Phase 6 PR branches from `d2bd008`. The maintainer merged #14 (`35c09b8`), #15
(`1b16d99`) and #16 (`d9956b1`). #17–#21 are combined into one branch,
`phase6/alpha-launch-combined`, with a merge commit per PR. Their content is not on `main` until that PR is merged.

| PR | Branch | Content | Head | CI of record |
|---|---|---|---|---|
| [#14](https://github.com/Persistora-Labs/persistora-db/pull/14) | `fix/final-alpha-readiness` | Fail-closed release pre-flight (`scripts/ci/release-preflight.sh`), chart provenance attestation and `gh attestation verify`, npm publish guards, rewritten RELEASE_CHECKLIST / RELEASE_PROCESS | `9c3d480` | CI [47036788208](https://github.com/Persistora-Labs/persistora-db/actions/runs/47036788208) 18/18; release dry run [47036788177](https://github.com/Persistora-Labs/persistora-db/actions/runs/47036788177) 7/7; SDK publish dry run [47036800509](https://github.com/Persistora-Labs/persistora-db/actions/runs/47036800509) |
| [#15](https://github.com/Persistora-Labs/persistora-db/pull/15) | `feat/use-case-demos` | Three offline demos with synthetic data: customer support, DevOps/SRE, multi-agent enterprise. They run in the `live clients` job, including a server restart between the write and verify phases | `b652248` | [47039067184](https://github.com/Persistora-Labs/persistora-db/actions/runs/47039067184) 18/18 |
| [#16](https://github.com/Persistora-Labs/persistora-db/pull/16) | `perf/retrieval-quality-v2` | Opt-in `keyword_ranking: bm25` (statistics over readable memories only), `selection: utility` and `format: compact` for context, an A/B evaluation harness with dev/held-out splits and LongMemEval in CI. **Defaults unchanged** | `1f36369` | [47044268000](https://github.com/Persistora-Labs/persistora-db/actions/runs/47044268000) 18/18 |
| [#17](https://github.com/Persistora-Labs/persistora-db/pull/17) | `docs/alpha-launch-kit` | 12-slide deck, 3-minute demo script, overviews, comparison, design-partner onboarding, distribution and registry drafts, issue forms and PR template (nothing posted) | `671865b` | [47038163286](https://github.com/Persistora-Labs/persistora-db/actions/runs/47038163286) 18/18 |
| [#18](https://github.com/Persistora-Labs/persistora-db/pull/18) | `feat/cognivex-website` | Astro + Starlight site (21 pages), GitHub Pages workflow that builds on PRs and deploys only on manual `workflow_dispatch` to the `github-pages` environment (**not deployed**) | `5318f50` | CI [47038284287](https://github.com/Persistora-Labs/persistora-db/actions/runs/47038284287) 18/18; website build [47038284412](https://github.com/Persistora-Labs/persistora-db/actions/runs/47038284412) |
| [#19](https://github.com/Persistora-Labs/persistora-db/pull/19) | `perf/scale-benchmarks` | 100K scale harness for Persistora vs plain pgvector vs Qdrant on one runner (new workflow `benchmarks-scale.yml`; `ci.yml` job names unchanged); results in `docs/benchmarks/SCALE_RESULTS.md` | `7f851ff` | CI at `c991f66` [47044379135](https://github.com/Persistora-Labs/persistora-db/actions/runs/47044379135) 18/18 (`7f851ff`, which only adds the second run's results, was still running); scale runs [47038585451](https://github.com/Persistora-Labs/persistora-db/actions/runs/47038585451) and repeat [47044379391](https://github.com/Persistora-Labs/persistora-db/actions/runs/47044379391) |
| [#20](https://github.com/Persistora-Labs/persistora-db/pull/20) | `test/security-gaps` | Adversarial tests: Studio stored XSS, DB interruption, concurrent visibility changes, revocation during operations, consolidation authorization, context framing in every format, selective vector search across tenants | `56daf68` | [47042496119](https://github.com/Persistora-Labs/persistora-db/actions/runs/47042496119) 18/18 (81 DB tests, 12/12 Playwright) |
| this PR | `docs/phase6-status` | Status documents for Phase 6 | — | docs only |

**Retrieval and context (PR #16, run 47044268000; no embedding provider — keyword + filters, not the hash embedder as first recorded; shared runner, smoke).**
LoCoMo has 1,982 questions. The dev split is the first half of the conversations; held-out is the second half.

| Config | Recall@10 (dev / held-out) | MRR@10 | nDCG@10 | Search p50 ms | Context coverage @1000 tokens |
|---|---|---|---|---|---|
| baseline (`cover_density`, `rank`, `text`) | 0.588 (0.591 / 0.586) | 0.430 | 0.455 | 4.9 | 0.603 |
| `bm25` search | **0.649** (0.648 / 0.650) | **0.489** | **0.512** | 6.4 | — |
| `utility` + `compact` + `bm25` context | — | — | — | — | **0.686** (0.685 / 0.686) |

- **Synthetic context fixture (400 tokens):**
  - The baseline packs 2/3 required facts.
  - `compact`, `utility_compact` and `utility_compact_bm25` pack **3/3 at 356 tokens** with 0 outdated and 0 duplicates. Strict CI now requires 3/3 for them.
  - The default floor stays 2. No label or case changed.
- **LongMemEval-S (50 questions):**
  - BM25 recall@10 is 1.0 and MRR 0.957, against 0.98 and 0.798 for the default.
  - Context coverage is 0 for every strategy, because sessions exceed 1,000 tokens and memories are never truncated.
- **Unchanged by any strategy:**
  - access: 127 checks, 0 unauthorized disclosures;
  - temporal: 16/16;
  - conflicts: the same P/R/F1.
- **Decision: keep the defaults for the alpha.** The LoCoMo recall@10 target of 0.75 is **not reached** (best 0.650).

**Defects found and fixed in Phase 6.** Each has a regression test, and all are on draft branches.
- **BM25 latency** (PR #16, found by its own A/B run [47036931004](https://github.com/Persistora-Labs/persistora-db/actions/runs/47036931004)): p50 was 216 ms because the tsquery sat in a CTE. The query text is now parsed first and the tsquery and lexemes are bound as parameters. p50 is 6.4 ms.
- **P3: a terminated database backend returned 500** (PR #20). It now returns 503.
- **P3: Unicode line breaks in memory content were not escaped** (PR #20). VT, FF, FS, GS and RS in text/compact, and U+0085, U+2028 and U+2029 in JSON, are now escaped. Test: `context_framing_escapes_every_unicode_line_break`.

**Found and not fixed.**
- **Filtered `auto` search at 100K** took 58 ms p50 on the exact path, against 4.3 ms for `exact` on the same filter (PR #19, SCALE_RESULTS.md). It reproduced on a second runner: 39.8 ms against 6.3 ms. Cause not yet diagnosed. The likely suspect is the bounded candidate-estimate query, which runs before the exact scan for every filtered request. Results are correct; this is a P2 latency issue.
- **Revocation semantics:** an API key is checked once per request, before its transaction starts. A request already in flight finishes after revocation (PR #20 documents and tests this).

**Scale (PR #19, run 47038585451).** Shared runner, not authoritative; 100,000 records, 384-d, clustered data, mean of 3 repeats.

| Metric | Persistora | Plain pgvector | Qdrant |
|---|---|---|---|
| Writes/s | 582 | 1297 | 1328 |
| Approximate top-10 p50 / p99 ms | 4.27 / 9.55 | 1.37 / 1.65 | 1.15 / 1.30 |
| Recall@10 | 0.9905 | 0.9907 | 0.9998 |
| QPS with 8 clients | 518 | 1990 | 1992 |
| Disk | 726 MiB | 394 MiB | 330–933 MiB |

Persistora is slower or larger on these metrics. Measured contributors to disk:
- `memory_versions`: 206 MiB;
- `audit_events`: 69 MiB;
- each update adds about 5.3 KB of history and audit.

The per-layer latency split (HTTP, auth, RLS, audit, ranking) has not been measured. Persistora makes no "faster" claim.

**Release readiness: NO-GO until the maintainer actions in [RELEASE_CHECKLIST.md](RELEASE_CHECKLIST.md) (PR #14) are done.** The dry runs pass. Still missing:
- the `release`, `pypi` and `npm` environments with reviewers;
- the PyPI pending publisher;
- the npm `@persistora-labs` org and its first manual publish;
- merging #14, then running the pre-flight on the exact `main` commit.

## Phase 5 — performance, intelligence, evaluations (2026-12-03)

All five PRs are merged on GitHub; #10 and #12 reach `main` through PR #13 (see the
table above). Each row names the CI evidence for the PR head at the time.

| PR | Content | Evidence |
|---|---|---|
| [#8](https://github.com/Persistora-Labs/persistora-db/pull/8) `fix/public-alpha-release` → `main` | Studio released with the server (image, chart default off), Studio Playwright suite run against the Kind deployment, SDK publish workflow (manual, dry run by default), maintainer release checklist | Head `5b7a58a`: all jobs pass, incl. Kind e2e with Studio browser tests (after fixing a stale API port-forward in `k8s-e2e.sh`) |
| [#9](https://github.com/Persistora-Labs/persistora-db/pull/9) `perf/adaptive-retrieval` → `main` | Adaptive vector retrieval (`auto`/`exact`/`approximate`, diagnostics, threshold 2000 from CI evidence), conflict candidates per validity class (no newest-500 limit), context formats `text`/`json`/`messages` with content escaping, token estimators, OpenAI-compatible embedder tests, safer integration recipes, dedup-before-budget fix | DB tests: `tests/integration/retrieval.rs` 7/7 and the intelligence suite pass in CI (run 47012602837 includes this branch via #12) |
| [#10](https://github.com/Persistora-Labs/persistora-db/pull/10) `feat/memory-evaluations` → #9 | Labelled synthetic evaluations (conflicts, temporal, access, context), retrieval-only LoCoMo/LongMemEval harness (datasets downloaded at run time, never vendored), Qdrant comparison smoke, warm-up and ANALYZE before timing | See "Evaluation results" below |
| [#11](https://github.com/Persistora-Labs/persistora-db/pull/11) `docs/competitive-launch` → `main` | COMPETITIVE_ANALYSIS §9 (sourced, dated 2026-12-02), `docs/business/*` drafts with no figures, 3-minute demo tracks | Docs only; terminal demo not yet rehearsed against a live server |
| [#12](https://github.com/Persistora-Labs/persistora-db/pull/12) `feat/consolidation-proposals` → #9 | Read-only consolidation proposals (`POST /v1/memories/consolidation`) | CI run [47012602837](https://github.com/Persistora-Labs/persistora-db/actions/runs/47012602837): `consolidation_proposes_duplicates_without_writing_or_widening_access` passes (16/16 intelligence DB tests) |

Defects found in Phase 5 and fixed (each with a regression test):

- **Context compile dropped content** (on `main` since v0.3): with `deduplicate`, a
  higher-ranked copy omitted for the budget suppressed a later identical copy that fit.
  Found by the synthetic context evaluation (PR #10), fixed in PR #9.
- **Memory content could forge structure in compiled context** (text lines, JSON
  items, the `</memories>` delimiter). Fixed by escaping in every format (PR #9).
- **`token_estimator` wire names** did not match the documented ones (unreleased; PR #9).
- **Conflict detection compared only the newest 500 statements** (PR #9).
- **Kind e2e**: a stale API port-forward after the Studio install rolled the API pods,
  and a wrong JSON path for the memory id (PR #8).

Found and fixed in the stabilization PR #13 ([TEST_REPORT.md](TEST_REPORT.md)):

- **P1: PRs #10 and #12 were not on `main`** (merged into a base branch that had
  already been merged). Landed by merging `perf/adaptive-retrieval` into `main`.
- **P2: context deduplication kept a later re-import instead of the original
  statement** (identical copies tie; the newer won the tie-break). The earliest copy
  `(valid_from, created_at, id)` is now kept, at the best copy's position.
- **P2: Kind e2e race after `helm rollback`**: `helm test` reached a terminating pod.
- **Tried and reverted:** dividing the keyword rank by memory length packed all three
  context facts but lowered LoCoMo recall@10 from 0.588 to 0.386. The context floor
  stays 2 (BENCHMARKS.md §5).

Evaluation results (synthetic, hand-labelled fixtures, deterministic, no LLM; one fresh
tenant per evaluation; CI run [47014668602](https://github.com/Persistora-Labs/persistora-db/actions/runs/47014668602)).
These measure the rules on curated cases, not real-world memory quality:

| Evaluation | Result |
|---|---|
| Conflicts, 16 well-formed cases | accuracy 1.0; precision/recall 1.0 for contradiction (7), duplicate (3), temporal change (4), none (2) |
| Conflicts, 4 cases labelled as known limitations (synonyms, aliases, multi-valued attributes, free text) | accuracy 0.0, as expected (MEMORY_INTELLIGENCE.md §6). All 20 cases: accuracy 0.8 |
| Temporal point-in-time answers | 16/16 correct |
| Access control (5 callers, 77 checks over every read surface and vector strategy, plus another tenant) | 0 leaks |
| Context at 400 tokens | **2 of 3 required facts packed**; nothing outdated or duplicated packed. **No token savings** against plain concatenation of search results (371 vs 237 approximate tokens): per-line metadata and the untrusted-data header cost more than they save here. Recorded as a known limitation with a floor (benchmarks/evaluations/README.md) |
| LoCoMo retrieval-only (1,982 questions, offline lexical `hash` embedder + keyword, no LLM; run [47016302750](https://github.com/Persistora-Labs/persistora-db/actions/runs/47016302750)) | recall@10 0.588, hit@10 0.644, 1,000-token context evidence coverage 0.603; categories 1 and 3 about 0.3. **Not comparable** with published QA scores (BENCHMARKS.md §5). The same run re-confirmed the synthetic results above with `--strict` passing |

Benchmarks: [BENCHMARKS.md](BENCHMARKS.md) §5. Runs on shared CI runners are smoke tests.
The default exact-search threshold (2000) is based on run 47007386550. The first
Persistora-vs-Qdrant smoke (run 47010965927) is recorded with its caveats: it predates the
warm-up and ANALYZE steps.

Not done in Phase 5: 100K/1M runs on documented hardware, soak and mixed read/write
workloads, Mem0/Zep/Graphiti runs (BENCHMARKS.md §3d explains why), a freshness or decay
heuristic, lifecycle policies with dry-run, typed Python response models, LangGraph and
Ollama runs in CI (recipes only; the OpenAI-compatible embedding protocol is unit-tested
against a stub).

## Phase 4 — release readiness (branch `fix/alpha-release-readiness`, from `1ce3f22`)

Independent review of v0.3 (tenant isolation, temporal correctness, concurrent
supersession, graph traversal, token budgets, deletion/retention, migration
compatibility, API/SDK consistency):

| # | Sev | Finding | Status |
|---|---|---|---|
| R1 | **P1** | Mixed-version rollout: v0.2 pods write `memory_versions` with a pre-v0.3 column list, so their versions of fact-carrying memories record no fact (silent loss of structured-fact history; `as_of` reads lose the fact) | **Fixed**: migration `20261204000001_version_fact_guard` (BEFORE INSERT trigger + repair of current versions). DB test `v02_writers_cannot_drop_fact_history` replays the exact v0.2 SQL; drill 2 runs a real v0.2 binary next to v0.3 |
| R2 | P1 (ops) | Documented backup (`pg_dump` as owner) cannot work: FORCE RLS applies to the owner, which has no BYPASSRLS | **Fixed (docs + role)**: `deploy/sql/backup-role.sql`; drill 5 records what the owner dump does and restores the backup-role dump into a fresh cluster |
| R3 | P2 | `PATCH` could extend a superseded memory's validity past its successor (two contradictory facts current again) | **Fixed**: `409 superseded_validity`; covered in `supersession_is_transactional_and_preserves_history` |
| R4 | P3 | Graph edges silently capped at 1000 | **Fixed**: `truncated` set |
| R5 | — | Versions disagreed (Cargo/chart 0.2.0-alpha.1 while `main` is v0.3; Python SDK separate) | **Fixed**: all `0.3.0-alpha.1` (Python `0.3.0a1`), enforced by `scripts/check-versions.sh` in CI, dry run and release |

Reviewed with no defect found: tenant filters + RLS on every new statement; 404 for
unreadable endpoints in conflicts/supersede/relations/traversal (readability is checked
per hop inside SQL); supersession serialization (per-tenant advisory lock, row locks in
id order, unique one-successor index, cycle check in the same transaction); token
accounting (sum of per-line ceilings + newlines ≥ ceil(chars/4) of the whole context,
header fits the 16-token minimum); purge cascades relations and versions, soft delete
keeps both; the v0.3 migration is additive.

| Check | Where | Result |
|---|---|---|
| fmt, clippy `-D warnings`, unit tests, OpenAPI regenerated | Local, Windows 11 | Pass |
| All CI jobs at `fc6e8d0` (fmt/clippy/unit, DB integration, deny/gitleaks, amd64 image/SBOM/scan, arm64 image, TLS, helm, benchmark smoke, Kind e2e, release drills) | [run 46981212908](https://github.com/Persistora-Labs/persistora-db/actions/runs/46981212908) | **Pass** |
| DB tests in that run: **58/58** (correctness 8, governance 10, integration 11, intelligence 12, P1 regression 6, security 11), incl. `v02_writers_cannot_drop_fact_history` and the superseded-validity regression | run 46981212908 | **Pass** |
| Release drills 1–6 (`scripts/release-drills.sh`): (1) upgrade v0.2 `de75741` → this branch, migrations 4 → 6, 150 memories with histories and visibility, v0.3 features on old data; (2) a real v0.2 binary stays ready on the new schema and its writes keep fact history; (3) two replicas: OCC, idempotency, supersession, disable/revoke visible across replicas; (4) native HTTPS: trusted CA OK, no CA / wrong CA / host mismatch / plaintext rejected; (5) backup with the BYPASSRLS read-only role, restore into a fresh cluster: dump 0 s, restore 3 s, 136 KiB, counts and checksums of 8 tables equal, RLS still forced (the owner's `pg_dump` is refused by RLS, as documented); (6) PostgreSQL `verify-full`: 2 TLS connections, 0 plaintext; wrong CA (`UnknownIssuer`), host mismatch (`not valid for name`) and plaintext (`pg_hba … no encryption`) rejected, each with its cause asserted | [job 143822484633](https://github.com/Persistora-Labs/persistora-db/actions/runs/46981212908/job/143822484633) | **Pass** |
| Kind e2e incl. step 12b (migration NetworkPolicy) | [job 143822484586](https://github.com/Persistora-Labs/persistora-db/actions/runs/46981212908/job/143822484586) | **Pass** |
| Release dry run at 0.3.0-alpha.1: version checks, native amd64/arm64 builds, chart package, Kind e2e of the packaged chart (nothing pushed) | [run 46981212699](https://github.com/Persistora-Labs/persistora-db/actions/runs/46981212699) | **Pass** |

Drill sizes are small (150 memories, 136 KiB dump): they prove the procedures, not
their duration at production scale.

## Phase 4 — Studio and developer experience (PR #6 `feat/typescript-sdk`, PR #7 `feat/cognivex-studio`)

All 16 CI jobs pass on PR #7 at `fd38065` (run 46986133739). PR #7 is stacked on #6 and contains #5 (merged in to share the 0.3.0-alpha.1 version
alignment); merge order #5 → #6 → #7. Nothing is published or tagged.

| Check | Where | Result |
|---|---|---|
| TypeScript SDK: lint, types, generated types = OpenAPI, 24 unit tests, package (publint, tarball import), `npm audit`; live tests and example against a real server | PR #6 [run 46975566446](https://github.com/Persistora-Labs/persistora-db/actions/runs/46975566446) | **Pass** (all 11 jobs) |
| New read endpoints `GET /v1/memories`, `/v1/stats`, `/v1/audit`: 3 DB tests (pagination within readable set, counts never include unreadable records, audit tenant/agent-scoped and content-free) | `integration` job on PR #7 | **Pass** (run [46986133739](https://github.com/Persistora-Labs/persistora-db/actions/runs/46986133739) at `fd38065`; 61/61 DB tests in that run) |
| Studio: ESLint (storage/cookie/console bans), types, unit tests, build + bundle credential check, `npm audit` | `studio` job | **Pass** |
| Studio image: amd64 + arm64 build, uid 101, `--read-only --cap-drop ALL`, CSP and security headers, SPA fallback, API proxy, no keys or source maps, SBOM, grype (critical, fixed) | `studio-container` job | **Pass**; 32.4 MB; grype: no findings after `apk upgrade` (the newest base digest had a fixable critical CVE) |
| Playwright against the **Studio container** and a real server: key never in storage/cookies/DOM/URL/requests/console, same origin only, reload/lock/401 lock, revoked key locks the session, reader restrictions agree with the server, explorer CRUD + history + 404 after delete, dashboard = `/v1/stats`, search explanations, axe WCAG 2 A/AA on sign-in + 8 screens in light and dark, keyboard skip link, the 11-step demo | `live clients` job | **Pass** (11/11 tests, run [46986133739](https://github.com/Persistora-Labs/persistora-db/actions/runs/46986133739) at `fd38065`; screenshots: artifact `studio-e2e`, committed under `docs/images/studio/`) |
| Python SDK: 13 unit tests; 3 live tests incl. listing/stats/audit and reader isolation; package build, `twine check --strict`, wheel install + import | `check`, `live clients`, `python sdk package` jobs | **Pass** |
| Offline agent integration (`examples/integrations/offline_agent.py`): duplicate skipped, own memory superseded, cross-agent conflict left for review, answers "unsure" | `live clients` job | **Pass** |
| Five-minute quickstart from a clean checkout (generated secrets, `.env` mode 600, all services ready, seed, Studio serves and proxies `/v1`) | `quickstart` job | **Pass**: ready in 207 s and 214 s in two runs on GitHub-hosted runners, including image builds |
| Helm: Studio off by default, restricted pod, image tag/digest, Ingress TLS from an existing Secret, NetworkPolicy (DNS + API only), strict mode requires an explicit client list, API policy admits Studio; EKS example renders and validates (kubeconform 1.30/1.33) | `helm` job (8 helm-unittest cases) | **Pass** |
| Studio in the Kind e2e; Studio image in `release.yml` | — | **Not done** |
| Ollama / OpenAI-compatible provider, LangGraph | — | **Not tested** (recipes only, docs/INTEGRATIONS.md) |

Defects found by the new tests and fixed in PR #7: fixable critical CVE in the nginx
base image; UUIDv7 short ids identical for records created together ("Supersede
01a238cf with 01a238cf"); scrollable tables unreachable by keyboard (axe, serious); the
resolution confirmation vanished with the resolved conflict; "what is valid now" was truncated to whole seconds and answered with the superseded value for statements recorded under a second earlier; an order-dependent live
test; QUICKSTART claimed Compose was CI-tested when no job ran it.

Known Studio limitations: JS bundle 667 KB (213 KB gzip) in one chunk; `style-src
'unsafe-inline'` (React Flow); conflict scan reads the newest 500 fact memories; idle
lock is per tab; no Prometheus metrics in the browser by design.

## v0.3 — memory intelligence (branch `feat/v0.3-memory-intelligence`, from `main` at `de75741`)

| Check | Where | Result |
|---|---|---|
| fmt, clippy `-D warnings`, `cargo test --workspace` (incl. 11 new core unit tests for conflict rules and packing, MCP argument parsing), Python SDK (14 tests, 2 live skipped) | Local, Windows 11 (GNU toolchain) | Pass |
| All 9 CI jobs at `62d75e4` (feature + DB tests): fmt/clippy/unit, DB integration, cargo-deny/gitleaks, amd64 image/SBOM/scan, arm64 image, TLS, helm, benchmark smoke, Kind e2e | [run 46949372692](https://github.com/Persistora-Labs/persistora-db/actions/runs/46949372692) | **Pass** |
| DB tests in that run (**57/57**): correctness 8, governance 10, integration 11, security 11, P1 regression 6, **intelligence 11** (facts in history, conflicts only on facts, no unreadable leaks, transactional supersession + historical query, self/cycle/competitor/stale rejections, 403 for non-owners, 8-way concurrent supersession → exactly one winner, relationships authorized/idempotent/acyclic, per-hop traversal auth + purge cascade, context authorized/current/within budget, context reports contradictions); P1 regression now covers `memory_relations` privileges | run 46949372692 | **Pass** |
| e2e with the two-agent demo across a restart, CLI `context` smoke, MCP fact → conflict → supersede → context | CI on `92b7935` | Pending — see the PR's latest run |
| v0.2 → v0.3 upgrade on a populated database | — | **Not run** |
| Conflict precision/recall, temporal correctness, context token efficiency, 100K | — | **Not run** (no labeled dataset yet) |

Not done in v0.3 so far: consolidation proposals, confidence decay/freshness signals,
TypeScript SDK, server-side model-assisted extraction, evaluations above.

## 0. v0.2.0-alpha.1 — verification

| Check | Where | Result |
|---|---|---|
| fmt, clippy `-D warnings`, `cargo test --workspace` (42 unit/property tests), Python SDK (13 tests, 2 live skipped) | Local, Windows 11 (GNU toolchain) | Pass |
| Same, on Linux | CI [run 46922781068](https://github.com/Persistora-Labs/persistora-db/actions/runs/46922781068) at `cde11c4` | Pass |
| Database tests, PostgreSQL 18 + pgvector 0.8.7, separate owner/runtime roles: correctness 8, governance 7, integration 10, P1 regression 6, security 11 | CI run 46922781068 | **Pass 42/42** |
| e2e (demo across restart, CLI, MCP smoke, live SDK tests, graceful shutdown), OpenAPI drift | CI run 46922781068 | Pass |
| cargo-deny, gitleaks; container build, SBOM, critical-CVE scan | CI run 46922781068 | Pass |
| Benchmark, 2,000 records (smoke) | CI run 46922781068 | Pass; recall regression found, see §0b |
| CI at `45608dd` (all v0.2 commits) | [run 46928864379](https://github.com/Persistora-Labs/persistora-db/actions/runs/46928864379) | Pass: fmt/clippy/unit, DB integration, benchmark, TLS feature build/tests, native arm64 image. **Fail** (4, all fixed in `313234a`/`dea7fd8`, see §0d): yanked `pin-project-lite` (cargo-deny), `persistora-mcp --version` required an API key (image smoke), `helm lint` given an unsupported `--api-versions` flag, Kind e2e helper misread a missing `readyReplicas` as non-zero |
| Kind e2e at `45608dd` (superseded) | run 46928864379 | Steps 1–10 passed (install, helm test, hybrid search, app restart, DB restart, upgrade, schema metric, scale to 3); step 11 (DB outage) failed only in the helper above — pods became unready with 0 restarts as intended; steps 12–14 (NetworkPolicy probes, rollback, uninstall/reinstall) **not yet run** |
| **Fixes for the review of `45608dd` (§0d) — run of record** | [run 46934938827](https://github.com/Persistora-Labs/persistora-db/actions/runs/46934938827) at `c091146` | **Pass, all 9 jobs**: fmt/clippy/unit; DB integration (incl. new spoofing, concurrent pre-auth, concurrent last-admin tests); cargo-deny/gitleaks; amd64 image + `--version`/`--help` smoke, SBOM, critical-CVE scan; native arm64 image; TLS feature tests; helm lint/unittest/kubeconform/guardrails; 10K benchmarks + EXPLAIN + recall sweep; **Kind e2e steps 1–14** (install, helm test, app/DB restart, upgrade, schema metric, scale to 3, DB outage with 0 restarts, NetworkPolicy DB + API allow/deny, rollback to rev 2, uninstall keeping data, re-install) |
| Release dry run (native amd64/arm64 builds + smoke, SBOM, CVE gate, digest-pin, `helm package`, Kind e2e of the packaged chart) | `release-dry-run.yml`, [run 46949932671](https://github.com/Persistora-Labs/persistora-db/actions/runs/46949932671) at `c672301` | **Pass** |
| Release workflow (GHCR push, signing, attestations, anonymous pull) | Tag-triggered only | **Not run**: no release tag has been created (needs maintainer approval) |
| CI negative guards (`! cmd` under `set -e`) | `ci.yml` image smoke + chart guardrails | **Defect found 2026-12-02**: bash ignores `set -e` for negated commands, so "no shell in image", "schema rejects unknown keys" and "no secret literals rendered" could not fail the step. Rewritten as explicit `if …; then exit 1; fi` on `ci/release-dry-run`; earlier green runs did not actually enforce these three checks |
| Benchmarks at 100K / 1M, comparison with pgvector and Qdrant | — | **Not run** (see §0c) |

No local PostgreSQL, Docker, Helm or Kubernetes was available in the development
environment; everything database- or cluster-backed relies on CI.

## 0a. Audit findings (severity, status)

| # | Sev | Finding | Fix | Evidence |
|---|---|---|---|---|
| F1 | P1 | Search could compare a server-embedded query against memories of a *different* client-specified model; client embeddings without a model compared vectors across embedding spaces | Search embedding requires `embedding_model`; vector channel filters model (+ version) and dimension; server embeds only when the request's model matches | DB test `embedding_spaces_are_never_mixed` (pass, run 46922781068) |
| F2 | P1 (re-verify) | v0.1 P1 fixes (historical authorization, RLS bypass) needed real-PostgreSQL regression tests across every path | New suite `tests/security/p1_regression.rs`: visibility round trips on get/versions/`as_of` get/`as_of` search, cross-tenant history, purge vs. soft delete, role privileges, pooled tenant-context leakage, pool recovery | 6/6 pass (run 46922781068) |
| F3 | P2 | Runtime role could `DELETE` tenants (cascading), `DELETE`/`TRUNCATE` agents and keys, and write `_sqlx_migrations` | Migration `20261202000004_runtime_privileges.sql` | `database_role_privileges_are_least_privilege` (pass) |
| F4 | P2 | Search channels and row load used separate READ COMMITTED snapshots and per-statement clocks | REPEATABLE READ snapshot, one bound `now()`, bounded retry | `search_channels_and_rows_share_one_snapshot` (pass) |
| F5 | P2 | No API to list/disable agents or rotate/revoke keys (SQL only, unaudited) | Governance API, audited, self-lockout guard, key cap | `tests/security/governance.rs` 7/7 (pass) |
| F6 | P2 | No pre-authentication abuse protection | Per-IP failure limiter before key lookup/body parsing | `repeated_auth_failures_are_rejected_before_credential_lookup` (pass) |
| F7 | P2 | `/ready` counted migrations instead of comparing versions; no schema gate for rollouts | `schema_status()` (missing/failed/newer), `schema-status` command, chart init container | Unit + DB tests (pass); Kind e2e pending |
| F8 | P2 | Vector recall@10 dropped to 0.813 (min 0.5) after F4: binding `now()` instead of volatile `clock_timestamp()` lets the planner use HNSW, whose `ef_search` was only 50 | `hnsw.ef_search` configurable (`PERSISTORA_HNSW_EF_SEARCH`, default 100); exact re-sort of `relaxed_order` candidates; representative `clustered` benchmark + SQL recall sweep | EXPLAIN confirms HNSW is used (run 46928864379). Run 46933221800: SQL recall sweep on the `clustered` 10K workload = 1.0 at `ef_search` 40–400 (index plan confirmed); `uniform` 0.39–0.53 (worst case). HTTP numbers in that run reflected sequential scans; with `plan_cache_mode = force_custom_plan` (run 46934544664) HTTP `clustered` recall@10 = 1.0 at vector p50 4.49 ms, `uniform` 0.342 (matches the index) — BENCHMARKS.md §5 |
| F9 | P3 | `/metrics` only on the API port | Optional separate listener; chart always uses it | `metrics_can_be_moved_off_the_api_listener` (pass) |
| F10 | P3 | Embedding-provider failures during search silently ignored | Counted (`persistora_embedding_failures_total`), search degrades to other channels | Code review; covered indirectly |
| F11 | P3 | No readiness drain on shutdown (in-flight requests could hit terminating pods) | Draining flag, `PERSISTORA_SHUTDOWN_DELAY_SECS` | `readiness_fails_while_draining_but_liveness_holds` (pending CI) |
| F12 | P3 | Container: unpinned bases, shell present, no OCI revision, Compose without read-only FS | Digest pins + Dependabot, distroless, labels, read-only/cap-drop | Container job (pending CI for the new Dockerfile) |

No P0 findings.

## 0b. Benchmark evidence so far

CI benchmark at `cde11c4` (run 46922781068, shared runner, **not comparable**,
BENCHMARKS.md §5): 2,000 records, dim 384 — writes 545.6/s (p50 14.09 ms); vector search
p50 6.02 ms, **recall@10 mean 0.813, min 0.5**; hybrid p50 11.69 ms. The v0.1 run
(`92ea00e`) had recall 1.0, most likely from exact scans (F8). The CI job now runs
10,000 records and captures EXPLAIN (ANALYZE, BUFFERS) to confirm the plan.

## 0d. Review of `45608dd` (PR #2 comment, 2026-12-02) — triage

| Item | Sev | Status | Evidence / remaining |
|---|---|---|---|
| cargo-deny advisories | P1 | **Fixed** | Not an advisory: `error[yanked]` for `pin-project-lite 0.2.18`; updated to 0.2.19 (no exception added) |
| Docker smoke: `--version` needed credentials | P1 | **Fixed** | `persistora-mcp --version/--help` parse before reading env; CI now runs `--version` and `--help` for all three binaries in the read-only, cap-dropped image |
| `helm lint --api-versions` | P1 | **Fixed** | Lint with CRD-backed resources off; `helm template --api-versions` + kubeconform still render and validate them |
| Kind e2e `readyReplicas` | P1 | **Fixed** | Empty field → 0; a kubectl error prints a marker that can never equal a number (no masking). Run 46933221800: steps 1–11 pass incl. DB outage (pods unready, 0 restarts, recovered); step 12 failed in the probe itself (`pg_isready` without `-U` as a UID without passwd entry exits 3 "no attempt"; the denied probe passed vacuously) — fixed in `bff6fdf`, denied probe must now time out |
| Trusted proxy boundary | P1 | **Fixed** | Confirmed: any direct client could set the header. Now honored only from `PERSISTORA_TRUSTED_PROXIES` (required with the header; chart: `config.trustedProxies`, render fails without it); right-to-left walk skipping trusted hops. Unit tests (spoofing, chains, garbage, IPv4-mapped) + DB test `forwarded_header_from_untrusted_peer_cannot_evade_preauth_limit` (pending CI). EKS ALB config not executed on AWS |
| NetworkPolicy breadth, migration Jobs | P1 | **Fixed (chart)** | `networkPolicy.strict` refuses permissive peers (API, metrics, DNS, database); production examples use it with explicit peers. Migration pods get their own policy (no ingress; DNS + DB egress), created as a hook at weight −10 before the hook Job (−5). helm-unittest cases added (pending CI). Enforcement of the migration policy is not probed in Kind yet |
| PreAuthLimiter overshoot | P2 | **Fixed** | Confirmed (check and debit were separate). Atomic reservation with refund-on-drop permit; unit test with 32 concurrent threads admits exactly the budget; DB test `concurrent_failed_auth_cannot_overshoot_the_preauth_budget` (pending CI). Still per replica (documented) |
| Governance: losing every admin, in-flight semantics | P2 | **Fixed** | Confirmed race (two admins disabling/demoting/revoking each other). Admin rows locked in id order, usable admins recounted → `409 last_admin`; caller re-checked under lock (403). DB test `concurrent_admin_changes_never_remove_every_admin` (pending CI) |
| Schema readiness: checksums, newer schemas | P2 | **Fixed** | Readiness compares applied checksums (`modified`); newer migrations tolerated only by the expand/contract rule and refused when named `*_breaking_*` (`incompatible`). Unit tests for the classifier |
| Database TLS `verify-full` | P2 | Partly | Production examples already use `verify-full` + CA; local example states `disable` is demo-only. Real TLS connections / rejected certificates not tested |
| Upgrade test with distinct v0.1/v0.2 images, populated data | P2 | **Open** | Kind upgrades change config with one image (now stated in UPGRADES.md) |
| Re-validate historical auth, isolation, snapshots, … on latest SHA | P2 | **Done** | Full DB suite passed at `c091146` (run 46934938827) |
| Full Kind matrix (GitOps Job mode, external PG, concurrent reapers, …) | P2 | Partly | Steps 1–14 pass (run 46934938827); GitOps Job mode, external PostgreSQL and migration-policy enforcement not in the e2e |
| EKS validation | P2 | **Open** | No AWS resources (not authorized) |
| Automated backup/restore drill | P2 | **Open** | Documented only |
| 100K benchmarks, pgvector/Qdrant comparisons | — | **Open** | Needs dedicated hardware (§0c) |
| Recall ≥ 0.95 on a representative workload | — | **Met** (10K, CI smoke) | `clustered` 10K: recall@10 1.0 over HTTP (run 46934544664) and in SQL at `ef_search` 40–400; 100K not run; see F8 |
| Release integrity (multi-arch scan, protected env, packaged chart install) | — | **Open** | Workflow unexecuted; no tags (maintainer only) |

## 0c. Not done in this milestone (blockers)

- 100K/1M-record benchmarks and comparisons with plain pgvector SQL and Qdrant: need
  dedicated, documented hardware (shared CI runners are noisy and time-limited); no
  results are claimed.
- Release publication (GHCR image, Helm OCI chart): the workflow exists but runs only on a
  maintainer-pushed tag; nothing has been published. First publication also requires a
  maintainer to make the GHCR packages public.
- EKS: guide only; no AWS resources were created (no authorization to incur charges).
- CNPG cluster manifest: schema-validated only; failover and backup/restore not exercised.

## 1. v0.1 verification (historical)

| Check | Where | Result |
|---|---|---|
| `cargo fmt --all -- --check` | Local, Windows 11 (GNU toolchain) | Pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | Local, Windows | Pass |
| `cargo test --workspace` | Local, Windows | Pass: 35 unit/property tests; the 22 database integration tests compile but are `#[ignore]`d without a database |
| Python SDK unit tests (mocked HTTP) | Local, Windows | Pass: 9 tests |
| fmt, clippy, unit tests, Python SDK tests (Linux) | CI [run 46831718981](https://github.com/Persistora-Labs/persistora-db/actions/runs/46831718981) at `a4daed3` | Pass |
| cargo-deny (advisories, licenses, bans, sources), gitleaks | CI run 46831718981 | Pass (one documented advisory exception, see §3) |
| Docker image build, smoke test, SBOM, vulnerability scan | CI run 46831718981 | Pass |
| Database tests (`--include-ignored`, PostgreSQL 18 + pgvector 0.8.7, non-superuser role) | CI run 46831718981 | Pass: correctness 5/5, integration 9/9, security 8/8 |
| End-to-end script (`scripts/e2e.sh`: demo across restart, CLI, live SDK tests, MCP smoke, graceful shutdown) | CI run 46831718981 | Pass (Python SDK: 10 tests incl. live) |
| OpenAPI document up to date | CI run 46831718981 | Pass |
| Benchmark smoke run (2,000 records, dim 384) | CI run 46830943082 (`92ea00e`) | Pass; numbers in BENCHMARKS.md §5 (not comparable) |

Earlier CI runs found three defects (AND-only keyword matching, punctuation-only content
rejected, rustfmt/cargo-deny config); all are fixed (`92ea00e`, `da73f20`).

No local PostgreSQL or Docker was available in the development environment (WSL2
virtualization disabled), which is why database-backed checks rely on CI.

## 1a. Review of PR #1 (2026-12-02, commit `a4daed3`)

| Finding | Status |
|---|---|
| P1 Historical authorization: `list_versions` checked only current visibility (versions recorded while private leaked after a change to `tenant`); `as_of` reads ignored later revocation | **Fixed**: `Principal::can_read_version` (tenant-visible when recorded AND now, unless owner/admin) applied to `GET /versions`, `as_of` get and `as_of` search. Unit tests + DB tests `history_does_not_disclose_versions_recorded_while_private`, `making_a_memory_private_revokes_historical_access` |
| P1 RLS hardening: policies trusted a `cognivex.bypass_rls` session flag settable by the runtime role; runtime role owned the tables | **Fixed**: migration `20261202000002_rls_harden.sql` removes the bypass; reaper runs per tenant under RLS; `deploy/sql/roles.sql` separates owner (migrations) and DML-only runtime roles, `audit_events` narrowed to INSERT/SELECT; CI uses both roles. DB test `runtime_role_cannot_bypass_or_alter_rls`. No separate maintenance role is needed (no job bypasses RLS) |
| P2 Consistent snapshot across search channels and row load (REPEATABLE READ + retry) | Done in v0.2 (F4) |
| P2 Enforce embedding model/version/dimension compatibility | Done in v0.2 (F1) |
| P2 EXPLAIN (ANALYZE, BUFFERS) evidence of HNSW use; filtered-ANN recall/latency | EXPLAIN capture in CI (pending first run); filtered-ANN recall still open |
| P2 Audited key rotation/revocation and agent-disable APIs | Done in v0.2 (F5) |
| P2 TLS test, pre-auth abuse protection, bounded historical search | Pre-auth done (F6); TLS feature build/tests in CI (HTTPS e2e open); bounded `as_of` search open |
| P2 Verify dedup/idempotency/expiry/concurrency (partly covered by DB tests), backup/restore, crash recovery, hard-delete/retention semantics | Expiry/purge races and pool recovery tested in v0.2; backup/restore documented, not drilled; DB restart/outage in Kind e2e (pending) |
| Release: 10K/100K benchmarks vs. PostgreSQL+pgvector and Qdrant | 10K in CI (pending); 100K+ and comparisons open |

DB-backed verification of the P1 fixes: **passed** (CI run 46831718981 and, with the extended regression suite, run 46922781068).

## 2. Acceptance checklist

Legend: ✅ yes · ⏳ pending (not yet run) · — not applicable. "CI" = passed in run 46922781068 unless noted.

| Capability | Implemented | Verified locally | CI |
|---|---|---|---|
| Rust workspace, edition 2024, 7 crates + tests crate | ✅ | ✅ build/fmt/clippy | — |
| PostgreSQL schema + migrations (RLS, versions, audit, HNSW) | ✅ | — | ✅ |
| Tenants, agents, API keys (hashed), roles | ✅ | ✅ unit (key format/hash) | ✅ |
| Memory CRUD with validation and limits | ✅ | ✅ unit (validation) | ✅ |
| Idempotency keys and deduplication under concurrency | ✅ | — | ✅ |
| Optimistic concurrency (`expected_version`) | ✅ | — | ✅ |
| Bitemporal history, `as_of` get/search, `valid_at` | ✅ | — | ✅ |
| Soft delete, purge, TTL + reaper | ✅ | — | ✅ |
| Tenant isolation (app checks + RLS) | ✅ | — | ✅ |
| Hybrid search (keyword + vector + recency + importance + confidence; weighted/RRF) | ✅ | ✅ ranking unit + property tests | ✅ |
| Embedding providers none/hash/openai | ✅ | ✅ hash unit tests | ✅ hash/none (openai not tested against a live provider) |
| Rate limiting, statement timeouts, request deadline, body limit | ✅ | ✅ rate limiter unit | ✅ |
| Audit log (append-only trigger) | ✅ | — | ✅ |
| REST API + OpenAPI 3.1 | ✅ | ✅ document generated | ✅ drift check |
| Prometheus metrics, JSON logs, request ids | ✅ | — | ✅ |
| Rust client + CLI | ✅ | ✅ build | ✅ e2e smoke |
| MCP stdio server | ✅ | ✅ 5 unit tests (protocol, tool parsing, delete gating) | ✅ mcp_smoke.py |
| Python SDK | ✅ | ✅ 13 tests (2 live skipped) | ✅ live tests |
| Agent demo (persistence across restart) | ✅ | — | ✅ |
| Dockerfile (non-root) + Compose (no default secrets) | ✅ | — | ✅ |
| CI workflow + `main` rulesets (5 required checks, PR review with admin merge bypass) | ✅ | — | ✅ green |
| Benchmark harness | ✅ | — | ✅ smoke (2K); 10K ⏳ |
| Documentation + ADRs | ✅ | — | — |
| TLS (`tls` feature) | ✅ (code) | — | ⏳ build/clippy/tests job; HTTPS e2e not covered |
| Consistent snapshots, embedding spaces, governance API, pre-auth limiter, least-privilege migration 4 | ✅ | ✅ unit | ✅ 42/42 DB tests |
| Readiness drain, `PERSISTORA_HNSW_EF_SEARCH` | ✅ | ✅ build/clippy | ⏳ |
| Hardened multi-arch image (distroless, pinned, read-only) | ✅ | — | ⏳ amd64 + arm64 jobs |
| Helm chart (schema, unittests, examples) | ✅ | ✅ YAML parse | ⏳ lint/unittest/kubeconform |
| Kind e2e (install … uninstall, outage, NetworkPolicy, rollback) | ✅ (script) | — | ⏳ |
| Release workflow (GHCR, cosign, attestations, Helm OCI) | ✅ | — | Not run (needs a maintainer tag) |

## 3. Known limitations

- Not production-ready; no published benchmarks; no ACID claims beyond PostgreSQL's.
- Rate limits and the pre-auth limiter are per replica (no shared limiter).
- Filtered vector recall depends on pgvector iterative scan; unmeasured.
- Filter-only search considers only the newest 400 matching memories.
- `as_of` search scans history without indexes.
- Expiry reaper visits every tenant each run (one small query per tenant); fine for
  v0.1 tenant counts, needs a due-tenant index or queue at large scale.
- Keyword search is English-only (`english` text-search config).
- Embeddings are stored in every version row.
- Audit table: runtime role has INSERT/SELECT only, plus an append-only trigger; the
  owner role and superusers can still alter it (ship events externally for tamper evidence).
- Single PostgreSQL primary; distributed mode is design-only.
- `chrono` is flagged unmaintained (RUSTSEC-2026-0543, not a vulnerability) and is
  ignored in `deny.toml`; sqlx also depends on it. Migrate to `jiff`/`time` in v0.2.
- Keyword channel matches ANY query term (OR), no query operator syntax.
- Content with no embeddable tokens is stored without an embedding when a server
  embedder is configured (vector search cannot find it; keyword/filter search can).
- Retrieval quality in CI is measured with no embedding provider (keyword + filters; first recorded as "hash embedder", corrected in Phase 7). LoCoMo recall@10 is 0.588 by default and 0.649 with opt-in BM25 (PR #16). The 0.75 target is not reached.
- Context compilation never truncates a memory. Memories longer than the budget, such as whole LongMemEval sessions, are omitted, and coverage is then 0.
- At 100K rows (PR #19, shared runner), Persistora has 2.2–3.8× lower write and query throughput than plain pgvector, plus the filtered `auto` latency anomaly described in Phase 6.
- Credentials are checked once per request. An in-flight request finishes after its key is revoked.

## 4. Next tasks (priority order)

The full prioritized launch backlog is [LAUNCH_SPRINT.md](LAUNCH_SPRINT.md).

1. Maintainer: review the combined Phase 8 PR from `phase8/combined` and merge it **with a merge commit** (not squash). Decide separately whether to tag `v0.3.0-alpha.1` from `main` before it ([RELEASE_CHECKLIST.md](RELEASE_CHECKLIST.md)); Phase 8 is v0.4 work.
2. Snapshots that can never restore revoked access: a design and ADR first (copy-on-read views evaluated with *current* visibility, or snapshot rows that store ids only and re-check on read).
3. MCP tools for the SQL interface, the change feed (poll with a cursor) and lifecycle preview/apply (dry run by default); OAuth resource-server metadata for MCP over HTTP (remote stays off by default).
4. Concurrent-read QPS on one dedicated runner, and per-request overhead profiling, before claiming any ≥30% improvement.
5. The flagship `examples/persistora-agent-platform/` (intake → reviewer via the feed, janitor via lifecycle, analyst via SQL), run in CI.
6. Earlier items still open: evaluate BM25/`utility`/`compact` with a real embedding model before changing defaults; shared (cross-replica) rate limiting; bound or index `as_of` search; per-tenant text-search language.

See [ROADMAP.md](ROADMAP.md) for later milestones.

## 5. How to resume work

1. Read [AGENTS.md](../AGENTS.md) (invariants, commands, task template) and this file.
2. Check the latest CI run on the PR for this branch; treat red jobs as task 1.
3. Run `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` locally.
4. With a database: set `PERSISTORA_TEST_DATABASE_URL` (non-superuser role) and run
   `cargo test -p persistora-tests --no-fail-fast -- --include-ignored`.
5. Update this file and [CHANGELOG.md](../CHANGELOG.md) with every change.
