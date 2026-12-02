#!/usr/bin/env bash
# End-to-end check with the real binaries: demo seed -> server restart -> recall (both
# examples/agent_demo.py and examples/intelligent-agent-memory/demo.py),
# plus the MCP stdio smoke test. Requires: COGNIVEX_DATABASE_URL (non-superuser role),
# COGNIVEX_ADMIN_TOKEN, built binaries in target/${PROFILE:-debug}.
set -euo pipefail
BIN="target/${PROFILE:-debug}"
export COGNIVEX_BIND="${COGNIVEX_BIND:-127.0.0.1:8080}"
export COGNIVEX_URL="http://${COGNIVEX_BIND}"
export COGNIVEX_EMBEDDING_PROVIDER="${COGNIVEX_EMBEDDING_PROVIDER:-hash}"
STATE_DIR="$(mktemp -d)"
export COGNIVEX_DEMO_STATE="$STATE_DIR/demo-state.json"
export COGNIVEX_INTEL_DEMO_STATE="$STATE_DIR/intel-demo-state.json"
LOG="$(mktemp)"

start() {
  "$BIN/cognivex-server" serve >>"$LOG" 2>&1 &
  PID=$!
  for _ in $(seq 1 60); do
    curl -fsS "$COGNIVEX_URL/ready" >/dev/null 2>&1 && return 0
    sleep 0.5
  done
  echo "server failed to become ready"; cat "$LOG"; exit 1
}
stop() { kill -TERM "$PID"; wait "$PID" || true; }
trap 'kill $PID 2>/dev/null || true; rm -rf "$STATE_DIR"' EXIT

# Production-style roles: migrate as the owner role when one is given; the server then
# runs as the DML-only runtime role in COGNIVEX_DATABASE_URL.
if [ -n "${COGNIVEX_MIGRATION_DATABASE_URL:-}" ]; then
  COGNIVEX_DATABASE_URL="$COGNIVEX_MIGRATION_DATABASE_URL" "$BIN/cognivex-server" migrate
fi

start
python3 examples/agent_demo.py seed
python3 examples/intelligent-agent-memory/demo.py setup
stop
echo "--- server restarted ---"
start
python3 examples/agent_demo.py recall
python3 examples/intelligent-agent-memory/demo.py verify

# CLI smoke
KEY="$(python3 -c 'import json,os;print(json.load(open(os.environ["COGNIVEX_DEMO_STATE"]))["api_key"])')"
COGNIVEX_API_KEY="$KEY" "$BIN/cognivex" memory search "PostgreSQL version production" --limit 3 | grep -q "version 17 in production"
COGNIVEX_API_KEY="$KEY" "$BIN/cognivex" agent whoami | grep -q '"role": "writer"'
COGNIVEX_API_KEY="$KEY" "$BIN/cognivex" context "PostgreSQL version production" --max-tokens 2000 --text | grep -q "version 17 in production"
echo "cli smoke: ok"

# Python SDK live tests (creates its own tenant)
COGNIVEX_TEST_URL="$COGNIVEX_URL" COGNIVEX_TEST_ADMIN_TOKEN="$COGNIVEX_ADMIN_TOKEN"   python3 -m unittest discover -s sdk/python/tests -v

# MCP smoke
COGNIVEX_API_KEY="$KEY" python3 tests/e2e/mcp_smoke.py "$BIN/cognivex-mcp"
stop
grep -q "shut down cleanly" "$LOG" && echo "graceful shutdown: ok"
