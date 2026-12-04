# Release process

Releases are cut **only by a maintainer**. Automation never creates release tags,
never publishes a stable release on its own and never merges pull requests.
The step-by-step list for the first public alpha is
[RELEASE_CHECKLIST.md](RELEASE_CHECKLIST.md).

## Artifacts

| Artifact | Location |
|---|---|
| Server image (linux/amd64 + linux/arm64) | `ghcr.io/persistora-labs/persistora-db:<version>` and `@sha256:<index digest>` |
| Studio image (linux/amd64 + linux/arm64) | `ghcr.io/persistora-labs/persistora-studio:<version>` and `@sha256:<index digest>` |
| Helm chart (both image digests pinned in its defaults) | `oci://ghcr.io/persistora-labs/charts/persistora-db --version <version>` |
| SBOM (SPDX), one per image | GitHub release assets; BuildKit SBOM attestations in the registry |
| Provenance | BuildKit SLSA provenance (`mode=max`) + GitHub build-provenance attestation per image; GitHub build-provenance attestation for the chart `.tgz` |
| Signatures | Keyless cosign (GitHub OIDC) on both image indexes and the chart |
| Python / TypeScript SDKs | PyPI `persistora`, npm `@persistora-labs/sdk`: `publish-packages.yml`, manual dispatch from a tag, dry run by default, OIDC trusted publishing (PyPI attestations, npm provenance). npm needs the package to exist before a trusted publisher can be configured, so the first npm version is published by hand (RELEASE_CHECKLIST.md §1.4) |

## Pre-flight (fail closed)

`scripts/ci/release-preflight.sh` runs first in `release.yml` (environment `release`) and
in `publish-packages.yml` when publishing (environments `pypi`, `npm`). It stops the run
unless the commit is on `main`, the **CI** and **Release dry run** workflows each
succeeded on exactly that commit, and every environment exists with required reviewers
and a deployment branch/tag policy. The release dry run runs it in report-only mode, so
a pull request shows what would block a release.

## Dry run (no publication)

`.github/workflows/release-dry-run.yml` runs on pull requests that touch the Dockerfiles,
`Cargo.lock`, the chart, Studio, the TypeScript SDK sources, the Kind e2e, `scripts/ci/`
or the release workflows, and on demand
(`gh workflow run "Release dry run" --ref <branch>`; manual dispatch needs the file on the
default branch; pull-request runs test the PR head, so before tagging dispatch it on
`main` to cover the merge commit). It has read-only permissions and pushes nothing. It
checks:

- the release pre-flight (report only);
- crate, chart `version` and `appVersion`, Studio/TypeScript `package.json` and the Python
  SDK agree and match the tag patterns;
- native amd64 and arm64 builds of **both images** with the release build args,
  smoke-tested (server: architecture, UID 10001, OCI `revision`/`version` labels,
  `--version`/`--help` of all three binaries read-only with no capabilities, no shell;
  Studio: `scripts/ci/studio-image-smoke.sh`, UID 101, read-only, headers, proxy, no
  key-shaped strings or source maps), SBOM, and the same critical/fixable CVE gate;
- the release digest-pin script (`scripts/ci/pin-chart-digests.sh`) changes exactly two
  lines and renders both `image@digest` references;
- `helm lint --strict`, `helm package`, no test files in the package;
- the full Kind e2e (`scripts/k8s-e2e.sh`, all steps) installing the **packaged** `.tgz`
  with the scanned amd64 images, including Studio (step 15: pod security, same-origin
  proxy, NetworkPolicy, pre-auth limiter behind Studio) and the Playwright suite against
  the Kind deployment.

Not covered by the dry run: registry push, multi-arch index, attestations, cosign
signatures, OCI chart push, anonymous pull and the draft release. Those run only from a
tag. The SDK packages are built, checked, installed in clean environments and imported
by the CI jobs `python sdk package` and `typescript sdk` on every change and by
`publish-packages.yml` (dry run by default) from the tag.

## Checklist

1. `main` is green (CI) and contains the release PR, merged by a human. The **Release dry
   run** is green on that exact commit (enforced by the pre-flight).
2. Versions agree (`scripts/check-versions.sh`): workspace `Cargo.toml`,
   `charts/persistora-db/Chart.yaml` `version` and `appVersion`, Studio and TypeScript
   `package.json`, Python SDK (`0.3.0a1` ↔ `0.3.0-alpha.1`); OpenAPI regenerated.
3. `CHANGELOG.md` has the release section; `docs/DEVELOPMENT_STATUS.md` lists the evidence
   (CI run links) and known limitations.
4. A maintainer tags the merge commit and pushes the tag:
   ```bash
   git tag -s v0.3.0-alpha.1 <sha> -m "Persistora v0.3.0-alpha.1"
   git push origin v0.3.0-alpha.1
   ```
5. `.github/workflows/release.yml` runs in the `release` environment, which must exist
   with required reviewers and a `v*` tag policy (the pre-flight fails otherwise):
   pre-flight + version check (tag = all versions) → native per-arch builds of both images pushed by digest → per-digest
   smoke test and critical-CVE gate → multi-arch index and tags per image → attestations
   + signatures per image → chart with both digests pinned → chart push, signature and
   provenance attestation → anonymous pull, signature and provenance verification →
   **draft** GitHub release.
6. First release only: GHCR packages are created **private** (they do not inherit the
   repository's visibility), so `verify` fails as expected. In the package settings
   (`persistora`, `persistora-studio` and `charts/persistora-db`) set visibility to public
   (irreversible) and connect the chart to the repository, then
   `gh run rerun <run-id> --failed`.
7. Review the draft release (notes, assets, digests) and publish it.

## Tag policy

- `vX.Y.Z-alpha.N|beta.N|rc.N` → pre-release: image tags `X.Y.Z-…` and `sha-…` only;
  GitHub release marked pre-release.
- `vX.Y.Z` → stable: adds `X.Y` and `latest`. Requires explicit maintainer approval of a
  stable release (not just a green CI).
- Tags are never moved or deleted after publication; fix forward with a new version.

## If something fails

- Build/scan fails: nothing is tagged (per-arch digests are pushed untagged). Fix, merge,
  tag a new pre-release number.
- Fails after tags were created (attestation, chart, verify): re-run the failed job; if
  the artifact is wrong, publish a new version and mark the GitHub release as not to be
  used. Do not overwrite tags.

## Permissions

Each job declares the minimum `GITHUB_TOKEN` permissions (`contents: read`,
`packages: write` only for pushing jobs, `id-token: write` + `attestations: write` only
for signing/attestation, `actions: read` for the pre-flight, `attestations: read` for
verification, `contents: write` only for the draft release). The workflow does not
trigger on pull requests or branches. All actions are pinned by commit SHA.
