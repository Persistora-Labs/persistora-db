# Docker image

`ghcr.io/persistora-labs/persistora-db` contains three binaries: `persistora-server` (entrypoint),
`persistora` (CLI) and `persistora-mcp` (MCP stdio server), built with native TLS (rustls +
aws-lc-rs) for HTTPS serving and TLS to PostgreSQL.

| Property | Value |
|---|---|
| Platforms | `linux/amd64`, `linux/arm64` (one multi-arch index; each arch built natively) |
| Base | `gcr.io/distroless/cc-debian13:nonroot`, pinned by digest (glibc, CA certificates, tzdata; no shell, no package manager) |
| Builder | `rust:1.100-slim-trixie`, pinned by digest; `cargo build --release --locked` |
| User | `10001:10001` (numeric, so Kubernetes `runAsNonRoot` can verify it) |
| Root filesystem | Never written; run with `--read-only` / `readOnlyRootFilesystem: true` |
| Capabilities | None needed (`--cap-drop ALL`) |
| Ports | `8080` API; `9090` optional metrics listener (`PERSISTORA_METRICS_BIND`) |
| Signals | The server is PID 1 and handles SIGTERM/SIGINT: readiness fails, optional `PERSISTORA_SHUTDOWN_DELAY_SECS` pause, then in-flight requests drain |
| Version | `persistora-server --version` prints the version and git commit; `persistora_build_info{version,commit}` metric |
| Labels | OCI `org.opencontainers.image.*` (source, revision, version, created, licenses) |
| Updates | Dependabot proposes base-image digest updates weekly (`.github/dependabot.yml`) |

## Tags

| Tag | Meaning |
|---|---|
| `X.Y.Z-alpha.N`, `-beta.N`, `-rc.N` | Pre-releases (immutable by policy) |
| `X.Y.Z`, `X.Y` | Stable releases only |
| `sha-<40 hex>` | Exact source commit |
| `latest` | Latest **stable** release only (never a pre-release) |

Pin by digest in production: `ghcr.io/persistora-labs/persistora-db@sha256:...`.

## Verify an image

```bash
cosign verify ghcr.io/persistora-labs/persistora-db:0.3.0-alpha.1 \
  --certificate-identity-regexp '^https://github.com/Persistora-Labs/persistora-db/\.github/workflows/release\.yml@refs/tags/v' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
gh attestation verify oci://ghcr.io/persistora-labs/persistora-db:0.3.0-alpha.1 --repo Persistora-Labs/persistora-db
```

Each release also carries BuildKit SLSA provenance (`mode=max`) and an SPDX SBOM.

## Run

```bash
docker run --rm --read-only --cap-drop ALL --security-opt no-new-privileges \
  -p 8080:8080 \
  -e PERSISTORA_DATABASE_URL='postgres://cognivex:...@db:5432/cognivex?sslmode=verify-full' \
  -e PERSISTORA_AUTO_MIGRATE=false \
  ghcr.io/persistora-labs/persistora-db:0.3.0-alpha.1
# migrations, with the owner role (once per upgrade):
docker run --rm -e PERSISTORA_DATABASE_URL='postgres://cognivex_owner:...@db/cognivex' \
  ghcr.io/persistora-labs/persistora-db:0.3.0-alpha.1 migrate
# CLI / MCP from the same image:
docker run --rm --entrypoint persistora ghcr.io/persistora-labs/persistora-db:0.3.0-alpha.1 --help
```

The image has a Docker `HEALTHCHECK` (`persistora health` against `127.0.0.1:8080`); it is
ignored by Kubernetes, which uses the chart's probes.

`docker-compose.yml` runs PostgreSQL + pgvector, a one-shot migration as the owner role
and the server with a read-only root filesystem and no capabilities. It requires the
passwords and admin token from your environment and has no default secrets.

## Build locally

```bash
docker buildx build --build-arg PERSISTORA_GIT_COMMIT=$(git rev-parse HEAD) -t persistora:dev .
```

The `tls` feature needs CMake, Perl and a C compiler in the builder (installed by the
Dockerfile). Cross-building arm64 under QEMU works but takes far longer than the native
runners used in CI.
