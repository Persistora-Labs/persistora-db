# Kubernetes deployment

The Helm chart is in [charts/persistora-db](../../charts/persistora-db) and is published as
`oci://ghcr.io/persistora-labs/charts/persistora-db`. Its README lists every option; this page
covers architecture and decisions.

## Architecture

```
            Ingress (optional, /v1 /health /openapi.json only)
                 │
          Service persistora (ClusterIP :8080)          Service persistora-metrics (ClusterIP :9090)
                 │                                            │  ServiceMonitor (optional)
     ┌───────────┴───────────┐                                │
  Pod persistora (stateless)  Pod persistora ... ◄────────────────┘
   init: wait-for-schema (runtime role, read-only)
   main: persistora-server serve (runtime role: DML only, RLS)
                 │  TLS (verify-full recommended)
           PostgreSQL ≥ 15 + pgvector  ◄── Job migrate (owner role, Helm hook or GitOps Job)
```

- The API tier holds no state: memories, versions, audit events, API keys and tenants
  live in PostgreSQL. HA and durability come from the database.
- Two database roles: `cognivex_owner` (migrations; owns tables) and `cognivex`
  (runtime; DML only, row-level security enforced, `FORCE ROW LEVEL SECURITY`).
- No component needs Kubernetes API access; service-account tokens are not mounted.

## Database modes

| Mode | Use | Notes |
|---|---|---|
| A1 CloudNativePG | Self-managed production in cluster | [deploy/kubernetes/cnpg-cluster.yaml](../../deploy/kubernetes/cnpg-cluster.yaml): 3 instances, sync replica, WAL archiving; TLS via CNPG CA |
| A2 Demo StatefulSet | Local, CI, demos | [deploy/kubernetes/postgres-demo.yaml](../../deploy/kubernetes/postgres-demo.yaml): one pod, no backups, no TLS |
| B External/managed | RDS, Aurora, Cloud SQL, Azure, existing clusters | `verify-full` + CA bundle; pgvector must be available (`CREATE EXTENSION vector`) |

Provision roles with [deploy/sql/roles.sql](../../deploy/sql/roles.sql) as a superuser
(on RDS: the master user, which has `rds_superuser`). The server refuses to start as a
superuser or a `BYPASSRLS` role.

## Install sequence

1. Database + pgvector, roles (`roles.sql`).
2. Secrets: runtime URL (or password), owner URL (or password), CA bundle, admin token,
   optional metrics token and embedding API key. Use External Secrets Operator / Sealed
   Secrets / CSI secrets store in production; never put values into Helm values.
3. `helm install` with an example values file.
4. The migration Job runs (hook), pods start after `wait-for-schema` succeeds and become
   ready when `/ready` passes (database reachable + schema complete).
5. `helm test <release>`.
6. Create a tenant: `POST /v1/admin/tenants` with the admin token (from inside the
   cluster or through your Ingress). Store the returned API key; it is shown once.

## Security controls

| Control | Default |
|---|---|
| Pod Security Standard | Compliant with `restricted` (CI installs into a namespace enforcing it) |
| Root FS / user / capabilities | read-only / 10001 / none |
| NetworkPolicy | enabled: ingress API+metrics ports; egress DNS + PostgreSQL (+ `extra`). Permissive peers by default; `networkPolicy.strict: true` (used by the production examples) requires explicit API clients, metrics scrapers, DNS namespace and database destinations. Migration Job pods get their own policy (no ingress; DNS + database egress), created as a hook before the Job in hook mode |
| Service type | ClusterIP; metrics on a separate ClusterIP Service |
| Ingress | disabled; when enabled routes only `/v1`, `/health`, `/openapi.json` |
| Secrets | only `secretKeyRef` / `existingSecret`; ConfigMap has no credentials (CI checks) |
| Admin API | off unless `config.adminToken.existingSecret` is set |
| Pre-auth abuse limit | 120 failed authentications per client IP per minute per replica |

## Probes

| Probe | Endpoint | Touches DB | Effect of DB outage |
|---|---|---|---|
| startup | `/health` | no | — |
| liveness | `/health` | no | none (no restart storm) |
| readiness | `/ready` | yes (+ schema) | pod removed from endpoints until recovery |

Verified in the Kind e2e: with PostgreSQL scaled to zero for 75 s all pods went unready
and none restarted; they became ready again after the database returned.

## Validation in CI

`helm lint --strict`, `helm unittest`, `kubeconform -strict` (Kubernetes 1.30/1.33 +
CRD catalog for ServiceMonitor/PrometheusRule/CNPG), credential-in-ConfigMap guard and
the Kind e2e (`scripts/k8s-e2e.sh`): install under restricted PSS, migration hook,
tenant/agent/memory, hybrid search, app restart, database restart, upgrade, schema
metric, scale to 3, database outage, NetworkPolicy enforcement (database and API),
rollback, `helm test`, uninstall keeping data, re-install against existing data.

## Not covered

- Multi-region / multi-cluster, database failover testing (CNPG manifest is schema-checked
  only), HPA behavior under load (HPA is off by default until measured), service mesh.
