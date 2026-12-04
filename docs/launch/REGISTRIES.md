# Registry listings: Artifact Hub (Helm chart) and the MCP Registry (`persistora-mcp`)

Status: instructions for the maintainer, 2026-12-02, updated 2026-12-04 for the proposed
first public alpha **`v0.4.0-alpha.1`** of Persistora DB (release path B, awaiting the
maintainer's approval). **Nothing has been tagged, registered, submitted or published**,
and no account was created. The repository transfer to
<https://github.com/Persistora-Labs/persistora-db> is complete (repository id 1480315911
unchanged). Every step below is a manual maintainer action, to be taken only after
`v0.4.0-alpha.1` is tagged, `release.yml` has succeeded and the GHCR packages are public.

Artifacts of `v0.4.0-alpha.1` (from [RELEASE_CHECKLIST.md](../RELEASE_CHECKLIST.md)), none
published yet:

| Artifact | Name |
|---|---|
| Server image (also contains `persistora` CLI and `persistora-mcp`) | `ghcr.io/persistora-labs/persistora-db:0.4.0-alpha.1` |
| Studio image | `ghcr.io/persistora-labs/persistora-studio:0.4.0-alpha.1` |
| Helm chart | `oci://ghcr.io/persistora-labs/charts/persistora-db --version 0.4.0-alpha.1` |
| Python SDK | `persistora==0.4.0a1` (PyPI) |
| TypeScript SDK | `@persistora-labs/sdk@0.4.0-alpha.1` (npm, dist-tag `next`) |
| MCP Registry name | `io.github.persistora-labs/persistora-db` |

Images and chart are signed keylessly with cosign; verify with
`--certificate-identity-regexp '^https://github.com/Persistora-Labs/persistora-db/\.github/workflows/release\.yml@refs/tags/v'`
and `--certificate-oidc-issuer https://token.actions.githubusercontent.com`.

Requirements were checked against the official documentation on **2026-12-02**; the
URLs are listed in each section. Both services change: re-read the pages before acting.

---

## 1. Artifact Hub listing for the Helm chart

### 1.1 Requirements (verified 2026-12-02)

| Requirement | What the docs say | Source |
|---|---|---|
| OCI repository URL | Register `oci://registry/namespace/chart-name`; the URL points at **one** chart; each chart version must be an OCI tag | [Helm charts repositories](https://artifacthub.io/docs/topics/repositories/helm-charts/) |
| Versions | Chart versions are expected to be valid semver | same |
| Repository metadata for OCI | Push `artifacthub-repo.yml` with `oras` to the special tag `artifacthub.io`, config media type `application/vnd.cncf.artifacthub.config.v1+yaml`, layer media type `application/vnd.cncf.artifacthub.repository-metadata.layer.v1.yaml` | same |
| Metadata fields | `repositoryID` (Verified Publisher), `owners` (name + email that matches the Artifact Hub sign-in, for ownership claims), `ignore` (packages or version regexes not to index) | [Repositories](https://artifacthub.io/docs/topics/repositories/), [artifacthub-repo.yml reference](https://github.com/artifacthub/hub/blob/master/docs/metadata/artifacthub-repo.yml) |
| Verified Publisher | Put the repository ID from the control panel into `repositoryID`; checked on the next processing of the repository, and unchanged repositories are not reprocessed | [Repositories](https://artifacthub.io/docs/topics/repositories/) |
| Official status | Needs Verified Publisher first and a `README.md`; requested through an issue in the Artifact Hub repository; only for software the publisher owns | same |
| Chart annotations | `artifacthub.io/*` keys in `Chart.yaml` (list below); categories: `ai-machine-learning`, `analytics`, `data-processing`, `database`, `integration-delivery`, `monitoring-logging`, `networking`, `security`, `storage`, `streaming-messaging`, `web-applications` (or `skip-prediction`) | [Helm annotations](https://artifacthub.io/docs/topics/annotations/helm/) |
| Reindexing | OCI repositories cannot yet be forced to reindex by changing a version's digest | [Helm charts repositories](https://artifacthub.io/docs/topics/repositories/helm-charts/) |

Not stated in the pages checked: the polling interval, and whether Artifact Hub
recognizes cosign signatures on OCI charts. Do not promise either.

### 1.2 Proposed `Chart.yaml` annotations (not applied)

`charts/persistora-db/Chart.yaml` is owned by the release work and was **not** changed here.
Proposed replacement for its `annotations:` block (keep the two existing keys):

```yaml
annotations:
  artifacthub.io/license: Apache-2.0
  artifacthub.io/prerelease: "true"
  artifacthub.io/category: database
  artifacthub.io/links: |
    - name: Documentation
      url: https://github.com/Persistora-Labs/persistora-db/blob/main/docs/deployment/KUBERNETES.md
    - name: Chart README
      url: https://github.com/Persistora-Labs/persistora-db/blob/main/charts/persistora-db/README.md
    - name: support
      url: https://github.com/Persistora-Labs/persistora-db/issues
    - name: Security policy
      url: https://github.com/Persistora-Labs/persistora-db/security/policy
  artifacthub.io/images: |
    - name: persistora
      image: ghcr.io/persistora-labs/persistora-db:0.4.0-alpha.1
      platforms:
        - linux/amd64
        - linux/arm64
    - name: persistora-studio
      image: ghcr.io/persistora-labs/persistora-studio:0.4.0-alpha.1
      platforms:
        - linux/amd64
        - linux/arm64
  artifacthub.io/screenshots: |
    - title: Conflict resolution in Studio
      url: https://raw.githubusercontent.com/Persistora-Labs/persistora-db/v0.4.0-alpha.1/docs/images/studio/05-conflict-assessment.png
    - title: Fact timeline
      url: https://raw.githubusercontent.com/Persistora-Labs/persistora-db/v0.4.0-alpha.1/docs/images/studio/07-fact-timeline.png
  artifacthub.io/changes: |
    - kind: added
      description: Memory intelligence (structured facts, deterministic conflicts, supersession, relationships, context compilation)
    - kind: added
      description: Optional Studio component (disabled by default)
    - kind: added
      description: Migration Job NetworkPolicy and strict NetworkPolicy mode
    - kind: added
      description: "Experimental: SQL query interface, change feed, lifecycle policies, memory snapshots, writable memory branches, OIDC authentication"
```

Notes for whoever applies it:

- `category`: `database` is the closest fit. `ai-machine-learning` is the alternative;
  choose one, as the annotation takes a single value.
- `images` must list the same tags that `release.yml` pins (it pins digests in the chart
  defaults). Update the tags with every release, or add the digest after the tag.
- `changes` must be rewritten for every chart version; take it from `CHANGELOG.md`.
- Screenshot URLs use the tag, so they only resolve after the tag exists.
- No `artifacthub.io/signKey`: it describes a long-lived key (`fingerprint`, `url`),
  and the release signs keylessly with cosign.
- Run `helm lint --strict` and the helm-unittest suite after the change; the chart CI
  job must stay green.

### 1.3 Steps (maintainer only)

1. Prerequisites: the tag exists; `helm pull oci://ghcr.io/persistora-labs/charts/persistora-db --version 0.4.0-alpha.1` works **without** credentials (anonymous pull, as the `verify` job of `release.yml` checks).
2. Sign in to <https://artifacthub.io> with the account that will own the listing
   (the maintainer creates it; agents never do).
3. Control panel → Repositories → Add: kind **Helm charts**, name `persistora`, URL
   `oci://ghcr.io/persistora-labs/charts/persistora-db`. Optionally create an organization first
   and add the repository to it.
4. Copy the repository ID from the repository card.
5. Create `artifacthub-repo.yml` (suggested location in the repository:
   `charts/persistora-db/artifacthub-repo.yml`, so it is versioned with the chart):

   ```yaml
   repositoryID: <repository ID from step 4>
   # owners is only needed for an ownership claim. The email becomes publicly
   # readable in the registry; leave owners out if that is not acceptable.
   # owners:
   #   - name: <maintainer name>
   #     email: <email used to sign in to Artifact Hub>
   ```

6. Push it next to the chart (needs `oras` and a GHCR login with `write:packages`):

   ```bash
   oras push ghcr.io/persistora-labs/charts/persistora-db:artifacthub.io \
     --config /dev/null:application/vnd.cncf.artifacthub.config.v1+yaml \
     charts/persistora-db/artifacthub-repo.yml:application/vnd.cncf.artifacthub.repository-metadata.layer.v1.yaml
   ```

   The `artifacthub.io` tag is not semver, so Helm ignores it. It must also be publicly
   pullable. Optionally add this step to `release.yml` after the chart push.
7. Wait for processing; check that the package shows the **Verified Publisher** label,
   the pre-release flag, the links and both images.
8. Optional, later: request **Official** status through the Artifact Hub repository's
   issue template (needs Verified Publisher and the chart README).

---

## 2. MCP Registry submission for `persistora-mcp`

### 2.1 Requirements (verified 2026-12-02)

Sources (all in `github.com/modelcontextprotocol/registry`, branch `main`, read 2026-12-02):
[quickstart](https://github.com/modelcontextprotocol/registry/blob/main/docs/modelcontextprotocol-io/quickstart.mdx) ·
[package types](https://github.com/modelcontextprotocol/registry/blob/main/docs/modelcontextprotocol-io/package-types.mdx) ·
[authentication](https://github.com/modelcontextprotocol/registry/blob/main/docs/modelcontextprotocol-io/authentication.mdx) ·
[versioning](https://github.com/modelcontextprotocol/registry/blob/main/docs/modelcontextprotocol-io/versioning.mdx) ·
[FAQ](https://github.com/modelcontextprotocol/registry/blob/main/docs/modelcontextprotocol-io/faq.mdx) ·
[GitHub Actions](https://github.com/modelcontextprotocol/registry/blob/main/docs/modelcontextprotocol-io/github-actions.mdx) ·
[server.json reference](https://github.com/modelcontextprotocol/registry/blob/main/docs/reference/server-json/generic-server-json.md) ·
schema `https://static.modelcontextprotocol.io/schemas/2025-12-11/server.schema.json` ·
API `https://registry.modelcontextprotocol.io/v0.1/servers`.

| Requirement | What the docs say |
|---|---|
| Status | The registry is in **preview**: breaking changes or data resets may happen before general availability |
| What is hosted | Metadata only. The package must already be published in a supported registry |
| Package types | `npm`, `pypi`, `nuget`, `cargo` (crates.io), `oci` (Docker Hub, **GHCR**, Quay, Artifact Registry, ACR, MCR), `mcpb` (GitHub or GitLab release assets) |
| Ownership proof | npm: `mcpName` in `package.json`. PyPI/NuGet: `mcp-name: <name>` in the README (may be in a comment). Cargo: `mcp-name: <name>` as **visible** text in the README (crates.io strips comments). OCI: `io.modelcontextprotocol.server.name` label/annotation on the image, equal to the server name. MCPB: URL contains "mcp" and a `fileSha256` is given |
| Namespace | GitHub login grants `io.github.<username>/*` (personal namespace always granted). Organization namespaces need the org **Owner** role, and `mcp-publisher login github` cannot currently publish to an org namespace (use GitHub Actions OIDC or a PAT with `read:org`). Domain namespaces (`com.example/*`) need a DNS TXT record on the apex or an HTTP `/.well-known/mcp-registry-auth` file |
| `server.json` | `$schema`, `name`, `description` (the quickstart states a 100-character limit), `version`, `repository`, `packages`; optional `title`, `websiteUrl`; per package `transport`, `environmentVariables` (`isRequired`, `isSecret`, `default`, `choices`), `runtimeArguments`, `packageArguments`. OCI examples put the tag in `identifier` and omit `version` |
| Versions | Required; semver recommended, prereleases such as `1.0.0-beta.1` allowed; ranges rejected; a published version and its metadata are **immutable** |
| Withdrawal | `mcp-publisher status` can mark a version `deleted` (hidden, not erased) and restore it |
| Tooling | `mcp-publisher init`, `mcp-publisher login github` (device flow) or `login github-oidc` in Actions (`id-token: write`), `mcp-publisher publish`; Actions should pin an `mcp-publisher` release and verify it with `cosign verify-blob` |

### 2.2 Which package type for a Rust stdio server

| Option | Work needed | Assessment |
|---|---|---|
| **A. Dedicated OCI image `ghcr.io/persistora-labs/persistora-mcp`** (recommended) | A small image target with `ENTRYPOINT ["/usr/local/bin/persistora-mcp"]` and `LABEL io.modelcontextprotocol.server.name="io.github.persistora-labs/persistora-db"`, built from the existing build stage and published, signed and scanned by `release.yml` like the other images | Reuses the signed multi-arch pipeline; users need only Docker |
| A'. Label the existing server image and override the entrypoint | `LABEL …server.name` on `ghcr.io/persistora-labs/persistora-db`, plus `runtimeArguments` `--entrypoint persistora-mcp` | Works on paper, but labels the server image as an MCP server and relies on every client honouring the entrypoint argument. Not recommended |
| B. `cargo` on crates.io | Publish `persistora-core`, `persistora-client` and `persistora-mcp` to crates.io (names not checked); visible `mcp-name: io.github.persistora-labs/persistora-db` line in the crate README | Users need a Rust toolchain; three crates to maintain on crates.io |
| C. `mcpb` bundle | Per-platform binaries and an MCPB manifest attached to GitHub releases | `release.yml` publishes no binaries today; most work |

`npm` and `pypi` do not fit a Rust binary unless a wrapper package is added; not proposed.

**What `v0.4.0-alpha.1` actually publishes.** `release.yml` builds only two images:
`ghcr.io/persistora-labs/persistora-db` and `ghcr.io/persistora-labs/persistora-studio`.
There is **no** `persistora-mcp` image, and neither image carries the
`io.modelcontextprotocol.server.name` label (checked in `Dockerfile` and `release.yml` on
2026-12-04). So for `v0.4.0-alpha.1` the only OCI package that exists is the server image,
whose `persistora-mcp` binary is at `/usr/local/bin/persistora-mcp`. The example below
names that image. The registry's OCI ownership check will still fail until a release adds
the label (option A' on the server image, or option A with a dedicated image in a later
release, which then replaces `identifier` and drops the `--entrypoint` argument).

### 2.3 Proposed `server.json` for `v0.4.0-alpha.1` (not committed)

Suggested location: `crates/persistora-mcp/server.json` (outside this change, because
`crates/` is owned by other work). Validate it with `mcp-publisher` before publishing, and
check the `runtimeArguments` shape against the current schema.

```json
{
  "$schema": "https://static.modelcontextprotocol.io/schemas/2025-12-11/server.schema.json",
  "name": "io.github.persistora-labs/persistora-db",
  "title": "Persistora DB",
  "description": "Governed memory for AI agents: facts with history, conflict checks, context. Alpha.",
  "version": "0.4.0-alpha.1",
  "websiteUrl": "https://github.com/Persistora-Labs/persistora-db",
  "repository": {
    "url": "https://github.com/Persistora-Labs/persistora-db",
    "source": "github",
    "subfolder": "crates/persistora-mcp"
  },
  "packages": [
    {
      "registryType": "oci",
      "identifier": "ghcr.io/persistora-labs/persistora-db:0.4.0-alpha.1",
      "transport": { "type": "stdio" },
      "runtimeArguments": [
        { "type": "named", "name": "--entrypoint", "value": "/usr/local/bin/persistora-mcp" }
      ],
      "environmentVariables": [
        {
          "name": "PERSISTORA_URL",
          "description": "Persistora server URL reachable from inside the container (127.0.0.1 is the container itself)",
          "isRequired": true,
          "default": "http://host.docker.internal:8080"
        },
        {
          "name": "PERSISTORA_API_KEY",
          "description": "API key of the one agent this MCP server acts as (cvx_...)",
          "isRequired": true,
          "isSecret": true
        },
        {
          "name": "PERSISTORA_MCP_ALLOW_DELETE",
          "description": "Expose memory_delete when set to true",
          "isRequired": false,
          "default": "false",
          "choices": ["false", "true"]
        }
      ]
    }
  ]
}
```

The description is 83 characters. The image needs to run with `-i` (stdio); MCP clients
that install OCI packages add that themselves, but test it with at least one client.

### 2.4 Steps (maintainer only)

1. Add the `io.modelcontextprotocol.server.name="io.github.persistora-labs/persistora-db"`
   label (option A' on the server image, or option A with a dedicated `persistora-mcp`
   image) to the Dockerfile and `release.yml`; keep the non-root user, read-only
   filesystem and the `--version` smoke test. This is a code and release change for its
   own PR, so it cannot be part of `v0.4.0-alpha.1` as proposed.
2. Tag and release; make the image public; check
   `docker buildx imagetools inspect ghcr.io/persistora-labs/persistora-db:<version>`
   shows the label, and that anonymous `docker pull` works.
3. Test locally with an MCP host (for example `docker run -i --rm --entrypoint /usr/local/bin/persistora-mcp -e PERSISTORA_URL -e PERSISTORA_API_KEY ghcr.io/persistora-labs/persistora-db:0.4.0-alpha.1`; `tools/list` returns the core tools plus the extended ones described in [INTEGRATIONS.md](../INTEGRATIONS.md#mcp-tools)).
4. Install `mcp-publisher` from a pinned release of `modelcontextprotocol/registry`,
   verifying its sigstore bundle.
5. Authenticate for the `io.github.persistora-labs/*` namespace. Organization namespaces
   need the **Owner** role of the `Persistora-Labs` organization, and
   `mcp-publisher login github` cannot currently publish to an organization namespace, so
   use GitHub Actions OIDC from `Persistora-Labs/persistora-db` (`login github-oidc`) or a
   PAT with `read:org` (docs/REBRANDING.md §4.3). The maintainer does this; agents never
   do.
6. `mcp-publisher publish` from the directory that holds `server.json`.
7. Verify: `curl "https://registry.modelcontextprotocol.io/v0.1/servers?search=io.github.persistora-labs/persistora-db"`.
8. For later releases, publish a new `version` each time (versions are immutable),
   ideally from `release.yml` with `mcp-publisher login github-oidc`.

What to say in listings: "alpha, not production-ready"; one agent key per stdio server
process; no raw SQL, purge or admin tools; `memory_delete` only when explicitly enabled;
`lifecycle_apply` stays a dry run and `branch_merge` is refused unless the operator opts in;
tools over experimental features (SQL subset, change feed, lifecycle, snapshots, branches)
are experimental.
