#!/usr/bin/env bash
# End-to-end check with the real binaries: demo seed -> server restart -> recall (both
# examples/agent_demo.py and examples/intelligent-agent-memory/demo.py),
# plus the MCP stdio smoke test. Requires: PERSISTORA_DATABASE_URL (non-superuser role),
# PERSISTORA_ADMIN_TOKEN, built binaries in target/${PROFILE:-debug}.
set -euo pipefail
BIN="target/${PROFILE:-debug}"
export PERSISTORA_BIND="${PERSISTORA_BIND:-127.0.0.1:8080}"
export PERSISTORA_URL="http://${PERSISTORA_BIND}"
export PERSISTORA_EMBEDDING_PROVIDER="${PERSISTORA_EMBEDDING_PROVIDER:-hash}"
STATE_DIR="$(mktemp -d)"
export PERSISTORA_DEMO_STATE="$STATE_DIR/demo-state.json"
export PERSISTORA_INTEL_DEMO_STATE="$STATE_DIR/intel-demo-state.json"
LOG="$(mktemp)"

start() {
  "$BIN/persistora-server" serve >>"$LOG" 2>&1 &
  PID=$!
  for _ in $(seq 1 60); do
    curl -fsS "$PERSISTORA_URL/ready" >/dev/null 2>&1 && return 0
    sleep 0.5
  done
  echo "server failed to become ready"; cat "$LOG"; exit 1
}
stop() { kill -TERM "$PID"; wait "$PID" || true; }
trap 'kill $PID 2>/dev/null || true; rm -rf "$STATE_DIR"' EXIT

# Production-style roles: migrate as the owner role when one is given; the server then
# runs as the DML-only runtime role in PERSISTORA_DATABASE_URL.
if [ -n "${PERSISTORA_MIGRATION_DATABASE_URL:-}" ]; then
  PERSISTORA_DATABASE_URL="$PERSISTORA_MIGRATION_DATABASE_URL" "$BIN/persistora-server" migrate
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
KEY="$(python3 -c 'import json,os;print(json.load(open(os.environ["PERSISTORA_DEMO_STATE"]))["api_key"])')"
PERSISTORA_API_KEY="$KEY" "$BIN/persistora" memory search "PostgreSQL version production" --limit 3 | grep -q "version 17 in production"
PERSISTORA_API_KEY="$KEY" "$BIN/persistora" agent whoami | grep -q '"role": "writer"'
PERSISTORA_API_KEY="$KEY" "$BIN/persistora" context "PostgreSQL version production" --max-tokens 2000 --text | grep -q "version 17 in production"
echo "cli smoke: ok"

# Export -> import round trip into a fresh tenant; a second import creates nothing.
EXPORT="$STATE_DIR/export.jsonl"
PERSISTORA_API_KEY="$KEY" "$BIN/persistora" memory export --out "$EXPORT"
N="$(grep -c . "$EXPORT")"
[ "$N" -gt 0 ] && ! grep -q '"embedding"' "$EXPORT"
NEWKEY="$("$BIN/persistora" admin create-tenant --name "export-roundtrip-$$" | python3 -c 'import json,sys;print(json.load(sys.stdin)["api_key"])')"
PERSISTORA_API_KEY="$NEWKEY" "$BIN/persistora" memory import "$EXPORT" > "$STATE_DIR/import1.jsonl"
PERSISTORA_API_KEY="$NEWKEY" "$BIN/persistora" memory import "$EXPORT" > "$STATE_DIR/import2.jsonl"
python3 - "$N" "$STATE_DIR/import1.jsonl" "$STATE_DIR/import2.jsonl" "$EXPORT" <<'PY'
import json, sys
n = int(sys.argv[1])
first = [json.loads(l) for l in open(sys.argv[2])]
second = [json.loads(l) for l in open(sys.argv[3])]
assert sum(b["created"] for b in first) == n and all(b["failed"] == 0 for b in first), first
assert sum(b["idempotent_replays"] for b in second) == n and sum(b["created"] for b in second) == 0, second
contents = sorted(json.loads(l)["content"] for l in open(sys.argv[4]))
assert len(contents) == n
PY
PERSISTORA_API_KEY="$NEWKEY" "$BIN/persistora" memory export --out "$STATE_DIR/export2.jsonl"
python3 - "$EXPORT" "$STATE_DIR/export2.jsonl" <<'PY'
import json, sys
def norm(path):
    rows = []
    for line in open(path):
        r = json.loads(line)
        r.pop("idempotency_key")  # names the source memory id, which differs by design
        rows.append(json.dumps(r, sort_keys=True))
    return sorted(rows)
assert norm(sys.argv[1]) == norm(sys.argv[2]), "re-export differs from the original export"
PY
echo "export/import round trip: ok ($N memories)"

# CLI snapshots: capture, read from the snapshot, empty diff right after capture, delete.
SNAP="$(PERSISTORA_API_KEY="$KEY" "$BIN/persistora" snapshot create --name "e2e-$$" | python3 -c 'import json,sys;print(json.load(sys.stdin)["id"])')"
PERSISTORA_API_KEY="$KEY" "$BIN/persistora" snapshot context "$SNAP" "PostgreSQL version production" --max-tokens 2000 --text | grep -q "version 17 in production"
PERSISTORA_API_KEY="$KEY" "$BIN/persistora" snapshot diff "$SNAP" | python3 -c 'import json,sys; d=json.load(sys.stdin); assert d["entries"] == [], d'
# CLI branches: add in a branch, nothing reaches live memory until an explicit, token-checked
# merge; the snapshot cannot be deleted while a branch uses it.
BR="$(PERSISTORA_API_KEY="$KEY" "$BIN/persistora" branch create --snapshot "$SNAP" --name "e2e-$$" | python3 -c 'import json,sys;print(json.load(sys.stdin)["id"])')"
PERSISTORA_API_KEY="$KEY" "$BIN/persistora" branch add "$BR" --type semantic --content "e2e branch marker $$" >/dev/null
PERSISTORA_API_KEY="$KEY" "$BIN/persistora" branch search "$BR" "e2e branch marker $$" | python3 -c 'import json,sys; d=json.load(sys.stdin); assert len(d["results"]) >= 1, d'
PERSISTORA_API_KEY="$KEY" "$BIN/persistora" memory search "e2e branch marker $$" | python3 -c "import json,sys; d=json.load(sys.stdin); assert not any('marker $$' in r['memory']['content'] for r in d['results']), d"
if PERSISTORA_API_KEY="$KEY" "$BIN/persistora" snapshot delete "$SNAP" 2>/dev/null; then echo "snapshot deleted under a branch" >&2; exit 1; fi
ITEM="$(PERSISTORA_API_KEY="$KEY" "$BIN/persistora" branch compare "$BR" | python3 -c 'import json,sys; e=json.load(sys.stdin)["entries"]; assert len(e) == 1 and e[0]["state"] == "ready", e; print(e[0]["change_id"] + ":" + e[0]["token"])')"
PERSISTORA_API_KEY="$KEY" "$BIN/persistora" branch merge "$BR" --item "$ITEM" | python3 -c 'import json,sys; d=json.load(sys.stdin); assert len(d["applied"]) == 1 and d["applied"][0]["action"] == "create", d'
PERSISTORA_API_KEY="$KEY" "$BIN/persistora" memory search "e2e branch marker $$" | python3 -c "import json,sys; d=json.load(sys.stdin); assert any('marker $$' in r['memory']['content'] for r in d['results']), d"
PERSISTORA_API_KEY="$KEY" "$BIN/persistora" branch delete "$BR"
echo "cli branches: ok"
PERSISTORA_API_KEY="$KEY" "$BIN/persistora" snapshot delete "$SNAP"
echo "cli snapshots: ok"

# Python SDK live tests (creates its own tenant)
PERSISTORA_TEST_URL="$PERSISTORA_URL" PERSISTORA_TEST_ADMIN_TOKEN="$PERSISTORA_ADMIN_TOKEN"   python3 -m unittest discover -s sdk/python/tests -v

# MCP smoke
PERSISTORA_API_KEY="$KEY" python3 tests/e2e/mcp_smoke.py "$BIN/persistora-mcp"
stop
grep -q "shut down cleanly" "$LOG" && echo "graceful shutdown: ok"
