# Upgrades and rollback

## Versioning

Semantic versioning. Pre-releases (`-alpha.N`, `-beta.N`, `-rc.N`) may change APIs and
configuration; read CHANGELOG.md before upgrading. The image version and chart
`appVersion` are the same.

## Schema migration policy (expand / contract)

- Migrations are **additive within a minor series**: new tables, nullable columns,
  indexes, new policies. A server version N must run correctly on schema N+1 (so a
  rollback of the API tier never needs a schema rollback).
- Destructive changes (drop/rename column, tighten constraints) happen in two releases:
  release N stops using the column (expand), release N+1 removes it (contract).
- Migrations are forward-only; there are no down migrations. Recovery from a bad
  migration is restore-from-backup (BACKUP_RESTORE.md), which is why the procedure below
  takes a backup first.
- Readiness requires the exact schema the binary embeds: every expected migration
  applied, none failed, and each applied migration's **checksum** equal to the embedded
  one (an edited migration file reports `modified` and the pod stays unready).
- Newer migrations (applied by a newer release during a rolling upgrade or rollback)
  are tolerated only because of the expand/contract rule. A migration that breaks
  older binaries must say so explicitly: name it `NNNN_breaking_<what>.sql`. Binaries
  that predate it then report `incompatible` and fail readiness, so a rollback of the
  API tier past a breaking migration cannot silently serve on an incompatible schema —
  restore the pre-upgrade backup instead. No breaking migration exists today.
- Large index builds: migrations use plain `CREATE INDEX` (sqlx runs each migration in a
  transaction). For big tables, pre-create the index with `CREATE INDEX CONCURRENTLY`
  under the same name during low traffic; the migration's `IF NOT EXISTS` then no-ops.

## How the chart applies upgrades

1. `helm upgrade` → the `pre-upgrade` hook Job runs `persistora-server migrate` as the owner
   role (advisory lock; already-applied migrations skipped). If it fails, Helm stops: the
   old pods keep serving the old version.
2. The Deployment rolls (`maxUnavailable: 0`). New pods wait in `wait-for-schema` until
   every migration they expect is applied, then pass `/ready` (database + schema).
3. Old pods receive SIGTERM: readiness fails, `shutdownDelaySecs`, drain, exit.

GitOps (`migration.mode: job`): the Job is named per revision; order it before the
Deployment with your tool (Argo CD sync waves: `argocd.argoproj.io/sync-wave: "-1"` and
`argocd.argoproj.io/hook: Sync` via `migration.annotations`). The init container protects
you if ordering is not enforced.

## Procedure

```bash
helm get values persistora -n persistora > previous-values.yaml
helm history persistora -n persistora
# 1. Backup / snapshot the database (managed snapshot or pg_dump)
# 2. Read CHANGELOG.md for the target version
helm upgrade persistora-db oci://ghcr.io/persistora-labs/charts/persistora-db --version <new> \
  -n persistora -f previous-values.yaml --wait --timeout 15m
kubectl -n persistora logs job/persistora-db-migrate
helm test persistora-db -n persistora
```

## Rollback

```bash
helm rollback persistora <revision> -n persistora --wait
```

- Rolls the API tier back; **does not** roll back the schema (no pre-rollback hook).
  Safe as long as the expand/contract policy held for the versions involved.
- If the newer schema is incompatible (a policy violation or a failed contract step),
  restore the database to the pre-upgrade backup, then roll back.

## What is tested, and what is not

Four different operations are often all called "upgrade" or "rollback". The evidence
differs for each (run ids in DEVELOPMENT_STATUS.md):

| Operation | Evidence | Limits |
|---|---|---|
| Configuration change, same image (`helm upgrade` with new values, `helm rollback`) | Kind e2e (`scripts/k8s-e2e.sh`): install (rev 1), two upgrades, `helm rollback` to rev 2, `helm test` | One image; no schema change |
| Older binary to newer binary on populated data | Release drill 1: the v0.2 binary (`de75741`) migrates and is populated through its API. The current binary then migrates it (4 → all migrations) and re-verifies every memory, history and visibility rule. v0.3+ features then run on the old data | One source version (v0.2). No other release was ever tagged, so there is no other published older version to start from |
| API-tier rollback on the newer schema | Release drill 2: v0.2 and the current binary serve one database at once. Drill 5: the v0.2 binary alone serves the current schema holding every current surface, stays ready and serves its data; the current binary then serves every surface unchanged | v0.2 cannot use or change newer surfaces (facts, snapshots, branches …). Writes it makes to memories with facts keep the fact (trigger), but it cannot set or clear one (0.2 → 0.3 notes below) |
| Database recovery from a backup | Release drill 5 (BACKUP_RESTORE.md) | Logical backup only. PITR, physical backups and managed snapshots are not exercised |

No migration was added between the release candidate `168b6ce` and `main` at
`f1bbe51`, so an API-tier rollback between those two builds runs on an identical schema.
Readiness compares the applied migrations with the embedded ones. Unit tests in
`persistora-storage` (`missing_failed_and_edited_migrations_are_not_ready`,
`newer_additive_migrations_are_tolerated_breaking_ones_are_not`) cover the cases:
- missing, failed and edited (`modified`) migrations make readiness fail;
- newer additive migrations are tolerated;
- a newer migration named `_breaking_` makes older binaries report `incompatible`.

Those tests evaluate the comparison only. No database test edits a checksum, and no
breaking migration exists.

## 0.1.0 → 0.2.0-alpha.1

- New migrations `20261202000003_governance_indexes` and `20261202000004_runtime_privileges`
  (additive; the latter revokes TRUNCATE/DELETE privileges the runtime role never needed).
- New configuration: `PERSISTORA_METRICS_BIND`, `PERSISTORA_AUTH_FAILURES_PER_MINUTE` (default 120),
  `PERSISTORA_CLIENT_IP_HEADER` + `PERSISTORA_TRUSTED_PROXIES` (the header now requires
  trusted proxies), `PERSISTORA_SHUTDOWN_DELAY_SECS`, `PERSISTORA_DB_ACQUIRE_TIMEOUT_MS`,
  `PERSISTORA_DB_CONNECT_RETRY_SECS`, `PERSISTORA_EMBEDDING_MODEL_VERSION`.
- Behavior: a search embedding now **requires** `embedding_model` (400 otherwise); vectors
  from different models/versions/dimensions are never compared.
- New commands: `persistora-server schema-status [--wait-secs N]`, `prune-audit`.

## 0.2.0-alpha.1 → 0.3.0-alpha.1

- Migrations: `20261203000001_memory_intelligence` (fact columns, `memory_relations`) and
  `20261204000001_version_fact_guard` (trigger + repair, see below). Both are additive:
  v0.2 pods stay **ready** against the new schema (expand/contract), so a normal rolling
  update works.
- **Mixed-version window.** While v0.2 and v0.3 pods serve together, a v0.2 pod that
  edits a memory carrying a structured fact used to record a version *without* the fact
  (its SQL predates the columns). The `version_fact_guard` trigger now copies the fact
  from the memory row into every new version written without one, and the migration
  repairs current versions written that way before it ran. Versions written by v0.2 in
  a window *between* `20261203000001` and `20261204000001` that were superseded again
  before the repair cannot be reconstructed; apply both migrations together (a v0.3
  binary always does) to avoid that window.
- A v0.2 pod cannot *set or clear* facts: an edit of the content by a v0.2 pod keeps the
  memory's existing fact unchanged, which may then describe the previous content. Keep
  the mixed window short (one rollout); re-check facts on memories edited during it with
  `POST /v1/memories/conflicts`.
- New behavior: `PATCH` of a superseded memory's validity past its successor's
  `valid_from` returns `409 superseded_validity`.

**Verified** with real binaries in CI (`scripts/release-drills.sh`, drills 1–2): the v0.2
binary (`de75741`) migrates and is populated through its API (150 memories, updates,
soft deletes, private and tenant visibility, three agents); the v0.3 binary migrates the
populated database, every memory, version history and visibility rule is unchanged,
facts/conflicts/supersession/context work on the old data; then the v0.2 binary is
started again next to v0.3 on the same database, stays ready, and its edits keep the
fact in every version.
