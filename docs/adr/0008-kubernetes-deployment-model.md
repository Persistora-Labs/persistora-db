# ADR 0008: Kubernetes deployment model

- Status: Accepted (0.2.0-alpha.1)
- Date: 2026-12-02

## Context

Persistora must run on Kubernetes (local, EKS, other managed clusters) without weakening
its invariants: least-privilege database roles, no RLS bypass, no secrets in
configuration, deterministic behavior, no mandatory external AI service.

## Decision

1. **Chart deploys only the stateless API tier.** PostgreSQL is external/managed,
   operator-managed (CloudNativePG example) or a demo StatefulSet outside the chart. A
   database inside the application chart would couple data lifetime to `helm uninstall`
   and hide durability decisions.
2. **Migrations run in a dedicated Job with the owner role**, never from server pods
   (`PERSISTORA_AUTO_MIGRATE=false`). Default: Helm `pre-install,pre-upgrade` hook that
   references only pre-existing Secrets (no chart-created dependency → no first-install
   deadlock). Alternative `job` mode for GitOps tools. sqlx's advisory lock serializes
   concurrent runs.
3. **Server pods verify the schema** in an init container (`schema-status --wait-secs`)
   and in `/ready`, comparing applied migrations with those compiled into the binary
   (missing, failed and newer versions).
4. **Liveness never depends on the database**; readiness does. Database outages remove
   pods from endpoints instead of restarting them. SIGTERM fails readiness, waits a
   configurable delay, then drains.
5. **Metrics on a separate listener and ClusterIP Service**, never on the API Service or
   Ingress.
6. **Secrets only by reference** (`existingSecret`/`secretKeyRef`); the chart never
   generates or templates secret values. CI fails if a ConfigMap contains credential-like keys.
7. **Restricted Pod Security by default**, NetworkPolicy on by default (DNS + PostgreSQL
   egress), Ingress off, ClusterIP Service, no service-account token.
8. **HPA off by default** until validated under load; rate limits are documented as per
   replica rather than adding a shared limiter dependency (Redis) now.

## Consequences

- Operators provision roles (`deploy/sql/roles.sql`) and Secrets before installing.
- Helm rollback does not roll back the schema; migrations must follow expand/contract.
- With N replicas, per-agent and pre-auth limits allow up to N× their budget; a gateway
  is required for strict global limits.
- The CI Kind e2e exercises install, upgrade, rollback, outage, NetworkPolicy and
  uninstall paths; managed-database specifics (RDS IAM, Aurora failover) are not tested.
