# Backup, restore and disaster recovery

All Persistora state is in PostgreSQL: tenants, agents, API-key hashes, memories, the
append-only version history and the audit log. The API pods are stateless. Backups are
therefore PostgreSQL backups; Persistora adds no backup tooling of its own.

**No zero-data-loss claim is made.** Your RPO/RTO are those of the PostgreSQL setup you
run and have **tested**. Nothing on this page has been exercised by Persistora CI except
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

Provider figures are the providers' published characteristics, not Persistora measurements.

## Logical backup and restore (any mode)

**Which role backs up.** Every table with tenant data uses `FORCE ROW LEVEL SECURITY`,
which applies to the table owner as well, and neither `cognivex_owner` nor the runtime
role has `BYPASSRLS` (by design). `pg_dump` disables row security for a dump and
therefore **refuses** to dump those tables as either role; with `--enable-row-security`
it would silently dump **no tenant rows**. Earlier versions of this page said to dump as
the owner role; that was wrong. Use the dedicated read-only backup role:

```bash
# Once, as a superuser / the managed service's admin role:
psql -v ON_ERROR_STOP=1 -v backup_pw="$BACKUP_PW" -d cognivex -f deploy/sql/backup-role.sql

# Backup (one consistent snapshot; read-only, BYPASSRLS, member of pg_read_all_data)
pg_dump -Fc -h "$DB_HOST" -U cognivex_backup -d cognivex -f persistora-$(date -u +%Y%m%dT%H%MZ).dump
```

Run `pg_dump` from a client whose major version is at least the server's (for example
inside the database container). Restore into a **new** cluster or database, as a
superuser (or the managed service's admin role): `COPY` into FORCE-RLS tables is refused
for roles subject to RLS, and the dump recreates ownership and grants.

```bash
# Target: an empty database named cognivex with the Persistora roles
createdb cognivex
psql -v ON_ERROR_STOP=1 -v owner_pw="$OWNER_PW" -v app_pw="$APP_PW" -d cognivex -f deploy/sql/roles.sql
pg_restore -U postgres -d cognivex --exit-on-error persistora-....dump
# Change feed (v0.4+): positions are transaction ids of the SOURCE cluster. Empty the
# feed so consumers resynchronise (old cursors then get 410 cursor_expired; docs/EVENTS.md).
psql -U postgres -d cognivex -c "TRUNCATE memory_events, memory_event_horizons"
```

Physical backups, PITR, replicas and `pg_upgrade` keep transaction ids, so the change
feed needs no step there.

**Verified** by `scripts/release-drills.sh` (CI job `release-drills`, drill 5): populated
database (upgraded from v0.2), dump with `cognivex_backup`, restore into a fresh
PostgreSQL 18 + pgvector cluster, then row counts and MD5 checksums of all eight tables
(tenants, agents, API keys, memories, versions, relations, audit, migrations) are equal,
`FORCE ROW LEVEL SECURITY` is still set, `schema-status` passes for the runtime role and
every memory, history and visibility rule is re-verified through the API. Timings from
that run are in DEVELOPMENT_STATUS.md (tiny data set; not a capacity statement).

Then validate before switching traffic:

```bash
PERSISTORA_DATABASE_URL="$RESTORE_RUNTIME_URL" persistora-server schema-status   # exit 0, JSON
psql "$RESTORE_OWNER_URL" -c "SELECT count(*) FROM _sqlx_migrations WHERE success"
# Spot-check through the API with an existing agent key: GET /v1/memories/<id>
```

Row-level security, the audit trigger and `FORCE ROW LEVEL SECURITY` are part of the
schema and restored with it. Verify with `\d+ memories` and `SELECT relforcerowsecurity
FROM pg_class WHERE relname = 'memories'`.

## Point-in-time recovery (operator error, bad deploy)

1. Stop writes: scale the Deployment to 0 (`kubectl scale deploy/persistora-db --replicas=0`).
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
