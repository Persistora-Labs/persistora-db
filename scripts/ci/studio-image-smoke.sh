#!/usr/bin/env bash
# Smoke test of a Persistora Studio image: non-root (uid 101), read-only root filesystem,
# no capabilities, security headers, SPA fallback, API proxy, no key-shaped strings and no
# source maps in the shipped files. Used by CI, the release dry run and the release.
#
# Usage: scripts/ci/studio-image-smoke.sh IMAGE_REF [GIT_SHA] [VERSION]
#   GIT_SHA / VERSION, when given, must equal the image's OCI revision / version labels.
set -euo pipefail
REF=$1 SHA=${2:-} VERSION=${3:-}
PORT=${STUDIO_SMOKE_PORT:-8090}
NAME="studio-smoke-$$"
cleanup() { docker logs "$NAME" 2>&1 | tail -20 || true; docker rm -f "$NAME" >/dev/null 2>&1 || true; }
trap cleanup EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }

docker image inspect "$REF" >/dev/null 2>&1 || docker pull "$REF"
[ "$(docker inspect -f '{{.Config.User}}' "$REF")" = "101:101" ] || fail "image user is not 101:101"
if [ -n "$SHA" ]; then
  [ "$(docker inspect -f '{{index .Config.Labels "org.opencontainers.image.revision"}}' "$REF")" = "$SHA" ] || fail "revision label"
fi
if [ -n "$VERSION" ]; then
  [ "$(docker inspect -f '{{index .Config.Labels "org.opencontainers.image.version"}}' "$REF")" = "$VERSION" ] || fail "version label"
fi
docker run -d --name "$NAME" --read-only --tmpfs /tmp --cap-drop ALL --security-opt no-new-privileges \
  -e PERSISTORA_API_UPSTREAM=http://127.0.0.1:9 -p "127.0.0.1:$PORT:8080" "$REF" >/dev/null
for _ in $(seq 1 30); do curl -fsS "http://127.0.0.1:$PORT/healthz" >/dev/null 2>&1 && break; sleep 1; done
curl -fsS "http://127.0.0.1:$PORT/healthz" >/dev/null || fail "/healthz not served"
tmp=$(mktemp -d)
curl -fsS -D "$tmp/headers.txt" -o "$tmp/index.html" "http://127.0.0.1:$PORT/memories/some-client-route"
grep -qi "^content-security-policy: default-src 'self'; script-src 'self'" "$tmp/headers.txt" || fail "CSP"
grep -qi "connect-src 'self'" "$tmp/headers.txt" || fail "CSP connect-src"
grep -qi '^x-frame-options: DENY' "$tmp/headers.txt" || fail "X-Frame-Options"
grep -qi '^referrer-policy: no-referrer' "$tmp/headers.txt" || fail "Referrer-Policy"
grep -qi '^cache-control: no-store' "$tmp/headers.txt" || fail "Cache-Control on the SPA shell"
grep -q '<div id="root">' "$tmp/index.html" || fail "SPA fallback"
# API paths are proxied (the upstream here is unreachable on purpose: 502).
[ "$(curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$PORT/v1/agents/me")" = "502" ] || fail "API proxy"
# Nothing secret-shaped and no source maps in the shipped files.
if docker run --rm --entrypoint sh "$REF" -c "grep -rEl 'cvx_[0-9a-f]{64}' /usr/share/nginx/html"; then
  fail "key-shaped string in the image"
fi
if docker run --rm --entrypoint sh "$REF" -c "ls /usr/share/nginx/html/assets/*.map" 2>/dev/null; then
  fail "source maps in the image"
fi
[ "$(docker inspect -f '{{.State.Running}}' "$NAME")" = "true" ] || fail "container exited"
# The pre-rebrand variable name still configures the upstream (docs/REBRANDING.md): with
# only COGNIVEX_API_UPSTREAM set, nginx starts (the default upstream host would not
# resolve here) and proxies to it.
LEGACY="studio-smoke-legacy-$$"
LPORT=$((PORT + 1))
docker run -d --name "$LEGACY" --read-only --tmpfs /tmp --cap-drop ALL --security-opt no-new-privileges   -e COGNIVEX_API_UPSTREAM=http://127.0.0.1:9 -p "127.0.0.1:$LPORT:8080" "$REF" >/dev/null
for _ in $(seq 1 30); do curl -fsS "http://127.0.0.1:$LPORT/healthz" >/dev/null 2>&1 && break; sleep 1; done
lcode=$(curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$LPORT/v1/agents/me" || true)
# Read the logs first: with pipefail, `docker logs | grep -q` fails when grep exits on the
# first line and docker logs then gets SIGPIPE writing the rest.
llogs=$(docker logs "$LEGACY" 2>&1)
grep -q 'COGNIVEX_API_UPSTREAM is deprecated' <<<"$llogs" || { docker rm -f "$LEGACY" >/dev/null; fail "no deprecation warning for COGNIVEX_API_UPSTREAM"; }
docker rm -f "$LEGACY" >/dev/null
[ "$lcode" = "502" ] || fail "legacy COGNIVEX_API_UPSTREAM not honored (got $lcode)"
docker image inspect "$REF" --format 'size={{.Size}} arch={{.Architecture}}'
echo "studio image smoke test passed: $REF"
