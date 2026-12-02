# Backup, restore and disaster recovery

All Cognivex state is in PostgreSQL: tenants, agents, API-key hashes, memories, the
append-only version history and the audit log. The API pods are stateless. Backups are
therefore PostgreSQL backups; Cognivex adds no backup tooling of its own.

**No zero-data-loss claim is made.** Your RPO/RTO are those of the PostgreSQL setup you
run and have **tested**. Nothing on this page has been exercised by Cognivex CI except
where marked.

## What to protect

| Data | Where | Notes |
|---|---|---|
| Everything durable | the `cognivex` database | One logical unit; restore it as a whole |
| Roles and grants | cluster globals | `pg_dumpall --globals-only` or re-run `deploy/sql/roles.sql` |
| Secrets (DB passwords, admin token, CA) | your secret manager | Not in the database; back them up separately |
| Embedding model identity | memory rows (`embedding_model`, `_version`, `_dim`) | Restores keep vectors comparable only with the same model |

## Strategies

| Strategy | Typical RPO | Typical RTO | When |
|---|---|---|---|
| Managed PITR (RDS/Aurora automated backups, Cloud SQL PITR) | ≈ 5 min (RDS) / seconds (Aurora) per provider docs | minutes–hours, size-dependent | Mode B (external) — recommended |
| CloudNativePG WAL archiving + base backups (Barman to S3/GCS/Azure) | seconds–minutes (archive_timeout) | minutes–hours | Mode A1 (CNPG) |
| Synchronous replica (CNPG `minSyncReplicas: 1`, Aurora storage) | 0 for committed transactions on node loss* | failover time | HA, not a backup |
| `pg_dump -Fc` nightly | up to 24 h | size-dependent | Small installs, migrations between environments |

\* Synchronous replication protects against losing one node, not against operator error,
bad migrations or corruption that replicates. Keep PITR in addition.

Provider figures are the providers' published characteristics, not Cognivex measurements.

## Logical backup and restore (any mode)

```bash
# Backup (consistent snapshot; run as the owner role or a superuser)
pg_dump -Fc --no-owner -d "$OWNER_URL" -f cognivex-$(date -u +%Y%m%dT%H%MZ).dump

# Restore into a NEW, empty database
createdb -O cognivex_owner cognivex_restore
psql -d cognivex_restore -c 'CREATE EXTENSION IF NOT EXISTS vector'
#   roles must exist (deploy/sql/roles.sql with the restore database name)
pg_restore --no-owner --role=cognivex_owner -d "$RESTORE_OWNER_URL" cognivex-....dump
# Re-apply grants the runtime role needs (default privileges are not in the dump)
psql -d cognivex_restore -f deploy/sql/roles.sql   # or the GRANT statements in it
```

Then validate before switching traffic:

```bash
COGNIVEX_DATABASE_URL="$RESTORE_RUNTIME_URL" cognivex-server schema-status   # exit 0, JSON
psql "$RESTORE_OWNER_URL" -c "SELECT count(*) FROM _sqlx_migrations WHERE success"
# Spot-check through the API with an existing agent key: GET /v1/memories/<id>
```

Row-level security, the audit trigger and `FORCE ROW LEVEL SECURITY` are part of the
schema and restored with it. Verify with `\d+ memories` and `SELECT relforcerowsecurity
FROM pg_class WHERE relname = 'memories'`.

## Point-in-time recovery (operator error, bad deploy)

1. Stop writes: scale the Deployment to 0 (`kubectl scale deploy/cognivex --replicas=0`).
2. Restore the database to a timestamp before the incident **into a new instance**
   (RDS "Restore to point in time", CNPG `bootstrap.recovery` with `recoveryTarget`).
3. Point the release at it (`database.existingSecret` / host), `helm upgrade`.
4. The migration hook runs (no-op if the schema matches); pods become ready.
5. Keep the old instance until the restore is verified.

Writes after the recovery target are lost by definition; the audit log of the old
instance tells you what they were.

## Disaster recovery checklist

- [ ] Backups run, are encrypted, and are copied to another region/account.
- [ ] A restore has been performed into an isolated environment within the last quarter,
      timed (actual RTO) and validated with `schema-status` + API spot checks.
- [ ] Secrets are recoverable independently of the cluster.
- [ ] The image digest and chart version of the running release are recorded
      (`helm get values`, `helm history`); both are pullable from GHCR.
- [ ] Runbook owner and escalation path documented.

## Kubernetes specifics

- `helm uninstall` never deletes the database or its volumes (verified in the Kind e2e:
  uninstall, re-install, data still readable). Deleting a namespace that holds the demo
  StatefulSet **does** delete its PVC unless the StorageClass retains volumes.
- The demo StatefulSet has no backups. Do not keep data you need in it.
