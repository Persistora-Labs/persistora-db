#!/usr/bin/env bash
# Kubernetes end-to-end test of the Helm chart on a local Kind cluster.
#
# Requires: docker, kind, kubectl, helm, curl, python3, openssl.
# Usage:    bash scripts/k8s-e2e.sh            (creates/reuses Kind cluster "cognivex-e2e")
#           KEEP_CLUSTER=1 bash scripts/k8s-e2e.sh
#
# Covers: PostgreSQL+pgvector, least-privilege roles, migration Job, install under the
# "restricted" Pod Security Standard, readiness, tenant/agent creation, memory write,
# hybrid search, app restart, database restart, persistence, upgrade (migration re-run),
# rollback, schema readiness metric, scale-out, database outage without restart storms,
# NetworkPolicy enforcement, metrics isolation, helm test, uninstall preserving data,
# re-install against existing data.
set -euo pipefail

CLUSTER="${CLUSTER:-cognivex-e2e}"
NS="${NS:-cognivex}"
REL="${REL:-cognivex}"
IMAGE_REPO="${IMAGE_REPO:-cognivex}"
IMAGE_TAG="${IMAGE_TAG:-e2e}"
# CHART may be the source directory or a packaged chart (.tgz): the release dry run
# installs exactly what `helm package` produced. Values come from the source tree.
CHART="${CHART:-charts/cognivex}"
VALUES_FILE="${VALUES_FILE:-charts/cognivex/examples/values-local.yaml}"
PF_PORT=18080
METRICS_PORT=19090
PF_PID=""

step() { printf '\n=== [%s] %s ===\n' "$(date -u +%H:%M:%S)" "$*"; }
die() { echo "FAIL: $*" >&2; exit 1; }

diag() {
  echo "----- diagnostics -----"
  kubectl -n "$NS" get all,pvc,jobs,networkpolicy -o wide || true
  kubectl -n "$NS" get events --sort-by=.lastTimestamp | tail -60 || true
  kubectl -n "$NS" describe pods | tail -150 || true
  kubectl -n "$NS" logs -l app.kubernetes.io/name=cognivex --all-containers --prefix --tail=150 || true
  kubectl -n "$NS" logs statefulset/cognivex-postgres --tail=80 || true
}
cleanup() {
  rc=$?
  [ -n "$PF_PID" ] && kill "$PF_PID" 2>/dev/null || true
  [ -n "${MPF_PID:-}" ] && kill "$MPF_PID" 2>/dev/null || true
  [ "$rc" -ne 0 ] && diag
  if [ -z "${KEEP_CLUSTER:-}" ] && [ -n "${CREATED_CLUSTER:-}" ]; then kind delete cluster --name "$CLUSTER" || true; fi
  exit "$rc"
}
trap cleanup EXIT

# ---- helpers ---------------------------------------------------------------------
pf_start() {
  [ -n "$PF_PID" ] && kill "$PF_PID" 2>/dev/null || true
  kubectl -n "$NS" port-forward "svc/$REL" "$PF_PORT:8080" >/tmp/pf.log 2>&1 &
  PF_PID=$!
  for _ in $(seq 1 60); do
    curl -fsS "http://127.0.0.1:$PF_PORT/ready" >/dev/null 2>&1 && return 0
    sleep 1
  done
  cat /tmp/pf.log; die "port-forward to the API did not become ready"
}
api() { # api METHOD PATH TOKEN [JSON] -> body on stdout, fails on HTTP >= 400
  local m=$1 p=$2 t=$3 d=${4:-}
  if [ -n "$d" ]; then
    curl -fsS -X "$m" "http://127.0.0.1:$PF_PORT$p" -H "Authorization: Bearer $t" -H 'Content-Type: application/json' -d "$d"
  else
    curl -fsS -X "$m" "http://127.0.0.1:$PF_PORT$p" -H "Authorization: Bearer $t"
  fi
}
json() { python3 -c "import json,sys; d=json.load(sys.stdin); print(eval(sys.argv[1], {'d': d}))" "$1"; }
# The API omits status.readyReplicas when it is 0.
# Prints the Deployment's ready replicas. The API omits status.readyReplicas when it is
# 0, so only an empty field means 0; a kubectl failure (e.g. the Deployment is gone)
# prints a marker that never equals a number, so it cannot pass for "0 ready".
ready_replicas() {
  local r
  r=$(kubectl -n "$NS" get deploy "$REL" -o jsonpath='{.status.readyReplicas}') || { echo "kubectl-error"; return 1; }
  case "$r" in
    "") echo 0 ;;
    *[!0-9]*) echo "invalid:$r"; return 1 ;;
    *) echo "$r" ;;
  esac
}
wait_ready_replicas() { # wait_ready_replicas N TIMEOUT_SECS
  for _ in $(seq 1 "$2"); do [ "$(ready_replicas)" = "$1" ] && return 0; sleep 1; done
  die "expected $1 ready replicas, have $(ready_replicas)"
}
restart_counts() {
  kubectl -n "$NS" get pods -l app.kubernetes.io/component=server \
    -o jsonpath='{range .items[*]}{.metadata.name}={.status.containerStatuses[0].restartCount}{"\n"}{end}' | sort
}
probe_pod() { # probe_pod NAME LABELS_JSON IMAGE CMD... -> exit code of the command
  local name=$1 labels=$2 image=$3; shift 3
  local cmd; cmd=$(python3 -c 'import json,sys; print(json.dumps(sys.argv[1:]))' "$@")
  kubectl -n "$NS" delete pod "$name" --ignore-not-found --wait >/dev/null
  cat <<EOF | kubectl -n "$NS" apply -f - >/dev/null
apiVersion: v1
kind: Pod
metadata: { name: $name, labels: $labels }
spec:
  restartPolicy: Never
  automountServiceAccountToken: false
  securityContext: { runAsNonRoot: true, runAsUser: 10001, runAsGroup: 10001, seccompProfile: { type: RuntimeDefault } }
  containers:
    - name: probe
      image: $image
      imagePullPolicy: IfNotPresent
      command: $cmd
      securityContext: { allowPrivilegeEscalation: false, readOnlyRootFilesystem: true, capabilities: { drop: [ALL] } }
EOF
  for _ in $(seq 1 90); do
    phase=$(kubectl -n "$NS" get pod "$name" -o jsonpath='{.status.phase}')
    case "$phase" in Succeeded|Failed) break ;; esac
    sleep 1
  done
  kubectl -n "$NS" get pod "$name" -o jsonpath='{.status.containerStatuses[0].state.terminated.exitCode}'
}

HELM_IMAGE_ARGS=(--set image.registry= --set "image.repository=$IMAGE_REPO" --set "image.tag=$IMAGE_TAG" --set image.pullPolicy=Never)
helm_install() { # extra args...
  helm upgrade --install "$REL" "$CHART" -n "$NS" -f "$VALUES_FILE" \
    "${HELM_IMAGE_ARGS[@]}" --wait --timeout 10m "$@"
}

# ---- 1. cluster and image ----------------------------------------------------------
step "1. Kind cluster and image"
if ! kind get clusters 2>/dev/null | grep -qx "$CLUSTER"; then
  kind create cluster --name "$CLUSTER" --wait 180s
  CREATED_CLUSTER=1
fi
kubectl config use-context "kind-$CLUSTER" >/dev/null
if [ -z "${SKIP_BUILD:-}" ]; then
  docker build -t "$IMAGE_REPO:$IMAGE_TAG" --build-arg "COGNIVEX_GIT_COMMIT=$(git rev-parse HEAD)" .
fi
kind load docker-image "$IMAGE_REPO:$IMAGE_TAG" --name "$CLUSTER"

# ---- 2. namespace (restricted PSS), secrets, PostgreSQL ----------------------------
step "2. Namespace with restricted Pod Security, secrets, PostgreSQL + pgvector"
kubectl create namespace "$NS" --dry-run=client -o yaml | kubectl apply -f -
kubectl label namespace "$NS" --overwrite \
  pod-security.kubernetes.io/enforce=restricted pod-security.kubernetes.io/warn=restricted
ADMIN_TOKEN=$(openssl rand -hex 32)
kubectl -n "$NS" create secret generic cognivex-db \
  --from-literal=superuser-password="$(openssl rand -hex 24)" \
  --from-literal=owner-password="$(openssl rand -hex 24)" \
  --from-literal=password="$(openssl rand -hex 24)" --dry-run=client -o yaml | kubectl apply -f -
kubectl -n "$NS" create secret generic cognivex-admin \
  --from-literal=admin-token="$ADMIN_TOKEN" --dry-run=client -o yaml | kubectl apply -f -
kubectl -n "$NS" apply -f deploy/kubernetes/postgres-demo.yaml
kubectl -n "$NS" get configmap cognivex-postgres-init -o jsonpath='{.data.roles\.sql\.in}' \
  | diff -u deploy/sql/roles.sql - || die "postgres-demo.yaml roles.sql copy is out of date"
kubectl -n "$NS" rollout status statefulset/cognivex-postgres --timeout=300s

# ---- 3. install ---------------------------------------------------------------------
step "3. helm install (migration hook Job, wait-for-schema init container)"
helm_install
[ "$(kubectl -n "$NS" get job "$REL-migrate" -o jsonpath='{.status.succeeded}')" = "1" ] \
  || die "migration Job did not succeed"
kubectl -n "$NS" logs "job/$REL-migrate" | tail -5
wait_ready_replicas 1 120

step "4. helm test"
helm test "$REL" -n "$NS" --timeout 3m

# ---- 5. API: tenant, agent, memory, hybrid search -----------------------------------
step "5. Tenant, memory, hybrid search through the Service"
pf_start
curl -fsS "http://127.0.0.1:$PF_PORT/health" | grep -q ok
# /metrics must not be served on the API port when the metrics listener is enabled.
code=$(curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$PF_PORT/metrics")
[ "$code" = "404" ] || die "/metrics reachable on the API port (HTTP $code)"
TENANT=$(api POST /v1/admin/tenants "$ADMIN_TOKEN" '{"name":"k8s-e2e"}')
KEY=$(echo "$TENANT" | json "d['api_key']")
WRITER=$(api POST /v1/agents "$KEY" '{"name":"e2e-writer","role":"writer"}')
WKEY=$(echo "$WRITER" | json "d['api_key']")
MEM=$(api POST /v1/memories "$WKEY" \
  '{"memory_type":"semantic","content":"The orders service stores state in PostgreSQL with the pgvector extension","metadata":{"source":"k8s-e2e"}}')
MID=$(echo "$MEM" | json "d['memory']['id']")
SEARCH=$(api POST /v1/memories/search "$WKEY" '{"query":"which database extension stores vectors","limit":5}')
echo "$SEARCH" | json "[h['memory']['id'] for h in d['results']]" | grep -q "$MID" || die "search did not return the memory"
[ "$(echo "$SEARCH" | json "d['keyword_candidates'] > 0 and d['vector_candidates'] > 0")" = "True" ] \
  || die "search was not hybrid: $SEARCH"
echo "hybrid search ok (memory $MID)"

# ---- 6. application restart -------------------------------------------------------
step "6. Application restart preserves data"
kubectl -n "$NS" rollout restart "deploy/$REL"
kubectl -n "$NS" rollout status "deploy/$REL" --timeout=300s
pf_start
api GET "/v1/memories/$MID" "$WKEY" >/dev/null || die "memory lost after app restart"

# ---- 7. database restart ------------------------------------------------------------
step "7. Database restart: pool recovers, data persists"
kubectl -n "$NS" delete pod cognivex-postgres-0 --wait
kubectl -n "$NS" rollout status statefulset/cognivex-postgres --timeout=300s
wait_ready_replicas 1 120
pf_start
for _ in $(seq 1 30); do api GET "/v1/memories/$MID" "$WKEY" >/dev/null 2>&1 && break; sleep 2; done
api GET "/v1/memories/$MID" "$WKEY" >/dev/null || die "memory unreadable after database restart"

# ---- 8. upgrade -------------------------------------------------------------------
step "8. helm upgrade (config change, 2 replicas, migration hook re-runs idempotently)"
helm_install --set replicaCount=2 --set config.logLevel=debug
[ "$(helm status "$REL" -n "$NS" -o json | json "d['version']")" = "2" ] || die "expected revision 2"
[ "$(kubectl -n "$NS" get job "$REL-migrate" -o jsonpath='{.status.succeeded}')" = "1" ] \
  || die "upgrade migration Job did not succeed"
wait_ready_replicas 2 180

step "9. Schema readiness metric on the metrics port"
kubectl -n "$NS" port-forward "svc/$REL-metrics" "$METRICS_PORT:9090" >/tmp/mpf.log 2>&1 &
MPF_PID=$!
for _ in $(seq 1 30); do curl -fsS "http://127.0.0.1:$METRICS_PORT/metrics" >/tmp/metrics.txt 2>/dev/null && break; sleep 1; done
grep -q '^cognivex_schema_ready 1' /tmp/metrics.txt || die "schema_ready metric is not 1"
grep -q '^cognivex_build_info{' /tmp/metrics.txt || die "build_info metric missing"
kill "$MPF_PID" 2>/dev/null || true; MPF_PID=""

# ---- 10. scale out ----------------------------------------------------------------
step "10. Scale to 3 replicas"
kubectl -n "$NS" scale "deploy/$REL" --replicas=3
wait_ready_replicas 3 180
pf_start
api GET "/v1/memories/$MID" "$WKEY" >/dev/null

# ---- 11. database outage ----------------------------------------------------------
step "11. Database outage: pods go unready, are NOT restarted, recover afterwards"
# Snapshot only after the rollout has fully settled: pods of the previous ReplicaSet
# can still be terminating after a scale-up and would vanish from a later snapshot.
kubectl -n "$NS" rollout status deploy/"$REL" --timeout=180s
settled=""
for _ in $(seq 1 120); do
  [ "$(restart_counts | grep -c .)" = "3" ] && { settled=1; break; }
  sleep 1
done
[ -n "$settled" ] || die "expected exactly 3 server pods before the outage: $(restart_counts | tr '
' ' ')"
BEFORE=$(restart_counts)
kubectl -n "$NS" scale statefulset/cognivex-postgres --replicas=0
kubectl -n "$NS" wait --for=delete pod/cognivex-postgres-0 --timeout=120s
wait_ready_replicas 0 120
echo "all API pods unready during outage; holding for 75s (> liveness window)"
sleep 75
kubectl -n "$NS" scale statefulset/cognivex-postgres --replicas=1
kubectl -n "$NS" rollout status statefulset/cognivex-postgres --timeout=300s
wait_ready_replicas 3 240
AFTER=$(restart_counts)
[ "$BEFORE" = "$AFTER" ] || die "server containers restarted during DB outage: before=[$BEFORE] after=[$AFTER]"
pf_start
api GET "/v1/memories/$MID" "$WKEY" >/dev/null || die "memory unreadable after outage"
echo "no restarts during outage: $AFTER"

# ---- 12. network policy -----------------------------------------------------------
step "12. NetworkPolicy enforcement"
PG_IMAGE=$(kubectl -n "$NS" get statefulset cognivex-postgres -o jsonpath='{.spec.template.spec.containers[0].image}')
# PostgreSQL accepts only Cognivex pods. Probes run as UID 10001, which has no passwd
# entry in the postgres image: without -U, libpq cannot pick a default user and
# pg_isready exits 3 ("no attempt") without connecting. Exit codes: 0 accepting,
# 1 rejecting, 2 no response (dropped by the policy), 3 no attempt.
PG_PROBE=(pg_isready -h cognivex-postgres -p 5432 -U cognivex -d cognivex -t 5)
rc=$(probe_pod np-db-allowed '{ app.kubernetes.io/name: cognivex }' "$PG_IMAGE" "${PG_PROBE[@]}")
[ "$rc" = "0" ] || die "Cognivex-labelled pod could not reach PostgreSQL (rc=$rc)"
# Same command, other labels: must time out (2), not fail for any other reason.
rc=$(probe_pod np-db-denied '{ app: np-probe }' "$PG_IMAGE" "${PG_PROBE[@]}")
[ "$rc" = "2" ] || die "unlabelled pod: expected no response from PostgreSQL (2), got rc=$rc"
# Restrict API ingress to labelled clients.
helm_install --set replicaCount=3 \
  --set-string 'networkPolicy.ingress.from[0].podSelector.matchLabels.cognivex-client=true'
URL="http://$REL.$NS.svc:8080"
rc=$(probe_pod np-api-allowed '{ cognivex-client: "true" }' "$IMAGE_REPO:$IMAGE_TAG" /usr/local/bin/cognivex --url "$URL" health)
[ "$rc" = "0" ] || die "allowed client could not reach the API (rc=$rc)"
rc=$(probe_pod np-api-denied '{ app: np-probe }' "$IMAGE_REPO:$IMAGE_TAG" /usr/local/bin/cognivex --url "$URL" health)
[ "$rc" != "0" ] || die "non-allowed client reached the API"
kubectl -n "$NS" delete pod np-db-denied np-db-allowed np-api-allowed np-api-denied --ignore-not-found >/dev/null
echo "network policies enforced"

step "12b. Migration NetworkPolicy enforcement (DNS + database egress only)"
# In hook mode the migration policy exists only while the hook Job runs, so apply the
# chart's rendered policy (same values) and probe with the migration pods' labels.
helm template "$REL" "$CHART" -n "$NS" -f "$VALUES_FILE" "${HELM_IMAGE_ARGS[@]}" \
  --show-only templates/networkpolicy.yaml \
  | python3 -c 'import sys
docs = sys.stdin.read().split("\n---")
mig = [d for d in docs if "name: '"$REL"'-migrate" in d]
assert len(mig) == 1, "migration NetworkPolicy not rendered"
print(mig[0])' | kubectl -n "$NS" apply -f - >/dev/null
MIG_LABELS="{ app.kubernetes.io/name: cognivex, app.kubernetes.io/instance: $REL, app.kubernetes.io/component: migration }"
rc=$(probe_pod np-mig-db "$MIG_LABELS" "$PG_IMAGE" "${PG_PROBE[@]}")
[ "$rc" = "0" ] || die "migration-labelled pod could not reach PostgreSQL (rc=$rc)"
# The API Service admits labelled clients only (see above); give the probe that label
# too, so only the migration EGRESS policy can block it.
MIG_CLIENT_LABELS="{ app.kubernetes.io/name: cognivex, app.kubernetes.io/instance: $REL, app.kubernetes.io/component: migration, cognivex-client: \"true\" }"
rc=$(probe_pod np-mig-api "$MIG_CLIENT_LABELS" "$IMAGE_REPO:$IMAGE_TAG" /usr/local/bin/cognivex --url "$URL" health)
[ "$rc" != "0" ] || die "migration pod reached the API: egress is not restricted"
kubectl -n "$NS" delete networkpolicy "$REL-migrate" >/dev/null
kubectl -n "$NS" delete pod np-mig-db np-mig-api --ignore-not-found >/dev/null
echo "migration network policy enforced"

step "13. helm rollback to revision 2"
helm rollback "$REL" 2 -n "$NS" --wait --timeout 10m
# Until the old pods are gone the Service can still route the test to one that is
# shutting down (seen in CI: /health with ready=false right after the rollback).
kubectl -n "$NS" rollout status "deploy/$REL" --timeout=180s
wait_ready_replicas 2 180
helm test "$REL" -n "$NS" --timeout 3m

# ---- 14. uninstall preserves data, re-install ----------------------------------------
step "14. Uninstall keeps the database; re-install serves existing data"
helm uninstall "$REL" -n "$NS" --wait
kubectl -n "$NS" get deploy "$REL" >/dev/null 2>&1 && die "deployment still present after uninstall"
kubectl -n "$NS" get pvc data-cognivex-postgres-0 >/dev/null || die "database volume removed"
helm_install
wait_ready_replicas 1 180
pf_start
api GET "/v1/memories/$MID" "$WKEY" >/dev/null || die "data not preserved across uninstall/re-install"
SEARCH=$(api POST /v1/memories/search "$WKEY" '{"query":"pgvector extension","limit":5}')
echo "$SEARCH" | json "[h['memory']['id'] for h in d['results']]" | grep -q "$MID" || die "search after re-install failed"
helm test "$REL" -n "$NS" --timeout 3m

step "ALL KUBERNETES E2E CHECKS PASSED"
