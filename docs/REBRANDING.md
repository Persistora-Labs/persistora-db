# Rebranding: Cognivex DB → Persistora DB

Status on 2026-12-04 (checked through the GitHub API after 19:00 UTC): the rename is on
`main` (PR #39, merge commit `20fd39a`), and the repository **has been transferred** to
the `Persistora-Labs` organization and renamed `persistora-db` (18:57 UTC). It is the same
repository (id `1480315911`), with every branch, pull request and workflow run;
`bash scripts/verify-transfer.sh` prints `transfer verified` (§4.4). The old
`vsakati6691/COGNIVEX` URLs redirect (API and git). Nothing is tagged or published, and the
website is not deployed yet (§6). Only the maintainer does those steps. Agents never
create organizations, transfer, publish, tag or change settings (AGENTS.md §4, §6).

**Canonical spelling.** GitHub spells the owner **`Persistora-Labs`** (`full_name`
`Persistora-Labs/persistora-db`). GitHub matches owner and repository names
case-insensitively, but strings compared by tools are not: shell `[ = ]` tests, Sigstore
certificate identities (the Fulcio SAN keeps GitHub's spelling) and npm provenance's
`repository.url` check. Repository links therefore use
`https://github.com/Persistora-Labs/persistora-db`; GHCR names
(`ghcr.io/persistora-labs/…`) and the Pages host (`persistora-labs.github.io`) are always
lower-case.

| Item | Value |
|---|---|
| Parent organization | Persistora Labs, an umbrella for future products |
| Product | Persistora DB |
| Product identifier | `persistora` |
| GitHub organization | `Persistora-Labs` (created 2026-12-04; GHCR and Pages use `persistora-labs`) |
| Repository | `Persistora-Labs/persistora-db` (id `1480315911`) |
| Tagline | The database for autonomous intelligence. |
| Positioning | Open-source, governed memory infrastructure for autonomous AI agents. |

The personal account `vsakati6691` stays as it is and remains the maintainer (CODEOWNERS).
Persistora AI, Persistora Cloud and Persistora Security are **concepts only**. No such
products exist, and no document may present them as existing.

## 1. Availability check (preliminary, not legal clearance)

Checked on 2026-12-04 from public sources. **This is not a trademark clearance.** Before
spending on the brand, have counsel run a full search (USPTO including design codes, EUIPO,
WIPO, common-law use).

| Check | Result | How |
|---|---|---|
| GitHub org `persistora-labs` | Was free (404) on 2026-12-04; **now created** as `Persistora-Labs` and owns the repository | `gh api orgs/persistora-labs` |
| GitHub `persistora` | **Taken**: an org named `Persistora`, created 2026-07-30, no public repos, no profile | `gh api orgs/persistora` |
| GHCR `ghcr.io/persistora-labs/*` | Free (it follows the GitHub org) | |
| PyPI `persistora`, `persistora-db`, `persistora-sdk` | **Free** (404) | `https://pypi.org/pypi/<name>/json` |
| npm `@persistora-labs/sdk`, `persistora` | **Free**: no packages; a registry search for "persistora" returns 0. The scope can only be claimed by creating the npm org; an anonymous check cannot confirm it is free | registry API |
| crates.io `persistora*` | Free (404); not used by this project | crates.io API |
| MCP Registry `io.github.persistora-labs/persistora-db` | **Free**: no servers match "persistora" | `registry.modelcontextprotocol.io/v0/servers?search=` |
| persistora.com | **Registered 2026-07-29**, Hostinger parking page | RDAP, DNS |
| persistora.ai | **Registered 2026-04-05**, Namecheap DNS, no site | RDAP, DNS |
| persistora.io, persistora.dev, persistoradb.com, persistora-labs.com | No RDAP record and no name servers: appear unregistered | RDAP, DNS (nothing was bought) |
| USPTO, "persistora" | **No records**, live or dead | tmsearch.uspto.gov |
| USPTO, similar marks | **PERSISTOR**, serial 75220164, **live, registered**, IC 009 "data storage devices, namely computer cards for embedded…", Persistor Instruments, Inc. Other PERSISTOR filings (IC 005, IC 009) are dead | tmsearch.uspto.gov |
| Companies and products named Persistora | None found | web search |
| Similar AI, database and memory brands | None named Persistora. Nearby: Persistent Systems (IT services), "Persista" marks (dead or unrelated classes), and the agent-memory projects Mem0, Memori, Letta, Stash, Cognee | web search |

**Conflicts to weigh** (none blocked the rebrand):

1. **PERSISTOR (IC 009, live).** It is phonetically close and covers data storage hardware.
   Software is also IC 009, as well as IC 042. Counsel should assess likelihood of
   confusion before Persistora files its own mark.
2. **An unknown party holds the `Persistora` GitHub org, persistora.com and
   persistora.ai.** The .com and the org were created a day apart in July 2026. If they
   are not yours, the brand's best domain and the bare GitHub name are held by someone
   else. Consider registering persistora.dev or persistora.io and persistora-labs.com (maintainer
   decision; nothing was bought).

## 2. Old and new names

| What | Old | New |
|---|---|---|
| Repository | `https://github.com/vsakati6691/COGNIVEX` | `https://github.com/Persistora-Labs/persistora-db` |
| Website | `https://vsakati6691.github.io/COGNIVEX/` (never deployed) | `https://persistora-labs.github.io/persistora-db/` (not deployed yet, §6) |
| Server image | `ghcr.io/vsakati6691/cognivex` | `ghcr.io/persistora-labs/persistora-db` |
| Studio image | `ghcr.io/vsakati6691/cognivex-studio` | `ghcr.io/persistora-labs/persistora-studio` |
| MCP image (proposed, REGISTRIES.md) | `ghcr.io/vsakati6691/cognivex-mcp` | `ghcr.io/persistora-labs/persistora-mcp` |
| Helm chart | `oci://ghcr.io/vsakati6691/charts/cognivex` | `oci://ghcr.io/persistora-labs/charts/persistora-db` |
| Python SDK | PyPI `cognivex`, `import cognivex`, `Cognivex` | PyPI `persistora`, `import persistora`, `Persistora` |
| TypeScript SDK | `@cognivex/sdk`, `CognivexClient` | `@persistora-labs/sdk`, `PersistoraClient` |
| MCP Registry id | `io.github.vsakati6691/cognivex` | `io.github.persistora-labs/persistora-db` |
| MCP server | `cognivex-mcp`, title "Cognivex DB" | `persistora-mcp`, title "Persistora DB" |
| Binaries | `cognivex-server`, `cognivex`, `cognivex-mcp` | `persistora-server`, `persistora`, `persistora-mcp` |
| Crates | `cognivex-{core,auth,storage,server,client,cli,mcp}`, `cognivex-tests` | `persistora-*` |
| Environment variables | `COGNIVEX_*` | `PERSISTORA_*` (old names still work, §3) |
| Prometheus metrics | `cognivex_*` | `persistora_*` |
| Alerts (PrometheusRule) | `Cognivex*` | `Persistora*` |
| Grafana dashboard | `deploy/grafana/cognivex-dashboard.json` | `deploy/grafana/persistora-dashboard.json` |
| Config directory in images | `/etc/cognivex` | `/etc/persistora` |
| Kubernetes labels | `app.kubernetes.io/name: cognivex`, `part-of: cognivex` | `persistora-db`, `persistora` |
| Recommended Helm release | `cognivex` | `persistora-db` (resources `persistora-db`, `persistora-db-migrate`, `persistora-db-metrics`, `persistora-db-studio`) |
| Compose project and service | `cognivex` | `persistora` |
| Demo PostgreSQL (Kubernetes) | `cognivex-postgres` | `persistora-postgres` |
| MCP OAuth default scope | `cognivex` | `persistora` |
| Example app | `examples/cognivex-agent-platform` | `examples/persistora-agent-platform` |
| Studio | Cognivex Studio | Persistora Studio, with a new logo and favicon |

GitHub redirects the old repository URLs, `git clone`, `fetch` and `push` after the
transfer (§4). It does **not** redirect GitHub Pages, and it does not move packages.
Nothing was ever published under the old names, so no package or image needs
migrating.

## 3. Compatibility

**Intentional legacy identifiers.** They keep the `cognivex` name because they are
stored, hashed or part of the database contract. Renaming any of them would break
existing data, checksums, tokens or roles. They are internal and never shown as product
names.

| Identifier | Where | Why it stays |
|---|---|---|
| Applied migrations (`migrations/*.sql`), including their comments | sqlx checksums | Editing an applied migration breaks readiness (invariant 14) |
| `cognivex.tenant_id`, `cognivex.bypass_rls` | PostgreSQL settings used by every RLS policy, and by `Store::begin_scoped` | The policies in applied migrations read these names |
| Roles `cognivex` (runtime), `cognivex_owner` (migrations), `cognivex_backup` | `deploy/sql/*.sql`, the chart's `database.user` default, CNPG and demo manifests, URLs | Never rename database roles; existing grants, secrets and drills use them |
| Database name `cognivex` (the default) | Compose, CI, chart `database.name` default, docs | Existing deployments; an operator may choose any name |
| Trigger functions `cognivex_audit_append_only`, `cognivex_version_fact_guard`, `cognivex_event_from_{version,relation,purge}`, `cognivex_content_sha256` | migrations | Database objects |
| Embedding model id `cognivex-hash-v1` | stored on every hash-embedded memory | Part of the embedding space (invariant 13); renaming would split one space in two |
| Hash domain separators `cognivex-lifecycle-v1`, `cognivex-branch-merge-v1` | `persistora-core` | Outstanding merge and lifecycle tokens would stop matching |
| `provenance.cognivex_branch` | written on memories merged from a branch | Stored data; readers depend on the key |
| API key prefix `cvx_` | `persistora-auth` | Every issued key; key hashes are looked up by format |
| `CHANGELOG.md` entries before 0.3.0-alpha.1, `benchmarks/results/**` | history | Records of what ran under the old name |
| CSS variables `--cvx-*`, `scripts/drills/cvx.py` | website, drills | Internal, not user-visible |
| Compose volume `cognivex_pgdata` of existing installs | Docker, created by the old project name | Holds existing data; reuse it with `COMPOSE_PROJECT_NAME=cognivex` (§3.1) |
| Old repository URL `github.com/vsakati6691/COGNIVEX` in history, CHANGELOG and CODEOWNERS owner `@vsakati6691` | docs, `.github/CODEOWNERS` | Historical attribution; the maintainer's personal account stays |

**Environment variables.** Every `COGNIVEX_X` variable is still accepted as `PERSISTORA_X`
when `PERSISTORA_X` is unset. The new name wins when both are set. A one-line
deprecation warning names the variable and never its value.
- Server and CLI: `persistora_core::compat::with_legacy_env` points each clap
  argument at the legacy variable before parsing. Defaults, range checks and precedence
  are unchanged. The workspace forbids `unsafe`, so the process environment is never
  modified.
- MCP server and test harness: `persistora_core::compat::env_var`.
- Build: `COGNIVEX_GIT_COMMIT` (`crates/persistora-server/build.rs`).
- Compose: every `${PERSISTORA_X}` falls back to `${COGNIVEX_X}`, so an existing `.env`
  keeps working. `scripts/quickstart.sh` reads either name.
- Studio image: `COGNIVEX_API_UPSTREAM` (`studio/deploy/05-persistora-env.envsh`).
- Helm sets the new names itself, so chart values need no change.
- Tests: `persistora-core` compat unit tests (6), `crates/persistora-{cli,server,mcp}/tests/legacy_env.rs`
  (9, which run the real binaries), a CI step that renders Compose from a legacy-only
  `.env`, and a Studio image smoke test with only `COGNIVEX_API_UPSTREAM`. The release
  drills still export `COGNIVEX_*` and run the pre-rebrand v0.2 binary next to the new one.

**SDKs.** `import cognivex` still works. It is a deprecated alias package inside the
`persistora` distribution: `cognivex.Cognivex is persistora.Persistora`, and importing it
emits a `DeprecationWarning`. `@persistora-labs/sdk` exports deprecated `Cognivex*` aliases
of every client and error class, so `instanceof` works with either name. Users still
need to install the new package names.

**Breaking for operators (alpha, never released under the old name):**
- Dashboards and alert rules that query `cognivex_*` metrics must switch to
  `persistora_*`. The bundled Grafana dashboard and PrometheusRule are updated.
- The chart is now `persistora-db`, so its selector labels change. An existing
  `cognivex` release cannot be upgraded in place, because Deployment selectors are
  immutable. Install `persistora-db` next to it and point clients at it, or uninstall
  first. The database, roles and Secrets are untouched. To keep the old resource names,
  set `fullnameOverride: <old-name>`; the labels still change.
- The CLI binary is `persistora` (was `cognivex`); scripts that call it must change.
- OIDC for MCP: the default required scope is now `persistora`. Set
  `PERSISTORA_MCP_SCOPES=cognivex` (or the legacy variable) to keep an authorization
  server configured with the old scope.

### 3.1 Docker Compose data volumes

The Compose project was `cognivex`; it is now `persistora`. Compose prefixes volume names
with the project name, so an existing install's data is in the volume `cognivex_pgdata`,
while the renamed file would create a new, empty `persistora_pgdata`. Nothing is deleted,
but a plain `docker compose up` after pulling would start on an empty database, and the
old containers (project `cognivex`) would still hold ports 8080 and 3000.

`scripts/quickstart.sh` detects this (a `cognivex_pgdata` volume, no `persistora_pgdata`
volume, and no explicit `COMPOSE_PROJECT_NAME`) and stops before starting anything. CI
proves the refusal (job `quickstart`). The choices:

```bash
# Keep the existing data (recommended). COMPOSE_PROJECT_NAME overrides the file's `name:`.
docker compose -p cognivex down --remove-orphans     # stops the old containers; keeps the volume
echo 'COMPOSE_PROJECT_NAME=cognivex' >> .env
docker compose up -d                                  # same volume, renamed services

# Or start a new, empty database and keep the old volume untouched:
docker compose -p cognivex down --remove-orphans
echo 'COMPOSE_PROJECT_NAME=persistora' >> .env
```

To move the data under the new project name later, take a logical backup from the old
stack and restore it into the new one ([operations/BACKUP_RESTORE.md](operations/BACKUP_RESTORE.md));
do not copy volume directories between PostgreSQL containers. Database roles, database
name and the existing `.env` (`COGNIVEX_*` names) work unchanged in either case.

Kubernetes is covered in §3 ("Breaking for operators"): the database and Secrets are
untouched; the Helm release is installed next to the old one.

## 4. Organization migration (completed 2026-12-04; kept as the record of how it was done)

Goal: `https://github.com/Persistora-Labs/persistora-db`, with history, every branch,
PR, issue, ruleset and CI run preserved. **Transfer the existing repository. Never
create an empty replacement repository**, and never create a repository named
`COGNIVEX` under `vsakati6691` afterwards: GitHub deletes the redirects permanently if
you do.

### 4.0 Baseline recorded before the transfer (2026-12-04)

| Item | Value |
|---|---|
| Repository id (must not change) | **`1480315911`** (node id `R_kgDOWDvUBw`) |
| Name, visibility | `vsakati6691/COGNIVEX`, public |
| `main` | `20fd39a6d669d4b4fc67ceaa39dee69de1773f87` |
| Branches | 45 (includes `phase10/unmerged-local-commits`, two local Phase 10 commits that never reached `main`, pushed so they are not lost) |
| Pull requests / issues | 39 / 0 |
| Workflow runs | 360 |
| Stars, forks, contributors | 0, 0, `vsakati6691` |
| Tags, releases, environments, Pages site, Actions secrets/variables | none |
| Rulesets on `main` | `28577617` "required CI and history protection" (**active**: no deletion, no force push, the five required jobs, no bypass actors); `28577619` "pull request review" (**disabled**) |
| Actions | all actions allowed, SHA pinning not enforced; default token **read**, cannot approve PRs |
| Private vulnerability reporting | disabled |

`bash scripts/verify-transfer.sh --before` checks this baseline (it passed on
2026-12-04). After the transfer, `bash scripts/verify-transfer.sh` must print
`transfer verified`: same id, new canonical name, API and git redirects from the old
name, every branch, PR #37–#39 readable, no fewer workflow runs, the five required
checks with no bypass actors, CODEOWNERS, a read-only workflow token, and `origin`
pointing at the new URL. Both modes are read-only.

### 4.1 Create the free organization

1. Signed in as `vsakati6691`: profile picture → **Settings** → **Organizations** →
   **New organization** → choose the **Free** plan.
2. Organization name `persistora-labs`. Contact email: yours. When asked who owns it,
   choose your personal account (you can convert later). Finish the prompts; you are
   the owner.
3. Optional (on the org page): display name "Persistora Labs", description "The
   database for autonomous intelligence." Leave it unverified until you own a domain.
4. **Organization → Settings → Authentication security**: require two-factor
   authentication.
5. **Organization → Settings → Actions → General**: allow GitHub Actions for all
   repositories, and allow actions by GitHub plus the specific actions the workflows
   use. All `uses:` lines are pinned to commit SHAs, so "Allow all actions" with "Require
   actions to be pinned to a full-length commit SHA" also works. Set "Workflow
   permissions" to **Read repository contents and packages permissions**; the workflows
   request `packages: write`, `id-token: write`, `pages: write` and `attestations: write`
   per job. Leave "Allow GitHub Actions to create and approve pull requests" **off**.
6. **Organization → Settings → Packages**: allow public packages, which the release
   needs (RELEASE_CHECKLIST.md §4).

### 4.2 Transfer the repository

1. Wait until no workflow is running on `vsakati6691/COGNIVEX` (Actions tab).
2. `https://github.com/vsakati6691/COGNIVEX/settings` → **General** → **Danger Zone** →
   **Transfer ownership** → choose a specific organization: `persistora-labs`, and
   repository name `persistora-db`. You can rename during the transfer because you own
   the target org. Otherwise transfer first, then rename under Settings → General →
   Repository name. Type the confirmation and transfer.
3. Check, with `gh` signed in as you:
   ```bash
   gh repo view persistora-labs/persistora-db --json nameWithOwner,visibility,defaultBranchRef
   git ls-remote https://github.com/vsakati6691/COGNIVEX.git HEAD     # redirect works
   gh api repos/persistora-labs/persistora-db/rulesets --jq '.[] | .name+" "+.enforcement'
   gh pr list -R persistora-labs/persistora-db --state all --limit 5
   ```
   The rulesets must still list the five required job names (AGENTS.md §6). If they
   did not move with the repository, recreate them before merging anything.
4. Update every local clone and worktree (worktrees share their clone's remote):
   ```bash
   git remote set-url origin https://github.com/Persistora-Labs/persistora-db.git
   git fetch --all --prune
   git remote -v
   bash scripts/verify-transfer.sh        # must end with "transfer verified"
   ```
5. **Apps and integrations.** A GitHub App installed on your personal account does not
   follow the repository into the organization. For each one you use (for example the
   Claude GitHub App, or the ChatGPT GitHub connector): Organization → Settings → GitHub
   Apps (or the app's own install page) → install it on `persistora-labs` with **Only
   select repositories** → `persistora-db`, and grant no more permissions than before.
   New organizations restrict OAuth apps by default (Settings → Third-party access →
   OAuth application policy): if `gh`, an IDE or a connector gets 403/404 on the new
   repository, approve that specific application there instead of lifting the
   restriction. Never paste tokens into issues, chats or docs while checking this.
6. Optional hardening while you are there (not required, never weakened): enable private
   vulnerability reporting (Settings → Code security), and in Settings → Actions →
   General enable "Require actions to be pinned to a full-length commit SHA" (every
   `uses:` is already pinned).

### 4.3 After the transfer

- **Merge order.** PR #39 is already on `main` (see the status at the top). The links,
  the `release.yml` and `publish-packages.yml` repository guards, cosign identities and
  Pages URLs start working when the transfer completes; nothing needs to be re-merged.
- **Environments** (none exist today). Create them under the transferred repository's
  Settings → Environments, each with **Required reviewers** (you) and a deployment
  branch/tag rule. `scripts/ci/release-preflight.sh` fails closed without them:
  `release` (tags `v*`), `pypi` and `npm` (tags `v*`), and `github-pages` (branch `main`;
  GitHub creates it when Pages is enabled, §6).
- **Trusted publishers** must name the new owner and repository, or OIDC publishing is
  rejected (RELEASE_CHECKLIST.md §1.3–§1.4). PyPI: owner `persistora-labs`, repository
  `persistora-db`, workflow `publish-packages.yml`, environment `pypi`. npm: create the
  org `persistora-labs` (free), then after the first manual publish, owner
  `persistora-labs`, repository `persistora-db`, workflow `publish-packages.yml`,
  environment `npm`.
- **Cosign and attestations.** Verification identities are now
  `https://github.com/Persistora-Labs/persistora-db/.github/workflows/release.yml@refs/tags/v…`.
  Nothing was signed under the old identity.
- **Dependabot, CODEOWNERS (`@vsakati6691`) and issue templates** need no change. Re-enable
  private vulnerability reporting if it was on, and check it in Settings → Code security.
- **MCP Registry**: publish as `io.github.persistora-labs/persistora-db`, with
  `mcp-publisher login github` as a member of `persistora-labs` (REGISTRIES.md §2).

### 4.4 Result (verified 2026-12-04, after the transfer)

`bash scripts/verify-transfer.sh` → **`transfer verified`**:

| Check | Result |
|---|---|
| Repository id | `1480315911`, unchanged; `full_name` `Persistora-Labs/persistora-db`, public, default branch `main` |
| Redirects | `repos/vsakati6691/COGNIVEX` (API) and `git ls-remote https://github.com/vsakati6691/COGNIVEX.git` resolve to the same repository |
| Branches, PRs, runs | 46 branches (baseline 45, incl. `phase10/unmerged-local-commits`), 40 PRs (baseline 39; #37–#39 readable), 369 workflow runs (baseline 360) |
| Ruleset `28577617` | active; blocks deletion and force push; the five required checks; no bypass actors |
| CODEOWNERS | `@vsakati6691` |
| Workflow token | read-only, cannot approve pull requests |
| Environments | none yet (`release`, `pypi`, `npm`, `github-pages`: maintainer, RELEASE_CHECKLIST.md §1) |

Found and fixed after the transfer (PR #41):

- **The in-flight `main` CI run was cancelled by the transfer.** Run 47402509200 on
  `915f342`: 13 jobs passed, the 5 still running were cancelled at 18:57:54 UTC, 12 s
  after the transfer event. No other run pre-empted it. Re-dispatched as run 47404121108.
- **gitleaks-action needs a paid license for organizations.** The required check
  `licenses / advisories / secrets` failed on `main` (`[Persistora-Labs] is an
  organization. License key is required.`), which blocks every merge. CI now runs the
  MIT gitleaks CLI (pinned 8.30.1, sha256-verified) with the same `.gitleaks.toml` over
  the full history; the job name, and so the ruleset, is unchanged.
- **Case-sensitive ownership guards.** `publish-packages.yml` compared
  `GITHUB_REPOSITORY` with a lower-case literal and would have refused to publish; it now
  compares the lower-cased name **and** requires `GITHUB_REPOSITORY_ID` `1480315911`
  (stricter, never removed). `release.yml` verified cosign signatures and attestations
  against a lower-cased identity that the Fulcio SAN (`Persistora-Labs/…`) never
  matches; the identity is now derived from `GITHUB_REPOSITORY`. The `if:` guard on
  `release.yml` already worked (expression `==` ignores case). `verify-transfer.sh`
  compares case-insensitively.

Still to do by the maintainer (§7): GitHub Apps on the org, environment reviewers,
trusted publishers, redeploying Pages after the launch-materials PR.

## 5. Release path: v0.4.0-alpha.1 (path B)

> **Decision needed (maintainer), 2026-12-04.** Recommended: **path B**, release the
> rebranded `main` as **`v0.4.0-alpha.1`** with the six v0.4 features labelled
> experimental. The version bump is on `main` (PR #41, merge commit `2db1b0b`). Path A below needs a hand backport (39
> conflicting file patches) and does not fit the 2026-12-05 deadline. Nothing is tagged
> until the maintainer approves.

### Background: why not `v0.3.0-alpha.1`

The reviewed baseline `79906f08a4717d48dc562e9c119846f0203e3a0e` (Phase 7, PR #29)
predates both the rebrand and the v0.4 experimental work now on `main`. What `main` adds
on top of it (from `scripts/ci/release-scope.sh 79906f0 20fd39a`, 2026-12-04): 25 API
paths (`/v1/query`, `/v1/events*`, `/v1/lifecycle/*`, `/v1/snapshots*`, `/v1/branches*`,
`/v1/agents/{id}/identities*`) and 5 migrations (`20261207000001_memory_events` through
`20261210000002_agent_identities`). None of that may ship in `v0.3.0-alpha.1`.

No rebranded `v0.3` candidate exists yet. **The maintainer chooses one of two paths;
both keep every release gate as it is.**

### Path A (recommended if the v0.3 scope matters): backport the rebrand to `79906f0`

Feasibility, measured on 2026-12-04 by applying PR #39's diff (`cd9658e..e7b9bfc`,
22,589 lines) to `79906f0` with `git apply -3` in a throwaway worktree: 252 file patches
apply cleanly, 39 conflict (mostly files that also carry v0.4 code: `ci.yml`,
`Cargo.lock`, `persistora-core` `api.rs`/`lib.rs`, server `config.rs`/`main.rs`/
`middleware.rs`/`openapi.rs`, MCP `lib.rs`/`http.rs`), 59 target v0.4-only files and
must be dropped, and 1 (`persistora-mcp/src/main.rs`) needs a manual port. This is
hand-resolution work, not a cherry-pick: blindly applying PR #39 would drag v0.4 code
(OIDC config, branch routes) into the release.

1. Maintainer: `git push origin 79906f08a4717d48dc562e9c119846f0203e3a0e:refs/heads/release/v0.3`.
2. Agent or contributor: branch `chore/persistora-rebrand-v0.3` from `release/v0.3`;
   apply the rebrand to the older tree file by file (names, compat module and its tests,
   legacy identifiers in §3, Compose volume guard §3.1, release-infra changes), and
   **no** v0.4 feature. Open a PR into `release/v0.3`; CI and the release dry run run on
   it (`pull_request`). Attach `bash scripts/ci/release-scope.sh 79906f0 <PR head>`,
   which must pass (no added API paths, no added or edited migrations).
3. Maintainer: review and merge into `release/v0.3` (merge commit `R`).
4. The pre-flight accepts only commits that are identical to or behind `main`. `R` is
   not. The only way to satisfy that without relaxing the gate is to record `R` in
   `main`'s history with an `-s ours` merge (no file of `main` changes):
   ```bash
   git fetch origin && git switch -c chore/merge-release-v0.3 origin/main
   git merge -s ours --no-ff origin/release/v0.3 -m "chore: record release/v0.3 (rebranded v0.3.0-alpha.1) in main's history"
   git push -u origin chore/merge-release-v0.3     # PR into main; "Create a merge commit"
   ```
   **This is an ancestry-only merge made to satisfy a release gate.** Agents do not
   open it on their own. The maintainer decides whether it is acceptable, and the PR
   must say plainly that it changes no file on `main`, show `git diff origin/main HEAD`
   (empty), and include the `release-scope.sh` output for `R`. The reviewed content of
   `R` is the PR in step 2, not this merge.
5. Maintainer: `gh workflow run ci.yml --ref release/v0.3` and
   `gh workflow run release-dry-run.yml --ref release/v0.3`; both must succeed on exactly
   `R`. Then RELEASE_CHECKLIST.md §2–§6 with `R` in place of `79906f0`.
6. After the release: bump `main` to `0.4.0-alpha.1`
   (`scripts/check-versions.sh` lists every file); v0.4 work stays on `main` only.

### Path B (fastest): release the rebranded `main` as `v0.4.0-alpha.1`

`main` already carries the rebrand and has CI and dry-run evidence. Releasing it under the
`0.3.0-alpha.1` version would be misleading, because it includes the experimental
endpoints above. Releasing it as `0.4.0-alpha.1` is honest: bump the version on a PR
(`scripts/check-versions.sh`), keep the README's "Experimental" section, and say in the
release notes which features are experimental. Then run CI and the dry run on that
exact merge commit (`gh workflow run release-dry-run.yml --ref main`) and follow
RELEASE_CHECKLIST.md with that SHA. No ancestry merge is needed (it is on `main`).
The cost: the first public alpha exposes APIs that may still change.

### Not proposed

Relaxing the pre-flight to accept `release/*` commits, tagging `79906f0` itself (it
still says Cognivex and publishes nowhere after the transfer: its release guard names
`vsakati6691/COGNIVEX`), or tagging `main` as `0.3.0-alpha.1`.

## 6. Website (GitHub Pages)

The site is built and link-checked on every PR (`website.yml`). It has never been
deployed, and nothing here claims it is live.

1. After the transfer: `persistora-labs/persistora-db` → Settings → **Pages** → Build and
   deployment → Source **GitHub Actions**.
2. Settings → Environments → `github-pages`: add yourself as a required reviewer, and
   limit deployment branches to `main`.
3. Leave the repository variables `WEBSITE_SITE` and `WEBSITE_BASE` unset. The
   defaults are `https://persistora-labs.github.io` and `/persistora-db`. For a custom
   domain later, set `WEBSITE_SITE=https://<domain>` and `WEBSITE_BASE=/`, and add the
   domain under Settings → Pages.
4. Actions → **Website** → Run workflow → branch `main`, then approve the `github-pages`
   deployment.
5. Verify before announcing it:
   `curl -fsSI https://persistora-labs.github.io/persistora-db/ | head -1` must print
   `HTTP/2 200`. Also open `/persistora-db/api/` and check the canonical URL in the page
   source.

## 7. Maintainer checklist (updated 2026-12-04, after the transfer)

- [x] Rebrand merged on `main` (PR #39, `20fd39a`; CI 18/18 and release dry run on the PR head).
- [ ] Decide on the conflicts in §1; optionally register a domain (no purchase is required).
- [x] Create the `persistora-labs` org (§4.1) and transfer and rename the repository (§4.2): done 2026-12-04, `Persistora-Labs/persistora-db`.
- [x] Run `bash scripts/verify-transfer.sh` until it prints `transfer verified` (§4.4); update every clone's `origin` (`git remote set-url origin https://github.com/Persistora-Labs/persistora-db.git`).
- [ ] Reinstall GitHub Apps on the org for `persistora-db` only; approve OAuth apps individually (§4.2 step 5).
- [ ] Create environments `release`, `pypi`, `npm`, `github-pages` with required reviewers.
- [ ] Add trusted publishers: PyPI pending publisher `persistora`; npm org `persistora-labs`.
- [ ] Enable Pages and deploy the site (§6); verify the public URL before announcing it.
- [ ] Approve release path B (`v0.4.0-alpha.1`, §5), review and merge PR #41, then RELEASE_CHECKLIST.md; nothing is tagged until then.
- [x] Set the repository description, homepage and topics (done 2026-12-04, FINAL_STATUS_2026-12-05.md §4).
- [ ] After the first release: make the three GHCR packages public (RELEASE_CHECKLIST.md §4).
