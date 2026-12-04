# Release-day runbook: v0.4.0-alpha.1 (2026-12-05)

One page, in order, for the **maintainer**. It condenses
[RELEASE_CHECKLIST.md](RELEASE_CHECKLIST.md) (the full reference) and adds the release-SHA
decision and the state found on 2026-12-04. Agents do not tag, publish, merge, change
package visibility, environments or rulesets (AGENTS.md §4, §6). Post-release development
lives on separate branches (§12) and does not touch anything below.

## 0. Release SHA decision (recommendation; the maintainer decides)

Facts checked 2026-12-04 (`git diff --stat 168b6ce 31fe48a`, `gh run list --commit …`,
`scripts/ci/release-preflight.sh --report`):

| | `168b6ce984654fea58bfd3fc2d6c406f2621d08e` | `31fe48a9530ee7d78196cb257adb6c10e08b0408` (main) |
|---|---|---|
| What it is | merge of PR #42 (launch materials) | merge of PR #43 = `168b6ce` + 2 docs commits |
| Code, migrations, chart, workflows, SDKs | — | **identical** to `168b6ce` (only 6 files under `docs/` differ: DEVELOPMENT_STATUS, FINAL_STATUS, HANDOVER, RELEASE_CHECKLIST, TEST_REPORT, LIVE_DEMO_3MIN) |
| CI on exactly this commit | push run 47415355545 **success (18/18)** | push run 47422327701 **failure**: one flaky Rust unit test (`segment_excerpts_merge_overlaps_and_never_repeat_text` matched `"567"` inside a random memory id); same code passed on `168b6ce`; test fix in PR #47 |
| Release dry run on exactly this commit | run 47415892210 **success (7/7)** | **none** (docs-only PRs do not trigger it; needs a dispatch) |
| Website deployed from it | yes (run 47415863576) | no |
| Pre-flight (commit + runs) | passes | **fails** today: CI failed and no dry run |

**Recommendation: tag `168b6ce`.** It is the commit every gate was proven on, and
`31fe48a` adds no code, only the documents that record `168b6ce`'s evidence, and its
own CI run failed on a flaky test. Tagging `31fe48a` would need a CI re-run
(`gh run rerun 47422327701 --failed`) **and** a dispatched dry run
(`gh workflow run release-dry-run.yml --ref main`) to both finish green first, for no
change in what ships. Do not merge PR #47 (or anything else) as a prerequisite: it is a
test-only fix and is not needed to release `168b6ce`. Either way, if
anything else merges into `main` first, keep tagging the SHA you verified, never
`origin/main`.

```bash
git fetch origin
SHA=168b6ce984654fea58bfd3fc2d6c406f2621d08e
git merge-base --is-ancestor "$SHA" origin/main && echo "on main"
git diff --stat "$SHA" origin/main -- . ':!docs'        # must print nothing
gh run list --commit "$SHA" --json workflowName,conclusion,url
```

## 1. GitHub environments (blocking; found 2026-12-04)

| Environment | State on 2026-12-04 | Needed |
|---|---|---|
| `release` | exists, tag policy `v*`, **no required reviewers** | add yourself as required reviewer |
| `pypi` | **missing** | create: required reviewer + tag rule `v*` |
| `npm` | **missing** | create: required reviewer + tag rule `v*` |
| `github-pages` | exists, branch policy `main`, no reviewer | optional reviewer |

Settings → Environments → (new / edit) → Required reviewers: you ("Prevent self-review"
off if you are the only maintainer) → Deployment branches and tags: Selected → tag rule
`v*` → no secrets. Then:

```bash
gh api repos/Persistora-Labs/persistora-db/environments \
  --jq '.environments[] | {name, rules: [.protection_rules[].type], policy: .deployment_branch_policy}'
# release, pypi, npm each show "required_reviewers" and a non-null policy
```

PyPI pending publisher and npm org: RELEASE_CHECKLIST.md §1.3–§1.4 (check
<https://pypi.org/project/persistora/> is still unclaimed right before publishing).

## 2. Release pre-flight (needs `jq`; on Windows run it in WSL or Git Bash with jq)

```bash
GITHUB_REPOSITORY=Persistora-Labs/persistora-db bash scripts/ci/release-preflight.sh "$SHA" release pypi npm
# expect: release pre-flight passed
git checkout --detach "$SHA" && bash scripts/check-versions.sh      # expect 0.4.0-alpha.1
cargo run -q -p persistora-server -- openapi | diff - docs/api/openapi.json && echo "openapi current"
git checkout -
```

Stop here if anything fails. Do not edit the candidate to make a check pass; fix on a
branch, merge, and re-run CI + dry run on the new SHA.

## 3. Signed tag

```bash
git config --get user.signingkey || echo "configure a GPG or SSH signing key first"
git tag -s v0.4.0-alpha.1 "$SHA" -m "Persistora DB v0.4.0-alpha.1 (public alpha; experimental features labelled)"
git tag -v v0.4.0-alpha.1
git rev-parse v0.4.0-alpha.1^{commit}          # must equal $SHA
git push origin v0.4.0-alpha.1
```

## 4. GitHub Actions approvals (Release workflow)

```bash
RUN=$(gh run list --workflow release.yml --limit 1 --json databaseId -q '.[0].databaseId')
gh run watch "$RUN"
```

Approve the `release` environment **three times** on the run page ("Review deployments"):
4 native builds → 2 image publishes → chart publish.

## 5. Docker and Helm publication (first release only: make packages public)

The `verify` job **fails on the first release** because GHCR creates packages private.
That is expected. For each package: Package settings → Change visibility → **Public**
(irreversible):

- <https://github.com/orgs/persistora-labs/packages/container/package/persistora-db/settings>
- <https://github.com/orgs/persistora-labs/packages/container/package/persistora-studio/settings>
- <https://github.com/orgs/persistora-labs/packages/container/package/charts%2Fpersistora-db/settings>
  (also "Connect repository" → `Persistora-Labs/persistora-db`; keep Actions access **Write** on all three)

```bash
gh run rerun "$RUN" --failed && gh run watch "$RUN"      # verify, then the draft release job
```

## 6. Anonymous artifact verification (no registry credentials)

```bash
export DOCKER_CONFIG=$(mktemp -d) HELM_REGISTRY_CONFIG=$(mktemp -d)/config.json
V=0.4.0-alpha.1
ID='^https://github.com/Persistora-Labs/persistora-db/\.github/workflows/release\.yml@refs/tags/v'
ISS=https://token.actions.githubusercontent.com
for img in ghcr.io/persistora-labs/persistora-db ghcr.io/persistora-labs/persistora-studio; do
  docker pull "$img:$V"
  docker buildx imagetools inspect "$img:$V"           # linux/amd64 + linux/arm64
  cosign verify "$img:$V" --certificate-identity-regexp "$ID" --certificate-oidc-issuer "$ISS" > /dev/null && echo "signed: $img"
  gh attestation verify "oci://$img:$V" --repo Persistora-Labs/persistora-db
done
helm pull oci://ghcr.io/persistora-labs/charts/persistora-db --version "$V"
cosign verify "ghcr.io/persistora-labs/charts/persistora-db:$V" --certificate-identity-regexp "$ID" --certificate-oidc-issuer "$ISS" > /dev/null && echo "signed: chart"
gh attestation verify "persistora-db-$V.tgz" --repo Persistora-Labs/persistora-db
helm show values "persistora-db-$V.tgz" | grep 'digest: "sha256:'   # two digests = draft release notes
```

## 7. GitHub prerelease

Review the **draft** release (notes, both image digests, chart digest, two SBOMs, chart
`.tgz`). Add: "experimental: SQL query interface, change feed, lifecycle, snapshots,
writable branches, OIDC" and "npm 0.4.0-alpha.1 has no provenance (first version published
by hand)". It is already a pre-release. Publish:

```bash
gh release view v0.4.0-alpha.1 --json isDraft,isPrerelease,assets -q '{isDraft,isPrerelease,assets:[.assets[].name]}'
gh release edit v0.4.0-alpha.1 --draft=false --prerelease
```

## 8. SDK publication

```bash
gh workflow run publish-packages.yml --ref v0.4.0-alpha.1 -f publish=false      # dry run from the tag
PUB=$(gh run list --workflow publish-packages.yml --limit 1 --json databaseId -q '.[0].databaseId'); gh run watch "$PUB"
gh run download "$PUB" -n sdk-packages -D sdk-packages
npm login                                                                       # interactive, 2FA
npm publish sdk-packages/npm/persistora-sdk-0.4.0-alpha.1.tgz --access public --tag next
gh workflow run publish-packages.yml --ref v0.4.0-alpha.1 -f publish=true       # PyPI (npm step skips: exists)
gh run watch "$(gh run list --workflow publish-packages.yml --limit 1 --json databaseId -q '.[0].databaseId')"   # approve `pypi`
```

Check:

```bash
python3 -m venv /tmp/px && /tmp/px/bin/pip install persistora==0.4.0a1 \
  && /tmp/px/bin/python -c "import persistora, importlib.metadata as m; print(m.version('persistora'))"
npm view @persistora-labs/sdk@0.4.0-alpha.1 version dist-tags                    # next = 0.4.0-alpha.1
```

## 9. Website deployment

The site was deployed from `168b6ce`. Redeploy only if `main` changed site inputs since
(it has not as of `31fe48a`):

```bash
git diff --stat 168b6ce origin/main -- website README.md docs/QUICKSTART.md   # empty = no redeploy needed
gh workflow run website.yml --ref main                                          # only if the line above is not empty
curl -fsS https://persistora-labs.github.io/persistora-db/ | grep -o '0\.4\.0-alpha\.1' | head -1
```

## 10. Final smoke tests (clean machine, Docker)

```bash
git clone https://github.com/Persistora-Labs/persistora-db.git /tmp/px-smoke && cd /tmp/px-smoke
git checkout v0.4.0-alpha.1
bash scripts/quickstart.sh                    # PostgreSQL + Persistora + Studio
curl -fsS http://127.0.0.1:8080/health && curl -fsS http://127.0.0.1:8080/ready
bash scripts/demo-cli.sh                      # asserted CLI demo (same as CI quickstart job)
docker compose down -v                        # throwaway clone only: -v deletes its volume
```

Then the Kind install of the **published** chart: RELEASE_CHECKLIST.md §5 (second block).

## 11. Rollback and failure handling

Never move, reuse or overwrite a tag or a published version; fix forward with
`v0.4.0-alpha.2`.

| Failure | Action |
|---|---|
| Pre-flight fails | Fix environments (§1) and re-run: `gh run rerun "$RUN"`. No tag change needed. |
| Build, smoke or CVE gate fails | Nothing is tagged in GHCR. Fix on a branch → PR → merge → CI + dry run on the new SHA → tag `v0.4.0-alpha.2`. Leave the `v0.4.0-alpha.1` tag in place. |
| `verify` fails (first release) | Expected until packages are public (§5); then `gh run rerun "$RUN" --failed`. |
| Attestation/chart push flake | `gh run rerun "$RUN" --failed`. |
| Draft release wrong | Edit it, or `gh release delete v0.4.0-alpha.1` (keeps the git tag). |
| Published release bad | Title prefix "DO NOT USE", link the fix, publish `v0.4.0-alpha.2`. |
| Bad image/chart | Publish a fix and say so. Delete a GHCR version only for a leaked secret or malicious content. |
| Bad PyPI release | pypi.org → `persistora` → Releases → `0.4.0a1` → **Yank** (with reason). |
| Bad npm release | `npm deprecate @persistora-labs/sdk@0.4.0-alpha.1 "<reason>; use 0.4.0-alpha.2"`; `npm dist-tag add @persistora-labs/sdk@0.4.0-alpha.2 next`. |
| Website broken | Deploys run from `main` only: revert the site change by PR, merge, then `gh workflow run website.yml --ref main`. |

## 12. Release and post-release development stay independent

Post-release branches were created from `31fe48a` on 2026-12-04 and are **not** part of
this release: `feat/framework-integrations`, `feat/customer-demos`,
`docs/commercial-readiness`, `docs/persistora-guard-design`, `docs/post-release-handover`
(and this branch, `docs/release-runbook-v0.4.0-alpha.1`, docs only). Merging any of
them before tagging moves `main` but not `$SHA`; keep tagging the verified SHA.
