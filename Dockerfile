# syntax=docker/dockerfile:1
#
# Persistora DB container image: persistora-server, persistora (CLI) and persistora-mcp, built
# with native TLS (rustls + aws-lc-rs) for HTTPS serving and TLS to PostgreSQL.
#
# - Base images are pinned by digest; Dependabot (.github/dependabot.yml) proposes
#   updates. Builder and runtime share the same Debian release (glibc match).
# - Dependencies resolve exactly from Cargo.lock (--locked).
# - Runtime: distroless "cc" (glibc, libgcc, CA certificates, tzdata; no shell, no
#   package manager), numeric non-root user 10001, no capabilities needed, nothing
#   written to the root filesystem (works with readOnlyRootFilesystem: true).
# - Multi-arch: build natively per platform (linux/amd64, linux/arm64), see
#   .github/workflows/release.yml. Emulated builds also work but are slow.
#
# Build:  docker buildx build --build-arg PERSISTORA_GIT_COMMIT=$(git rev-parse HEAD) -t persistora:dev .

# Image references stay literal in FROM lines so Dependabot can update tag + digest.
FROM rust:1.100-slim-trixie@sha256:391b75c3f92c9be38199a8c5b93a4e05394f1b33e288aac99f327706f918a578 AS build
# aws-lc-rs (TLS) needs cmake, perl, make and a C compiler (gcc is in the rust image).
RUN apt-get update \
    && apt-get install -y --no-install-recommends cmake perl make \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY . .
ARG PERSISTORA_GIT_COMMIT=unknown
ENV PERSISTORA_GIT_COMMIT=${PERSISTORA_GIT_COMMIT} \
    CARGO_TERM_COLOR=never
RUN --mount=type=cache,id=persistora-cargo-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=persistora-target,target=/src/target \
    cargo build --release --locked \
      -p persistora-server -p persistora-cli -p persistora-mcp \
      --features persistora-server/tls,persistora-cli/tls,persistora-mcp/tls \
    && mkdir -p /out \
    && cp target/release/persistora-server target/release/persistora target/release/persistora-mcp /out/ \
    && /out/persistora-server --version

FROM gcr.io/distroless/cc-debian13:nonroot@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd
ARG VERSION=0.0.0-dev
ARG PERSISTORA_GIT_COMMIT=unknown
ARG BUILD_DATE=1970-01-01T00:00:00Z
LABEL org.opencontainers.image.title="persistora" \
      org.opencontainers.image.description="Persistora DB: AI-native agent memory database (server, CLI, MCP server)" \
      org.opencontainers.image.source="https://github.com/Persistora-Labs/persistora-db" \
      org.opencontainers.image.url="https://github.com/Persistora-Labs/persistora-db" \
      org.opencontainers.image.documentation="https://github.com/Persistora-Labs/persistora-db/blob/main/docs/deployment/DOCKER.md" \
      org.opencontainers.image.licenses="Apache-2.0" \
      org.opencontainers.image.vendor="Persistora DB contributors" \
      org.opencontainers.image.version="${VERSION}" \
      org.opencontainers.image.revision="${PERSISTORA_GIT_COMMIT}" \
      org.opencontainers.image.created="${BUILD_DATE}"
COPY --from=build /out/ /usr/local/bin/
# Numeric UID/GID so Kubernetes runAsNonRoot can verify it without /etc/passwd.
USER 10001:10001
ENV PERSISTORA_BIND=0.0.0.0:8080 \
    PERSISTORA_LOG_FORMAT=json
# 8080: API. 9090: optional metrics listener (PERSISTORA_METRICS_BIND=0.0.0.0:9090).
EXPOSE 8080 9090
# The server is PID 1 and handles SIGTERM itself (graceful drain, then exit).
STOPSIGNAL SIGTERM
HEALTHCHECK --interval=10s --timeout=3s --start-period=20s --retries=3 \
    CMD ["/usr/local/bin/persistora", "--url", "http://127.0.0.1:8080", "health"]
ENTRYPOINT ["/usr/local/bin/persistora-server"]
CMD ["serve"]
