# Release process

Releases are cut **only by a maintainer**. Automation never creates release tags,
never publishes a stable release on its own and never merges pull requests.

## Artifacts

| Artifact | Location |
|---|---|
| Container image (linux/amd64 + linux/arm64) | `ghcr.io/vsakati6691/cognivex:<version>` and `@sha256:<index digest>` |
| Helm chart | `oci://ghcr.io/vsakati6691/charts/cognivex --version <version>` |
| SBOM (SPDX) | GitHub release asset; BuildKit SBOM attestation in the registry |
| Provenance | BuildKit SLSA provenance (`mode=max`) + GitHub artifact attestation |
| Signatures | Keyless cosign (GitHub OIDC) on the image index and the chart |

## Dry run (no publication)

`.github/workflows/release-dry-run.yml` runs on pull requests that touch the Dockerfile,
`Cargo.lock`, the chart, the Kind e2e or the release workflows, and on demand
(`gh workflow run "Release dry run" --ref <branch>`; manual dispatch needs the file on the
default branch). It has read-only permissions and pushes nothing. It checks:

- crate, chart `version` and `appVersion` agree and match the tag patterns;
- native amd64 and arm64 builds with the release build args, smoke-tested (architecture,
  UID 10001, OCI `revision`/`version` labels, `--version`/`--help` of all three binaries
  read-only with no capabilities, no shell), SBOM, and the same critical/fixable CVE gate;
- the release digest-pin `sed` changes exactly one line and renders `image@digest`;
- `helm lint --strict`, `helm package`, no test files in the package;
- the full Kind e2e (`scripts/k8s-e2e.sh`, all steps) installing the **packaged** `.tgz`
  with the scanned amd64 image.

Not covered by the dry run: registry push, multi-arch index, attestations, cosign
signatures, OCI chart push, anonymous pull and the draft release. Those run only from a
tag.

## Checklist

1. `main` is green (all required checks) and contains the release PR, merged by a human.
   The latest **Release dry run** on that commit is green.
2. Versions agree: workspace `Cargo.toml`, `charts/cognivex/Chart.yaml` `version` and
   `appVersion`, Python SDK (`0.2.0a1` ↔ `0.2.0-alpha.1`), OpenAPI regenerated.
3. `CHANGELOG.md` has the release section; `docs/DEVELOPMENT_STATUS.md` lists the evidence
   (CI run links) and known limitations.
4. A maintainer tags the merge commit and pushes the tag:
   ```bash
   git tag -s v0.2.0-alpha.1 -m "Cognivex v0.2.0-alpha.1" <sha>
   git push origin v0.2.0-alpha.1
   ```
5. `.github/workflows/release.yml` runs in the `release` environment (configure required
   reviewers under Settings → Environments → release to add a second approval gate):
   version check → native per-arch builds pushed by digest → per-digest critical-CVE gate
   → multi-arch index and tags → attestations + signatures → chart push → anonymous pull
   and signature verification → **draft** GitHub release.
6. First release only: GHCR packages are created **private**. In the package settings
   (`cognivex` and `charts/cognivex`) set visibility to public and link them to the
   repository, then re-run the `verify` job.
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
for signing/attestation, `contents: write` only for the draft release). The workflow does
not trigger on pull requests or branches.
