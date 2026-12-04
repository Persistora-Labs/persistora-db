# Scaling and high availability

## Model

- **API tier**: stateless, horizontally scalable. Any replica can serve any request.
- **PostgreSQL**: the single source of truth and the scaling limit (single primary).
  Read replicas are not used by Persistora in 0.2.
- **Distributed mode** (sharding, multi-primary) is design-only (DISTRIBUTED_DESIGN.md).

## What is per replica

| Mechanism | Scope | Consequence with N replicas |
|---|---|---|
| Per-agent rate limit (`rate_limit_per_minute`) | in-process token bucket | an agent can reach up to N × its limit |
| Pre-auth failure limit (`authFailuresPerMinute`) | in-process, per client IP | an attacker can make up to N × limit failed attempts per minute |
| Connection pool (`database.maxConnections`) | per pod | total = N × maxConnections |
| Query statement timeout | per transaction (database-enforced) | global |
| Key revocation / agent disable | database lookup on every request | immediate on all replicas |

For globally enforced limits, put a rate-limiting gateway (Envoy, NGINX, an API
gateway, AWS WAF) in front, or keep replicas low. A shared limiter (PostgreSQL or Redis)
is on the roadmap.

## Connection budget

```
replicas_max × database.maxConnections + migration (2) + admin/maintenance headroom
    ≤ max_connections − superuser_reserved_connections
```

On RDS/Aurora the default `max_connections` is derived from instance memory (check the
parameter group); HPA max 8 × 10 = 80 fits most instance classes. A small CNPG/demo instance
with `max_connections = 100` fits at most ~8 replicas × 10. Watch
`persistora_db_pool_connections{state="in_use"}` and `persistora_db_pool_acquire_duration_seconds`.
Use PgBouncer in **transaction** mode only if you understand that Persistora sets
transaction-local settings (`SET LOCAL`, `set_config(..., true)`), which is compatible
with transaction pooling; session pooling is not needed.

## Background work across replicas

- **Expiry reaper**: every replica runs it. Each pass claims rows with
  `FOR UPDATE SKIP LOCKED` in tenant-scoped transactions, so replicas never tombstone the
  same memory twice (DB test `expiry_is_immediate_for_reads_and_exactly_once_under_concurrent_reapers`).
  More replicas means more (cheap) polling, not duplicate work.
- **Migrations**: only the migration Job; sqlx holds a PostgreSQL advisory lock while
  migrating, so overlapping Jobs serialize.

## Kubernetes settings for HA

```yaml
replicaCount: 3
podDisruptionBudget: { enabled: true, minAvailable: 2 }
topologySpreadConstraints:
  - { maxSkew: 1, topologyKey: topology.kubernetes.io/zone, whenUnsatisfiable: ScheduleAnyway }
podAntiAffinity: soft          # or hard with enough nodes
config: { shutdownDelaySecs: 10 }
terminationGracePeriodSeconds: 45   # > shutdownDelaySecs + request timeout
```

Rolling updates use `maxUnavailable: 0, maxSurge: 1`. Readiness fails first on SIGTERM so
endpoints are removed before the drain starts.

## Autoscaling

The HPA template exists but is **off by default** and has **not been validated under
load**. CPU is a reasonable first signal (ranking and JSON are CPU-bound in the API tier;
vector search is CPU-bound in PostgreSQL, which the HPA cannot scale). Before enabling:

1. Load-test with your embedding dimension and filter mix.
2. Confirm the database is not the bottleneck (`pg_stat_activity`, CPU, IOPS); adding API
   replicas does not help a saturated database and consumes connections.
3. Set `maxReplicas` from the connection budget above.

## Database scaling levers

- Vertical scaling of the primary (most effective for vector search).
- HNSW indexes exist for 384/768/1024/1536 dimensions; other dimensions use exact scans.
- `hnsw.ef_search` is set per query to `max(candidate_k, 40)`; iterative scans
  (`relaxed_order`) keep filtered recall reasonable (pgvector ≥ 0.8).
- Partitioning, read replicas and per-tenant sharding are roadmap items.
