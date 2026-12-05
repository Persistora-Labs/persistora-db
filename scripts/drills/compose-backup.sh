#!/usr/bin/env bash
# Backup, restore check and pilot exit on the supported pilot path: the Compose stack
# started by scripts/quickstart.sh (CI job "quickstart", after compose-ops.sh). It runs
# the commands of docs/operations/BACKUP_RESTORE.md, "Compose pilot stack", against the
# running stack. It never changes the pilot database's data: the restore goes into a
# disposable database that is dropped at the end, and the exit check uses its own
# synthetic tenant. Prints no secret: passwords travel only through the environment.
#
#   backup-role  deploy/sql/backup-role.sql once, as the superuser; the role is
#                NOSUPERUSER BYPASSRLS, reads every tenant and cannot write or create
#   backup       with the API stopped (no writer, so the comparison is exact), every table
#                is counted and checksummed, then pg_dump -Fc runs as cognivex_backup
#                inside the PostgreSQL container; the API is started again
#   restore      pg_restore as the superuser into a disposable database of the same
#                cluster; every table (count and checksum of all rows) and every schema
#                object equal the source; the change feed is reset; schema-status as the
#                runtime role reports ready
#   cleanup      the disposable database is dropped and the dump deleted
#   exit         drill.py pilot-exit: a revoked key and a disabled agent get 401; the last
#                admin cannot lock itself out through the API (409)
#
# Usage: bash scripts/drills/compose-backup.sh   (needs docker, curl, python3)
set -euo pipefail
cd "$(dirname "$0")/../.."

API=${PERSISTORA_URL:-http://127.0.0.1:8080}
CHECK_DB=persistora_restore_check
WORK=$(mktemp -d)
SUMMARY="$WORK/summary.txt"; : >"$SUMMARY"
cleanup() {
  docker compose exec -T postgres dropdb -U postgres --if-exists "$CHECK_DB" >/dev/null 2>&1 || true
  docker compose exec -T postgres rm -f /tmp/restore-check.dump >/dev/null 2>&1 || true
  docker compose start persistora >/dev/null 2>&1 || true
}
trap 'rc=$?; cleanup; echo; echo "----- compose backup summary"; cat "$SUMMARY"; rm -rf "$WORK"; exit $rc' EXIT
step() { printf '\n=== [%s] %s ===\n' "$(date -u +%H:%M:%S)" "$*"; }
pass() { echo "PASS: $*" | tee -a "$SUMMARY"; }
die() { echo "FAIL: $*" | tee -a "$SUMMARY" >&2; docker compose ps -a >&2 || true; exit 1; }
code() { curl -s -o /dev/null -w '%{http_code}' --max-time 5 "$@" || true; }
wait_code() { # wait_code URL WANT SECONDS
  local got=""
  for _ in $(seq 1 $(($3 * 2))); do got=$(code "$1"); [ "$got" = "$2" ] && return 0; sleep 0.5; done
  die "$1 answered $got, expected $2 within $3 s"
}
env_value() { sed -n "s/^$1=//p" .env | tail -1; }
secs() { awk -v a="$1" -v b="$2" 'BEGIN { printf "%.1f", b - a }'; }
psql_db() { docker compose exec -T postgres psql -qAt -U postgres -d "$1" -v ON_ERROR_STOP=1 -c "$2"; }
backup_psql() { PGPASSWORD=$BACKUP_PW docker compose exec -T -e PGPASSWORD postgres psql -qAt -h 127.0.0.1 -U cognivex_backup -d cognivex -v ON_ERROR_STOP=1 -c "$1"; }
[ -f .env ] || die "no .env: start the stack with scripts/quickstart.sh first"
[ -n "$(docker compose ps -q postgres)" ] || die "the Compose stack is not running"
export COGNIVEX_ADMIN_TOKEN PERSISTORA_ADMIN_TOKEN
PERSISTORA_ADMIN_TOKEN=$(env_value PERSISTORA_ADMIN_TOKEN); COGNIVEX_ADMIN_TOKEN=$PERSISTORA_ADMIN_TOKEN
wait_code "$API/ready" 200 60

step "backup role (once, as the superuser)"
# An operator keeps this password with the stack's other secrets. The drill generates a
# throwaway one; it reaches psql through the environment, never a host command line.
BACKUP_PW=$(python3 -c 'import secrets; print(secrets.token_urlsafe(32))')
export BACKUP_PW
if [ "$(psql_db cognivex "SELECT count(*) FROM pg_roles WHERE rolname = 'cognivex_backup'")" = 0 ]; then
  docker compose exec -T -e BACKUP_PW postgres \
    sh -c 'psql -q -U postgres -d cognivex -v ON_ERROR_STOP=1 -v backup_pw="$BACKUP_PW"' <deploy/sql/backup-role.sql
else # a rerun on the same stack: keep the role, set the new password
  docker compose exec -T -e BACKUP_PW postgres \
    sh -c 'psql -q -U postgres -d cognivex -v ON_ERROR_STOP=1 -v backup_pw="$BACKUP_PW"' \
    <<<"ALTER ROLE cognivex_backup PASSWORD :'backup_pw';"
fi
[ "$(psql_db cognivex "SELECT rolsuper::text || rolbypassrls::text || rolcreaterole::text || rolcreatedb::text FROM pg_roles WHERE rolname = 'cognivex_backup'")" = "falsetruefalsefalse" ] \
  || die "cognivex_backup must be NOSUPERUSER BYPASSRLS NOCREATEROLE NOCREATEDB"
# Positive control first, so that a connection failure cannot pass as a refusal.
TENANTS=$(psql_db cognivex "SELECT count(DISTINCT tenant_id) FROM memories")
[ "$(backup_psql "SELECT count(DISTINCT tenant_id) FROM memories")" = "$TENANTS" ] \
  || die "the backup role does not read every tenant's memories ($TENANTS tenants hold some)"
for ro in "UPDATE tenants SET name = name WHERE false" "DELETE FROM memories WHERE false" \
          "INSERT INTO lifecycle_policies SELECT * FROM lifecycle_policies WHERE false" "CREATE TABLE backup_probe ()"; do
  if backup_psql "$ro" >/dev/null 2>&1; then die "the backup role could run: $ro"; fi
done
pass "backup role: NOSUPERUSER BYPASSRLS NOCREATEROLE NOCREATEDB; reads all $TENANTS tenants; UPDATE, DELETE, INSERT and CREATE refused"

step "backup: pg_dump -Fc as cognivex_backup inside the PostgreSQL container"
# Same inventory as release drill 5: every table, its row count and a checksum of all its
# rows in a canonical order (no table list is hard-coded), and the schema objects.
TABLES=$(psql_db cognivex "SELECT tablename FROM pg_tables WHERE schemaname = 'public' ORDER BY 1")
INV_SQL=""
for t in $TABLES; do
  [ -n "$INV_SQL" ] && INV_SQL="$INV_SQL UNION ALL "
  INV_SQL="$INV_SQL SELECT '$t', count(*), md5(coalesce(string_agg(x::text, '|' ORDER BY x::text), '')) FROM public.\"$t\" x"
done
INV_SQL="SELECT * FROM ($INV_SQL) inv ORDER BY 1"
SCHEMA_SQL="
SELECT 'table', c.relname, pg_get_userbyid(c.relowner) || ' rls=' || c.relrowsecurity || ' force=' || c.relforcerowsecurity || ' acl=' || coalesce(c.relacl::text, '')
  FROM pg_class c WHERE c.relnamespace = 'public'::regnamespace AND c.relkind IN ('r', 'p', 'S', 'v', 'm')
UNION ALL SELECT 'policy', tablename || '.' || policyname, cmd || ' ' || roles::text || ' ' || coalesce(qual, '') || ' ' || coalesce(with_check, '')
  FROM pg_policies WHERE schemaname = 'public'
UNION ALL SELECT 'constraint', conrelid::regclass::text || '.' || conname, contype::text || ' ' || pg_get_constraintdef(oid)
  FROM pg_constraint WHERE connamespace = 'public'::regnamespace
UNION ALL SELECT 'index', tablename || '.' || indexname, indexdef FROM pg_indexes WHERE schemaname = 'public'
UNION ALL SELECT 'trigger', tgrelid::regclass::text || '.' || tgname, tgenabled::text || ' ' || pg_get_triggerdef(oid)
  FROM pg_trigger WHERE NOT tgisinternal
UNION ALL SELECT 'function', p.proname || '(' || pg_get_function_identity_arguments(p.oid) || ')', pg_get_userbyid(p.proowner) || ' secdef=' || p.prosecdef || ' ' || md5(pg_get_functiondef(p.oid))
  FROM pg_proc p WHERE p.pronamespace = 'public'::regnamespace AND p.prokind IN ('f', 'p')
UNION ALL SELECT 'sequence', sequencename, coalesce(last_value::text, 'unset') FROM pg_sequences WHERE schemaname = 'public'
UNION ALL SELECT 'extension', extname, extversion FROM pg_extension
ORDER BY 1, 2"
# No writer while the source is inventoried and dumped (the reaper runs in the API too).
# pg_dump itself reads one consistent snapshot; routine backups do not stop the API.
docker compose stop persistora >/dev/null
psql_db cognivex "$INV_SQL" >"$WORK/inventory-source.txt"
psql_db cognivex "$SCHEMA_SQL" >"$WORK/schema-source.txt"
NTABLES=$(wc -l <"$WORK/inventory-source.txt"); NROWS=$(awk -F'|' '{s += $2} END {print s}' "$WORK/inventory-source.txt")
DUMP="$WORK/persistora-$(date -u +%Y%m%dT%H%MZ).dump"
T0=$(date +%s.%N)
PGPASSWORD=$BACKUP_PW docker compose exec -T -e PGPASSWORD postgres \
  pg_dump -h 127.0.0.1 -U cognivex_backup -d cognivex -Fc >"$DUMP"
T1=$(date +%s.%N)
docker compose start persistora >/dev/null
wait_code "$API/ready" 200 60
[ -s "$DUMP" ] || die "the dump is empty"
pass "backup: $NTABLES tables, $NROWS rows, dump $(du -h "$DUMP" | cut -f1) in $(secs "$T0" "$T1") s; API ready again"

step "restore check into a disposable database of the same cluster"
[ "$(psql_db cognivex "SELECT count(*) FROM pg_database WHERE datname = '$CHECK_DB'")" = 0 ] \
  || die "$CHECK_DB already exists; drop it first (it is never the pilot database)"
docker compose exec -T postgres createdb -U postgres "$CHECK_DB"
T2=$(date +%s.%N)
docker compose cp "$DUMP" postgres:/tmp/restore-check.dump >/dev/null
docker compose exec -T postgres pg_restore -U postgres -d "$CHECK_DB" --exit-on-error /tmp/restore-check.dump
docker compose exec -T postgres rm -f /tmp/restore-check.dump
T3=$(date +%s.%N)
psql_db "$CHECK_DB" "$INV_SQL" >"$WORK/inventory-restored.txt"
psql_db "$CHECK_DB" "$SCHEMA_SQL" >"$WORK/schema-restored.txt"
diff -u "$WORK/inventory-source.txt" "$WORK/inventory-restored.txt" || die "restored rows differ from the source"
diff -u "$WORK/schema-source.txt" "$WORK/schema-restored.txt" || die "restored schema objects differ from the source"
NOBJ=$(wc -l <"$WORK/schema-restored.txt")
# Logical restore: empty the change feed and expire pre-restore cursors (BACKUP_RESTORE.md).
docker compose exec -T postgres psql -q -U postgres -d "$CHECK_DB" -v ON_ERROR_STOP=1 <deploy/sql/reset-event-feed.sql
[ "$(psql_db "$CHECK_DB" "SELECT count(*) FROM memory_events")" = 0 ] || die "the change feed was not emptied"
[ "$(psql_db "$CHECK_DB" "SELECT count(*) = (SELECT count(*) FROM tenants) FROM memory_event_horizons")" = t ] \
  || die "not every tenant has a feed horizon"
# The server's own readiness check, as the runtime role, against the restored database.
APP_URL="postgres://cognivex:$(env_value PERSISTORA_DB_PASSWORD)@postgres:5432/$CHECK_DB"
STATUS=$(PERSISTORA_DATABASE_URL=$APP_URL docker compose exec -T -e PERSISTORA_DATABASE_URL persistora \
  persistora-server schema-status) || die "schema-status on the restored database exited non-zero"
unset APP_URL
grep -q '"ready":true' <<<"$STATUS" || die "schema-status on the restored database: not ready"
pass "restore check: $NTABLES tables (counts and checksums of all rows) and $NOBJ schema objects equal the source; feed reset; schema-status as the runtime role: ready; restored in $(secs "$T2" "$T3") s"

step "cleanup: disposable database and dump removed"
docker compose exec -T postgres dropdb -U postgres "$CHECK_DB"
[ "$(psql_db cognivex "SELECT count(*) FROM pg_database WHERE datname = '$CHECK_DB'")" = 0 ] || die "$CHECK_DB still exists"
rm -f "$DUMP"
[ "$(psql_db cognivex "SELECT count(*) FROM memories")" -gt 0 ] || die "the pilot database lost its rows"
pass "cleanup: $CHECK_DB dropped, dump deleted, the pilot database untouched"

step "pilot exit: credential revocation through the API"
python3 scripts/drills/drill.py pilot-exit "$API"
pass "exit: revoked key and disabled agent refused (401) at once; the last admin cannot revoke its own last key or disable itself (409)"
echo "ALL COMPOSE BACKUP AND EXIT CHECKS PASSED"
