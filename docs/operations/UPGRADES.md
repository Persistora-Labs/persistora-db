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

1. `helm upgrade` → the `pre-upgrade` hook Job runs `cognivex-server migrate` as the owner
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
helm get values cognivex -n cognivex > previous-values.yaml
helm history cognivex -n cognivex
# 1. Backup / snapshot the database (managed snapshot or pg_dump)
# 2. Read CHANGELOG.md for the target version
helm upgrade cognivex oci://ghcr.io/vsakati6691/charts/cognivex --version <new> \
  -n cognivex -f previous-values.yaml --wait --timeout 15m
kubectl -n cognivex logs job/cognivex-migrate
helm test cognivex -n cognivex
```

## Rollback

```bash
helm rollback cognivex <revision> -n cognivex --wait
```

- Rolls the API tier back; **does not** roll back the schema (no pre-rollback hook).
  Safe as long as the expand/contract policy held for the versions involved.
- If the newer schema is incompatible (a policy violation or a failed contract step),
  restore the database to the pre-upgrade backup, then roll back.

Exercised by the Kind e2e (`scripts/k8s-e2e.sh`; results in DEVELOPMENT_STATUS.md):
install (rev 1) → upgrade (rev 2) → upgrade (rev 3) → `helm rollback` to rev 2 →
`helm test`. **Limitation:** those upgrades change configuration with the same image;
an upgrade from a released 0.1 image with populated data has not been tested yet.

## 0.1.0 → 0.2.0-alpha.1

- New migrations `20261202000003_governance_indexes` and `20261202000004_runtime_privileges`
  (additive; the latter revokes TRUNCATE/DELETE privileges the runtime role never needed).
- New configuration: `COGNIVEX_METRICS_BIND`, `COGNIVEX_AUTH_FAILURES_PER_MINUTE` (default 120),
  `COGNIVEX_CLIENT_IP_HEADER` + `COGNIVEX_TRUSTED_PROXIES` (the header now requires
  trusted proxies), `COGNIVEX_SHUTDOWN_DELAY_SECS`, `COGNIVEX_DB_ACQUIRE_TIMEOUT_MS`,
  `COGNIVEX_DB_CONNECT_RETRY_SECS`, `COGNIVEX_EMBEDDING_MODEL_VERSION`.
- Behavior: a search embedding now **requires** `embedding_model` (400 otherwise); vectors
  from different models/versions/dimensions are never compared.
- New commands: `cognivex-server schema-status [--wait-secs N]`, `prune-audit`.
