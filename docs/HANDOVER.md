# Handover (Phases 1–5 of the pilot readiness work, 2026-12-05)

## Now

- **Pilot decision: [PILOT_READINESS.md](PILOT_READINESS.md).** GO for a **supervised**
  self-hosted staging pilot of candidate `420ae9c` (main CI 21/21), inside its envelope
  (Compose on one Linux host, loopback only, one API replica, synthetic or
  anonymized data). Not unsupervised: no independent evaluator has run the
  onboarding yet. Before a pilot starts the maintainer names the support owner and
  escalation path (P1) and decides P2-9 (D1); until D1, restriction R1 (one trust
  domain per tenant) applies. Not a release, production, certification or
  data-acceptance decision.
- **Pilot readiness phases** (DEVELOPMENT_STATUS.md has the evidence of each):
  - Phase 1, core correctness: merged in PR #52 (`2606901`).
  - Phase 2, security review: merged in PR #54 (`f1bbe51`).
  - Phase 3, operations: merged in PR #55 (`7e10414`). Its record was never written
    in that PR; Phase 5 reconstructs it from the drill output of main CI on the
    candidate (DEVELOPMENT_STATUS.md, Phase 5).
  - Phase 4, onboarding: merged in PR #56 (`420ae9c`). One canonical
    [QUICKSTART.md](QUICKSTART.md) that CI's `onboarding` job runs verbatim. Agent-run
    only: no human evaluator yet.
  - Phase 5, readiness review: draft PR #57 (branch `codex/phase5-pilot-readiness`).
    Two invariant fixes (explicit tenant filters on version snapshots and snapshot
    items, invariant 2; `delete_branch` re-opens its snapshot, invariant 28), the
    Compose backup, restore check and pilot-exit drill in CI, and the readiness
    record. Merging it is the maintainer's decision.
- **`main` has moved past the release candidate.** `168b6ce` (below) predates Phases 1
  and 2. No migration was added since. Whether to tag `168b6ce` or a later `main` commit
  is the maintainer's decision (RELEASE_CHECKLIST.md).
- **Phase 13 (post-release work)** was combined into PR #50 and merged; its per-topic PRs
  #44–#49 are closed. Background in
  [POST_RELEASE_HANDOVER_2026-12.md](POST_RELEASE_HANDOVER_2026-12.md) (the 30/60/90-day
  plan and the
  [performance and intelligence plan](research/PERFORMANCE_AND_INTELLIGENCE_PLAN_2026-12.md)).
- **Read [FINAL_STATUS_2026-12-05.md](FINAL_STATUS_2026-12-05.md) first**: the 15-row
  acceptance matrix and the maintainer's remaining steps, in order. The only FAIL there is
  the environments: required reviewers are missing, and `pypi`/`npm` do not exist.
- **Quickstart is executable.** Every `<!-- step: … -->` block of docs/QUICKSTART.md runs in
  CI's `onboarding` job and its "Expected output" is checked; the website page must use
  the same commands (`python3 scripts/drills/onboarding.py check-sync`). Change the guide,
  the script output and the expectations together.
- **Demo:** `scripts/demo-cli.sh` is demo B of `docs/business/launch/LIVE_DEMO_3MIN.md`,
  executable and asserted, and CI's `quickstart` job runs it. If you change a CLI flag
  or an API field it uses, update the script, the demo doc and the deck together.
- **Launch texts** are drafts in `docs/launch/LAUNCH_DRAFTS.md` (index) and
  `docs/launch/ORG_PROFILE_README.md`. Show HN and Reddit must be written by the
  maintainer in their own words; nothing is posted by an agent.
- The repository is **`Persistora-Labs/persistora-db`** (transferred 2026-12-04, same id
  `1480315911`; `bash scripts/verify-transfer.sh` → `transfer verified`). Clones:
  `git remote set-url origin https://github.com/Persistora-Labs/persistora-db.git`.
- **Release path B chosen in practice:** the version bump to `0.4.0-alpha.1` and the
  post-transfer fixes are on `main` (PR #41, `2db1b0b`). The release candidate is
  **`168b6ce`** (merge of #42), with CI 18/18 and dry run 7/7 on exactly that commit. Tag
  that SHA explicitly, not `origin/main`. Nothing is tagged or published; the maintainer
  tags (RELEASE_CHECKLIST.md §0–§3) after required reviewers exist on the environments.
- **Experimental in 0.4.0-alpha.1:** SQL query interface, event streams, lifecycle,
  snapshots, writable branches, OIDC. Never describe them as stable.
- **Owner spelling matters to tools.** GitHub spells the owner `Persistora-Labs`; shell
  compares, Sigstore identities and npm provenance are case-sensitive. GHCR and Pages are
  lower-case. AGENTS.md invariant 31.
- **CI secret scanning** is the gitleaks CLI (pinned, sha256-checked), not
  gitleaks-action, which needs a paid license for organization repositories.
- **Website** is live at `https://persistora-labs.github.io/persistora-db/`, deployed from
  `168b6ce` (0.4.0-alpha.1).
- **Unmerged work kept:** `phase10/unmerged-local-commits` (`4968658`: ADR 0017 and the
  flagship planner's branch what-if). Port it in its own PR after the release.
- **Never rename** database roles, RLS settings, migrations, stored keys, `cvx_`, hash
  domain separators or `cognivex-hash-v1` (REBRANDING.md §3). Keep the Compose legacy
  volume guard (REBRANDING.md §3.1).
- **Next development priorities** (not started): ROADMAP.md "Now".

## Build and test

```bash
bash scripts/test.sh quick   # no database: fmt, clippy, Rust unit tests, Python and example tests
bash scripts/test.sh db      # + DB tests, e2e and the OpenAPI diff, on a throwaway pgvector container
bash scripts/test.sh all     # + TypeScript SDK and Studio
```

After changing routes or wire types, run `make openapi`, then
`cd sdk/typescript && npm run generate`. CI checks both.

## Things that bit us

- **Owner capitalisation.** `Persistora-Labs` vs `persistora-labs`: GitHub does not
  care, `[ "$a" = "$b" ]`, Sigstore and npm provenance do (AGENTS.md invariant 31).
- **Org-only licensing.** gitleaks-action needs a paid license for organizations; the
  CLI does not.
- **Search is hybrid.** The vector channel ranks every candidate in the embedding space,
  including items that share no keyword with the query. Assert rank and membership,
  never "empty result".
- On Windows, DB tests need Docker or a native PostgreSQL with pgvector; CI is the source
  of truth for them. `python3` may be the Microsoft Store stub: put a `python3` shim on
  `PATH` for `scripts/check-versions.sh`; `jq` may be missing for
  `scripts/ci/release-preflight.sh` (CI has it).
- A script named after a stdlib module, such as `platform.py`, breaks imports of that
  module when its directory is on `sys.path`.

Earlier handovers (Phase 9 and before, including the superseded `v0.3.0-alpha.1` release
plan) are in this file's git history and in DEVELOPMENT_STATUS.md; they are not
instructions any more.
