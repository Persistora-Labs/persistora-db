# Amazon EKS deployment guide

A reference architecture for running Persistora on EKS with Amazon RDS or Aurora
PostgreSQL. **This guide creates nothing**: it describes resources you create with your
own IaC (Terraform/CDK/eksctl) and review for cost. It has not been executed against a
real AWS account by the project; treat it as a reviewed design, not a tested recipe.

## Architecture

```
Clients ──► ALB (internal or internet-facing, ACM cert, TLS 1.2/1.3 policy, optional WAF)
              │ target-type ip
          EKS (private subnets, ≥ 2 AZs)
            ├─ persistora pods (Deployment, ≥ 2 replicas, zone spread, PDB)
            ├─ migration Job (owner role)
            └─ (optional) Prometheus / Grafana / External Secrets Operator
              │ TLS verify-full (RDS CA bundle)
          RDS PostgreSQL ≥ 15 / Aurora PostgreSQL (Multi-AZ, pgvector, private subnets)
```

## Prerequisites (you create)

| Component | Recommendation |
|---|---|
| VPC | Private subnets in ≥ 2 AZs for nodes and database; NAT or VPC endpoints for ECR/GHCR pulls, STS, Secrets Manager |
| EKS | Kubernetes ≥ 1.29, managed node groups or Karpenter; Graviton (arm64) supported by the multi-arch image |
| CNI policies | VPC CNI with `enableNetworkPolicy: "true"` (or Calico/Cilium) — otherwise the chart's NetworkPolicy is not enforced |
| Database | RDS PostgreSQL 16/17 or Aurora PostgreSQL with the `vector` extension (pgvector is available on both; check the version for your engine release). Multi-AZ, encryption at rest (KMS), automated backups with PITR, deletion protection, `rds.force_ssl=1` |
| Security groups | DB SG allows 5432 **only** from the node/pod SG (Security Groups for Pods if you want pod-level scoping) |
| Load balancer | AWS Load Balancer Controller (IRSA) |
| Secrets | AWS Secrets Manager + External Secrets Operator (IRSA, least-privilege policy on the specific secret ARNs) |
| Image | Pull `ghcr.io/persistora-labs/persistora-db@sha256:...` directly, or mirror into ECR (pull-through cache) |

## Database setup

```sql
-- as the RDS master user (rds_superuser), in database cognivex
CREATE EXTENSION IF NOT EXISTS vector;
\i deploy/sql/roles.sql      -- psql -v owner_pw=... -v app_pw=...
```

Neither Persistora role may be the master user (the server refuses roles that bypass RLS;
`rds_superuser` members are not superusers, but keep them separate anyway). Parameter
group: keep `synchronous_commit=on`; size `max_connections` for `replicas × pool`
(SCALING.md); consider `shared_preload_libraries` defaults (pgvector needs none).

CA bundle: download the RDS global bundle (`global-bundle.pem` from AWS documentation)
and create `kubectl -n persistora create secret generic rds-ca-bundle --from-file=ca.crt=global-bundle.pem`
(or sync it via External Secrets).

## Secrets via External Secrets Operator (example)

```yaml
apiVersion: external-secrets.io/v1
kind: ExternalSecret
metadata: { name: persistora-db-runtime, namespace: persistora }
spec:
  refreshInterval: 1h
  secretStoreRef: { kind: ClusterSecretStore, name: aws-secrets-manager }
  target:
    name: persistora-db-runtime
    template:
      data:
        database-url: "postgres://persistora:{{ .password | urlquery }}@{{ .host }}:5432/persistora?sslmode=verify-full&sslrootcert=/etc/persistora/db-ca/ca.crt"
  dataFrom:
    - extract: { key: prod/persistora/db-runtime }   # JSON with host, password
```

Repeat for `persistora-db-owner` and `persistora-admin`. Rotate the database password in
Secrets Manager, let ESO refresh, then `kubectl rollout restart deploy/persistora-db`.

## Install

```bash
helm upgrade --install persistora-db oci://ghcr.io/persistora-labs/charts/persistora-db \
  --version 0.4.0-alpha.1 -n persistora -f charts/persistora-db/examples/values-eks.yaml \
  --set image.digest=sha256:<released digest> --wait --timeout 15m
helm test persistora-db -n persistora
```

[values-eks.yaml](../../charts/persistora-db/examples/values-eks.yaml) sets: ALB Ingress
(internal, HTTPS only, TLS 1.3 policy, `/health` health check, short deregistration
delay), `clientIpHeader: x-forwarded-for` honored only from `trustedProxies` (the ALB
subnets: in IP target mode the ALB's ENIs connect to the pods), `shutdownDelaySecs: 15`,
arm64 preference, Spot toleration for the stateless API pods, zone spread, PDB, and a
`strict` NetworkPolicy: API ingress only from the ALB subnets, metrics only from
Prometheus, DNS only to kube-system, database egress only to the database subnets.
Replace every CIDR with yours; this example has not been applied to a real EKS cluster.

## Operations

- **Observability**: Amazon Managed Prometheus / self-managed Prometheus scraping
  `persistora-metrics:9090`; import `deploy/grafana/persistora-dashboard.json`. Container
  logs are JSON (`PERSISTORA_LOG_FORMAT=json`) for CloudWatch/Fluent Bit.
- **Backups**: RDS automated backups + PITR; cross-region snapshot copy for DR
  (BACKUP_RESTORE.md).
- **Upgrades**: RDS minor versions in a maintenance window (pods become unready during
  failover and recover; they do not restart). Persistora upgrades per UPGRADES.md.
- **Cost drivers**: RDS instance class and Multi-AZ (largest), ALB hours/LCUs, NAT data
  processing, cross-AZ traffic. The API pods are small (requests 250m/256Mi in
  values-ha.yaml); measure before sizing.

## Security checklist

- [ ] Database in private subnets, no public accessibility, SG restricted to pods/nodes
- [ ] `rds.force_ssl=1` and `sslMode: verify-full` with the RDS CA bundle
- [ ] Separate owner/runtime roles; master credentials not in the cluster
- [ ] Secrets from Secrets Manager via IRSA-scoped ESO; KMS encryption for EKS secrets
- [ ] NetworkPolicy enforcement enabled in the CNI
- [ ] ALB: HTTPS only, modern TLS policy, WAF rate rules (Persistora rate limits are per pod)
- [ ] Image pinned by digest and signature verified (`cosign verify`, see DOCKER.md)
- [ ] Admin token only where tenants are provisioned; consider disabling it afterwards
