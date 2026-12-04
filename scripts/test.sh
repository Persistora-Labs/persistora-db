#!/usr/bin/env bash
# One entrypoint for the test tiers CI runs (docs/HANDOVER.md).
#
#   bash scripts/test.sh quick   # fmt, clippy, Rust unit/property tests, Python SDK and
#                                # flagship-example unit tests (no database, no network)
#   bash scripts/test.sh sdk     # + TypeScript SDK and Studio lint/types/unit (needs npm)
#   bash scripts/test.sh db      # + DB tests and e2e against a throwaway PostgreSQL+pgvector
#                                # container (needs Docker); same roles and steps as CI
#   bash scripts/test.sh all     # quick + sdk + db
#
# The db tier starts container `persistora-test-pg` on 127.0.0.1:${PERSISTORA_TEST_PG_PORT:-55432}
# with throwaway local passwords and removes it afterwards (keep it: KEEP_PG=1).
# It never touches another database. Results are printed, not recorded: put evidence in
# docs/DEVELOPMENT_STATUS.md only from CI runs or runs you can link to.
set -euo pipefail
cd "$(dirname "$0")/.."
tier=${1:-quick}
say() { printf '\n== %s\n' "$*"; }
# python3, or `python` where python3 is missing or a stub (Windows); override with PYTHON=.
PY=${PYTHON:-python3}
"$PY" -c '' > /dev/null 2>&1 || PY=python

quick() {
  say "fmt / clippy"
  cargo fmt --all -- --check
  cargo clippy --workspace --all-targets -- -D warnings
  say "Rust unit and property tests (DB tests are #[ignore]d)"
  cargo test --workspace
  say "Python SDK unit tests"
  "$PY" -m unittest discover -s sdk/python/tests
  say "integration adapters: core unit tests (framework tests skip unless installed)"
  "$PY" -m unittest discover -s integrations/python/tests
  say "flagship example: offline decision tests"
  "$PY" -m unittest discover -s examples/persistora-agent-platform
}

sdk() {
  say "TypeScript SDK"
  (cd sdk/typescript && npm ci --no-audit --no-fund && npm run lint && npm run typecheck && npm test)
  say "Studio"
  (cd studio && npm ci --no-audit --no-fund && npm run lint && npm run typecheck && npm test && npm run build)
}

db() {
  command -v docker > /dev/null || { echo "the db tier needs Docker" >&2; exit 1; }
  local port=${PERSISTORA_TEST_PG_PORT:-55432} name=persistora-test-pg
  local su_pw=local-superuser-pw owner_pw=local-owner-pw app_pw=local-app-pw
  say "PostgreSQL+pgvector container $name on 127.0.0.1:$port"
  docker rm -f "$name" > /dev/null 2>&1 || true
  docker run -d --name "$name" -e POSTGRES_USER=postgres -e POSTGRES_PASSWORD="$su_pw" \
    -e POSTGRES_DB=cognivex -p "127.0.0.1:$port:5432" \
    pgvector/pgvector:0.8.7-pg18-bookworm > /dev/null
  [ "${KEEP_PG:-0}" = 1 ] || trap 'docker rm -f '"$name"' > /dev/null 2>&1 || true' EXIT
  for _ in $(seq 1 60); do
    docker exec "$name" pg_isready -U postgres -d cognivex > /dev/null 2>&1 && break
    sleep 1
  done
  docker exec -i "$name" psql -U postgres -d cognivex -v ON_ERROR_STOP=1 \
    -v owner_pw="$owner_pw" -v app_pw="$app_pw" -f - < deploy/sql/roles.sql > /dev/null
  export PERSISTORA_TEST_DATABASE_URL="postgres://cognivex:$app_pw@127.0.0.1:$port/cognivex"
  export PERSISTORA_TEST_MIGRATION_DATABASE_URL="postgres://cognivex_owner:$owner_pw@127.0.0.1:$port/cognivex"
  export PERSISTORA_DATABASE_URL=$PERSISTORA_TEST_DATABASE_URL
  export PERSISTORA_MIGRATION_DATABASE_URL=$PERSISTORA_TEST_MIGRATION_DATABASE_URL
  export PERSISTORA_ADMIN_TOKEN=local-admin-token-not-a-secret-0123456789abcdef
  say "DB-backed tests (integration, security, correctness)"
  cargo test -p persistora-tests --no-fail-fast -- --include-ignored
  say "end to end (binaries, restart, CLI, MCP, Python live)"
  cargo build -p persistora-server -p persistora-cli -p persistora-mcp
  bash scripts/e2e.sh
  say "OpenAPI document is current"
  ./target/debug/persistora-server openapi | diff -u docs/api/openapi.json -
}

case "$tier" in
  quick) quick ;;
  sdk) quick; sdk ;;
  db) quick; db ;;
  all) quick; sdk; db ;;
  *) echo "usage: scripts/test.sh [quick|sdk|db|all]" >&2; exit 2 ;;
esac
say "scripts/test.sh $tier: passed"
