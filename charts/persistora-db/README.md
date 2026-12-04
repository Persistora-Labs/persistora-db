# Persistora DB Helm chart

Deploys the **stateless Persistora API tier** (REST API, `/metrics` on a separate port, a
migration Job) on Kubernetes ≥ 1.27. PostgreSQL ≥ 15 with pgvector is provided
separately. The chart never creates database credentials, never installs CRDs and
never exposes anything outside the cluster unless you enable an Ingress.

> Status: **0.3.0-alpha.1, pre-release, not production-ready.** See
> [docs/DEVELOPMENT_STATUS.md](../../docs/DEVELOPMENT_STATUS.md) for what has been
> verified and what has not.

## Install

```bash
# 1. Database roles (once, as a superuser / rds_superuser): deploy/sql/roles.sql
# 2. Secrets (values never go into Helm values):
kubectl -n persistora create secret generic persistora-db-runtime --from-literal=database-url='postgres://cognivex:...@db:5432/cognivex?sslmode=verify-full&sslrootcert=/etc/persistora/db-ca/ca.crt'
kubectl -n persistora create secret generic persistora-db-owner   --from-literal=database-url='postgres://cognivex_owner:...@db:5432/cognivex?sslmode=verify-full&sslrootcert=/etc/persistora/db-ca/ca.crt'
kubectl -n persistora create secret generic persistora-db-ca      --from-file=ca.crt=./db-ca.pem
kubectl -n persistora create secret generic persistora-admin      --from-literal=admin-token="$(openssl rand -hex 32)"
# 3. Chart
helm install persistora-db oci://ghcr.io/persistora-labs/charts/persistora-db --version 0.3.0-alpha.1 \
  -n persistora -f values-external-postgres.yaml
```

Examples (no secret values, only Secret references):

| File | Use |
|---|---|
| [examples/values-local.yaml](examples/values-local.yaml) | Kind/k3d/minikube with [deploy/kubernetes/postgres-demo.yaml](../../deploy/kubernetes/postgres-demo.yaml). Used by the CI Kind e2e test. |
| [examples/values-external-postgres.yaml](examples/values-external-postgres.yaml) | Managed/external PostgreSQL with `verify-full` TLS |
| [examples/values-ha.yaml](examples/values-ha.yaml) | 3+ replicas, HPA, PDB, zone spread, ServiceMonitor/PrometheusRule |
| [examples/values-eks.yaml](examples/values-eks.yaml) | AWS EKS + RDS/Aurora + ALB (see [docs/deployment/EKS.md](../../docs/deployment/EKS.md)) |

## Database modes

- **A. Self-managed in cluster**: CloudNativePG ([deploy/kubernetes/cnpg-cluster.yaml](../../deploy/kubernetes/cnpg-cluster.yaml))
  or, for demos only, the single-pod `postgres-demo.yaml`.
- **B. External**: RDS, Aurora PostgreSQL, Cloud SQL, Azure Database, any PostgreSQL with
  pgvector. Use `database.sslMode: verify-full` and a CA bundle (`database.tls.caSecret`).

Credentials, two forms per role (runtime: `database.*`, migrations: `migration.database.*`):

1. `existingSecret` + `urlKey`: a Secret holding the full URL (any password characters,
   percent-encoded).
2. `host`/`port`/`name`/`user` + `passwordSecret`: the chart assembles the URL; the
   password must be URL-safe (`A-Z a-z 0-9 - . _ ~`).

The migration role (`cognivex_owner`) owns the schema; the runtime role (`cognivex`) has
DML only and is subject to row-level security. Never use a superuser for either.

## Migrations

- `migration.mode: hook` (default): a `pre-install,pre-upgrade` hook Job runs
  `persistora-server migrate` with the owner role before any server pod changes. It only
  references pre-existing Secrets, so a first install cannot deadlock on chart-created
  resources.
- `migration.mode: job`: a plain Job named `<release>-migrate-<revision>` for Argo CD /
  Flux (add their sync-wave/hook annotations via `migration.annotations`).
- Server pods never migrate (`PERSISTORA_AUTO_MIGRATE=false`). An init container
  (`waitForSchema`) blocks start-up until every migration the image expects is applied,
  and `/ready` keeps checking the schema, so an old schema never serves a new version.
- Concurrent runs are serialized by sqlx's PostgreSQL advisory lock; applied migrations
  are skipped. Migrations are additive (expand/contract); see
  [docs/operations/UPGRADES.md](../../docs/operations/UPGRADES.md).

## Security defaults

- Restricted Pod Security Standard: non-root UID 10001, read-only root FS, no
  capabilities, `RuntimeDefault` seccomp, no service-account token.
- `NetworkPolicy` on by default: ingress to the API/metrics ports, egress only to DNS
  and PostgreSQL (`networkPolicy.egress.extra` for an embedding service). Needs a CNI
  that enforces policies.
- `Service` is `ClusterIP`; Ingress disabled; `/metrics` only on its own port and its own
  ClusterIP Service (optionally bearer-token protected), never routed by the Ingress.
- ConfigMap holds non-secret settings only; every credential comes from a Secret.
- `values.schema.json` rejects unknown keys and invalid enums.

## Probes and shutdown

`/health` (liveness, startup) never touches the database: a database outage makes pods
unready (no traffic) without restarting them. `/ready` checks the database and schema.
On SIGTERM the pod fails readiness for `config.shutdownDelaySecs`, then drains in-flight
requests (keep `terminationGracePeriodSeconds` larger than delay + request timeout).

## Scaling

The API tier is stateless; PostgreSQL is the single source of truth and the scaling
limit. Before raising `replicaCount` or enabling the HPA read
[docs/operations/SCALING.md](../../docs/operations/SCALING.md): per-agent and pre-auth
rate limits are **per replica**, and `replicas × database.maxConnections` must fit the
server's `max_connections`. The expiry reaper is safe on every replica.

## Values

All values are documented inline in [values.yaml](values.yaml) and validated by
[values.schema.json](values.schema.json). Most-used keys:

| Key | Default | Notes |
|---|---|---|
| `image.repository` / `tag` / `digest` | `persistora-labs/persistora-db` / appVersion / `""` | Set `digest` to pin |
| `replicaCount` | `1` | Ignored when `autoscaling.enabled` |
| `database.existingSecret` | `""` | Secret with the runtime URL |
| `database.sslMode` | `prefer` | Use `verify-full` outside demos |
| `database.maxConnections` | `10` | Per replica |
| `migration.mode` | `hook` | `hook` or `job` |
| `config.adminToken.existingSecret` | `""` | Unset = admin API disabled |
| `config.embedding.provider` | `none` | `none`, `hash` (dev/test only), `openai` |
| `config.authFailuresPerMinute` | `120` | Per client IP, per replica |
| `config.clientIpHeader` | `""` | Only behind a proxy; requires `config.trustedProxies` |
| `config.trustedProxies` | `[]` | CIDRs of the proxies allowed to set `clientIpHeader` |
| `networkPolicy.enabled` | `true` | |
| `networkPolicy.strict` | `false` | Fail unless API/metrics sources, DNS namespace and database destinations are explicit (recommended for production) |
| `networkPolicy.migration.enabled` | `true` | Policy for migration Job pods (hook in hook mode) |
| `metrics.enabled` / `port` | `true` / `9090` | |
| `metrics.serviceMonitor.enabled` | `false` | Needs Prometheus Operator CRDs |
| `metrics.prometheusRule.enabled` | `false` | Suggested thresholds, not SLO commitments |
| `podDisruptionBudget.enabled` | `false` | Enable with ≥ 2 replicas |

## Tests

- `helm test <release>` checks `/health` through the Service.
- CI: `helm lint --strict`, `helm unittest` ([unittests/](unittests/)), `kubeconform` against
  Kubernetes 1.30 and 1.33 schemas, and a Kind end-to-end run
  ([scripts/k8s-e2e.sh](../../scripts/k8s-e2e.sh)).
