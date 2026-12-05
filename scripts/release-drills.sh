#!/usr/bin/env bash
# Release-readiness drills with real binaries and real PostgreSQL containers.
#
#   1. upgrade   v0.2 binary (V02_REF) migrates and is populated through the API; the new
#                binary migrates the populated database and must serve everything
#                unchanged; v0.3 features then work on the old data
#   2. mixed     v0.2 and the new binary serve the SAME database at once (rolling
#                update): writes by v0.2 must not lose structured-fact history
#   3. replicas  two replicas of the new binary: optimistic concurrency, idempotency,
#                supersession and governance hold across replicas
#   4. https     native TLS serving: trusted CA passes, untrusted/mismatched/plaintext fail
#   5. recovery  every current durable surface is seeded through the API (key lifecycle,
#                OIDC bindings, facts, relations, segments, embeddings, lifecycle
#                policies, snapshots, branches, two tenants); an API crash (SIGKILL) and
#                a graceful drain lose no acknowledged write; the v0.2 binary serves the
#                current schema (API-tier rollback); the documented logical backup
#                (dedicated BYPASSRLS read-only role) is restored into a FRESH cluster;
#                rows of every table (schema inventory) and the schema objects (owners,
#                grants, RLS, policies, constraints, indexes, triggers, functions,
#                sequences) match before any API traffic; the change-feed reset
#                (deploy/sql/reset-event-feed.sql) expires pre-restore cursors and
#                resynchronised consumers get new events; the API re-verifies every
#                recorded view and the access rules on the restored data
#   6. pgtls     PostgreSQL TLS verify-full: connects with the right CA and host name;
#                a wrong CA, a host name mismatch and plaintext are all rejected
#
# Requires: docker, openssl, curl, python3, cargo, git. Linux (GitHub runner) only.
# Usage: bash scripts/release-drills.sh            (all drills)
set -euo pipefail
cd "$(dirname "$0")/.."

PG_IMAGE="${PG_IMAGE:-pgvector/pgvector:0.8.7-pg18-bookworm}"
V02_REF="${V02_REF:-de75741}"     # merge of PR #2 = v0.2.0-alpha.1 content (never tagged)
WORK="${WORK:-$(mktemp -d)}"
SUMMARY="$WORK/summary.txt"
mkdir -p "$WORK"
: >"$SUMMARY"

SUPER_PW=$(openssl rand -hex 16)
OWNER_PW=$(openssl rand -hex 16)
APP_PW=$(openssl rand -hex 16)
BACKUP_PW=$(openssl rand -hex 16)
export COGNIVEX_ADMIN_TOKEN
COGNIVEX_ADMIN_TOKEN=$(openssl rand -hex 24)
export COGNIVEX_EMBEDDING_PROVIDER=hash COGNIVEX_AUTO_MIGRATE=false COGNIVEX_LOG_FORMAT=text
DRILL="python3 scripts/drills/drill.py"

step() { printf '\n=== [%s] %s ===\n' "$(date -u +%H:%M:%S)" "$*"; }
pass() { echo "PASS: $*" | tee -a "$SUMMARY"; }
die() { echo "FAIL: $*" | tee -a "$SUMMARY" >&2; exit 1; }

PIDS=()
CONTAINERS=()
cleanup() {
  rc=$?
  for p in "${PIDS[@]:-}"; do [ -n "$p" ] && kill "$p" 2>/dev/null || true; done
  if [ "$rc" -ne 0 ]; then
    for f in "$WORK"/*.log; do [ -f "$f" ] && { echo "----- $f"; tail -60 "$f"; }; done
    for c in "${CONTAINERS[@]:-}"; do [ -n "$c" ] && docker logs --tail 40 "$c" 2>&1 | sed "s/^/[$c] /"; done
  fi
  for c in "${CONTAINERS[@]:-}"; do [ -n "$c" ] && docker rm -f "$c" >/dev/null 2>&1 || true; done
  git worktree remove --force "$WORK/v02-src" >/dev/null 2>&1 || true
  echo; echo "----- drill summary"; cat "$SUMMARY" || true
  exit "$rc"
}
trap cleanup EXIT

# ---- helpers -----------------------------------------------------------------------
pg_wait() { # pg_wait CONTAINER
  for _ in $(seq 1 90); do
    docker exec "$1" pg_isready -h 127.0.0.1 -U postgres -d cognivex >/dev/null 2>&1 && return 0
    sleep 1
  done
  docker logs "$1"; die "PostgreSQL container $1 did not start"
}
pg_start() { # pg_start NAME PORT  -> fresh cluster with the least-privilege roles
  docker run -d --name "$1" -e POSTGRES_PASSWORD="$SUPER_PW" -e POSTGRES_DB=cognivex \
    -p "127.0.0.1:$2:5432" "$PG_IMAGE" >/dev/null
  CONTAINERS+=("$1")
  pg_wait "$1"
  roles "$1"
}
roles() {
  docker exec -i "$1" psql -q -U postgres -d cognivex -v ON_ERROR_STOP=1 \
    -v owner_pw="$OWNER_PW" -v app_pw="$APP_PW" <deploy/sql/roles.sql
}
psql_super() { # psql_super CONTAINER SQL
  docker exec -i "$1" psql -qAt -U postgres -d cognivex -v ON_ERROR_STOP=1 -c "$2"
}
owner_url() { echo "postgres://cognivex_owner:$OWNER_PW@${HOST:-127.0.0.1}:$1/cognivex${2:-}"; }
app_url() { echo "postgres://cognivex:$APP_PW@${HOST:-127.0.0.1}:$1/cognivex${2:-}"; }

start_server() { # start_server LOGNAME BIN DB_PORT HTTP_PORT [ENV=VAL ...]
  local name=$1 bin=$2 dbport=$3 port=$4; shift 4
  env COGNIVEX_DATABASE_URL="$(app_url "$dbport")" COGNIVEX_BIND="127.0.0.1:$port" "$@" \
    "$bin" serve >>"$WORK/$name.log" 2>&1 &
  PIDS+=("$!")
  eval "PID_${name//-/_}=$!"
}
wait_ready() { # wait_ready URL [curl args...]
  local url=$1; shift
  for _ in $(seq 1 90); do
    curl -fsS "$@" "$url/ready" >/dev/null 2>&1 && return 0
    sleep 0.5
  done
  die "server at $url did not become ready"
}
stop_server() { # stop_server LOGNAME
  local v="PID_${1//-/_}"; local pid=${!v}
  kill -TERM "$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
}

# ---- build -------------------------------------------------------------------------
step "build: new binary (with TLS) and the v0.2 binary from $V02_REF"
cargo build -p persistora-server --features tls
NEW_BIN="$PWD/target/debug/persistora-server"
"$NEW_BIN" --version
git worktree add --detach "$WORK/v02-src" "$V02_REF" >/dev/null
# The v0.2 source predates the rebrand: its package and binary are still cognivex-server.
CARGO_TARGET_DIR="$PWD/target/v02" cargo build --manifest-path "$WORK/v02-src/Cargo.toml" -p cognivex-server
OLD_BIN="$PWD/target/v02/debug/cognivex-server"
"$OLD_BIN" --version

# ---- 1. upgrade --------------------------------------------------------------------
step "1. upgrade: v0.2 schema + data -> new binary"
pg_start drill-pg-a 55432
COGNIVEX_DATABASE_URL="$(owner_url 55432)" "$OLD_BIN" migrate
start_server v02 "$OLD_BIN" 55432 18080
wait_ready http://127.0.0.1:18080
$DRILL populate http://127.0.0.1:18080 "$WORK/manifest.json"
$DRILL verify http://127.0.0.1:18080 "$WORK/manifest.json"
stop_server v02
BEFORE=$(psql_super drill-pg-a "SELECT count(*) FROM _sqlx_migrations")
COGNIVEX_DATABASE_URL="$(owner_url 55432)" "$NEW_BIN" migrate
AFTER=$(psql_super drill-pg-a "SELECT count(*) FROM _sqlx_migrations")
COGNIVEX_DATABASE_URL="$(app_url 55432)" "$NEW_BIN" schema-status | tee "$WORK/schema-status.json"
echo "migrations: $BEFORE -> $AFTER"
start_server head-a "$NEW_BIN" 55432 18081
wait_ready http://127.0.0.1:18081
$DRILL verify http://127.0.0.1:18081 "$WORK/manifest.json"
$DRILL features http://127.0.0.1:18081 "$WORK/manifest.json"
$DRILL verify http://127.0.0.1:18081 "$WORK/manifest.json"
pass "upgrade v0.2 ($V02_REF) -> $(git rev-parse --short HEAD): migrations $BEFORE -> $AFTER, 150 memories, histories, visibility, v0.3 features on old data"

# ---- 2. mixed versions -------------------------------------------------------------
step "2. mixed-version rollout: v0.2 and new binary on one database"
start_server v02 "$OLD_BIN" 55432 18080
wait_ready http://127.0.0.1:18080
$DRILL mixed http://127.0.0.1:18080 http://127.0.0.1:18081 "$WORK/manifest.json"
stop_server v02
pass "mixed versions: v0.2 stays ready on the new schema; its writes keep fact history"

# ---- 3. replicas -------------------------------------------------------------------
step "3. two replicas of the new binary"
start_server head-b "$NEW_BIN" 55432 18082
wait_ready http://127.0.0.1:18082
$DRILL replicas http://127.0.0.1:18081 http://127.0.0.1:18082 "$WORK/manifest.json"
stop_server head-b
pass "multi-replica: OCC, idempotency, supersession, disable/revoke visible across replicas"

# ---- certificates ------------------------------------------------------------------
step "certificates (throwaway CA, valid 2 days)"
CERTS="$WORK/certs"; mkdir -p "$CERTS"
mkca() { # mkca NAME
  openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj "/CN=Persistora drill $1" \
    -keyout "$CERTS/$1.key" -out "$CERTS/$1.crt" \
    -addext "basicConstraints=critical,CA:TRUE" -addext "keyUsage=critical,keyCertSign,cRLSign" 2>/dev/null
}
mkca ca
mkca other-ca
openssl req -newkey rsa:2048 -nodes -subj "/CN=localhost" \
  -keyout "$CERTS/server.key" -out "$CERTS/server.csr" 2>/dev/null
printf 'subjectAltName=DNS:localhost\nbasicConstraints=CA:FALSE\nkeyUsage=critical,digitalSignature,keyEncipherment\nextendedKeyUsage=serverAuth\n' >"$CERTS/ext.cnf"
openssl x509 -req -in "$CERTS/server.csr" -CA "$CERTS/ca.crt" -CAkey "$CERTS/ca.key" \
  -CAcreateserial -days 2 -out "$CERTS/server.crt" -extfile "$CERTS/ext.cnf" 2>/dev/null
chmod 644 "$CERTS"/*.crt; chmod 600 "$CERTS"/*.key

# ---- 4. HTTPS ----------------------------------------------------------------------
step "4. HTTPS serving (native TLS)"
start_server https "$NEW_BIN" 55432 18443 COGNIVEX_TLS_CERT="$CERTS/server.crt" COGNIVEX_TLS_KEY="$CERTS/server.key"
wait_ready https://localhost:18443 --cacert "$CERTS/ca.crt"
curl -fsS --cacert "$CERTS/ca.crt" https://localhost:18443/health | grep -q '"status"' || die "HTTPS health"
if curl -fsS https://localhost:18443/health >/dev/null 2>&1; then die "HTTPS accepted without trusting the CA"; fi
if curl -fsS --cacert "$CERTS/other-ca.crt" https://localhost:18443/health >/dev/null 2>&1; then die "HTTPS accepted with the wrong CA"; fi
if curl -fsS --cacert "$CERTS/ca.crt" https://127.0.0.1:18443/health >/dev/null 2>&1; then die "HTTPS accepted a host name mismatch"; fi
if curl -fsS --max-time 5 http://localhost:18443/health >/dev/null 2>&1; then die "plaintext HTTP served on the TLS port"; fi
COGNIVEX_DRILL_CAFILE="$CERTS/ca.crt" $DRILL verify https://localhost:18443 "$WORK/manifest.json"
stop_server https
pass "HTTPS: trusted CA OK; no CA / wrong CA / host mismatch / plaintext rejected; full API verify over TLS"

# ---- 5. current state, crash/drain, API-tier rollback, backup and restore -------------
step "5a. every current durable surface on the upgraded database; API process crash"
stop_server head-a   # quiesce the earlier servers; each step below starts its own
# An issuer under the reserved .invalid domain: identities can be bound and listed, and
# no token is ever verified, so its JWKS URI is never fetched.
export PERSISTORA_OIDC_CONFIG='{"issuers":[{"issuer":"https://issuer.drill.invalid/realms/agents","jwks_uri":"https://issuer.drill.invalid/jwks","audiences":["https://persistora.drill.invalid"]}]}'
CUR="$WORK/current.json"   # holds synthetic API keys: never printed, never uploaded
start_server seed "$NEW_BIN" 55432 18085
wait_ready http://127.0.0.1:18085
$DRILL seed-current http://127.0.0.1:18085 "$CUR"
kill -KILL "$PID_seed"; wait "$PID_seed" 2>/dev/null || true   # API crash: no drain at all
start_server after-crash "$NEW_BIN" 55432 18086 PERSISTORA_SHUTDOWN_DELAY_SECS=4
wait_ready http://127.0.0.1:18086
$DRILL verify-current http://127.0.0.1:18086 "$CUR"
pass "API process crash (SIGKILL): every acknowledged write of the seeded state is intact after restart"

step "5b. graceful shutdown: readiness fails first, requests drain, clean exit"
WKEY=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["keys"]["w"])' "$CUR")
code() { curl -s -o /dev/null -w '%{http_code}' --max-time 5 "$@" || true; }
kill -TERM "$PID_after_crash"
sleep 1
R=$(code http://127.0.0.1:18086/ready); H=$(code http://127.0.0.1:18086/health)
A=$(code -H "Authorization: Bearer $WKEY" http://127.0.0.1:18086/v1/agents/me)
echo "during the 4 s shutdown delay: /ready $R, /health $H, API $A"
[ "$R" = 503 ] && [ "$H" = 200 ] && [ "$A" = 200 ] || die "shutdown delay: /ready $R /health $H API $A (want 503 200 200)"
for _ in $(seq 1 40); do kill -0 "$PID_after_crash" 2>/dev/null || break; sleep 0.5; done
if kill -0 "$PID_after_crash" 2>/dev/null; then die "server did not exit within 20 s of SIGTERM"; fi
grep -q 'readiness failing; delaying drain' "$WORK/after-crash.log" || die "no shutdown-delay log line"
grep -q 'shut down cleanly' "$WORK/after-crash.log" || die "no clean-shutdown log line"
start_server drain "$NEW_BIN" 55432 18087
wait_ready http://127.0.0.1:18087
$DRILL drain http://127.0.0.1:18087 "$PID_drain" "$CUR"
for _ in $(seq 1 40); do kill -0 "$PID_drain" 2>/dev/null || break; sleep 0.5; done
if kill -0 "$PID_drain" 2>/dev/null; then die "server did not exit within 20 s of SIGTERM"; fi
grep -q 'shut down cleanly' "$WORK/drain.log" || die "no clean-shutdown log line after the drain"
start_server restarted "$NEW_BIN" 55432 18088
wait_ready http://127.0.0.1:18088
$DRILL record http://127.0.0.1:18088 "$CUR"
$DRILL verify-current http://127.0.0.1:18088 "$CUR"
stop_server restarted
pass "graceful shutdown: /ready 503 with /health 200 and the API serving during the delay; a 500-item batch sent before SIGTERM committed and is readable after restart"

step "5c. API-tier rollback: the v0.2 binary on the current schema holding every surface"
start_server rollback "$OLD_BIN" 55432 18089
wait_ready http://127.0.0.1:18089
$DRILL verify http://127.0.0.1:18089 "$WORK/manifest.json"
stop_server rollback
start_server forward "$NEW_BIN" 55432 18090
wait_ready http://127.0.0.1:18090
$DRILL verify-current http://127.0.0.1:18090 "$CUR"
stop_server forward
pass "API-tier rollback: v0.2 ($V02_REF) ready on the $(psql_super drill-pg-a 'SELECT count(*) FROM _sqlx_migrations')-migration schema with current data, its data intact; the new binary then serves every surface unchanged"

step "5d. backup with the dedicated read-only role"
docker exec -i drill-pg-a psql -q -U postgres -d cognivex -v ON_ERROR_STOP=1 \
  -v backup_pw="$BACKUP_PW" <deploy/sql/backup-role.sql
[ "$(psql_super drill-pg-a "SELECT rolsuper::text || rolbypassrls::text || rolcreaterole::text || rolcreatedb::text FROM pg_roles WHERE rolname = 'cognivex_backup'")" = "falsetruefalsefalse" ] \
  || die "cognivex_backup must be NOSUPERUSER BYPASSRLS NOCREATEROLE NOCREATEDB"
backup_psql() { docker exec -e PGPASSWORD="$BACKUP_PW" drill-pg-a psql -qAt -h 127.0.0.1 -U cognivex_backup -d cognivex -v ON_ERROR_STOP=1 -c "$1"; }
# Positive control first (so a connection failure cannot pass as a refusal): it reads
# every tenant's rows despite FORCE ROW LEVEL SECURITY.
[ "$(backup_psql "SELECT count(DISTINCT tenant_id) > 2 FROM memories")" = t ] || die "the backup role cannot read every tenant"
# Statements that succeed for any role with the privilege (zero rows, or an empty table).
for ro in "UPDATE tenants SET name = name WHERE false" "DELETE FROM memories WHERE false"           "INSERT INTO lifecycle_policies SELECT * FROM lifecycle_policies WHERE false" "CREATE TABLE drill_backup_probe ()"; do
  if backup_psql "$ro" >/dev/null 2>&1; then die "the backup role could run: $ro"; fi
done
echo "backup role: reads every tenant; UPDATE, DELETE, INSERT and CREATE refused"
# The owner role cannot back up FORCE-RLS tables (documented in deploy/sql/backup-role.sql).
if docker exec -e PGPASSWORD="$OWNER_PW" drill-pg-a pg_dump -h 127.0.0.1 -U cognivex_owner -d cognivex -Fc >/dev/null 2>"$WORK/owner-dump.err"; then
  OWNER_DUMP="succeeded"
else
  OWNER_DUMP="refused: $(grep -m1 -o 'row-level security[^"]*' "$WORK/owner-dump.err" || head -1 "$WORK/owner-dump.err")"
fi
echo "pg_dump as cognivex_owner: $OWNER_DUMP" | tee -a "$SUMMARY"

# Inventory: every table in the schema, with a count and a checksum of all its rows in a
# canonical order. Nothing is hard-coded: a table added by a later migration is covered.
TABLES=$(psql_super drill-pg-a "SELECT tablename FROM pg_tables WHERE schemaname = 'public' ORDER BY 1")
INV_SQL=""
for t in $TABLES; do
  [ -n "$INV_SQL" ] && INV_SQL="$INV_SQL UNION ALL "
  INV_SQL="$INV_SQL SELECT '$t', count(*), md5(coalesce(string_agg(x::text, '|' ORDER BY x::text), '')) FROM public.\"$t\" x"
done
INV_SQL="SELECT * FROM ($INV_SQL) inv ORDER BY 1"
# Schema objects that a restore must reproduce: ownership, grants, RLS, policies,
# constraints, indexes, triggers, functions, sequence positions, extensions.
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
psql_super drill-pg-a "$INV_SQL" >"$WORK/inventory-source.txt"
psql_super drill-pg-a "$SCHEMA_SQL" >"$WORK/schema-source.txt"
cat "$WORK/inventory-source.txt"
# Meaningful rows, not empty tables: every table holds data except the retention
# horizons, which only the reaper writes after PERSISTORA_EVENT_RETENTION_HOURS.
EMPTY=$(awk -F'|' '$2 == 0 && $1 != "memory_event_horizons" {print $1}' "$WORK/inventory-source.txt")
[ -z "$EMPTY" ] || die "tables without seeded rows: $EMPTY"
NTABLES=$(wc -l <"$WORK/inventory-source.txt"); NROWS=$(awk -F'|' '{s += $2} END {print s}' "$WORK/inventory-source.txt")
DBSIZE=$(psql_super drill-pg-a "SELECT pg_size_pretty(pg_database_size('cognivex'))")
T0=$(date +%s.%N)
docker exec -e PGPASSWORD="$BACKUP_PW" drill-pg-a pg_dump -h 127.0.0.1 -U cognivex_backup -d cognivex -Fc >"$WORK/backup.dump"
T1=$(date +%s.%N)

step "5e. restore into a new, isolated cluster and compare before any API traffic"
pg_start drill-pg-b 55433   # a fresh container: nothing else lives in it
T2=$(date +%s.%N)
docker cp "$WORK/backup.dump" drill-pg-b:/tmp/backup.dump
docker exec drill-pg-b pg_restore -U postgres -d cognivex --exit-on-error /tmp/backup.dump
docker exec drill-pg-b rm -f /tmp/backup.dump
T3=$(date +%s.%N)
psql_super drill-pg-b "$INV_SQL" >"$WORK/inventory-restored.txt"
psql_super drill-pg-b "$SCHEMA_SQL" >"$WORK/schema-restored.txt"
diff -u "$WORK/inventory-source.txt" "$WORK/inventory-restored.txt" || die "restored rows differ from the source"
diff -u "$WORK/schema-source.txt" "$WORK/schema-restored.txt" || die "restored schema objects differ from the source"
NOBJ=$(wc -l <"$WORK/schema-restored.txt")
for trg in audit_events_no_update_delete memory_versions_fact_guard memories_content_sha256 \
           memory_versions_emit_event memory_relations_emit_event memories_emit_purge_event; do
  grep -q "^trigger|[a-z_]*\.$trg|O " "$WORK/schema-restored.txt" || die "trigger $trg missing or disabled after restore"
done
[ "$(psql_super drill-pg-b "SELECT count(*) FROM pg_roles WHERE rolname IN ('cognivex', 'cognivex_owner') AND NOT rolsuper AND NOT rolbypassrls")" = 2 ] \
  || die "restored cluster roles must be NOSUPERUSER NOBYPASSRLS"
COGNIVEX_DATABASE_URL="$(app_url 55433)" "$NEW_BIN" schema-status >/dev/null || die "restored schema not ready"
grep '|' "$WORK/inventory-source.txt" >"$WORK/source.txt"   # kept for the artifact (counts and checksums only)

step "5f. change feed after a logical restore"
C1_TXID=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["cursor_txid"])' "$CUR")
# The procedure documented before this drill: empty the feed only.
psql_super drill-pg-b "TRUNCATE memory_events, memory_event_horizons"
start_server restored "$NEW_BIN" 55433 18083
wait_ready http://127.0.0.1:18083
NOW_TXID=$(psql_super drill-pg-b "SELECT pg_current_xact_id()")
echo "kept cursor txid $C1_TXID; restored cluster's counter $NOW_TXID"
if [ "$C1_TXID" -gt "$NOW_TXID" ]; then
  $DRILL feed http://127.0.0.1:18083 "$CUR" gone   # refused as foreign while the counter is below it
fi
# Reproduce the limitation: once the target cluster has used more transaction ids than the
# kept cursor's, a feed that was only emptied accepts the stale cursor silently.
[ $((C1_TXID - NOW_TXID)) -lt 2000000 ] || die "cursor txid $C1_TXID too far ahead to reproduce"
psql_super drill-pg-b "DO \$\$ BEGIN WHILE pg_current_xact_id()::text::bigint <= $C1_TXID + 1 LOOP COMMIT; END LOOP; END \$\$"
$DRILL feed http://127.0.0.1:18083 "$CUR" accepted
echo "LIMITATION REPRODUCED: an emptied feed accepts a pre-restore cursor once the target's transaction ids pass it" | tee -a "$SUMMARY"
# The documented procedure: empty the feed and set a horizon for every tenant.
docker exec -i drill-pg-b psql -q -U postgres -d cognivex -v ON_ERROR_STOP=1 <deploy/sql/reset-event-feed.sql
$DRILL feed http://127.0.0.1:18083 "$CUR" gone
$DRILL resync http://127.0.0.1:18083 "$CUR"
pass "change feed: with deploy/sql/reset-event-feed.sql the pre-restore cursor gets 410 cursor_expired even after the target's transaction ids pass it; after=now then delivers new changes by listing and SSE"

step "5g. the restored database through the public API"
$DRILL verify-current http://127.0.0.1:18083 "$CUR"
$DRILL verify http://127.0.0.1:18083 "$WORK/manifest.json"
stop_server restored
pass "$(printf 'backup/restore: %s tables (%s rows, database %s), dump %.1fs as cognivex_backup (%s), restore %.1fs into a fresh cluster; rows of every table and %s schema objects (owners, grants, RLS, policies, constraints, indexes, triggers, functions, sequences) equal; current-state API views and access rules re-verified' \
  "$NTABLES" "$NROWS" "$DBSIZE" "$(awk "BEGIN {print $T1 - $T0}")" "$(du -h "$WORK/backup.dump" | cut -f1)" "$(awk "BEGIN {print $T3 - $T2}")" "$NOBJ")"
rm -f "$WORK/backup.dump"
unset PERSISTORA_OIDC_CONFIG

# ---- 6. PostgreSQL TLS verify-full -------------------------------------------------
step "6. PostgreSQL TLS (verify-full)"
mkdir -p "$WORK/initdb"
# Reject every non-TLS TCP connection (local socket stays open for setup).
cat >"$WORK/initdb/10-hostssl.sh" <<'EOF'
#!/bin/bash
set -e
sed -i '1i hostnossl all all all reject' "$PGDATA/pg_hba.conf"
EOF
chmod 755 "$WORK/initdb/10-hostssl.sh"
docker run -d --name drill-pg-tls -e POSTGRES_PASSWORD="$SUPER_PW" -e POSTGRES_DB=cognivex \
  -p 127.0.0.1:55434:5432 -v "$CERTS:/certs:ro" -v "$WORK/initdb:/docker-entrypoint-initdb.d:ro" \
  --entrypoint bash "$PG_IMAGE" -c 'set -e; mkdir -p /etc/pgtls; cp /certs/server.crt /certs/server.key /etc/pgtls/;
    chown -R postgres:postgres /etc/pgtls; chmod 600 /etc/pgtls/server.key;
    exec docker-entrypoint.sh postgres -c ssl=on -c ssl_cert_file=/etc/pgtls/server.crt -c ssl_key_file=/etc/pgtls/server.key' >/dev/null
CONTAINERS+=(drill-pg-tls)
pg_wait drill-pg-tls
roles drill-pg-tls
TLS_Q="?sslmode=verify-full&sslrootcert=$CERTS/ca.crt"
HOST=localhost COGNIVEX_DATABASE_URL="$(HOST=localhost owner_url 55434 "$TLS_Q")" "$NEW_BIN" migrate
COGNIVEX_DATABASE_URL="$(HOST=localhost app_url 55434 "$TLS_Q")" "$NEW_BIN" schema-status >/dev/null \
  || die "verify-full with the right CA and host name failed"
start_server pgtls "$NEW_BIN" 55434 18084 COGNIVEX_DATABASE_URL="$(HOST=localhost app_url 55434 "$TLS_Q")"
wait_ready http://127.0.0.1:18084
SSL_USED=$(docker exec drill-pg-tls psql -qAt -U postgres -d cognivex -c \
  "SELECT count(*) FROM pg_stat_ssl s JOIN pg_stat_activity a USING (pid) WHERE s.ssl AND a.usename = 'cognivex'")
[ "$SSL_USED" -ge 1 ] || die "server connections are not using TLS"
NOSSL=$(docker exec drill-pg-tls psql -qAt -U postgres -d cognivex -c \
  "SELECT count(*) FROM pg_stat_ssl s JOIN pg_stat_activity a USING (pid) WHERE NOT s.ssl AND a.usename = 'cognivex'")
[ "$NOSSL" = "0" ] || die "server has plaintext connections"
stop_server pgtls
expect_refused() { # expect_refused LABEL CAUSE_REGEX URL
  # The connection must fail, and for the stated reason: the error chain
  # ("Caused by:" lines) must match CAUSE_REGEX, so a wrong password or a stopped
  # server cannot pass for a TLS rejection.
  if COGNIVEX_DATABASE_URL="$3" timeout 60 "$NEW_BIN" schema-status >"$WORK/neg.out" 2>&1; then
    cat "$WORK/neg.out"; die "PostgreSQL TLS: $1 was accepted"
  fi
  local cause
  cause=$(sed -n '/Caused by:/,$p' "$WORK/neg.out" | grep -v 'Caused by:' | tr -s ' \n' ' ' | cut -c1-240)
  if ! grep -qiE "$2" <<<"$cause"; then
    cat "$WORK/neg.out"; die "PostgreSQL TLS: $1 failed for another reason"
  fi
  echo "rejected as expected ($1): $cause"
}
expect_refused "untrusted CA" 'certificate|UnknownIssuer|tls|ssl' \
  "$(HOST=localhost app_url 55434 "?sslmode=verify-full&sslrootcert=$CERTS/other-ca.crt")"
expect_refused "host name mismatch (127.0.0.1 vs DNS:localhost)" 'certificate|NotValidForName|name|tls|ssl' \
  "$(HOST=127.0.0.1 app_url 55434 "$TLS_Q")"
expect_refused "plaintext (sslmode=disable)" 'pg_hba|no encryption|SSL off|hostnossl' \
  "$(HOST=localhost app_url 55434 "?sslmode=disable")"
pass "PostgreSQL TLS: verify-full connects ($SSL_USED TLS server connections, 0 plaintext); wrong CA, host mismatch and plaintext rejected"

step "ALL RELEASE DRILLS PASSED"
