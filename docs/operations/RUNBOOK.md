# Operations Runbook

Persistora is **not** declared production-ready. Kubernetes specifics:
[deployment/KUBERNETES.md](../deployment/KUBERNETES.md); see also
[BACKUP_RESTORE](BACKUP_RESTORE.md), [SCALING](SCALING.md), [UPGRADES](UPGRADES.md),
[TROUBLESHOOTING](TROUBLESHOOTING.md). This runbook describes how the
implemented system is meant to be operated. What CI exercises, and what it does not, is
listed in §9; anything not listed there is untested.

## 1. Configuration

Empty values are treated as unset. Server binary: `persistora-server serve`.

| Variable | Default | Notes |
|---|---|---|
| `PERSISTORA_DATABASE_URL` | — (required) | `serve`: the DML-only runtime role (`cognivex`); `migrate`: the owner role (`cognivex_owner`). Never a superuser or `BYPASSRLS` role |
| `PERSISTORA_DB_MAX_CONNECTIONS` | 20 | sqlx pool size (per replica) |
| `PERSISTORA_DB_ACQUIRE_TIMEOUT_MS` | 5000 | Wait for a pooled connection |
| `PERSISTORA_HNSW_EF_SEARCH` | 100 | pgvector `hnsw.ef_search` floor for vector search (1–1000); recall vs. CPU |
| `PERSISTORA_EXACT_SEARCH_MAX_ROWS` | 2000 | Adaptive retrieval: exact vector search when the caller's readable candidates are at most this many (0 = always the HNSW index); see QUERY_ENGINE.md §5 |
| `PERSISTORA_DB_CONNECT_RETRY_SECS` | 0 | Keep retrying the initial connection this long (containers starting before the database) |
| `PERSISTORA_BIND` | `127.0.0.1:8080` | Use `0.0.0.0:8080` in containers |
| `PERSISTORA_ADMIN_TOKEN` | unset | ≥32 chars; unset disables `/v1/admin/*` (404) |
| `PERSISTORA_METRICS_TOKEN` | unset | ≥16 chars; unset leaves `/metrics` open |
| `PERSISTORA_METRICS_BIND` | unset | e.g. `0.0.0.0:9090`: serve `/metrics` (+ `/health`, `/ready`) there and not on the API port |
| `PERSISTORA_AUTH_FAILURES_PER_MINUTE` | 120 | Pre-auth limiter per client IP per replica; 0 disables |
| `PERSISTORA_CLIENT_IP_HEADER` | unset | Proxy header with the client IP, e.g. `x-forwarded-for`; honored only from `PERSISTORA_TRUSTED_PROXIES` (required with it) |
| `PERSISTORA_TRUSTED_PROXIES` | unset | Comma-separated CIDRs/addresses of the proxies allowed to set the header |
| `PERSISTORA_SHUTDOWN_DELAY_SECS` | 0 | Readiness fails this long before draining on SIGTERM |
| `PERSISTORA_EMBEDDING_PROVIDER` | `none` | `none` · `hash` · `openai` |
| `PERSISTORA_EMBEDDING_DIM` | 384 (`hash`) | `hash`: output size; `openai`: enforced if set |
| `PERSISTORA_EMBEDDING_URL` / `_MODEL` / `_API_KEY` | unset | For `openai` (any OpenAI-compatible `/embeddings`) |
| `PERSISTORA_EMBEDDING_MODEL_VERSION` | unset | Recorded with every server-made embedding; part of the embedding space |
| `PERSISTORA_WORKING_MEMORY_TTL_SECS` | 86400 | Default TTL for `working` memories |
| `PERSISTORA_REAPER_INTERVAL_SECS` | 30 | Expiry reaper period (batches of 500) |
| `PERSISTORA_REQUEST_TIMEOUT_MS` | 30000 | Whole-request deadline → 503 |
| `PERSISTORA_MAX_BODY_BYTES` | 1048576 | → 413 |
| `PERSISTORA_MAX_BATCH_ITEMS` | 500 | Items per `POST /v1/memories/batch` (1..1000) |
| `PERSISTORA_MAX_BATCH_BODY_BYTES` | 16777216 | Body limit of the batch route only → 413 |
| `PERSISTORA_AUTO_MIGRATE` | true | Apply migrations at startup |
| `PERSISTORA_AUDIT_READS` | true | Audit get/search/versions |
| `PERSISTORA_READ_AUDIT_ASYNC_COMMIT` | false | Opt-in. Read transactions (get, search, versions, context, conflicts) commit without waiting for the WAL flush (`SET LOCAL synchronous_commit = off`). Reads stay audited and each audit row is still atomic with its read, but a PostgreSQL crash (not an app crash) may lose the read-audit rows of roughly the last 3 × `wal_writer_delay` (600 ms by default). Writes and their audit rows always commit synchronously. Leave off where read audit must survive a database crash |
| `PERSISTORA_LOG_FORMAT` | `text` | `json` for log shippers |
| `PERSISTORA_LOG` | `info` | tracing filter, e.g. `persistora=debug,info` |
| `PERSISTORA_TLS_CERT` / `PERSISTORA_TLS_KEY` | unset | Requires `--features tls` (enabled in the image). HTTPS serving is exercised end to end by the release drills (drill 4: trusted CA accepted; no CA, wrong CA, host-name mismatch and plaintext refused) |

Per-agent settings (`rate_limit_per_minute`, `query_timeout_ms`, capped at 30 s by the
server) are set when the agent is created and changed with `PATCH /v1/agents/{id}`.

Other commands: `persistora-server migrate`, `schema-status [--wait-secs N]`,
`create-tenant`, `prune-audit --older-than-days N [--batch N]` (owner role),
`openapi`.

## 2. Deploy

- Compose: see [QUICKSTART.md](../QUICKSTART.md). The image runs as UID 10001.
- Bare metal / VM: run `persistora-server serve` under a supervisor (systemd) with the
  environment above; put a TLS-terminating reverse proxy (with request-rate limits) in front.
- Probes: liveness `GET /health`, readiness `GET /ready`.
- Shutdown: SIGTERM/Ctrl-C triggers graceful shutdown: `/ready` fails at once (`/health`
  stays 200), requests are still served for `PERSISTORA_SHUTDOWN_DELAY_SECS`, then
  in-flight requests finish, the reaper stops and the log says "shut down cleanly".
  Behind a load balancer, set the delay longer than its health-check interval.
- Bootstrap without the admin API: `persistora-server create-tenant --name acme` (uses
  `PERSISTORA_DATABASE_URL`; prints the admin key once).

## 3. Migrations

Embedded in the binary (`migrations/`), tracked in `_sqlx_migrations`. Run with
`PERSISTORA_AUTO_MIGRATE=true` or `persistora-server migrate` before rolling out a new version.
Migrations are forward-only; take a backup first. `/ready` fails if migrations are missing.
The migration creates the `vector` extension if absent — that needs a role allowed to
create it, so pre-create it as a superuser (Compose's `init-db.sh` does).

## 4. Backup and restore

Persistora has no backup tooling of its own; use PostgreSQL's. The one procedure is
[BACKUP_RESTORE.md](BACKUP_RESTORE.md): back up as the dedicated read-only
`cognivex_backup` role, restore into a **new** database as a superuser (or the managed
service's admin role), reset the change feed with `deploy/sql/reset-event-feed.sql`, and
verify before switching traffic. Neither the runtime role nor the owner role can back up
or restore (FORCE ROW LEVEL SECURITY); earlier versions of this page restored as the
runtime role, which does not work.

For point-in-time recovery use WAL archiving (`archive_mode`, `archive_command`) or a tool
such as pgBackRest/WAL-G, or your managed provider's PITR; Persistora CI does not exercise
those. HNSW indexes are rebuilt on restore and can take a while on large tables. A JSONL
export (`persistora memory export`, [IMPORT_EXPORT.md](../IMPORT_EXPORT.md)) is not a
database backup: it holds the caller's readable current memories only, without ids,
version history, agents, keys, audit, relations, snapshots or branches.

## 5. Data deletion policy

| Action | Effect |
|---|---|
| `DELETE /v1/memories/{id}` | Soft delete: hidden from reads/search; tombstone version (`change_kind=delete`); history retained and visible to `as_of` / `versions` |
| `DELETE …?purge=true` (admin) | Hard delete of the memory and **all** versions in one transaction |
| Expiry (`expires_at`, working-memory TTL) | Invisible at `expires_at`; reaper writes an `expire` tombstone; history retained |
| Audit events | Never deleted by the API; contain ids/counts, not content |

For "right to be forgotten" requests: purge every memory for the subject (e.g. search by
`user_id` as an admin and purge each id), then account for backups and WAL archives, which
still contain the data until rotated.

## 6. Monitoring

`GET /metrics` (Prometheus):

| Metric | Watch for |
|---|---|
| `persistora_http_requests_total{method,route,status}` | 5xx rate, 429 rate |
| `persistora_http_request_duration_seconds` | p95/p99 by route |
| `persistora_auth_failures_total{reason}` | spikes (credential stuffing, misconfigured clients) |
| `persistora_rate_limited_total` | agents hitting limits |
| `persistora_memory_writes_total{op,status}` | write errors |
| `persistora_search_results{mode}` | empty-result trends |
| `persistora_memories_expired_total` | reaper progress |
| `persistora_db_pool_connections{state}` | pool exhaustion |
| `persistora_schema_ready`, `persistora_pgvector_supported` | 0 = not ready: schema mismatch, or pgvector older than 0.8.0 (updated by each `/ready` check) |

Also monitor PostgreSQL itself (connections, replication lag, disk, autovacuum on
`memories`/`memory_versions`).

## 7. Common tasks

Use the API (audited) rather than SQL. With a tenant-admin key:

```bash
# Rotate a key with overlap (old key keeps working until revoked)
curl -X POST $URL/v1/agents/$AGENT/keys -H "Authorization: Bearer $ADMIN_KEY" -H 'Content-Type: application/json' -d '{"revoke_existing": false}'
# Revoke a key (effective on the next request, every replica)
curl -X DELETE $URL/v1/agents/$AGENT/keys/$KEY_ID -H "Authorization: Bearer $ADMIN_KEY"
# Disable an agent / change its limits
curl -X PATCH $URL/v1/agents/$AGENT -H "Authorization: Bearer $ADMIN_KEY" -H 'Content-Type: application/json' -d '{"disabled": true}'
curl -X PATCH $URL/v1/agents/$AGENT -H "Authorization: Bearer $ADMIN_KEY" -H 'Content-Type: application/json' -d '{"rate_limit_per_minute": 1200, "query_timeout_ms": 10000}'
# Audit retention (owner role; records an audit.prune event)
PERSISTORA_DATABASE_URL=$OWNER_URL persistora-server prune-audit --older-than-days 365
```

Break-glass only (no audit event is written by SQL):

```sql
UPDATE api_keys SET revoked_at = now() WHERE key_prefix = 'cvx_1a2b3c4d';
```

Run these as the application role (identity tables are not under RLS) or an operator role.

After a bulk import (thousands of memories in minutes), run `ANALYZE memories` as the owner
role, or wait for autovacuum to do it. Until the statistics are current, the planner may
choose a different plan than the HNSW index scan. In two CI smoke runs on the same data,
`approximate` search took 18.5 ms p50 (recall 1.0, an exact-scan profile) when measured
right after the load, and 5.6 ms (recall 0.39, the index profile) after ANALYZE and a
warm-up (docs/BENCHMARKS.md §5, runs 47010965927 and 47013000215; no plan was captured,
so the cause is inferred).

## 8. Troubleshooting

| Symptom | Likely cause |
|---|---|
| `/ready` 503 | DB unreachable, migrations not applied, an applied migration was edited (`modified`), a newer migration is marked breaking (`incompatible`), or pgvector is older than 0.8.0 (`pgvector.status` is `unsupported`, `missing`, `malformed` or `setting_missing`, with a `remedy`); run `persistora-server schema-status` |
| Server exits with `refusing to start: the database role is a superuser or has BYPASSRLS` | Connect as a `NOSUPERUSER NOBYPASSRLS` role (see QUICKSTART) |
| All memory queries return nothing | `cognivex.tenant_id` not set (code bug) or rows belong to another tenant |
| 504 `query_timeout` | Agent `query_timeout_ms` too low, or `as_of` search over large history |
| 502 `embedding_provider_error` | `openai` provider URL/model/key wrong or provider down |
| Vector search returns few results with filters | pgvector < 0.8 (no iterative scan) or very selective filter — see QUERY_ENGINE.md |
| 429 with many replicas | Limits are per process; lower per-agent limit accordingly |

## 9. What is exercised in CI

Executed evidence and run ids are in DEVELOPMENT_STATUS.md. Everything else on this page
is a description of intended operation, not tested.

| Procedure | Where | Covers |
|---|---|---|
| Compose install from a clean checkout | CI `quickstart` | generated secrets (no defaults, `.env` mode 600), build labelled with the commit, migrations by the one-shot service before the API starts, API and Studio ready, the live demo (two agents, a fact conflict, an admin supersession, a restart) |
| Compose failures | CI `quickstart`, `scripts/drills/compose-ops.sh` | pinned PostgreSQL/pgvector, role attributes, no secret in container logs; API SIGKILL; PostgreSQL stopped (`/ready` 503, `/health` 200, writes refused with a 5xx, recovery without an API restart, idempotent retry creates once); PostgreSQL SIGKILL (crash recovery keeps acknowledged writes); graceful stop |
| Compose backup, restore check, pilot exit | CI `quickstart`, `scripts/drills/compose-backup.sh` | the commands of BACKUP_RESTORE.md "Compose pilot stack": backup role (reads every tenant, cannot write), `pg_dump` inside the container, restore into a disposable database compared table by table and object by object, change-feed reset, `schema-status` as the runtime role, cleanup; a revoked key and a disabled agent get 401, the last admin cannot lock itself out (409). Full recovery into a new volume is not run |
| Logical backup and restore | CI `release-drills`, drill 5 | every table and the schema objects compared after a restore into a fresh cluster; change-feed reset; API re-verification of every current surface and its access rules |
| Graceful drain and API crash | CI `release-drills`, drill 5 | readiness fails during the shutdown delay while requests are served; a batch sent before SIGTERM commits; SIGKILL loses no acknowledged write |
| Upgrade and API-tier rollback | CI `release-drills`, drills 1, 2 and 5 | v0.2 binary → current binary on populated data; v0.2 serving the current schema next to and instead of the current binary |
| HTTPS, PostgreSQL TLS | CI `release-drills`, drills 4 and 6 | as described in §1 and SECURITY_MODEL.md |
| Kubernetes install, upgrade, `helm rollback`, app and database restarts, database outage | CI `kubernetes e2e (kind)` | configuration-only upgrades with one image (UPGRADES.md) |
| Not exercised | — | PITR and WAL archiving, managed-service snapshots, physical backups, multi-node failover, cross-region recovery, `READ_AUDIT_ASYNC_COMMIT=true` under a database crash |
