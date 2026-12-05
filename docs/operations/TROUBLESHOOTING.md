# Troubleshooting

This page is for Kubernetes. For the Docker Compose quickstart (first run, credentials,
Studio sign-in, ports, memory, pip), see
[QUICKSTART.md §7](../QUICKSTART.md#7-troubleshooting).

Start with: `kubectl -n <ns> get pods,jobs`, `kubectl -n <ns> describe pod <pod>`,
`kubectl -n <ns> logs <pod> --all-containers`, and the metrics on port 9090.
Every response carries `x-request-id`; server logs include it.

| Symptom | Likely cause | Check / fix |
|---|---|---|
| `helm install` hangs then fails on the migration hook | Database unreachable, wrong owner credentials, pgvector missing | `kubectl logs job/<release>-migrate`. The Job keeps retrying the connection for `database.connectRetrySecs`. Fix the Secret / NetworkPolicy egress (`networkPolicy.egress.database`) / `CREATE EXTENSION vector` as superuser |
| Migration fails with "permission denied for schema public" | Owner role lacks `CREATE` on `public` (PostgreSQL 15+ default) | Re-run `deploy/sql/roles.sql` (grants `USAGE, CREATE` to `cognivex_owner`) |
| Pods stuck in `Init:0/1` | `wait-for-schema` waiting: migrations not applied or runtime role cannot connect | `kubectl logs <pod> -c wait-for-schema` prints JSON `{missing, failed, newer}`. Run/repair the migration Job |
| `/ready` 503 and `schema-status` reports `"pgvector": {"status": "unsupported", ...}` (exit 1); the server logs `Persistora needs pgvector >= 0.8.0` | pgvector older than 0.8.0: approximate vector search would fail with 500 because it sets `hnsw.iterative_scan` (D4) | Install pgvector >= 0.8.0 on the PostgreSQL server, then `ALTER EXTENSION vector UPDATE;` in the database as the extension owner. `setting_missing` means the catalog says >= 0.8.0 but the loaded library is older: install a matching library. Metric `persistora_pgvector_supported` |
| `schema-status` reports `newer` | Database has migrations this image doesn't know (rolled back the image across a contract step) | Upgrade the image, or restore the pre-upgrade backup |
| Server exits: "refusing to start: the database role is a superuser or has BYPASSRLS" | Runtime URL uses `postgres` or a privileged role | Use the DML-only `cognivex` role; superusers bypass RLS |
| Pods `Running` but not `Ready` | `/ready` failing: database down, pool exhausted, schema incomplete, pgvector older than 0.8.0, or draining | `curl :9090/ready`; metrics `persistora_schema_ready`, `persistora_pgvector_supported`, `persistora_db_pool_connections{state="in_use"}` |
| Pods restart repeatedly | Liveness `/health` failing — not the database (liveness never touches it); usually OOM or CPU starvation | `kubectl describe pod` (OOMKilled?), raise `resources.limits.memory` |
| `503 timeout` responses | Request exceeded `PERSISTORA_REQUEST_TIMEOUT_MS` or the agent's statement timeout | Search filters too broad; check `persistora_search_duration_seconds`, PostgreSQL CPU; EXPLAIN (scripts/explain-plans.sh) |
| `429 rate_limited` | Per-agent limit (per replica) | Raise `rate_limit_per_minute` via `PATCH /v1/agents/{id}` |
| `429` before authentication | Pre-auth limiter: too many failed keys from one IP | Fix the client's key; behind a proxy set `config.clientIpHeader` so clients are not grouped under the proxy IP |
| `401` for a key that worked | Key revoked, agent disabled, or tenant disabled | `GET /v1/agents/{id}/keys` (admin); audit events `agent.key.revoke`, `agent.disable` |
| Vector search returns nothing | No embedding model on the request, or memories embedded with another model/version/dimension | Send `embedding_model` (+ `embedding_model_version`) with query embeddings; server-side embedding applies only when the request's model matches the server's |
| `/metrics` 404 on port 8080 | Expected: with `PERSISTORA_METRICS_BIND` set, metrics move to the metrics port | Scrape `<release>-metrics:9090` |
| NetworkPolicy blocks the embedding service | Default egress is DNS + PostgreSQL only | Add `networkPolicy.egress.extra` |
| `sslmode=verify-full` fails | CA not mounted, or host name not in the server certificate | `database.tls.caSecret`; connect via the certificate's host name (RDS endpoint, CNPG `<cluster>-rw`) |

## Useful commands

```bash
kubectl -n persistora port-forward svc/persistora-db-metrics 9090:9090 &
curl -s localhost:9090/metrics | grep -E 'persistora_(schema_ready|pgvector_supported|db_pool|reaper_last)'
kubectl -n persistora run schema --rm -i --restart=Never --image=ghcr.io/persistora-labs/persistora-db:0.4.0-alpha.1 \
  --overrides='{"spec":{"securityContext":{"runAsNonRoot":true,"runAsUser":10001,"seccompProfile":{"type":"RuntimeDefault"}},"containers":[{"name":"schema","image":"ghcr.io/persistora-labs/persistora-db:0.4.0-alpha.1","args":["schema-status"],"env":[{"name":"PERSISTORA_DATABASE_URL","valueFrom":{"secretKeyRef":{"name":"persistora-db-runtime","key":"database-url"}}}],"securityContext":{"allowPrivilegeEscalation":false,"capabilities":{"drop":["ALL"]}}}]}}'
```
