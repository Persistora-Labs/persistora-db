# syntax=docker/dockerfile:1.7
# Persistora Studio: static files served by unprivileged nginx, which also proxies the
# API paths to the Persistora server so the browser talks to ONE origin (no CORS, CSP
# connect-src 'self'). Build from the repository root:
#   docker build -f studio/Dockerfile -t persistora-studio .
# The image contains no credentials; operators sign in with an agent key at runtime.

FROM --platform=$BUILDPLATFORM node:24-alpine3.24@sha256:da569d43a16b0fb87cfd57abdbf55e8bf7175a19683ebca4328bbddb68061a4c AS build
WORKDIR /src
COPY studio/package.json studio/package-lock.json studio/
RUN cd studio && npm ci --no-audit --no-fund
# Studio compiles the TypeScript SDK from source (one client implementation).
COPY sdk/typescript/src sdk/typescript/src
COPY studio/ studio/
RUN cd studio && npm run build

FROM nginxinc/nginx-unprivileged:1.31.7-alpine3.24@sha256:b5047b9b76845eac124358373c6852377c52e4b05834a47647e955dd91cb8f1e
ARG VERSION=dev
ARG PERSISTORA_GIT_COMMIT=unknown
LABEL org.opencontainers.image.title="persistora-studio" \
      org.opencontainers.image.description="Persistora Studio: browser console for Persistora DB" \
      org.opencontainers.image.source="https://github.com/Persistora-Labs/persistora-db" \
      org.opencontainers.image.licenses="Apache-2.0" \
      org.opencontainers.image.version="${VERSION}" \
      org.opencontainers.image.revision="${PERSISTORA_GIT_COMMIT}"
# Pick up Alpine security fixes published after the base image digest was built.
USER root
RUN apk upgrade --no-cache && rm -rf /var/cache/apk/*
COPY studio/deploy/nginx.conf /etc/nginx/nginx.conf
COPY studio/deploy/security-headers.conf /etc/nginx/snippets/security-headers.conf
COPY studio/deploy/studio.conf.template /etc/nginx/templates/studio.conf.template
# Resolves PERSISTORA_API_UPSTREAM (legacy COGNIVEX_API_UPSTREAM accepted, default
# http://persistora:8080); the entrypoint sources executable *.envsh files.
COPY --chmod=0755 studio/deploy/05-persistora-env.envsh /docker-entrypoint.d/05-persistora-env.envsh
COPY --from=build /src/studio/dist /usr/share/nginx/html
# The rendered server block goes to /tmp so the root filesystem can be read-only.
# No PERSISTORA_API_UPSTREAM default here: the .envsh above applies it after the
# legacy name, so a pre-rebrand COGNIVEX_API_UPSTREAM is not shadowed.
ENV NGINX_ENVSUBST_OUTPUT_DIR=/tmp \
    NGINX_ENTRYPOINT_QUIET_LOGS=1
USER 101:101
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=3s --start-period=5s CMD wget -q -O /dev/null http://127.0.0.1:8080/healthz || exit 1
