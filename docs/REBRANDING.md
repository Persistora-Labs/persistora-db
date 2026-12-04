# Rebranding: Cognivex DB → Persistora DB

Status on 2026-12-04: the code, packages, images, chart, website and docs are renamed
in this repository. The GitHub organization does not exist yet, the repository has not
been transferred, and nothing has been published. Only the maintainer does those steps
(§4–§7). Agents never transfer, publish, tag or change settings (AGENTS.md §4, §6).

| Item | Value |
|---|---|
| Parent organization | Persistora Labs, an umbrella for future products |
| Product | Persistora DB |
| Product identifier | `persistora` |
| GitHub organization | `persistora-labs` |
| Repository | `persistora-labs/persistora-db` |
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
| GitHub org `persistora-labs` | **Free** (404) | `gh api users/persistora-labs` |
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
| Repository | `https://github.com/vsakati6691/COGNIVEX` | `https://github.com/persistora-labs/persistora-db` |
| Website | `https://vsakati6691.github.io/COGNIVEX/` (never deployed) | `https://persistora-labs.github.io/persistora-db/` (not deployed, §6) |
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

## 4. Organization migration (maintainer only; do not let an agent do this)

Goal: `https://github.com/persistora-labs/persistora-db`, with history, every branch,
PR, issue, ruleset and CI run preserved. **Transfer the existing repository. Never
create an empty replacement repository**, and never create a repository named
`COGNIVEX` under `vsakati6691` afterwards: GitHub deletes the redirects permanently if
you do.

State checked on 2026-12-04: the repository is public with 0 forks, 0 tags, 0 Actions
secrets or variables, no environments and no Pages site. It has two `main` rulesets:
"required CI and history protection" (active) and "pull request review" (disabled).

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
4. Update every local clone and worktree:
   `git remote set-url origin https://github.com/persistora-labs/persistora-db.git`.

### 4.3 After the transfer

- **Merge order.** This PR's links, the `release.yml` guard
  (`github.repository == 'persistora-labs/persistora-db'`), cosign identities and Pages
  URLs all assume the new location. Transfer **before** merging it. Before the transfer
  the new links 404, and the release job refuses to run (it fails closed).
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
  `https://github.com/persistora-labs/persistora-db/.github/workflows/release.yml@refs/tags/v…`.
  Nothing was signed under the old identity.
- **Dependabot, CODEOWNERS (`@vsakati6691`) and issue templates** need no change. Re-enable
  private vulnerability reporting if it was on, and check it in Settings → Code security.
- **MCP Registry**: publish as `io.github.persistora-labs/persistora-db`, with
  `mcp-publisher login github` as a member of `persistora-labs` (REGISTRIES.md §2).

## 5. Release readiness: `v0.3.0-alpha.1`

The recommended candidate `79906f08a4717d48dc562e9c119846f0203e3a0e` (Phase 7) predates
both the rebrand and the v0.4 experimental work (SQL subset, change feed, lifecycle,
snapshots, writable branches, OIDC) that is now on `main`. The version stays
`0.3.0-alpha.1`. No technical reason requires a change.

**Recommended path.** Every step is a maintainer action unless marked; gates are unchanged.

1. Merge this PR into `main` after the transfer (§4).
2. Maintainer: `git push origin 79906f08a4717d48dc562e9c119846f0203e3a0e:refs/heads/release/v0.3`.
3. Agent or contributor: from `release/v0.3`, branch `chore/persistora-rebrand-v0.3` and
   apply the same rebrand to that older tree: `docs/REBRANDING.md`, the compat module
   and its tests, the legacy identifiers above, and no v0.4 features. Open a PR into
   `release/v0.3`. CI and the release dry run run on it (`pull_request`).
4. Maintainer: merge that PR into `release/v0.3` (merge commit `R`).
5. `R` must be on `main` for the pre-flight, which accepts only commits that are
   identical to or behind `main`. Do **not** relax that check. Record the ancestry
   without changing `main`'s files:
   ```bash
   git fetch origin && git switch -c chore/merge-release-v0.3 origin/main
   git merge -s ours --no-ff origin/release/v0.3 -m "chore: record release/v0.3 (rebranded v0.3.0-alpha.1) in main's history"
   git push -u origin chore/merge-release-v0.3     # PR into main; merge with "Create a merge commit" (not squash/rebase)
   ```
6. Maintainer: run CI and the dry run on exactly `R`:
   `gh workflow run ci.yml --ref release/v0.3` and
   `gh workflow run release-dry-run.yml --ref release/v0.3`. Both must succeed. Then
   follow RELEASE_CHECKLIST.md §2–§6 with `R` in place of `79906f0`.
7. Afterwards, bump `main` to `0.4.0-alpha.1`. Keep v0.4 work on `main` only.

The alternative is to tag the rebranded `main`. That is simpler, but it ships every v0.4
experimental endpoint in the first public alpha, which the earlier release decision
avoided. Relaxing the pre-flight to accept `release/*` commits would weaken a release
gate, so it is not proposed.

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

## 7. Maintainer checklist

- [ ] Decide on the conflicts in §1; optionally register a domain.
- [ ] Create the `persistora-labs` org (§4.1) and transfer and rename the repository (§4.2).
- [ ] Check that the rulesets still require the five CI jobs; recreate them if not.
- [ ] Review and merge this PR (merge commit, after the transfer).
- [ ] Create environments `release`, `pypi`, `npm`, `github-pages` with required reviewers.
- [ ] Add trusted publishers: PyPI pending publisher `persistora`; npm org `persistora-labs`.
- [ ] Enable Pages and deploy the site (§6).
- [ ] Release path for `v0.3.0-alpha.1` (§5).
- [ ] After the first release: make the three GHCR packages public (RELEASE_CHECKLIST.md §4).
