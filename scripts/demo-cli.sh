#!/usr/bin/env bash
# Demo B of docs/business/launch/LIVE_DEMO_3MIN.md, executable: the offline CLI fallback,
# beat by beat, with the same commands and an assertion on each beat's expected outcome.
# CI runs it in the `quickstart` job against the Compose stack with
# PERSISTORA_EMBEDDING_PROVIDER=none (no external AI service, no embeddings).
#
#   PERSISTORA_URL=http://127.0.0.1:8080 PERSISTORA_ADMIN_TOKEN=... bash scripts/demo-cli.sh
#
# Needs: the `persistora` CLI on PATH, jq, curl. Creates a fresh tenant (synthetic data
# only) and prints no API key. DEMO_RESTART is the command that restarts the API server
# (default: docker compose restart persistora); set DEMO_RESTART=skip to leave it out.
set -euo pipefail

: "${PERSISTORA_URL:?set PERSISTORA_URL}"
: "${PERSISTORA_ADMIN_TOKEN:?set PERSISTORA_ADMIN_TOKEN (the operator token from .env)}"
export PERSISTORA_URL
RESTART=${DEMO_RESTART:-docker compose restart persistora}
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT

beat() { printf '\n== %s\n' "$*"; }
fail() { echo "FAIL: $*" >&2; exit 1; }
# expect_api_error STATUS cmd...: the command must fail with that HTTP status.
expect_api_error() {
  local want=$1; shift
  if "$@" > "$WORK/out" 2> "$WORK/err"; then fail "expected HTTP $want, the call succeeded: $*"; fi
  grep -q "API error $want" "$WORK/err" || { cat "$WORK/err" >&2; fail "expected HTTP $want: $*"; }
  sed 's/^/   /' "$WORK/err"
}

beat "setup: fresh tenant, three agents (keys stay in variables)"
ADMIN_KEY=$(persistora admin create-tenant --name "cli-demo-$(date +%s)-$$" | jq -r .api_key)
SUPPORT_KEY=$(PERSISTORA_API_KEY="$ADMIN_KEY" persistora agent create --name support-agent --role writer | jq -r .api_key)
BILLING_KEY=$(PERSISTORA_API_KEY="$ADMIN_KEY" persistora agent create --name billing-agent --role writer | jq -r .api_key)
AUDITOR_KEY=$(PERSISTORA_API_KEY="$ADMIN_KEY" persistora agent create --name auditor --role reader | jq -r .api_key)
for k in "$ADMIN_KEY" "$SUPPORT_KEY" "$BILLING_KEY" "$AUDITOR_KEY"; do
  [[ "$k" == cvx_* ]] || fail "agent key missing"
done
unset PERSISTORA_ADMIN_TOKEN # the demo runs as agents from here on
cvx() {
  local k
  case $1 in admin) k=$ADMIN_KEY ;; support) k=$SUPPORT_KEY ;; billing) k=$BILLING_KEY ;; auditor) k=$AUDITOR_KEY ;;
    *) echo "unknown agent: $1" >&2; return 2 ;; esac
  shift; PERSISTORA_API_KEY="$k" persistora "$@"
}

beat "0:00 health"
persistora health

beat "0:08 ingestion: a shared structured fact and a private note"
MONTHLY=$(cvx support memory add "Globex is on the monthly billing plan (onboarding call)." --shared --source support-call --confidence 0.9 --entity customer:globex --attribute billing_plan --value monthly | jq -r .memory.id)
PRIVATE=$(cvx support memory add --type episodic "Private: Globex's CFO prefers calls on Fridays." | jq -r .memory.id)
[[ -n "$MONTHLY" && "$MONTHLY" != null && -n "$PRIVATE" && "$PRIVATE" != null ]] || fail "ingestion"

beat "0:20 conflict check before writing (deterministic)"
cvx billing memory conflicts --entity customer:globex --attribute billing_plan --value annual --confidence 0.95 \
  | jq '.conflicts[] | {conflict_type, recommended_resolution, basis}' | tee "$WORK/conflicts.json"
grep -q '"recommended_resolution"' "$WORK/conflicts.json" || fail "no conflict reported"

beat "0:32 the billing agent records its statement"
ANNUAL=$(cvx billing memory add "Globex switched to the annual billing plan (signed renewal)." --shared --source billing-system --confidence 0.95 --entity customer:globex --attribute billing_plan --value annual | jq -r .memory.id)
[[ -n "$ANNUAL" && "$ANNUAL" != null ]] || fail "annual statement"

beat "0:40 hybrid search (keyword and recency only with no embedding provider)"
cvx billing memory search "Globex billing plan" --limit 3 | jq '.results[] | {score, content: .memory.content}' | tee "$WORK/search.json"
grep -q 'Globex' "$WORK/search.json" || fail "search found nothing"

beat "0:50 context compilation flags the conflict"
cvx billing context "Which billing plan is Globex on?" --entity customer:globex --max-tokens 200 | jq '{conflicts}' | tee "$WORK/ctx1.json"
[[ $(jq '.conflicts | length' "$WORK/ctx1.json") -ge 1 ]] || fail "context did not flag the conflict"

beat "1:00 experimental: snapshot the Globex facts"
SNAP=$(cvx admin snapshot create --name globex-before --entity customer:globex --shared | jq -r .id)
[[ -n "$SNAP" && "$SNAP" != null ]] || fail "snapshot"

beat "1:08 permissions: 403, 403, 404"
expect_api_error 403 cvx billing memory supersede "$MONTHLY" --by "$ANNUAL"
expect_api_error 403 cvx auditor memory add "test"
expect_api_error 404 cvx auditor memory get "$PRIVATE"

beat "1:22 an admin supersedes: version, edge and audit event in one transaction"
sleep 1 # T0 must fall after version 1 was recorded (second resolution)
T0=$(date -u +%Y-%m-%dT%H:%M:%SZ)
sleep 1
cvx admin memory supersede "$MONTHLY" --by "$ANNUAL" --reason "signed renewal" | jq '{status, superseded_by}' | tee "$WORK/sup.json"
grep -q "$ANNUAL" "$WORK/sup.json" || fail "supersession"

beat "1:32 temporal history"
cvx admin memory get "$MONTHLY" --as-of "$T0" | jq '{version, valid_to}' | tee "$WORK/asof.json"
[[ $(jq .version "$WORK/asof.json") == 1 ]] || fail "as-of read is not version 1"
cvx admin memory history "$MONTHLY" | jq -c '.versions[] | {version, change_kind}' | tee "$WORK/hist.txt"
[[ $(wc -l < "$WORK/hist.txt") -eq 2 ]] || fail "expected two versions"

beat "1:45 same question, current answer only"
cvx billing context "Which billing plan is Globex on?" --entity customer:globex --max-tokens 200 --text | tee "$WORK/ctx2.txt"
grep -q 'annual' "$WORK/ctx2.txt" || fail "current context lacks the annual plan"
if grep -q 'monthly billing plan' "$WORK/ctx2.txt"; then fail "current context still contains the superseded statement"; fi

beat "1:52 experimental SQL subset"
cvx admin query 'SELECT version, change_kind, valid_to FROM memory_versions WHERE memory_id = $1 ORDER BY version' -p "$MONTHLY" | tee "$WORK/sql.txt"
grep -q 'update' "$WORK/sql.txt" || fail "SQL subset did not return the supersession version (change_kind update)"

beat "2:02 experimental change feed (content-free; the private note is invisible to the auditor)"
cvx auditor events | jq -c '{event_type, memory_id, version}' | tee "$WORK/events.txt"
grep -q "$MONTHLY" "$WORK/events.txt" || fail "auditor does not see the shared memory's events"
if grep -q "$PRIVATE" "$WORK/events.txt"; then fail "auditor sees the private note's events"; fi

beat "2:12 experimental snapshots and branches"
cvx admin snapshot diff "$SNAP" | jq -c '.entries[]'
BR=$(cvx admin branch create --snapshot "$SNAP" --name what-if | jq -r .id)
[[ -n "$BR" && "$BR" != null ]] || fail "branch"
cvx admin branch add "$BR" --type semantic --content "Globex asked about an invoice portal (what-if)." --shared > /dev/null
cvx admin branch compare "$BR" | jq -c '.entries[] | {action, state}' | tee "$WORK/compare.txt"
grep -q '"ready"' "$WORK/compare.txt" || fail "branch has no mergeable change"
cvx billing memory search "invoice portal" --limit 3 | jq -r '.results[].memory.content' > "$WORK/live.txt"
if grep -q 'what-if' "$WORK/live.txt"; then fail "authoritative search sees a branch row"; fi

beat "2:30 experimental lifecycle: proposals; apply is a dry run"
printf '%s' '{"name":"superseded-lower","action":"lower_importance","importance_factor":0.5,"match":{"unchanged_for_hours":0,"superseded":true}}' \
  | cvx admin lifecycle create-policy - > /dev/null
cvx admin lifecycle preview > "$WORK/preview.json"
jq -c '.recommendations[] | {memory_id, reasons}' "$WORK/preview.json"
cvx admin lifecycle apply --from-preview "$WORK/preview.json" | jq '{dry_run, would_apply}' | tee "$WORK/apply.json"
[[ $(jq .dry_run "$WORK/apply.json") == true ]] || fail "lifecycle apply was not a dry run"

beat "2:42 audit (never content)"
cvx admin query "SELECT created_at, action, outcome FROM audit_events WHERE action = 'memory.supersede' ORDER BY created_at DESC LIMIT 5" | tee "$WORK/audit.txt"
grep -q 'denied' "$WORK/audit.txt" || fail "audit lacks the denied supersession"
grep -q 'success' "$WORK/audit.txt" || fail "audit lacks the successful supersession"

beat "2:50 restart: everything is in PostgreSQL"
if [[ "$RESTART" != skip ]]; then
  $RESTART
  for _ in $(seq 1 60); do curl -fsS "$PERSISTORA_URL/ready" > /dev/null 2>&1 && break; sleep 1; done
  curl -fsS "$PERSISTORA_URL/ready" > /dev/null || fail "server not ready after restart"
fi
[[ $(cvx admin memory history "$MONTHLY" | jq '.versions | length') == 2 ]] || fail "history lost across restart"

beat "optional: explicit, token-checked branch merge"
ITEM=$(cvx admin branch compare "$BR" | jq -r '.entries[] | select(.state == "ready") | "\(.change_id):\(.token)"' | head -1)
cvx admin branch merge "$BR" --item "$ITEM" --reason "approved what-if" | jq -c '.applied'

echo
echo "demo-cli: all beats passed"
