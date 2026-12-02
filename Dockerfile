# syntax=docker/dockerfile:1
# Multi-stage build for Cognivex DB (server, CLI, MCP server) with native TLS support.
FROM rust:1.100-slim-bookworm AS build
WORKDIR /src
RUN apt-get update && apt-get install -y --no-install-recommends cmake perl make \
    && rm -rf /var/lib/apt/lists/*
COPY . .
RUN cargo build --release --locked \
      -p cognivex-server -p cognivex-cli -p cognivex-mcp \
      --features cognivex-server/tls,cognivex-cli/tls,cognivex-mcp/tls \
    && mkdir -p /out \
    && cp target/release/cognivex-server target/release/cognivex target/release/cognivex-mcp /out/

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --no-create-home --shell /usr/sbin/nologin cognivex
COPY --from=build /out/ /usr/local/bin/
USER 10001
ENV COGNIVEX_BIND=0.0.0.0:8080 \
    COGNIVEX_LOG_FORMAT=json
EXPOSE 8080
HEALTHCHECK --interval=10s --timeout=3s --start-period=20s --retries=3 \
    CMD ["cognivex", "--url", "http://127.0.0.1:8080", "health"]
ENTRYPOINT ["cognivex-server"]
CMD ["serve"]
