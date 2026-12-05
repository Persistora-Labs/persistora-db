#!/usr/bin/env bash
# pgvector compatibility drill (defect D4 in docs/E2E_TEST_REPORT_2026-12-04.md).
#
# Persistora needs pgvector >= 0.8.0: approximate vector search sets
# `hnsw.iterative_scan`, which older versions reject. For each image the drill starts a
# fresh cluster with the least-privilege roles (deploy/sql/roles.sql), migrates as the
# owner role, serves as the runtime role and records what an operator sees:
#
#   0.7.4 (unsupported)    schema-status exits 1 and reports pgvector "unsupported"
#                          0.7.4 with a remedy; /ready is 503 while /health stays 200;
#                          migrate and serve log the remedy; approximate vector search
#                          fails (the failure readiness must not hide)
#   0.8.0 (exact minimum)  schema-status exits 0 ("supported"); /ready is 200;
#                          approximate vector search returns 200
#
# No log or output may contain a password or token. Every observation is printed
# before the expectations are checked, so a failing run still shows the whole picture.
#
# Requires: docker, curl, python3, openssl, cargo. Linux (GitHub runner).
# Usage: bash scripts/drills/pgvector-compat.sh
set -euo pipefail
cd "$(dirname "$0")/../.."

UNSUPPORTED_IMAGE="${UNSUPPORTED_IMAGE:-pgvector/pgvector:0.7.4-pg17}"
MINIMUM_IMAGE="${MINIMUM_IMAGE:-pgvector/pgvector:0.8.0-pg17}"
WORK="${WORK:-$(mktemp -d)}"
mkdir -p "$WORK"
SUMMARY="$WORK/summary.txt"
: >"$SUMMARY"

SUPER_PW=$(openssl rand -hex 16)
OWNER_PW=$(openssl rand -hex 16)
APP_PW=$(openssl rand -hex 16)
ADMIN_TOKEN=$(openssl rand -hex 24)
export COGNIVEX_ADMIN_TOKEN="$ADMIN_TOKEN" # read by scripts/drills/cvx.py

FAILURES=0
CONTAINER=""
SERVER_PID=""
cleanup() {
  rc=$?
  if [ -n "$SERVER_PID" ]; then kill "$SERVER_PID" 2>/dev/null || true; fi
  if [ -n "$CONTAINER" ]; then docker rm -f "$CONTAINER" >/dev/null 2>&1 || true; fi
  echo
  echo "----- pgvector drill summary"
  cat "$SUMMARY" || true
  exit "$rc"
}
trap cleanup EXIT

note() { echo "$*" | tee -a "$SUMMARY"; }
fail() { note "FAIL: $*"; FAILURES=$((FAILURES + 1)); }
expect() { # expect DESCRIPTION ACTUAL WANTED
  if [ "$2" = "$3" ]; then note "PASS: $1 ($2)"; else fail "$1: got '$2', want '$3'"; fi
}
expect_in_log() { # expect_in_log DESCRIPTION TEXT FILE
  if grep -qF -- "$2" "$3"; then note "PASS: $1"; else fail "$1: '$2' not in $(basename "$3")"; fi
}
expect_no_secret() { # expect_no_secret FILE...
  local s
  for s in "$SUPER_PW" "$OWNER_PW" "$APP_PW" "$ADMIN_TOKEN"; do
    if grep -qF -- "$s" "$@"; then
      fail "a password or token appears in one of: $*"
      return
    fi
  done
  note "PASS: no password or token in the migrate, schema-status and server output"
}
jget() { # jget FILE KEY... -> the value (strings bare, JSON otherwise), or "unparseable"
  python3 - "$@" <<'PY'
import json, sys
try:
    d = json.load(open(sys.argv[1]))
    for k in sys.argv[2:]:
        d = d.get(k) if isinstance(d, dict) else None
    print(d if isinstance(d, str) else json.dumps(d))
except Exception:
    print("unparseable")
PY
}
searches() { # searches PROBE_JSON -> all_200 | some_500 | other
  python3 - "$1" <<'PY'
import json, sys
try:
    codes = json.loads(sys.argv[1])["search_status"]
    print("all_200" if codes and all(c == 200 for c in codes)
          else "some_500" if 500 in codes else "other")
except Exception:
    print("other")
PY
}

echo "=== build"
cargo build -p persistora-server
BIN="$PWD/target/debug/persistora-server"
"$BIN" --version

run_case() { # run_case NAME IMAGE EXPECTED_EXTVERSION SUPPORTED(yes|no) PG_PORT HTTP_PORT
  local name=$1 image=$2 want_version=$3 supported=$4 pgport=$5 port=$6
  local base="http://127.0.0.1:$port"
  local owner_url="postgres://cognivex_owner:$OWNER_PW@127.0.0.1:$pgport/cognivex"
  local app_url="postgres://cognivex:$APP_PW@127.0.0.1:$pgport/cognivex"
  local migrate_log="$WORK/$name-migrate.log" status_json="$WORK/$name-schema-status.json"
  local status_err="$WORK/$name-schema-status.err" log="$WORK/$name-server.log"
  note ""
  note "=== $name: $image"

  CONTAINER="drill-pgvector-$name"
  docker run -d --name "$CONTAINER" -e POSTGRES_PASSWORD="$SUPER_PW" -e POSTGRES_DB=cognivex \
    -p "127.0.0.1:$pgport:5432" "$image" >/dev/null
  local up=no
  for _ in $(seq 1 90); do
    if docker exec "$CONTAINER" pg_isready -h 127.0.0.1 -U postgres -d cognivex >/dev/null 2>&1; then
      up=yes
      break
    fi
    sleep 1
  done
  [ "$up" = yes ] || { docker logs "$CONTAINER"; fail "$name: PostgreSQL did not start"; return; }
  docker exec -i "$CONTAINER" psql -q -U postgres -d cognivex -v ON_ERROR_STOP=1 \
    -v owner_pw="$OWNER_PW" -v app_pw="$APP_PW" <deploy/sql/roles.sql
  local extversion
  extversion=$(docker exec "$CONTAINER" psql -qAt -U postgres -d cognivex \
    -c "SELECT extversion FROM pg_extension WHERE extname = 'vector'")

  set +e
  PERSISTORA_DATABASE_URL="$owner_url" "$BIN" migrate >"$migrate_log" 2>&1
  local migrate_rc=$?
  PERSISTORA_DATABASE_URL="$app_url" "$BIN" schema-status >"$status_json" 2>"$status_err"
  local status_rc=$?
  set -e

  # One pooled connection: the memory write loads pgvector's library on it, so every
  # search then runs where the library (and its reserved `hnsw.*` prefix) is loaded.
  PERSISTORA_DATABASE_URL="$app_url" PERSISTORA_BIND="127.0.0.1:$port" \
    PERSISTORA_ADMIN_TOKEN="$ADMIN_TOKEN" PERSISTORA_EMBEDDING_PROVIDER=hash \
    PERSISTORA_AUTO_MIGRATE=false PERSISTORA_DB_MAX_CONNECTIONS=1 PERSISTORA_LOG_FORMAT=text \
    "$BIN" serve >"$log" 2>&1 &
  SERVER_PID=$!
  local health=000
  for _ in $(seq 1 120); do
    health=$(curl -s -o /dev/null -w '%{http_code}' "$base/health" || true)
    [ "$health" = 200 ] && break
    sleep 0.5
  done
  local ready probe
  ready=$(curl -s -o /dev/null -w '%{http_code}' "$base/ready" || true)
  probe=$(python3 scripts/drills/pgvector_probe.py "$base" 3 2>"$WORK/$name-probe.err" ||
    echo '{"search_status": "probe failed"}')
  kill "$SERVER_PID" 2>/dev/null || true
  wait "$SERVER_PID" 2>/dev/null || true
  SERVER_PID=""
  docker rm -f "$CONTAINER" >/dev/null
  CONTAINER=""

  note "observed: pg_extension.extversion = $extversion"
  note "observed: migrate exit $migrate_rc"
  note "observed: schema-status exit $status_rc: $(cat "$status_json")"
  note "observed: /health $health, /ready $ready, approximate searches $probe"
  grep -iE 'pgvector' "$migrate_log" "$log" | sed 's/^/observed log: /' | tee -a "$SUMMARY" || true

  expect "$name: installed pgvector" "$extversion" "$want_version"
  expect "$name: migrate exit code" "$migrate_rc" 0
  expect "$name: /health (liveness never depends on the database)" "$health" 200
  expect "$name: schema-status pgvector.version" "$(jget "$status_json" pgvector version)" "$want_version"
  expect "$name: schema-status pgvector.minimum" "$(jget "$status_json" pgvector minimum)" "0.8.0"
  if [ "$supported" = yes ]; then
    expect "$name: schema-status exit code" "$status_rc" 0
    expect "$name: schema-status ready" "$(jget "$status_json" ready)" true
    expect "$name: schema-status pgvector.status" "$(jget "$status_json" pgvector status)" supported
    expect "$name: /ready" "$ready" 200
    expect "$name: approximate vector search" "$(searches "$probe")" all_200
    expect_in_log "$name: server logs the supported pgvector" "pgvector supported" "$log"
  else
    expect "$name: schema-status exit code" "$status_rc" 1
    expect "$name: schema-status ready" "$(jget "$status_json" ready)" false
    expect "$name: schema-status pgvector.status" "$(jget "$status_json" pgvector status)" unsupported
    expect "$name: /ready" "$ready" 503
    expect "$name: approximate vector search (the failure readiness must not hide)" \
      "$(searches "$probe")" some_500
    expect_in_log "$name: migrate names the minimum" "Persistora needs pgvector >= 0.8.0" "$migrate_log"
    expect_in_log "$name: server names the remedy" "ALTER EXTENSION vector UPDATE" "$log"
    expect_in_log "$name: schema-status names the remedy" "ALTER EXTENSION vector UPDATE" "$status_json"
  fi
  expect_no_secret "$migrate_log" "$status_json" "$status_err" "$log" "$WORK/$name-probe.err"
}

run_case unsupported "$UNSUPPORTED_IMAGE" 0.7.4 no 55440 18090
run_case minimum "$MINIMUM_IMAGE" 0.8.0 yes 55441 18091

note ""
if [ "$FAILURES" -ne 0 ]; then
  note "pgvector drill FAILED: $FAILURES expectation(s)"
  exit 1
fi
note "pgvector drill passed"
