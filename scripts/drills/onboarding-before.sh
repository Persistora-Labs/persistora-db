#!/usr/bin/env bash
# Phase 4 "before" rehearsal (one-off evidence, removed again in the same PR).
#
# Follows the PUBLISHED quickstart (docs/QUICKSTART.md and the identical website page,
# `main` at 7e10414) literally, on a fresh machine, and records what happens: exit code,
# duration and redacted output of every documented command. Where a documented command
# cannot work as written, the step is recorded as it failed and the next step uses the
# smallest substitution a first-time evaluator would need; every substitution is logged
# as SUBSTITUTION so the friction is visible.
#
# Keys and the operator token are never written unredacted to the logs or the artifact.
# No `set -u`: the published commands rely on a reader's shell, where an unset variable
# expands to an empty string.
set -o pipefail

OUT=${OUT:-$PWD/rehearsal}
WORK=${WORK:-$PWD/rehearsal-work}
REPO_URL=${REPO_URL:-https://github.com/Persistora-Labs/persistora-db}
mkdir -p "$OUT" "$WORK"
: > "$OUT/steps.tsv"
: > "$OUT/notes.txt"
T0=$(date +%s%N)

secret_values=()
mask() { # mask a runtime secret in the GitHub log and in every artifact
  [[ -n "${1:-}" ]] || return 0
  secret_values+=("$1")
  [[ -n "${GITHUB_ACTIONS:-}" ]] && echo "::add-mask::$1"
  return 0
}
redact() {
  local s
  s=$(sed -E 's/cvx_[A-Za-z0-9_-]{8,}/cvx_<redacted>/g')
  for v in "${secret_values[@]:-}"; do [[ -n "$v" ]] && s=${s//"$v"/<redacted>}; done
  printf '%s\n' "$s"
}
since() { echo $(( ($(date +%s%N) - T0) / 1000000 )); }
note() { echo "$*" | tee -a "$OUT/notes.txt"; }
milestone() { echo -e "milestone\t$1\t$(since)" >> "$OUT/steps.tsv"; note "MILESTONE $1 at $(( $(since) / 1000 ))s"; }

LAST=""
# run ID DESCRIPTION -- command (runs in this shell, so cd/export persist)
run() {
  local id=$1 desc=$2; shift 3
  local start rc raw; start=$(date +%s%N); raw=$(mktemp)
  "$@" > "$raw" 2>&1; rc=$?
  local ms=$(( ($(date +%s%N) - start) / 1000000 ))
  LAST=$(cat "$raw"); rm -f "$raw"
  printf '%s\n' "$LAST" | redact > "$OUT/$id.log"
  echo -e "step\t$id\t$rc\t$ms\t$desc" >> "$OUT/steps.tsv"
  echo "--- $id (exit $rc, ${ms} ms): $desc"
  tail -n 15 "$OUT/$id.log"
  return 0
}
http() { curl -s -o /dev/null -w '%{http_code}' "$@"; }

# ---------------------------------------------------------------- environment
env_info() {
  uname -a; echo; cat /etc/os-release | head -4; echo
  echo "cpus: $(nproc) $(lscpu | sed -n 's/^Model name: *//p')"; free -h; df -h / | tail -1; echo
  docker version --format 'docker client {{.Client.Version}} server {{.Server.Version}}'
  docker compose version
  git --version; curl --version | head -1
  echo "python3: $(python3 --version 2>&1)"
  echo "python: $(command -v python || echo 'NOT FOUND') $(python --version 2>&1 || true)"
  echo "pip: $(command -v pip || echo 'NOT FOUND')"
  echo "cargo: $(command -v cargo || echo 'NOT FOUND') $(cargo --version 2>&1 || true)"
  echo "node: $(node --version 2>&1 || true)"
  docker system df
}
run env "Runner hardware and tool versions" -- env_info

# ---------------------------------------------------------------- 0. quickstart.sh
cd "$WORK"
# Documented: git clone https://github.com/Persistora-Labs/persistora-db && cd persistora-db
clone1() { git clone "$REPO_URL" && cd persistora-db; }
run b1-clone "git clone ... && cd persistora-db (published URL, default branch)" -- clone1
note "tested commit: $(git rev-parse HEAD) (tree $(git rev-parse 'HEAD^{tree}'))"
CLONE1=$PWD

run b2-quickstart "bash scripts/quickstart.sh (cold: no images, no build cache)" -- bash scripts/quickstart.sh
ADMIN_KEY=$(awk '$1=="admin"{print $2}' <<<"$LAST"); mask "$ADMIN_KEY"
SUPPORT_KEY=$(awk '$1=="support-agent"{print $2}' <<<"$LAST"); mask "$SUPPORT_KEY"
BILLING_KEY=$(awk '$1=="billing-agent"{print $2}' <<<"$LAST"); mask "$BILLING_KEY"
AUDITOR_KEY=$(awk '$1=="auditor"{print $2}' <<<"$LAST"); mask "$AUDITOR_KEY"
OPERATOR=$(sed -n 's/^PERSISTORA_ADMIN_TOKEN=//p' .env); mask "$OPERATOR"
grep -o 'Ready in [0-9]*s' "$OUT/b2-quickstart.log" | tee -a "$OUT/notes.txt"
milestone install-ready
images() { docker images --format '{{.Repository}}:{{.Tag}} {{.Size}}'; docker system df; }
run b2-images "Image sizes and Docker disk use after the cold build" -- images
note "keys printed by the seed: admin=${ADMIN_KEY:+yes} support=${SUPPORT_KEY:+yes} billing=${BILLING_KEY:+yes} auditor=${AUDITOR_KEY:+yes}"

# Documented: "open http://127.0.0.1:3000 and sign in with the admin key". Studio's
# sign-in is GET /v1/agents/me through Studio's own origin.
studio_signin() {
  echo "studio / -> $(http http://127.0.0.1:3000/)"
  echo "studio sign-in (GET /v1/agents/me via Studio, admin key) -> $(http -H "Authorization: Bearer $ADMIN_KEY" http://127.0.0.1:3000/v1/agents/me)"
  echo "studio sign-in with a wrong key -> $(curl -s -H "Authorization: Bearer cvx_wrong" http://127.0.0.1:3000/v1/agents/me)"
}
run b3-studio "Studio serves and accepts the printed admin key" -- studio_signin

# The only documented terminal path to a first memory is section A.3 ("the support-bot
# key"); after the script the evaluator has the seeded support-agent key instead.
a3_store() {
  export PERSISTORA_API_KEY=$SUPPORT_KEY   # documented: export PERSISTORA_API_KEY=cvx_...
  curl -s -X POST http://127.0.0.1:8080/v1/memories \
    -H "Authorization: Bearer $PERSISTORA_API_KEY" -H "Content-Type: application/json" \
    -H "Idempotency-Key: note-1" \
    -d '{"memory_type": "semantic", "content": "Customer Ada prefers email over phone.",
         "user_id": "ada", "importance": 0.8}'
  echo
  curl -s -X POST http://127.0.0.1:8080/v1/memories/search \
    -H "Authorization: Bearer $PERSISTORA_API_KEY" -H "Content-Type: application/json" \
    -d '{"query": "how should we contact Ada", "filters": {"user_id": "ada"}, "limit": 5}'
}
run b4-first-memory "Section A.3 store + search with the seeded support-agent key" -- a3_store
milestone first-authenticated-memory
note "conflict workflow: no terminal steps are published; the only documented path is Studio (demo page steps 4-11)"

# Failure modes an evaluator meets: API down behind Studio, invalid key.
failure_modes() {
  docker compose stop persistora
  echo "API down: curl /ready -> $(http http://127.0.0.1:8080/ready) (000 = connection refused)"
  echo "API down: Studio sign-in body:"
  curl -s -H "Authorization: Bearer $ADMIN_KEY" http://127.0.0.1:3000/v1/agents/me | head -c 400; echo
  docker compose start persistora
  for _ in $(seq 1 60); do curl -fsS http://127.0.0.1:8080/ready >/dev/null 2>&1 && break; sleep 1; done
  echo "after start: /ready -> $(curl -s http://127.0.0.1:8080/ready)"
}
run b5-failure-modes "Stop the API: what Studio's sign-in returns; start it again" -- failure_modes

# Lost keys: re-running the script is the only recovery for an evaluator without another admin key.
rerun() { bash scripts/quickstart.sh; }
run b6-rerun "Run quickstart.sh again (warm: images built; new demo tenant)" -- rerun
grep -o 'Ready in [0-9]*s' "$OUT/b6-rerun.log" | tee -a "$OUT/notes.txt"
for k in $(grep -oE 'cvx_[A-Za-z0-9_-]{8,}' <<<"$LAST"); do mask "$k"; done

restart_warm() {
  docker compose down
  local t; t=$(date +%s); bash scripts/quickstart.sh --no-seed; echo "warm up --no-seed after down: $(( $(date +%s) - t ))s"
  echo "seeded tenant still readable after down/up: $(http -H "Authorization: Bearer $SUPPORT_KEY" http://127.0.0.1:8080/v1/agents/me)"
}
run b7-down-up "docker compose down, then quickstart.sh --no-seed (data kept)" -- restart_warm

# ---------------------------------------------------------------- A. Compose by hand
# A different evaluator choosing path A: fresh clone, nothing from path 0 left behind.
docker compose down -v >/dev/null 2>&1
cd "$WORK" && rm -rf clone2 && mkdir clone2 && cd clone2
run a0-clone "git clone (fresh directory for path A)" -- clone1
a1_env() {
  cp .env.example .env
  # Documented: "Edit .env: replace every change-me value ... Generate values with:"
  python -c "import secrets; print(secrets.token_urlsafe(32))"
}
run a1-env "cp .env.example .env; python -c ... (documented generator)" -- a1_env
a1_edit() {
  local gen=python
  command -v python >/dev/null || { gen=python3; echo "SUBSTITUTION: 'python' not found, used python3"; }
  for key in POSTGRES_PASSWORD PERSISTORA_DB_PASSWORD PERSISTORA_OWNER_DB_PASSWORD PERSISTORA_ADMIN_TOKEN; do
    v=$($gen -c "import secrets; print(secrets.token_urlsafe(32))")
    sed -i "s|^$key=.*|$key=$v|" .env
  done
  grep -c change-me .env || true
}
run a1-edit "Manual edit of .env (emulated with sed)" -- a1_edit
OPERATOR2=$(sed -n 's/^PERSISTORA_ADMIN_TOKEN=//p' .env); mask "$OPERATOR2"
a1_up() {
  PERSISTORA_GIT_COMMIT=$(git rev-parse HEAD) docker compose up -d --build
  curl -s http://127.0.0.1:8080/ready; echo " <- immediate /ready (exit $?)"
}
run a1-up "PERSISTORA_GIT_COMMIT=... docker compose up -d --build; curl /ready" -- a1_up
for _ in $(seq 1 60); do curl -fsS http://127.0.0.1:8080/ready >/dev/null 2>&1 && break; sleep 1; done
milestone path-a-ready
a_tenant_literal() {
  # Documented as written; PERSISTORA_ADMIN_TOKEN is in .env, not in this shell.
  echo "PERSISTORA_ADMIN_TOKEN set in shell: ${PERSISTORA_ADMIN_TOKEN:+yes}${PERSISTORA_ADMIN_TOKEN:-no}"
  curl -s -X POST http://127.0.0.1:8080/v1/admin/tenants \
    -H "Authorization: Bearer $PERSISTORA_ADMIN_TOKEN" \
    -H "Content-Type: application/json" \
    -d '{"name": "acme"}'
  echo
}
unset PERSISTORA_ADMIN_TOKEN PERSISTORA_API_KEY
run a2-tenant-literal "Section A.1 create tenant, literally" -- a_tenant_literal
a_tenant_fixed() {
  echo "SUBSTITUTION: export PERSISTORA_ADMIN_TOKEN from .env (not documented)"
  export PERSISTORA_ADMIN_TOKEN=$OPERATOR2
  curl -s -X POST http://127.0.0.1:8080/v1/admin/tenants \
    -H "Authorization: Bearer $PERSISTORA_ADMIN_TOKEN" \
    -H "Content-Type: application/json" \
    -d '{"name": "acme"}'
}
run a3-tenant "Section A.1 with the token exported" -- a_tenant_fixed
A_ADMIN=$(tail -n 1 <<<"$LAST" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("api_key",""))' 2>/dev/null); mask "$A_ADMIN"
a_agent() {
  export PERSISTORA_API_KEY=$A_ADMIN   # documented: the admin key from step 1
  curl -s -X POST http://127.0.0.1:8080/v1/agents \
    -H "Authorization: Bearer $PERSISTORA_API_KEY" -H "Content-Type: application/json" \
    -d '{"name": "support-bot", "role": "writer"}'
}
run a4-agent "Section A.2 create writer agent" -- a_agent
A_BOT=$(python3 -c 'import json,sys; print(json.loads(sys.stdin.read()).get("api_key",""))' <<<"$LAST" 2>/dev/null); mask "$A_BOT"
SUPPORT_KEY=$A_BOT
run a5-store "Section A.3 store + search as support-bot" -- a3_store

# ---------------------------------------------------------------- B. CLI
b_cli_literal() {
  export PERSISTORA_URL=http://127.0.0.1:8080
  persistora admin create-tenant --name acme
}
run c1-cli-literal "Section B: persistora admin create-tenant --name acme (literal)" -- b_cli_literal
b_cli_build() { cargo build -p persistora-cli; }
run c2-cli-build "Section B: cargo build -p persistora-cli (documented local build, cold)" -- b_cli_build
b_cli() {
  local p=./target/debug/persistora
  echo "SUBSTITUTION: ./target/debug/persistora (the doc does not say where the binary is)"
  $p admin create-tenant --name acme; echo "exit $?"
  $p agent whoami; echo "exit $?"
  $p memory add --type episodic "Ada reported a login bug on 2026-11-30" --user-id ada; echo "exit $?"
  mid=$($p memory search "login bug" --limit 5 | python3 -c 'import json,sys; print(json.load(sys.stdin)["results"][0]["memory"]["id"])')
  $p memory search "login bug" --limit 5 >/dev/null; echo "search exit $?"
  $p memory update "$mid" --content "Ada's login bug was fixed in 2.3.1" --reason "fixed"; echo "exit $?"
  $p memory history "$mid"; echo "exit $?"
  $p memory get "$mid" --as-of 2026-12-01T00:00:00Z; echo "exit $? (as-of example date)"
}
run c3-cli "Section B commands in order" -- b_cli

# ---------------------------------------------------------------- C. Python SDK
c_pip() { pip install -e sdk/python; }
run d1-pip "Section C: pip install -e sdk/python (literal, no venv)" -- c_pip
c_py() {
  python3 - "$SUPPORT_KEY" <<'PY'
import sys
sys.path.insert(0, "sdk/python")
from persistora import Persistora

db = Persistora("http://127.0.0.1:8080", api_key=sys.argv[1])
m = db.memories.create("semantic", "Ada prefers email", user_id="ada", importance=0.8)
hits = db.memories.search("contact preference", user_id="ada", limit=5)
for h in hits["results"]:
    print(round(h["score"], 3), h["memory"]["content"])
PY
}
run d2-python "Section C snippet (key substituted)" -- c_py

# ---------------------------------------------------------------- E. demo across a restart
e_demo() {
  PERSISTORA_ADMIN_TOKEN=$OPERATOR2 python examples/agent_demo.py seed; echo "seed exit $?"
  docker compose restart persistora
  python examples/agent_demo.py recall; echo "recall exit $? (immediately after restart)"
}
run e1-demo "Section E demo, literal (python)" -- e_demo

# ---------------------------------------------------------------- LangGraph integration README
lg() {
  bash scripts/quickstart.sh --no-seed
  export PERSISTORA_URL=http://127.0.0.1:8080
  export PERSISTORA_ADMIN_TOKEN="$(sed -n 's/^PERSISTORA_ADMIN_TOKEN=//p' .env | tail -1)"
  python3 -m venv .venv && . .venv/bin/activate
  pip install -r integrations/python/requirements-ci.txt
  pip install -e sdk/python -e integrations/python
  cd integrations/python/examples
  python3 langgraph_support_agent.py; echo "example exit $?"
  cd - >/dev/null
  deactivate
}
run f1-langgraph "integrations/python README: install + langgraph_support_agent.py" -- lg
milestone integration-done
lg_down() {
  . .venv/bin/activate
  docker compose stop persistora
  PERSISTORA_API_KEY=cvx_not_a_real_key python3 - <<'PY'
import sys
sys.path.insert(0, "integrations/python")
from persistora_integrations import AgentMemory, MemoryError_
m = AgentMemory.from_env()
try:
    m.recall("anything")
except MemoryError_ as e:
    print("server down ->", e.code, "|", e)
PY
  docker compose start persistora
  for _ in $(seq 1 60); do curl -fsS http://127.0.0.1:8080/ready >/dev/null 2>&1 && break; sleep 1; done
  PERSISTORA_API_KEY=cvx_not_a_real_key python3 - <<'PY'
import sys
sys.path.insert(0, "integrations/python")
from persistora_integrations import AgentMemory, MemoryError_
try:
    AgentMemory.from_env().recall("anything")
except MemoryError_ as e:
    print("invalid key ->", e.code, "|", e)
PY
  env -u PERSISTORA_API_KEY python3 -c 'import sys; sys.path.insert(0,"integrations/python")
from persistora_integrations import AgentMemory, MemoryError_
try: AgentMemory.from_env()
except MemoryError_ as e: print("no key ->", e.code, "|", e)'
  deactivate
}
run f2-adapter-errors "Adapter errors: server down, invalid key, missing key" -- lg_down

docker compose down -v >/dev/null 2>&1
cd "$CLONE1" && docker compose down -v >/dev/null 2>&1 || true

# ---------------------------------------------------------------- stock distributions
# The runner image adds `python`, pip and venv support; a stock distribution does not.
stock() {
  for img in ubuntu:24.04 ubuntu:26.04; do
    echo "== $img (distribution python3 and pip only)"
    docker run --rm -v "$CLONE1/sdk/python:/src:ro" "$img" bash -c '
      apt-get update -qq >/dev/null && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq python3 python3-pip >/dev/null 2>&1
      echo "python3: $(python3 --version 2>&1)"
      command -v python >/dev/null && echo "python: present" || echo "python: command not found"
      cp -r /src /tmp/sdk
      pip install -e /tmp/sdk > /tmp/pip.log 2>&1; echo "pip install -e sdk/python (no venv): exit $?"; grep -m1 -o "externally-managed-environment" /tmp/pip.log || true
      python3 -m venv /tmp/v > /tmp/venv.log 2>&1; echo "python3 -m venv: exit $?"; grep -m1 -oE "python3[.0-9]*-venv" /tmp/venv.log || true'
  done
}
run x1-stock-distro "Stock Ubuntu: python, pip outside a venv, python3 -m venv" -- stock

# ---------------------------------------------------------------- summary
{
  echo "| step | exit | seconds | what |"
  echo "|---|---|---|---|"
  awk -F'\t' '$1=="step"{printf "| %s | %s | %.1f | %s |\n", $2, $3, $4/1000, $5}' "$OUT/steps.tsv"
  echo
  awk -F'\t' '$1=="milestone"{printf "- %s at %.0f s after the clone started\n", $2, $3/1000}' "$OUT/steps.tsv"
  echo
  sed 's/^/    /' "$OUT/notes.txt"
} > "$OUT/summary.md"
cat "$OUT/summary.md"
[[ -n "${GITHUB_STEP_SUMMARY:-}" ]] && cat "$OUT/summary.md" >> "$GITHUB_STEP_SUMMARY"
# Final guard: nothing key-shaped may be left in the artifact.
if grep -rqE 'cvx_[A-Za-z0-9_-]{20,}' "$OUT"; then echo "FAIL: key-shaped string in $OUT"; exit 1; fi
for v in "${secret_values[@]:-}"; do [[ -n "$v" ]] && grep -rqF "$v" "$OUT" && { echo "FAIL: secret in $OUT"; exit 1; }; done
exit 0
