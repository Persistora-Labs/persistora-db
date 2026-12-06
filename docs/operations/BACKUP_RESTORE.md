# Backup, restore and disaster recovery

All Persistora state is in PostgreSQL: tenants, agents, API-key hashes, OIDC bindings,
memories with their versions, facts, relations, segments and embeddings, the audit log,
the change feed, lifecycle policies, snapshots and branches. The API pods are stateless. Backups are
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

A JSONL export (`persistora memory export`, [IMPORT_EXPORT.md](../IMPORT_EXPORT.md)) is
**not** a backup. It holds only the memories the exporting agent can read now, without
ids, history, agents, keys, audit, relations, snapshots or branches.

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
for roles subject to RLS, and the dump recreates ownership and grants. Keep dumps
encrypted and out of CI artifacts and tickets: they contain every tenant's memory content.

**Restore procedure** (the one procedure; RUNBOOK.md links here):

```bash
# 1. Stop writers to the source if you are moving, not recovering (scale the API to 0).
# 2. A NEW, empty target: a fresh cluster (or a new database), with the Persistora roles.
#    Never restore over a database that holds data you may still need.
createdb cognivex
psql -v ON_ERROR_STOP=1 -v owner_pw="$OWNER_PW" -v app_pw="$APP_PW" -d cognivex -f deploy/sql/roles.sql
# 3. Restore as a superuser (or the managed service's admin role).
pg_restore -U postgres -d cognivex --exit-on-error persistora-....dump
# 4. Change feed (logical restores only): empty it and expire every pre-restore cursor.
psql -U postgres -v ON_ERROR_STOP=1 -d cognivex -f deploy/sql/reset-event-feed.sql
```

`roles.sql` grants `CONNECT` on a database named `cognivex`; for another name, adjust
that grant. The dump recreates every table, ownership (`cognivex_owner`), grants,
row-level security and its policies, constraints, indexes, triggers and sequence
positions. Physical backups, PITR, replicas and `pg_upgrade` keep transaction ids, so
the change feed needs no step there.

**Change-feed cursors after a logical restore.** Feed positions are transaction ids of
the cluster that wrote them, and a logical restore does not keep them.
`reset-event-feed.sql` empties the feed and records a horizon at the reset for every
tenant. Any cursor below it gets 410 `cursor_expired`, which covers the usual case and a
restore into another database of the same cluster. The exception is a cursor whose
transaction id is above the target's counter at the reset, which happens when the source
had used more transaction ids than the target. That cursor is refused as foreign only
until the target has used that many; after that it is accepted silently. **Resynchronise
every consumer after a logical restore** (`after=now` plus a listing; docs/EVENTS.md)
instead of relying on the 410 alone. Emptying the feed without the horizon (the step
documented before) has the same gap for every cursor once the target's counter passes
it; the release drill reproduces that.

**Verify before switching traffic:**

```bash
PERSISTORA_DATABASE_URL="$RESTORE_RUNTIME_URL" persistora-server schema-status   # exit 0, "ready": true
psql -U postgres -d cognivex -c "SELECT relname FROM pg_class WHERE relnamespace = 'public'::regnamespace AND relkind = 'r' AND relrowsecurity AND NOT relforcerowsecurity"   # no rows
psql -U postgres -d cognivex -c "SELECT rolname, rolsuper, rolbypassrls FROM pg_roles WHERE rolname LIKE 'cognivex%'"   # only cognivex_backup may have BYPASSRLS
```

Then compare row counts of every table with the source (taken while writes were
stopped), start one API replica against the restored database, check a few known
memories, an agent key, a revoked key (401) and a private memory read by another agent
(404), and only then route traffic. `scripts/release-drills.sh` (drill 5) is a worked
example of each check, including a per-table checksum.

**Verified** by `scripts/release-drills.sh` (CI job `release-drills`, drill 5):
- The source is the upgraded and populated drill database. Every current durable
  surface is seeded through the API:
  - agents and the key lifecycle (overlapping and revoking rotations, a disabled agent);
  - active and revoked OIDC bindings;
  - facts, supersession, relations, segments and embeddings, history and soft deletes;
  - lifecycle policies, snapshots, and a branch with pending and merged changes;
  - two tenants.
- The backup role reads every tenant, and `UPDATE`, `DELETE`, `INSERT` and `CREATE` are
  refused for it.
- The dump is restored into a fresh PostgreSQL 18 + pgvector cluster. Before any API
  traffic, two things are compared and must be equal:
  - every table of a schema inventory, by count and a checksum of all rows (no table
    list is hard-coded);
  - every schema object: owners, grants, RLS, policies, constraints, indexes, triggers,
    functions, sequence positions and extensions.
- The change-feed gap above is reproduced, then the reset script is applied. Consumers
  resynchronise by listing and by SSE.
- Every recorded API view and the access rules are re-verified on the restored data:
  credentials, private memories, snapshots, branches and tenant isolation.

Timings and sizes are in DEVELOPMENT_STATUS.md. The data set is small; the timings are
not a capacity or RTO statement.

## Compose pilot stack

The stack started by `scripts/quickstart.sh` ([QUICKSTART.md](../QUICKSTART.md)) is the
supported pilot path ([PILOT_READINESS.md](../PILOT_READINESS.md)). Its `pgdata` volume
is not a backup. Run these from the checkout that holds `.env`, on a single-user machine
(the backup password is visible to `ps` inside the PostgreSQL container while psql
starts). `scripts/drills/compose-backup.sh` runs the same commands in CI (job
`quickstart`) and checks every result.

```bash
# Once: the read-only backup role. Keep its password with the stack's other secrets.
read -rs BACKUP_PW && export BACKUP_PW          # paste a generated password, Enter
docker compose exec -T -e BACKUP_PW postgres \
  sh -c 'psql -q -U postgres -d cognivex -v ON_ERROR_STOP=1 -v backup_pw="$BACKUP_PW"' \
  < deploy/sql/backup-role.sql

# Each backup: one consistent snapshot; the API keeps serving.
mkdir -p backups && chmod 700 backups
PGPASSWORD=$BACKUP_PW docker compose exec -T -e PGPASSWORD postgres \
  pg_dump -h 127.0.0.1 -U cognivex_backup -d cognivex -Fc \
  > backups/persistora-$(date -u +%Y%m%dT%H%MZ).dump
```

**Check that a backup restores** (into a disposable database of the same cluster; the
pilot database is not touched):

```bash
DUMP=backups/persistora-....dump
docker compose exec -T postgres createdb -U postgres persistora_restore_check
docker compose cp "$DUMP" postgres:/tmp/restore-check.dump
docker compose exec -T postgres pg_restore -U postgres -d persistora_restore_check --exit-on-error /tmp/restore-check.dump
docker compose exec -T postgres rm -f /tmp/restore-check.dump
docker compose exec -T postgres psql -q -U postgres -d persistora_restore_check -v ON_ERROR_STOP=1 < deploy/sql/reset-event-feed.sql
PERSISTORA_DATABASE_URL="postgres://cognivex:$(sed -n 's/^PERSISTORA_DB_PASSWORD=//p' .env)@postgres:5432/persistora_restore_check" \
  docker compose exec -T -e PERSISTORA_DATABASE_URL persistora persistora-server schema-status   # "ready":true
docker compose exec -T postgres dropdb -U postgres persistora_restore_check
```

The CI drill also compares every table (row count and a checksum of all rows) and every
schema object of the restored database with the source, taken with the API stopped. The
commands above check only that the dump restores and that the server accepts the schema.

**Recover the stack from a backup** (**not executed in CI**; the steps are those of
[the one restore procedure](#logical-backup-and-restore-any-mode), which release drill 5
runs on the same pinned image):

1. `docker compose down` stops the stack and keeps its volume. Never add `-v` here.
2. `docker compose -p persistora-recovered up -d --wait postgres` starts PostgreSQL in a
   new, empty volume. The compose file fixes the project name to `persistora`, so a new
   directory alone would reuse the old volume; `-p` gives a new one. `init-db.sh` creates
   the roles from `.env` (step 2 of the procedure).
3. Copy the dump in and `pg_restore` it as `postgres` into `cognivex`, as in the restore
   check above but with `-p persistora-recovered` and `-d cognivex`; then run
   `reset-event-feed.sql` on it.
4. `docker compose -p persistora-recovered up -d --wait`, then verify (`schema-status`,
   a known memory, a revoked key, a private memory) before anyone uses it. Pass the same
   `-p` to every later `docker compose` command.

**Retention and cleanup are yours.** Nothing rotates or deletes dumps. A dump holds every
tenant's memory content: keep it encrypted and outside the checkout, delete old ones
(for example `find backups -name 'persistora-*.dump' -mtime +14 -delete`), and delete all
of them when the pilot ends. `docker compose down -v` does not delete them.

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
