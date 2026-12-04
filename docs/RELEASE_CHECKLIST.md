# Release checklist: v0.3.0-alpha.1 (first public alpha)

One page for the maintainer. Agents never run the steps marked **maintainer**: tagging,
publishing, merging, changing package visibility, environments, secrets or rulesets
(AGENTS.md §4, §6). Every command below is exact; run them from a clean clone.
Background and failure handling: [RELEASE_PROCESS.md](RELEASE_PROCESS.md).

## What gets released

| Artifact | Where | Built by | Integrity |
|---|---|---|---|
| Persistora DB image, linux/amd64 + linux/arm64 (native runners) | `ghcr.io/persistora-labs/persistora-db:0.3.0-alpha.1` | `release.yml` (tag) | cosign keyless signature, GitHub build-provenance attestation, BuildKit SLSA provenance + SBOM, SPDX SBOM release asset |
| Persistora Studio image, linux/amd64 + linux/arm64 (native runners) | `ghcr.io/persistora-labs/persistora-studio:0.3.0-alpha.1` | `release.yml` (tag) | same as above |
| Helm chart, both image digests pinned in its defaults | `oci://ghcr.io/persistora-labs/charts/persistora-db --version 0.3.0-alpha.1` | `release.yml` (tag) | cosign keyless signature on the OCI digest, build-provenance attestation on the `.tgz` |
| SBOMs (SPDX), chart `.tgz` | **draft** GitHub release assets | `release.yml` (tag) | |
| Python SDK `persistora==0.3.0a1` | PyPI | `publish-packages.yml` (manual, from the tag) | trusted publishing (OIDC) + PyPI attestations |
| TypeScript SDK `@persistora-labs/sdk@0.3.0-alpha.1` (dist-tag `next`) | npm | by hand for this first version (see §1.4), `publish-packages.yml` afterwards | trusted publishing + npm provenance from the second version on |

Nothing needs a repository secret: images and chart use `GITHUB_TOKEN` and keyless
Sigstore signing; PyPI and npm use OIDC trusted publishing.

## 0. Which commit to release (maintainer decision, updated 2026-12-04, rebrand)

> **Status 2026-12-04 (verified).** No release candidate exists yet. The repository is
> not transferred and has no environments, so every publishing workflow fails closed
> today: `release.yml` skips outside `persistora-labs/persistora-db`,
> `publish-packages.yml` refuses `publish: true` there, and the pre-flight fails on the
> missing environments. Choose path A (rebranded `release/v0.3` from `79906f0`) or path B
> (`main` as `0.4.0-alpha.1`) in [REBRANDING.md §5](REBRANDING.md#5-release-readiness-v030-alpha1).
> For path A, attach `bash scripts/ci/release-scope.sh 79906f08a4717d48dc562e9c119846f0203e3a0e <candidate>`
> (must pass) to the release PR; for both paths, CI **and** the release dry run must
> succeed on the exact SHA you tag.

> **Rebrand (2026-12-04).** The project is now Persistora DB, at
> `persistora-labs/persistora-db` once the maintainer transfers it. `79906f0` predates the
> rebrand. The rebranded `v0.3.0-alpha.1` candidate is cut from it on `release/v0.3`
> and recorded in `main`'s history without relaxing the pre-flight:
> [REBRANDING.md §5](REBRANDING.md#5-release-readiness-v030-alpha1). Everything below
> still applies, with that candidate's SHA in place of `79906f0`. Transfer the repository
> and create the environments first ([REBRANDING.md §4](REBRANDING.md#4-organization-migration-maintainer-only-do-not-let-an-agent-do-this)).

### Earlier decision (2026-12-03, Phase 9)

Verified on 2026-12-03 (Phase 9 baseline):

| Commit | What it is | CI | Release dry run on this exact SHA |
|---|---|---|---|
| `79906f08a4717d48dc562e9c119846f0203e3a0e` | Phase 7 release candidate (merged as PR #29), on `main` (`compare main...79906f0` → `behind`) | [47199393798](https://github.com/Persistora-Labs/persistora-db/actions/runs/47199393798) success | **none yet.** [47189699557](https://github.com/Persistora-Labs/persistora-db/actions/runs/47189699557) passed on `999ae1a`, whose tree is identical, but the pre-flight requires the exact SHA |
| `f9382292de2b804fef2fdf20966860a1d5d1e895` | `main` after Phase 8 (PR #33, which contains #30–#32): adds the experimental SQL subset, change feed and lifecycle | [47257193118](https://github.com/Persistora-Labs/persistora-db/actions/runs/47257193118) success | none yet (the Phase 8 PR dry run [47214791168](https://github.com/Persistora-Labs/persistora-db/actions/runs/47214791168) ran on the PR head) |

Both commits carry version `0.3.0-alpha.1` everywhere (`scripts/check-versions.sh`).
Phase 9 (snapshots, new MCP tools, flagship example) is **v0.4 experimental work** on
draft PRs. It is not part of `v0.3.0-alpha.1`.

**Recommendation: tag `v0.3.0-alpha.1` on `79906f0`.** This is the reviewed Phase 7
candidate. It does not ship Phase 8's experimental endpoints in the first public alpha.
The release pre-flight accepts it because it is on `main` (`behind`). It still needs a
release dry run on exactly that SHA, and `workflow_dispatch` runs on a branch tip, so a
branch has to point at it. Maintainer commands:

```bash
git fetch origin
SHA=79906f08a4717d48dc562e9c119846f0203e3a0e
git push origin "$SHA:refs/heads/release/v0.3"          # maintenance branch (maintainer)
gh workflow run release-dry-run.yml --ref release/v0.3
gh run list --workflow release-dry-run.yml --commit "$SHA" --limit 1 --json databaseId,status
GITHUB_REPOSITORY=persistora-labs/persistora-db bash scripts/ci/release-preflight.sh "$SHA" release pypi npm
```

Then continue at §2 with `SHA` set as above (not `origin/main`), and tag in §3. Later
`0.3.x` fixes go to `release/v0.3` by PR, are cherry-picked from `main`, and need
their own CI and dry run.

**Alternative: tag current `main` (`f938229`).** Dispatch the dry run with
`--ref main`. This ships the Phase 8 endpoints, which are documented as experimental,
in the alpha. Choose this only if you want them in it.

- [ ] Decide `79906f0` (recommended) or `f938229`. Agents do not create the branch or
  the tag.
- [ ] After tagging, bump `main` to `0.4.0-alpha.1` in one PR (Cargo workspace, chart
  `version`/`appVersion`, Studio and TypeScript `package.json`, Python `0.4.0a1`;
  `scripts/check-versions.sh` must agree) so v0.4 work is never confused with the
  release. This is not done yet, because bumping before the decision would break the
  alternative.
- [ ] Read DEVELOPMENT_STATUS.md for what is measured and what is still pending.

## 1. One-time configuration (maintainer)

`release.yml` and `publish-packages.yml` run `scripts/ci/release-preflight.sh` first and
**stop** unless this section is done. As of 2026-12-02 the repository has **no**
environments (`gh api repos/persistora-labs/persistora-db/environments` → `total_count: 0`);
without the pre-flight GitHub would create them on first use with no protection.

### 1.1 Environments

Settings → Environments → New environment, three times: `release`, `pypi`, `npm`. For each:

- [ ] **Required reviewers**: you. If you are the only maintainer, leave "Prevent
      self-review" off, otherwise nobody can approve.
- [ ] **Deployment branches and tags** → "Selected branches and tags" → add a **tag** rule
      `v*` (no branch rules).
- [ ] No environment secrets.

Check (prints one line per environment with `required_reviewers` and a non-null policy):

```bash
gh api repos/persistora-labs/persistora-db/environments \
  --jq '.environments[] | {name, rules: [.protection_rules[].type], policy: .deployment_branch_policy}'
```

### 1.2 Repository settings

- [ ] Settings → Actions → General → Workflow permissions: "Read repository contents"
      (verified 2026-12-02: `default_workflow_permissions: read`). Every job declares
      its own write permissions.
- [ ] Recommended: a tag ruleset (Settings → Rules → Rulesets → New tag ruleset) that
      targets `v*` and restricts creation, update and deletion to maintainers. Agents never
      create or edit rulesets.

### 1.3 PyPI trusted publisher (pending publisher)

Verified against <https://docs.pypi.org/trusted-publishers/creating-a-project-through-oidc/>
on 2026-12-02. On pypi.org → your account → Publishing → "Add a new pending publisher" →
GitHub:

- [ ] PyPI project name `persistora`, owner `persistora-labs`, repository `persistora-db`, workflow
      `publish-packages.yml`, environment `pypi`.
- [ ] A pending publisher does **not** reserve the name; if someone registers `persistora`
      first the publisher is invalidated. Check <https://pypi.org/project/persistora/> is
      still free shortly before publishing.
- `pypa/gh-action-pypi-publish` (v1.14.3, pinned) uploads PEP 740 attestations by default
  with trusted publishing; no token is configured anywhere.

### 1.4 npm (first version by hand, then trusted publishing)

Verified against <https://docs.npmjs.com/trusted-publishers> and the npm `npm trust`
manual on 2026-12-02: trusted publishing needs npm CLI ≥ 11.5.1 and Node ≥ 22.14.0 (the
workflow checks npm), `id-token: write` (set), a `repository.url` in `package.json` that
matches the GitHub repository (it does), and the package **must already exist** on the
registry. A new trusted-publisher configuration must complete a publish within 2 days
or it expires. Provenance is automatic for a public package published this way.

- [ ] The npm organization `persistora-labs` (scope `@persistora-labs`) exists and you own it.
- [ ] **First version (`0.3.0-alpha.1`) by hand**, from the tarball CI built on the tag
      (after §3, from the `sdk-packages` artifact of the publish-packages dry run in §6):
      ```bash
      gh run download <publish-packages-dry-run-id> -n sdk-packages -D sdk-packages
      npm publish sdk-packages/npm/persistora-sdk-0.3.0-alpha.1.tgz --access public --tag next
      ```
      (interactive login with 2FA; no long-lived token). Alternatively
      `npm stage publish` the same tarball and promote it on npmjs.com. This version has
      **no** npm provenance; say so in the release notes.
- [ ] Then, right before the next release (the configuration expires after 2 days
      without a publish): npmjs.com → `@persistora-labs/sdk` → Settings → Trusted publishing →
      GitHub Actions: organization or user `persistora-labs`, repository `persistora-db`, workflow
      filename `publish-packages.yml`, environment `npm` (or `npm trust github …` with
      npm ≥ 11.10.0; see `npm trust github --help`). Then set Publishing access to
      "Require two-factor authentication and disallow tokens".
- `publish-packages.yml` skips the npm job's publish step when the version already exists,
  so running it with `publish=true` for `0.3.0-alpha.1` publishes only to PyPI.

## 2. Pre-flight on the exact commit (maintainer verifies)

All gates are checked on **one commit**, the one you will tag. A merge after the dry run
moves `main` and the pre-flight will reject the old commit.

```bash
git fetch origin
SHA=$(git rev-parse origin/main)
echo "$SHA"
```

- [ ] The release PRs are merged by a human; nothing merged is stranded on another branch.
      For every merged PR's base branch other than `main` this prints nothing:
      `git log --oneline origin/main..origin/<base-branch>`
- [ ] **CI green on `$SHA`** (all jobs, including the five required checks, `quickstart`,
      `release readiness drills` (upgrade from v0.2, mixed versions, replicas, HTTPS,
      backup/restore, PostgreSQL TLS), `kubernetes e2e (kind)`, `python sdk package`,
      `typescript sdk`, `studio`, `live clients`):
      `gh run list --workflow CI --commit "$SHA" --json conclusion,url`
- [ ] **Release dry run green on `$SHA`** (native amd64 + arm64 builds and smoke tests of
      both images, SBOMs, critical-CVE gate, digest pin, `helm package`, Kind install of the
      packaged chart with Studio and the Playwright suite). Pull-request runs are on the
      PR head, not the merge commit, so dispatch it on `main`:
      ```bash
      gh workflow run release-dry-run.yml --ref main
      gh run list --workflow release-dry-run.yml --commit "$SHA" --limit 1 --json databaseId,status
      gh run watch <databaseId>
      ```
- [ ] The same check the release runs, locally:
      `GITHUB_REPOSITORY=persistora-labs/persistora-db bash scripts/ci/release-preflight.sh "$SHA" release pypi npm`
      → `release pre-flight passed`.
- [ ] Versions agree (Cargo workspace, chart `version`/`appVersion`, Studio and TypeScript
      `package.json`, Python `0.3.0a1`): `git checkout "$SHA" && bash scripts/check-versions.sh`
      prints `0.3.0-alpha.1`.
- [ ] `docs/api/openapi.json` is current:
      `cargo run -q -p persistora-server -- openapi | diff - docs/api/openapi.json`
- [ ] `CHANGELOG.md` has the `0.3.0-alpha.1` section; `docs/DEVELOPMENT_STATUS.md` lists the
      evidence (run URLs) and known limitations.

## 3. Tag (maintainer)

`git tag -s` needs a configured signing key (GPG, or SSH with `gpg.format=ssh`).

```bash
git tag -s v0.3.0-alpha.1 "$SHA" -m "Persistora v0.3.0-alpha.1"
git tag -v v0.3.0-alpha.1
git push origin v0.3.0-alpha.1
gh run watch "$(gh run list --workflow release.yml --limit 1 --json databaseId -q '.[0].databaseId')"
```

`release.yml`: pre-flight + versions (tag = Cargo = chart = SDKs) → 4 native builds
(2 images × 2 architectures, pushed untagged by digest) → smoke test + critical-CVE gate
per digest → multi-arch index and tags per image → provenance attestation, SBOM, cosign
signature per image → chart with both digests pinned, pushed, signed, attested →
anonymous pull + signature + provenance verification → **draft** GitHub release.

Approve the `release` environment three times: the 4 builds, the 2 image publishes, the
chart publish (`gh run view <run-id>` or the run page → "Review deployments").

## 4. First release only: make the packages public (maintainer)

GHCR creates new packages **private**, and a package does not inherit the repository's
visibility (verified 2026-12-02,
<https://docs.github.com/en/packages/learn-github-packages/configuring-a-packages-access-control-and-visibility>).
So on the first release the `verify` job **fails** (anonymous pull denied) and the draft
release is skipped. That is expected.

- [ ] For each package, Package settings → Danger Zone → Change visibility → **Public**.
      This cannot be undone.
      - <https://github.com/orgs/persistora-labs/packages/container/package/persistora-db/settings>
      - <https://github.com/orgs/persistora-labs/packages/container/package/persistora-studio/settings>
      - <https://github.com/orgs/persistora-labs/packages/container/package/charts%2Fpersistora-db/settings>
- [ ] The images are linked to the repository through their
      `org.opencontainers.image.source` label; the chart is not: on its page use
      "Connect repository" → `persistora-labs/persistora-db`. Under "Manage Actions access" the
      repository must keep **Write** on all three (future releases push with
      `GITHUB_TOKEN`).
- [ ] Anonymous pull, with empty credentials:
      ```bash
      export DOCKER_CONFIG=$(mktemp -d) HELM_REGISTRY_CONFIG=$(mktemp -d)/config.json
      docker pull ghcr.io/persistora-labs/persistora-db:0.3.0-alpha.1
      docker pull ghcr.io/persistora-labs/persistora-studio:0.3.0-alpha.1
      helm pull oci://ghcr.io/persistora-labs/charts/persistora-db --version 0.3.0-alpha.1 -d /tmp
      ```
- [ ] Re-run the failed jobs (`verify`, then `github-release` runs):
      `gh run rerun <run-id> --failed` and `gh run watch <run-id>`.

## 5. Verify like a user (anyone, no registry credentials; `gh` needs a login)

```bash
V=0.3.0-alpha.1
ID='^https://github.com/Persistora-Labs/persistora-db/\.github/workflows/release\.yml@refs/tags/v'
ISS=https://token.actions.githubusercontent.com
for img in ghcr.io/persistora-labs/persistora-db ghcr.io/persistora-labs/persistora-studio; do
  docker buildx imagetools inspect "$img:$V"      # linux/amd64 and linux/arm64
  cosign verify "$img:$V" --certificate-identity-regexp "$ID" --certificate-oidc-issuer "$ISS" > /dev/null && echo "signed: $img"
  gh attestation verify "oci://$img:$V" --repo Persistora-Labs/persistora-db
done
cosign verify "ghcr.io/persistora-labs/charts/persistora-db:$V" --certificate-identity-regexp "$ID" --certificate-oidc-issuer "$ISS" > /dev/null && echo "signed: chart"
helm pull oci://ghcr.io/persistora-labs/charts/persistora-db --version "$V"
gh attestation verify "persistora-db-$V.tgz" --repo Persistora-Labs/persistora-db
helm show values "persistora-db-$V.tgz" | grep 'digest: "sha256:'   # two lines: server, Studio
```

The digests must equal the ones in the draft release notes.

Install the published chart (Kind, demo PostgreSQL, as in `scripts/k8s-e2e.sh`):

```bash
kind create cluster --name persistora-release
kubectl create namespace persistora
# demo database + roles + Secrets: follow docs/deployment/KUBERNETES.md with
# deploy/kubernetes/postgres-demo.yaml and charts/persistora-db/examples/values-local.yaml
helm install persistora-db oci://ghcr.io/persistora-labs/charts/persistora-db --version "$V" \
  -n persistora -f charts/persistora-db/examples/values-local.yaml --set studio.enabled=true --wait
helm test persistora-db -n persistora
kubectl -n persistora get pods -o jsonpath='{range .items[*]}{.spec.containers[*].image}{"\n"}{end}'   # image@sha256 refs
kind delete cluster --name persistora-release
```

## 6. Publish the SDKs (maintainer)

Dry run from the tag first (builds, `twine check`, installs the wheel and the npm tarball
in clean environments and imports them; publishes nothing), then for real. Approve the
`pypi` (and `npm`) environment when asked.

```bash
gh workflow run publish-packages.yml --ref v0.3.0-alpha.1 -f publish=false
gh run watch "$(gh run list --workflow publish-packages.yml --limit 1 --json databaseId -q '.[0].databaseId')"
# npm 0.3.0-alpha.1 by hand from that run's artifact (§1.4), then:
gh workflow run publish-packages.yml --ref v0.3.0-alpha.1 -f publish=true
```

Check in clean environments:

```bash
python3 -m venv /tmp/cx && /tmp/cx/bin/pip install persistora==0.3.0a1 \
  && /tmp/cx/bin/python -c "import persistora, importlib.metadata as m; print(m.version('persistora'), persistora.Persistora)"
pipx run pypi-attestations verify pypi --repository https://github.com/Persistora-Labs/persistora-db \
  pypi:persistora-0.3.0a1-py3-none-any.whl
npm view @persistora-labs/sdk@0.3.0-alpha.1 version dist-tags   # `next` = 0.3.0-alpha.1, no `latest` change
mkdir /tmp/cxjs && cd /tmp/cxjs && npm init -y > /dev/null && npm install @persistora-labs/sdk@0.3.0-alpha.1 \
  && node --input-type=module -e "import { VERSION } from '@persistora-labs/sdk'; console.log(VERSION)" \
  && npm audit signatures   # registry signatures; provenance only from the second version on
```

## 7. Publish the GitHub release (maintainer)

Review the draft: notes, both image digests, chart digest, the two SBOMs and the chart
`.tgz`; add the npm-provenance note for this version. It is already marked pre-release.
Publish it.

## Rollback and yank

Tags and published versions are **never moved, overwritten or reused**; fix forward with
`v0.3.0-alpha.2`. What to do depends on how far the release got:

| Situation | Action |
|---|---|
| Pre-flight, build, smoke or CVE gate failed | Nothing was tagged in the registry (per-arch digests are untagged). Fix on `main`, then tag `v0.3.0-alpha.2`. Delete nothing. |
| Failed after image tags exist (attestation, chart, verify) | `gh run rerun <run-id> --failed`. If the artifact itself is wrong, release `v0.3.0-alpha.2`. |
| Draft release is wrong, not yet published | Fix the notes, or `gh release delete v0.3.0-alpha.1` (the git tag stays). |
| Published GitHub release is bad | Edit it: title prefix "DO NOT USE", link the fixed version; unmark "latest". |
| Bad image or chart | Release a fixed version and say so in the bad release. Deleting a GHCR version is permanent and breaks every install pinned by digest; do it only for a leaked secret or malicious content, and record why. |
| Bad PyPI release | pypi.org → `persistora` → Manage → Releases → `0.3.0a1` → Options → **Yank** (with a reason). Pinned installs still work; resolvers skip it. Never delete. |
| Bad npm release | `npm deprecate @persistora-labs/sdk@0.3.0-alpha.1 "<reason>; use 0.3.0-alpha.2"` and `npm dist-tag add @persistora-labs/sdk@0.3.0-alpha.2 next`. Avoid `npm unpublish` (version numbers can never be reused). |
