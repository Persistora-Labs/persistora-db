#!/usr/bin/env bash
# Operations drill for the supported pilot path: the Compose stack started by
# scripts/quickstart.sh (CI job "quickstart"). Run from the repository root after the
# stack is up. Uses only the stack's own containers and one synthetic tenant per check;
# it never removes containers, volumes or data. Prints no secret: values from .env are
# only compared, never echoed.
#
#   identity   commit, image ids and revision labels, PostgreSQL and pgvector versions
#   roles      runtime and owner roles are neither superuser nor BYPASSRLS; the server
#              connects as the runtime role; the owner owns every table; migrations ran
#              (one-shot service) before the server started; read-audit async commit off
#   secrets    no placeholder or secret value appears in any container log
#   api-crash  SIGKILL of the API process: acknowledged writes survive the restart
#   pg-outage  PostgreSQL stopped: /ready 503, /health 200, writes refused (5xx), the
#              API is not restarted; PostgreSQL back: service recovers on its own, the
#              refused write is absent and an idempotent retry creates it exactly once
#   pg-crash   SIGKILL of PostgreSQL right after acknowledged writes: crash recovery
#              keeps every one of them
#   shutdown   docker compose stop of the API: graceful drain and clean exit
#
# Usage: bash scripts/drills/compose-ops.sh   (needs docker, curl, python3, git)
set -euo pipefail
cd "$(dirname "$0")/../.."

API=${PERSISTORA_URL:-http://127.0.0.1:8080}
STUDIO=${PERSISTORA_STUDIO_URL:-http://127.0.0.1:3000}
WORK=$(mktemp -d)
STATE="$WORK/ops-state.json"   # synthetic keys: never printed
SUMMARY="$WORK/summary.txt"; : >"$SUMMARY"
trap 'rc=$?; echo; echo "----- compose operations summary"; cat "$SUMMARY"; rm -rf "$WORK"; exit $rc' EXIT
DRILL="python3 scripts/drills/drill.py"
step() { printf '\n=== [%s] %s ===\n' "$(date -u +%H:%M:%S)" "$*"; }
pass() { echo "PASS: $*" | tee -a "$SUMMARY"; }
die() { echo "FAIL: $*" | tee -a "$SUMMARY" >&2; docker compose ps -a >&2 || true; exit 1; }
code() { curl -s -o /dev/null -w '%{http_code}' --max-time 5 "$@" || true; }
env_value() { sed -n "s/^$1=//p" .env | tail -1; }
wait_code() { # wait_code URL WANT SECONDS
  local got=""
  for _ in $(seq 1 $(($3 * 2))); do got=$(code "$1"); [ "$got" = "$2" ] && return 0; sleep 0.5; done
  die "$1 answered $got, expected $2 within $3 s"
}
psql_pg() { docker compose exec -T postgres psql -qAt -U postgres -d cognivex -v ON_ERROR_STOP=1 -c "$1"; }
cid() { docker compose ps -q "$1"; }
[ -f .env ] || die "no .env: start the stack with scripts/quickstart.sh first"
[ -n "$(cid persistora)" ] && [ -n "$(cid postgres)" ] || die "the Compose stack is not running"
export COGNIVEX_ADMIN_TOKEN PERSISTORA_ADMIN_TOKEN
PERSISTORA_ADMIN_TOKEN=$(env_value PERSISTORA_ADMIN_TOKEN); COGNIVEX_ADMIN_TOKEN=$PERSISTORA_ADMIN_TOKEN

step "identity: commit, images, versions"
wait_code "$API/ready" 200 60   # the demo before this restarts the API
HEAD=$(git rev-parse HEAD)
REV=$(docker image inspect persistora:local -f '{{index .Config.Labels "org.opencontainers.image.revision"}}')
SREV=$(docker image inspect persistora-studio:local -f '{{index .Config.Labels "org.opencontainers.image.revision"}}')
case "$REV" in "$HEAD"|"$HEAD-dirty") ;; *) die "server image revision label is '$REV', not $HEAD" ;; esac
[ "$SREV" = "$REV" ] || die "Studio image revision label '$SREV' differs from the server's '$REV'"
# Capture before grepping (with pipefail, `cmd | grep -q` can fail on SIGPIPE). Compose logs
# JSON ("commit":"<sha>"); accept the text format too (commit=<sha>, field names coloured,
# so strip ANSI codes).
APILOG=$(docker compose logs --no-color persistora 2>&1 | sed -E 's/\x1b\[[0-9;]*m//g')
grep -qE "commit=$REV|\"commit\":\"$REV\"" <<<"$APILOG" || die "the server's startup log does not name commit $REV"
PG_DIGEST=$(docker image inspect "$(docker inspect -f '{{.Image}}' "$(cid postgres)")" -f '{{join .RepoDigests " "}}')
grep -q "${PG_DIGEST##*@}" docker-compose.yml || die "running PostgreSQL image $PG_DIGEST is not the pinned digest"
PGV=$(psql_pg "SHOW server_version"); VECV=$(psql_pg "SELECT extversion FROM pg_extension WHERE extname = 'vector'")
case "$PGV" in 18.*) ;; *) die "PostgreSQL $PGV, expected 18.x" ;; esac
[ "$VECV" = "0.8.7" ] || die "pgvector $VECV, expected 0.8.7"
echo "commit $REV"
echo "server image $(docker image inspect persistora:local -f '{{.Id}}'), Studio image $(docker image inspect persistora-studio:local -f '{{.Id}}') (built locally, not published)"
echo "PostgreSQL $PGV, pgvector $VECV, image ${PG_DIGEST##*@}"
READY=$(curl -fsS "$API/ready") || die "/ready is not 200"
echo "/ready: $READY"
[ "$(code "$STUDIO/healthz")" = 200 ] && [ "$(code "$STUDIO/ready")" = 200 ] || die "Studio is not available"
pass "identity: images labelled $REV (logged at startup), PostgreSQL $PGV + pgvector $VECV (pinned digest), API ready, Studio ready through its proxy"

step "roles, migrations and durability settings"
[ "$(psql_pg "SELECT count(*) FROM pg_roles WHERE rolname IN ('cognivex', 'cognivex_owner') AND NOT rolsuper AND NOT rolbypassrls")" = 2 ] \
  || die "the runtime and owner roles must be NOSUPERUSER NOBYPASSRLS"
[ "$(psql_pg "SELECT has_schema_privilege('cognivex', 'public', 'CREATE')")" = f ] || die "the runtime role can create objects"
[ "$(psql_pg "SELECT count(*) FROM pg_tables WHERE schemaname = 'public' AND tableowner <> 'cognivex_owner'")" = 0 ] \
  || die "a table is not owned by cognivex_owner"
USERS=$(psql_pg "SELECT string_agg(DISTINCT usename, ',') FROM pg_stat_activity WHERE datname = 'cognivex' AND backend_type = 'client backend' AND usename <> 'postgres'")
[ "$USERS" = cognivex ] || die "server connections use role(s) '$USERS', expected only cognivex"
NMIG=$(ls migrations/*.sql | wc -l)
[ "$(psql_pg "SELECT count(*) FROM _sqlx_migrations WHERE success")" = "$NMIG" ] || die "not all $NMIG migrations are applied"
MIG=$(docker compose ps -a -q migrate)
[ "$(docker inspect -f '{{.State.ExitCode}}' "$MIG")" = 0 ] || die "the migrate service failed"
MIG_END=$(docker inspect -f '{{.State.FinishedAt}}' "$MIG"); API_START=$(docker inspect -f '{{.State.StartedAt}}' "$(cid persistora)")
[ "$(date -d "$MIG_END" +%s%N)" -le "$(date -d "$API_START" +%s%N)" ] || die "the API started ($API_START) before migrations finished ($MIG_END)"
CFG=$(docker compose config 2>/dev/null)
if grep -q 'READ_AUDIT_ASYNC_COMMIT' <<<"$CFG"; then die "read-audit async commit is configured"; fi
unset CFG
[ "$(psql_pg "SHOW synchronous_commit")" = on ] || die "synchronous_commit is not on"
pass "roles: runtime and owner NOSUPERUSER NOBYPASSRLS, runtime cannot CREATE, owner owns every table, server connects as cognivex; $NMIG migrations applied by the one-shot service before the API started; synchronous_commit on, read-audit async commit off"

step "secrets stay out of logs"
grep -q 'change-me' .env && die ".env holds a placeholder"
[ "$(stat -c %a .env)" = 600 ] || die ".env is not private (mode $(stat -c %a .env))"
LOGS="$WORK/compose.log"; docker compose logs --no-color >"$LOGS" 2>&1
for k in POSTGRES_PASSWORD PERSISTORA_DB_PASSWORD PERSISTORA_OWNER_DB_PASSWORD PERSISTORA_ADMIN_TOKEN; do
  v=$(env_value "$k"); [ "${#v}" -ge 16 ] || die "$k is missing or short in .env"
  if grep -qF -- "$v" "$LOGS"; then die "the value of $k appears in the container logs"; fi
done
grep -qE 'cvx_[0-9a-f]{64}' "$LOGS" && die "an API key appears in the container logs"
rm -f "$LOGS"
pass "secrets: generated (no placeholder), .env mode 600, no secret value or API key in any container log"

step "API process crash (SIGKILL)"
$DRILL ack "$API" "$STATE" 25
docker compose kill -s SIGKILL persistora >/dev/null
docker compose start persistora >/dev/null
wait_code "$API/ready" 200 60
$DRILL acked "$API" "$STATE"
pass "API crash: 25 acknowledged writes intact after SIGKILL and restart"

step "PostgreSQL outage (clean stop): readiness, liveness, refused writes, recovery"
API_CID=$(cid persistora); API_STARTED=$(docker inspect -f '{{.State.StartedAt}}' "$API_CID")
docker compose stop postgres >/dev/null
wait_code "$API/ready" 503 30
[ "$(code "$API/health")" = 200 ] || die "/health must stay 200 while the database is down"
$DRILL outage-write "$API" "$STATE"
docker compose start postgres >/dev/null
T0=$(date +%s)
wait_code "$API/ready" 200 90
echo "service recovered $(( $(date +%s) - T0 )) s after PostgreSQL was started"
[ "$(docker inspect -f '{{.State.StartedAt}}' "$API_CID")" = "$API_STARTED" ] || die "the API container was restarted during the outage"
$DRILL retry "$API" "$STATE"
$DRILL acked "$API" "$STATE"
pass "PostgreSQL outage: /ready 503 and /health 200 during it, write refused with a 5xx; afterwards the pool recovered without an API restart, the refused write was absent and one idempotent retry created it once"

step "PostgreSQL crash (SIGKILL right after acknowledged writes)"
$DRILL ack "$API" "$STATE" 25
docker compose kill -s SIGKILL postgres >/dev/null
# The restart policy may bring PostgreSQL back at once, so the outage window is reported,
# not required here (the clean-stop outage above asserts it).
seen=no
for _ in $(seq 1 10); do [ "$(code "$API/ready")" = 503 ] && { seen=yes; break; }; sleep 0.5; done
echo "/ready 503 observed after the crash: $seen"
docker compose start postgres >/dev/null
wait_code "$API/ready" 200 120
PGLOG=$(docker compose logs --no-color postgres 2>&1)
grep -qE 'database system was (interrupted|not properly shut down)|automatic recovery in progress' <<<"$PGLOG" \
  || die "PostgreSQL did not report crash recovery"
unset PGLOG
$DRILL acked "$API" "$STATE"
pass "PostgreSQL crash: WAL crash recovery ran and all 50 acknowledged writes are intact"

step "graceful API shutdown"
API_CID=$(cid persistora)
docker compose stop persistora >/dev/null
[ "$(docker inspect -f '{{.State.ExitCode}}' "$API_CID")" = 0 ] || die "the API exited with $(docker inspect -f '{{.State.ExitCode}}' "$API_CID")"
APILOG=$(docker logs "$API_CID" 2>&1)
grep -q 'shut down cleanly' <<<"$APILOG" || die "no clean-shutdown log line"
docker compose start persistora >/dev/null
wait_code "$API/ready" 200 60
$DRILL acked "$API" "$STATE"
pass "graceful shutdown: SIGTERM from docker compose stop, exit 0 after draining, data intact after start"
echo "ALL COMPOSE OPERATIONS CHECKS PASSED"
