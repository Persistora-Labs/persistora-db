# Release checklist: v0.3.0-alpha.1 (first public alpha)

One page for the maintainer. Agents never run the steps marked **maintainer**: tagging,
publishing, merging, changing package visibility, environments or rulesets
(AGENTS.md §4, §6). Every command below is exact; run them from a clean clone of `main`.
Background: [RELEASE_PROCESS.md](RELEASE_PROCESS.md).

## What gets released

| Artifact | Where | Built by |
|---|---|---|
| Cognivex DB image, linux/amd64 + linux/arm64 | `ghcr.io/vsakati6691/cognivex:0.3.0-alpha.1` | `release.yml` (tag) |
| Cognivex Studio image, linux/amd64 + linux/arm64 | `ghcr.io/vsakati6691/cognivex-studio:0.3.0-alpha.1` | `release.yml` (tag) |
| Helm chart, both image digests pinned | `oci://ghcr.io/vsakati6691/charts/cognivex --version 0.3.0-alpha.1` | `release.yml` (tag) |
| SBOMs (SPDX), chart `.tgz` | draft GitHub release assets | `release.yml` (tag) |
| Provenance + cosign signatures (both images, chart) | registry | `release.yml` (tag) |
| Python SDK `cognivex==0.3.0a1` | PyPI | `publish-packages.yml` (manual, after the tag) |
| TypeScript SDK `@cognivex/sdk@0.3.0-alpha.1` (npm dist-tag `next`) | npm | `publish-packages.yml` (manual, after the tag) |

## 1. One-time GitHub and registry configuration (maintainer)

- [ ] **Environments** (Settings → Environments): `release`, `pypi`, `npm`, each with you as
      a required reviewer and deployment restricted to tags `v*`.
- [ ] **Actions** (Settings → Actions → General): workflow permissions "Read repository
      contents"; workflows declare their own write permissions per job.
- [ ] **PyPI trusted publisher**: on pypi.org, add a *pending* publisher for project
      `cognivex`: owner `vsakati6691`, repository `COGNIVEX`, workflow
      `publish-packages.yml`, environment `pypi`. Confirm the name `cognivex` is free or
      yours first.
- [ ] **npm trusted publisher**: the `@cognivex` scope (npm organization) must exist and
      be yours. On npmjs.com → package settings → Trusted publishing: GitHub Actions,
      `vsakati6691/COGNIVEX`, workflow `publish-packages.yml`, environment `npm`. (The very
      first publish of a new package may need a one-time token-based `npm publish` by you
      if npm requires the package to exist before trusted publishing can be configured.)
- [ ] Nothing else needs secrets: images and chart use `GITHUB_TOKEN` + keyless signing.

## 2. Pre-tag gates (maintainer verifies; evidence links go in DEVELOPMENT_STATUS.md)

- [ ] The release PRs are merged by a human; `main` is green on all required checks.
      `gh run list --branch main --workflow CI --limit 1`
- [ ] Nothing merged is stranded on another branch (a PR merged into a base branch
      after that base was merged, as happened to #10 and #12). For each merged PR's
      base other than `main`, this must print nothing:
      `git fetch origin && git log --oneline origin/main..origin/<base-branch>`
- [ ] The **Release dry run** is green on the commit to be tagged. It builds, smoke-tests,
      scans and SBOMs both images on both architectures, pins both digests, packages the
      chart, and runs the full Kind e2e from the packaged chart with Studio and the
      browser suite:
      `gh workflow run "Release dry run" --ref main` then
      `gh run watch "$(gh run list --workflow 'Release dry run' --limit 1 --json databaseId -q '.[0].databaseId')"`
- [ ] Versions agree: `bash scripts/check-versions.sh` prints `0.3.0-alpha.1`.
- [ ] `docs/api/openapi.json` is current:
      `cargo run -q -p cognivex-server -- openapi | diff - docs/api/openapi.json`
- [ ] Fresh install and quickstart from a clean machine (CI `quickstart` job covers the
      Compose path): `bash scripts/quickstart.sh` → "Ready in Ns", Studio on :3000.
- [ ] Upgrade, mixed versions, backup/restore, HTTPS and PostgreSQL TLS: CI job
      `release readiness drills` green on the tagged commit.
- [ ] `CHANGELOG.md` has the `0.3.0-alpha.1` section; `docs/DEVELOPMENT_STATUS.md` lists
      the evidence and the known limitations.

## 3. Tag (maintainer)

```bash
git fetch origin && git checkout main && git pull --ff-only
git tag -s v0.3.0-alpha.1 -m "Cognivex v0.3.0-alpha.1" "$(git rev-parse HEAD)"
git push origin v0.3.0-alpha.1
```

Approve the `release` environment when asked. `release.yml` runs: versions → 4 native
builds (2 images × 2 arches, pushed untagged by digest) → smoke + critical-CVE gate per
digest → multi-arch index + tags per image → provenance attestation, SBOM, cosign
signature per image → chart with both digests pinned → push + sign chart → anonymous
pull + signature verification of everything → **draft** GitHub release.

## 4. First release only: make the packages public (maintainer)

GHCR creates new packages **private**. For each of `cognivex`, `cognivex-studio` and
`charts/cognivex`: Package settings → Change visibility → Public, and "Connect
repository" → `vsakati6691/COGNIVEX`. Then re-run the `verify` job:
`gh run rerun <run-id> --job <verify-job-id>` (or "Re-run failed jobs" in the UI).

## 5. Verify like a user (anyone, no credentials)

```bash
V=0.3.0-alpha.1
ID='^https://github.com/vsakati6691/COGNIVEX/\.github/workflows/release\.yml@refs/tags/v'
ISS=https://token.actions.githubusercontent.com
for img in ghcr.io/vsakati6691/cognivex ghcr.io/vsakati6691/cognivex-studio; do
  docker buildx imagetools inspect "$img:$V"          # both linux/amd64 and linux/arm64
  cosign verify "$img:$V" --certificate-identity-regexp "$ID" --certificate-oidc-issuer "$ISS" >/dev/null && echo "signed: $img"
  gh attestation verify "oci://$img:$V" --repo vsakati6691/COGNIVEX
done
helm pull oci://ghcr.io/vsakati6691/charts/cognivex --version "$V"
helm show values "cognivex-$V.tgz" | grep 'digest: "sha256:'   # two lines: server and Studio
```

## 6. Publish the SDKs (maintainer, optional for the alpha)

Dry run first (publishes nothing), then for real; approve the `pypi` and `npm`
environments when asked:

```bash
gh workflow run "Publish SDK packages" --ref v0.3.0-alpha.1 -f publish=false
gh workflow run "Publish SDK packages" --ref v0.3.0-alpha.1 -f publish=true
pip install cognivex==0.3.0a1 && python -c "import cognivex; print(cognivex.Cognivex)"
npm view @cognivex/sdk@0.3.0-alpha.1 version dist-tags
```

## 7. Publish the GitHub release (maintainer)

Review the draft (notes, both image digests, chart digest, the two SBOMs and the chart
`.tgz`), mark it as a pre-release, and publish.

## If something fails

Nothing is tagged until every architecture of both images passes its gate. After tags
exist, re-run the failed job; if an artifact is wrong, release `v0.3.0-alpha.2` and mark
the bad GitHub release "do not use". Tags and published versions are never moved,
deleted or overwritten (PyPI and npm forbid re-uploading a version anyway).
