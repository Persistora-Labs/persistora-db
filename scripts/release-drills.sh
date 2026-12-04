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
#   5. backup    the documented logical backup (dedicated BYPASSRLS read-only role) and a
#                restore into a FRESH cluster; row counts and checksums of every table
#                match; the new binary serves the restored data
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

# ---- 5. backup and restore ---------------------------------------------------------
step "5. backup (BYPASSRLS read-only role) and restore into a fresh cluster"
stop_server head-a   # quiesce: no writes (requests, audit, reaper) during dump and compare
docker exec -i drill-pg-a psql -q -U postgres -d cognivex -v ON_ERROR_STOP=1 \
  -v backup_pw="$BACKUP_PW" <deploy/sql/backup-role.sql
# The owner role cannot back up FORCE-RLS tables (documented in deploy/sql/backup-role.sql).
if docker exec -e PGPASSWORD="$OWNER_PW" drill-pg-a pg_dump -h 127.0.0.1 -U cognivex_owner -d cognivex -Fc >/dev/null 2>"$WORK/owner-dump.err"; then
  OWNER_DUMP="succeeded"
else
  OWNER_DUMP="refused: $(grep -m1 -o 'row-level security[^"]*' "$WORK/owner-dump.err" || head -1 "$WORK/owner-dump.err")"
fi
echo "pg_dump as cognivex_owner: $OWNER_DUMP" | tee -a "$SUMMARY"
T0=$(date +%s)
docker exec -e PGPASSWORD="$BACKUP_PW" drill-pg-a pg_dump -h 127.0.0.1 -U cognivex_backup -d cognivex -Fc >"$WORK/backup.dump"
T1=$(date +%s)
ls -l "$WORK/backup.dump"
pg_start drill-pg-b 55433
docker cp "$WORK/backup.dump" drill-pg-b:/tmp/backup.dump
docker exec drill-pg-b pg_restore -U postgres -d cognivex --exit-on-error /tmp/backup.dump
T2=$(date +%s)
CHECK_SQL="
SELECT 'tenants', count(*), md5(coalesce(string_agg(t::text, '|' ORDER BY id), '')) FROM tenants t UNION ALL
SELECT 'agents', count(*), md5(coalesce(string_agg(a::text, '|' ORDER BY id), '')) FROM agents a UNION ALL
SELECT 'api_keys', count(*), md5(coalesce(string_agg(k::text, '|' ORDER BY id), '')) FROM api_keys k UNION ALL
SELECT 'memories', count(*), md5(coalesce(string_agg(m::text, '|' ORDER BY id), '')) FROM memories m UNION ALL
SELECT 'memory_versions', count(*), md5(coalesce(string_agg(v::text, '|' ORDER BY memory_id, version), '')) FROM memory_versions v UNION ALL
SELECT 'memory_relations', count(*), md5(coalesce(string_agg(r::text, '|' ORDER BY id), '')) FROM memory_relations r UNION ALL
SELECT 'memory_segments', count(*), md5(coalesce(string_agg(g::text, '|' ORDER BY id), '')) FROM memory_segments g UNION ALL
SELECT 'audit_events', count(*), md5(coalesce(string_agg(e::text, '|' ORDER BY id), '')) FROM audit_events e UNION ALL
SELECT '_sqlx_migrations', count(*), md5(coalesce(string_agg(version::text || encode(checksum, 'hex'), '|' ORDER BY version), '')) FROM _sqlx_migrations UNION ALL
SELECT 'rls_forced', count(*), string_agg(relname, ',' ORDER BY relname) FROM pg_class WHERE relforcerowsecurity"
psql_super drill-pg-a "$CHECK_SQL" >"$WORK/source.txt"
psql_super drill-pg-b "$CHECK_SQL" >"$WORK/restored.txt"
cat "$WORK/source.txt"
diff -u "$WORK/source.txt" "$WORK/restored.txt" || die "restored database differs from the source"
grep -q '^memories|1[5-9][0-9]|' "$WORK/source.txt" || die "unexpected memory count in the backup"
COGNIVEX_DATABASE_URL="$(app_url 55433)" "$NEW_BIN" schema-status >/dev/null || die "restored schema not ready"
start_server restored "$NEW_BIN" 55433 18083
wait_ready http://127.0.0.1:18083
$DRILL verify http://127.0.0.1:18083 "$WORK/manifest.json"
stop_server restored
pass "backup/restore: dump $((T1 - T0))s, restore $((T2 - T1))s, $(du -h "$WORK/backup.dump" | cut -f1); counts + checksums of 8 tables equal; RLS forced; API verify on restored DB"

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
