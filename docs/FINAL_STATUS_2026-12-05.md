# Final status for the Persistora DB public alpha (prepared 2026-12-04, for 2026-12-05)

Everything below was checked through the GitHub API or run locally on 2026-12-04. Nothing
was claimed without a run, and nothing was transferred, tagged, published, deployed or
reconfigured: those are maintainer actions (AGENTS.md §4, §6).

## 1. Organization and repository

| | Verified state |
|---|---|
| Organization `persistora-labs` | **Does not exist.** `gh api users/persistora-labs` and `orgs/persistora-labs` return 404, so the name looks free, but only creating the org proves it. (The bare name `Persistora` is held by an unknown party: REBRANDING.md §1.) |
| Canonical repository today | **`https://github.com/vsakati6691/COGNIVEX`** (public, admin: `vsakati6691`) |
| Target | `https://github.com/Persistora-Labs/persistora-db`: returns 404 until the maintainer transfers the repository |
| Repository id | **`1480315911`** (node `R_kgDOWDvUBw`), recorded as the baseline; `scripts/verify-transfer.sh` fails if it changes |

## 2. Repository id check

`bash scripts/verify-transfer.sh --before` passed on 2026-12-04 (id, 45 branches, 39 PRs,
360 workflow runs, the five required checks with no bypass actors, CODEOWNERS, read-only
workflow token). After the transfer, `bash scripts/verify-transfer.sh` must print
`transfer verified`. It has **not** been run against the new name, because the transfer
has not happened.

## 3. Latest commits

| Ref | SHA |
|---|---|
| `main` | `20fd39a6d669d4b4fc67ceaa39dee69de1773f87` (merge of PR #39) |
| This preparation branch | `chore/repository-migration-prep`, PR into `main` (see §6) |
| Phase 10 work not on `main` | `phase10/unmerged-local-commits` at `4968658` (ADR 0017 `fdc590c`, flagship branch what-if `4968658`), pushed so it is not lost |

Phase 10 on `main`: writable memory branches (PR #37, merged 15:49 UTC) and OIDC
authentication (PR #38, merged 16:04 UTC) are both ancestors of `20fd39a`.

## 4. Branding

Done in PR #39 (audited here, not redone): crates, binaries, images, chart, SDKs, MCP
server, metrics, Studio name and logo, website, docs and launch kit. Package metadata
(`Cargo.toml`, `pyproject.toml`, `package.json`, `Chart.yaml`) points at
`persistora-labs/persistora-db`.

Fixed on this branch:
- README said the repository **had moved**; it now says it is being moved and that the
  old repository is canonical until the transfer.
- README and website listed the SQL subset, change feed, lifecycle, snapshots, branches
  and MCP over HTTP as "planned". They are built: MCP over HTTP is in the v0.3 baseline,
  the rest are now labelled **Experimental (v0.4)** and separated from the alpha scope.
- Compose project rename could leave existing data behind (§5).
- `publish-packages.yml` had no repository-ownership check (now fail-closed).

Still stale: the committed Studio screenshots (`docs/images/studio/*.png`, used by
the README, website, DEMO.md and the deck) show **"Cognivex Studio"**. They come from the
CI Playwright demo of 2026-12-02. The post-rebrand `main` CI run 47388900205 uploaded a
fresh `studio-e2e` artifact; replacing the images from it is a maintainer-approved step.

GitHub repository description and topics are **empty**. Suggested (set them after the
transfer, Settings → General):
- Description: "Open-source, governed memory infrastructure for autonomous AI agents.
  Temporal memory, hybrid retrieval, agent governance and MCP integration." (Snapshots
  are experimental, so the description leaves them out until they ship in a release.)
- Topics: `ai-agents`, `agent-memory`, `memory`, `postgresql`, `pgvector`, `rust`, `mcp`,
  `model-context-protocol`, `hybrid-search`, `temporal-database`, `multi-tenant`.

## 5. Intentional legacy identifiers

Full table: REBRANDING.md §3. They stay because they are stored, hashed or part of the
database contract: applied migrations and their checksums; `cognivex.tenant_id` and
`cognivex.bypass_rls`; roles `cognivex`, `cognivex_owner`, `cognivex_backup`; the default
database name `cognivex`; trigger functions `cognivex_*`; embedding model
`cognivex-hash-v1`; hash domain separators `cognivex-lifecycle-v1` and
`cognivex-branch-merge-v1`; `provenance.cognivex_branch`; the `cvx_` key prefix;
`COGNIVEX_*` variables (the `PERSISTORA_*` name wins when both are set: compat unit test
`new_name_wins_when_both_are_set`, and `crates/persistora-cli/tests/legacy_env.rs`
`new_variable_wins_over_the_legacy_one`); deprecated `import cognivex` and `Cognivex*`
TypeScript aliases; pre-rebrand CHANGELOG entries and benchmark results; and the Compose
volume `cognivex_pgdata` of existing installs. This branch changes no migration
(`git diff 20fd39a -- migrations` is empty).

**Compose data volumes.** The project rename moves new installs to `persistora_pgdata`;
an existing install's data stays in `cognivex_pgdata`. `scripts/quickstart.sh` now stops
instead of starting on an empty database, and REBRANDING.md §3.1 gives the safe choices
(`COMPOSE_PROJECT_NAME=cognivex` keeps the data). A new CI step in the `quickstart` job
proves the refusal.

## 6. CI results and PRs

| What | Run | Result |
|---|---|---|
| PR [#37](https://github.com/vsakati6691/COGNIVEX/pull/37) writable branches | merged | (CI of record on the PR) |
| PR [#38](https://github.com/vsakati6691/COGNIVEX/pull/38) OIDC | CI 47369962907, dry run 47369962940 on `3a4d408` | success, success |
| PR [#39](https://github.com/vsakati6691/COGNIVEX/pull/39) rebrand, head `e7b9bfc` | CI [47384201253](https://github.com/vsakati6691/COGNIVEX/actions/runs/47384201253) | **18/18 success** |
| | Release dry run [47384201366](https://github.com/vsakati6691/COGNIVEX/actions/runs/47384201366) | **7/7 success** |
| | Scale benchmarks [47384201237](https://github.com/vsakati6691/COGNIVEX/actions/runs/47384201237) | success (an earlier run, 47382867970 on `69f6ab0`, failed; fixed by `e7b9bfc`) |
| | Semantic evaluations [47384201257](https://github.com/vsakati6691/COGNIVEX/actions/runs/47384201257) | **still running** when this was written |
| `main` `20fd39a` | CI [47388900205](https://github.com/vsakati6691/COGNIVEX/actions/runs/47388900205) | **18/18 success** |
| | Website [47388900361](https://github.com/vsakati6691/COGNIVEX/actions/runs/47388900361) | success (build and checks only) |
| | Release dry run on `20fd39a` | **none** (needed only for release path B) |
| This branch | PR into `main`, CI on its head | see the PR's checks; local results in TEST_REPORT.md §13 |

The CI links use the old repository URL on purpose: it works now and redirects after the
transfer.

## 7. Release candidate SHA

**None yet.** `79906f0` is the reviewed v0.3 feature baseline, but it predates the
rebrand and its release guard names `vsakati6691/COGNIVEX`, so it cannot publish after
the transfer. `main` (`20fd39a`) carries 25 experimental v0.4 API paths and 5
migrations that the v0.3 alpha must not ship (`scripts/ci/release-scope.sh 79906f0 20fd39a`
fails, as intended). The maintainer chooses:

- **Path A:** backport the rebrand to `79906f0` on `release/v0.3` (measured: 252 of 351
  file patches apply cleanly, 39 conflict, 59 target v0.4-only files and are dropped, 1
  needs a manual port), then an ancestry-only merge into `main` that the maintainer
  reviews explicitly. Realistically more than one working day including CI.
- **Path B:** release `main` as **`0.4.0-alpha.1`**, with the experimental features
  labelled in the release notes. Needs a version-bump PR, then CI and the release dry
  run on its merge commit. Fits the 2026-12-05 deadline.

Details and exact commands: REBRANDING.md §5.

## 8. Website

**Not deployed.** Pages is not enabled (`repos/…/pages` → 404). The site builds locally
and in CI with base `/persistora-db/`: canonical
`https://persistora-labs.github.io/persistora-db/`, sitemap, `robots.txt`, favicon,
Open Graph tags, Pagefind search index, 21 pages, internal links and anchors checked, no
third-party resources (`npm run build`, TEST_REPORT.md §13). Maintainer steps:
REBRANDING.md §6 (after the transfer: Pages source "GitHub Actions", protect
`github-pages`, dispatch **Website** on `main`, approve, then
`curl -fsSI https://persistora-labs.github.io/persistora-db/`).

## 9. Public artifacts

None exist: no GHCR images or chart, no PyPI `persistora`, no npm `@persistora-labs/sdk`,
no MCP Registry entry, no GitHub release, no tag. All publishing workflows fail closed
until the transfer and the protected environments exist.

## 10. Maintainer actions, in order

1. Create the free org `persistora-labs` (REBRANDING.md §4.1), require 2FA.
2. Wait until no workflow runs; transfer `vsakati6691/COGNIVEX` → `persistora-labs`,
   renamed `persistora-db` (§4.2). Do not create a new `COGNIVEX` repository afterwards.
3. `git remote set-url origin https://github.com/Persistora-Labs/persistora-db.git`,
   `git fetch --all`, `bash scripts/verify-transfer.sh` → `transfer verified`.
4. Reinstall the Claude GitHub App and any ChatGPT/GitHub connector on the org, for
   `persistora-db` only; approve OAuth apps individually (§4.2 step 5).
5. Review and merge this branch's PR (merge commit).
6. Set the repository description and topics (§4 above).
7. Create environments `release`, `pypi`, `npm`, `github-pages` with you as required
   reviewer and tag/branch rules; add PyPI and npm trusted publishers.
8. Choose release path A or B (§7), then RELEASE_CHECKLIST.md.
9. Enable Pages and deploy the website (§8); verify the URL.
10. Approve refreshing the Studio screenshots from CI (§4).
11. Decide whether to enable the disabled "pull request review" ruleset: AGENTS.md §6
    describes it as active, but it is **disabled** today. Agents do not change it.

## 11. Blockers

- The org does not exist and the repository is not transferred (maintainer).
- No release candidate: path A or B must be chosen (maintainer).
- No protected environments or trusted publishers (maintainer, after the transfer).
- Studio screenshots still show the old name.
- Semantic evaluation run 47384201257 had not finished at the time of writing.

## 12. Recommendation

**NO-GO for a public alpha on 2026-12-05 as things stand**: there is no organization,
no transferred repository, no release candidate and no protected release environment,
and nothing can be published until they exist. The code on `main` is green (CI 18/18).

**GO is reachable on 2026-12-05** if the maintainer does steps 1–7 in the morning and
picks **path B** (`0.4.0-alpha.1` from `main`, experimental features labelled): every
remaining gate is then a run of existing, fail-closed workflows. Path A preserves the
v0.3 scope, but it is unlikely to be ready by the deadline.
