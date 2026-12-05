# Quickstart

Three paths: the **five-minute script** (Compose + Studio + demo data), **Docker
Compose** by hand, or **from source** against your own PostgreSQL. All end with an agent
storing and recalling memories.

> Verification: `scripts/quickstart.sh` runs from a clean checkout in CI on every change
> (job `quickstart`: generated secrets, all services ready, seed, Studio serving and
> proxying the API). The from-source path is exercised by `scripts/e2e.sh` in the
> `integration` job. Report problems via GitHub issues.

## 0. Five minutes: `scripts/quickstart.sh`

Requirements: Docker with Compose v2, `python3`, `curl`.

```bash
git clone https://github.com/Persistora-Labs/persistora-db && cd persistora-db
bash scripts/quickstart.sh
```

It writes `.env` with random secrets (mode 600, git-ignored; an existing `.env` is kept),
builds and starts PostgreSQL, the migration job, the server and Studio, waits for
readiness, and runs `scripts/seed-demo.py`, which creates a tenant with an admin, two
writer agents and a reader, plus the synthetic memories of the Studio demo. The agent
keys are printed once and stored nowhere. Then open http://127.0.0.1:3000 and sign in
with the admin key. `--no-seed` skips the demo data; `docker compose down -v` removes
everything.

On Kubernetes, enable Studio with `--set studio.enabled=true` (see docs/STUDIO.md).

## A. Docker Compose

Requirements: Docker with Compose v2.

```bash
cp .env.example .env
# Edit .env: replace every change-me value (POSTGRES_PASSWORD, PERSISTORA_DB_PASSWORD, PERSISTORA_OWNER_DB_PASSWORD,
# PERSISTORA_ADMIN_TOKEN ≥ 32 chars). Generate values with:
python -c "import secrets; print(secrets.token_urlsafe(32))"
PERSISTORA_GIT_COMMIT=$(git rev-parse HEAD) docker compose up -d --build   # quickstart.sh sets it for you
curl -s http://127.0.0.1:8080/ready
```

Compose refuses to start if a required secret is missing. PostgreSQL is not published to
the host; the API listens on `127.0.0.1:${PERSISTORA_PORT:-8080}`. The default embedding
provider in Compose is `hash` (offline, lexical). `PERSISTORA_GIT_COMMIT` labels the
locally built images and appears in the server's startup log (`commit=`); without it they
say `unknown`. These images are built on your machine from your checkout. They are not
the signed images a maintainer publishes for a tagged release.

This stack is the supported path for a bounded staging pilot. Its PostgreSQL 18 + pgvector
0.8.7 image is pinned by digest. A migrate service runs as the owner role and finishes
before the API starts; the API serves as the runtime role. CI's `quickstart` job runs
`scripts/drills/compose-ops.sh` against it: it kills and restarts the API and
PostgreSQL, takes PostgreSQL down, and checks that no secret reaches the logs. Back it up
with [operations/BACKUP_RESTORE.md](operations/BACKUP_RESTORE.md); the `pgdata` volume
alone is not a backup.

### 1. Create a tenant (operator)

```bash
curl -s -X POST http://127.0.0.1:8080/v1/admin/tenants \
  -H "Authorization: Bearer $PERSISTORA_ADMIN_TOKEN" \
  -H "Content-Type: application/json" \
  -d '{"name": "acme"}'
```

The response contains `api_key` for the tenant's `admin` agent — **shown once**.

### 2. Create a writer agent (tenant admin)

```bash
export PERSISTORA_API_KEY=cvx_...   # the admin key from step 1
curl -s -X POST http://127.0.0.1:8080/v1/agents \
  -H "Authorization: Bearer $PERSISTORA_API_KEY" -H "Content-Type: application/json" \
  -d '{"name": "support-bot", "role": "writer"}'
```

### 3. Store and search

```bash
export PERSISTORA_API_KEY=cvx_...   # the support-bot key
curl -s -X POST http://127.0.0.1:8080/v1/memories \
  -H "Authorization: Bearer $PERSISTORA_API_KEY" -H "Content-Type: application/json" \
  -H "Idempotency-Key: note-1" \
  -d '{"memory_type": "semantic", "content": "Customer Ada prefers email over phone.",
       "user_id": "ada", "importance": 0.8}'

curl -s -X POST http://127.0.0.1:8080/v1/memories/search \
  -H "Authorization: Bearer $PERSISTORA_API_KEY" -H "Content-Type: application/json" \
  -d '{"query": "how should we contact Ada", "filters": {"user_id": "ada"}, "limit": 5}'
```

Each hit includes `score` and a `breakdown` of keyword/vector/recency/importance/confidence.

PowerShell users: use `Invoke-RestMethod` with `-Headers @{ Authorization = "Bearer $env:PERSISTORA_API_KEY" }`
and `-ContentType application/json`, or the CLI below.

## B. CLI

The image contains the `persistora` CLI; locally build it with `cargo build -p persistora-cli`.

```bash
export PERSISTORA_URL=http://127.0.0.1:8080
persistora admin create-tenant --name acme            # needs PERSISTORA_ADMIN_TOKEN
persistora agent whoami                               # needs PERSISTORA_API_KEY
persistora memory add --type episodic "Ada reported a login bug on 2026-11-30" --user-id ada
persistora memory search "login bug" --limit 5
persistora memory update <id> --content "Ada's login bug was fixed in 2.3.1" --reason "fixed"
persistora memory history <id>
persistora memory get <id> --as-of 2026-12-01T00:00:00Z
```

## C. Python SDK

```bash
pip install -e sdk/python      # or add sdk/python to PYTHONPATH; standard library only
```

```python
from persistora import Persistora

db = Persistora("http://127.0.0.1:8080", api_key="cvx_...")
m = db.memories.create("semantic", "Ada prefers email", user_id="ada", importance=0.8)
hits = db.memories.search("contact preference", user_id="ada", limit=5)
for h in hits["results"]:
    print(round(h["score"], 3), h["memory"]["content"])
```

## D. MCP (Claude Desktop, Claude Code, other MCP hosts)

Build `persistora-mcp` (`cargo build --release -p persistora-mcp`) and register it:

```json
{ "mcpServers": { "persistora": {
    "command": "/path/to/persistora-mcp",
    "env": { "PERSISTORA_URL": "http://127.0.0.1:8080", "PERSISTORA_API_KEY": "cvx_..." } } } }
```

Tools: `memory_store`, `memory_search`, `memory_get`, `memory_update`, `memory_history`
(+ `memory_delete` when `PERSISTORA_MCP_ALLOW_DELETE=true`). Use a dedicated agent key with
the least role needed (`reader` for recall-only assistants).

## E. Demo

```bash
PERSISTORA_ADMIN_TOKEN=... python examples/agent_demo.py seed
docker compose restart persistora
python examples/agent_demo.py recall
```

`seed` stores and corrects memories; `recall` (after a restart) retrieves them, time-travels
with `as_of`, and exits non-zero if any check fails.

## F. From source (no Docker)

1. PostgreSQL ≥15 with pgvector ≥0.8 (0.8.7 used in CI). The server checks this: with an
   older pgvector, `/ready` stays 503 and `persistora-server schema-status` names the fix.
2. Create the database and the two least-privilege roles (neither is a superuser,
   which would bypass RLS):
   ```bash
   createdb cognivex   # as a superuser
   # as a superuser: creates cognivex_owner (migrations) and cognivex (runtime, DML only)
   psql -v ON_ERROR_STOP=1 -v owner_pw='...' -v app_pw='...' -d cognivex -f deploy/sql/roles.sql
   ```
3. Run:
   ```bash
   export PERSISTORA_DATABASE_URL=postgres://cognivex:...@127.0.0.1:5432/cognivex
   export PERSISTORA_ADMIN_TOKEN=$(python -c "import secrets;print(secrets.token_urlsafe(32))")
   export PERSISTORA_EMBEDDING_PROVIDER=hash
   cargo run --release -p persistora-server -- serve
   ```
   Apply migrations first as the owner role:
   `PERSISTORA_DATABASE_URL=postgres://cognivex_owner:...@127.0.0.1:5432/cognivex persistora-server migrate`.
   The server, running as `persistora`, only migrates automatically if migrations are
   pending and its role is allowed to (single-role development setups).

Windows notes (GNU toolchain + WinLibs) are in [AGENTS.md](../AGENTS.md). Configuration
reference: [operations/RUNBOOK.md](operations/RUNBOOK.md).
