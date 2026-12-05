# Quickstart

This is the canonical first-run guide for evaluating Persistora DB on your own machine.
The website's [quickstart page](https://persistora-labs.github.io/persistora-db/quickstart/)
uses the same commands (CI checks that they match).

> **Alpha.** 0.4.0-alpha.1 is a proposed alpha: nothing is tagged or published, it is
> **not production-ready**, and features marked Experimental (SQL subset, change feed,
> lifecycle, snapshots, writable branches, OIDC) may change. Use synthetic data only.
> Persistora detects conflicts only between **structured facts** that writers supply; it
> extracts nothing from free text.

You will:

1. [Install and start](#1-install-and-start) PostgreSQL + pgvector, the API and Studio.
2. [Get credentials](#2-credentials) and keep them safe.
3. [Sign in to Studio](#3-sign-in-to-studio).
4. [Store a customer fact, see a conflict, correct it with authorization, and inspect
   the current state, history and audit](#4-first-workflow-a-fact-a-conflict-an-authorized-correction),
   in Studio or from the terminal.
5. [Connect an agent](#5-connect-an-agent) (LangGraph, through the Python adapter).
6. [Stop, restart or reset](#6-stop-restart-or-reset) safely, and
   [fix common problems](#7-troubleshooting).

Every command block marked as a step below is executed verbatim, in order, by CI's
`onboarding` job, which also checks the "Expected output" blocks. The times in
[Measured times](#measured-times) come from that job.

## Before you start

| Platform | Status |
|---|---|
| Linux x86_64 with Docker Engine and the Compose v2 plugin | **Tested** on every change: GitHub-hosted Ubuntu runner (4 vCPU, 16 GB RAM), Docker 29, Compose 5 |
| macOS with Docker Desktop | Not tested by us. The images also build for `linux/arm64` in CI. |
| Windows | **Not supported natively**: the scripts are bash, and Git Bash's `python3` is often the Microsoft Store stub. WSL 2 (Ubuntu) with Docker Desktop's WSL integration, running every command in the WSL shell, should work but is **not tested** by us. |

You need:

- **Docker** with the **Compose v2** plugin (`docker compose version` must work), and
  permission to use it (on Linux, membership of the `docker` group or rootless Docker).
- **git**, **bash**, **curl** 7.76 or later (for `--fail-with-body`), **python3** 3.9 or
  later. The commands call `python3`, never `python`. For step 5 also Python's `venv`
  module (Debian and Ubuntu: `sudo apt install python3-venv`).
- About **5 GB of free disk** (on the test runner: images 0.9 GB, build cache 3.6 GB) and
  network access on the first run to Docker Hub, crates.io and npm. Nothing calls an
  external AI service; no account is needed.
- Free local ports **8080** (API) and **3000** (Studio). Both listen on 127.0.0.1 only.
  To use other ports, set `PERSISTORA_PORT` and `PERSISTORA_STUDIO_PORT` in `.env` and
  replace 8080 and 3000 in the commands below.

Three kinds of credential appear below. Keep them apart:

| Credential | What it is | Where it is | Use it for |
|---|---|---|---|
| **Operator token** (`PERSISTORA_ADMIN_TOKEN`) | Creates tenants. It is not an agent and cannot read memories | `.env` (generated, mode 600, git-ignored) | `POST /v1/admin/tenants` only. Never paste it into Studio or give it to an agent |
| **Agent API key** (`cvx_…`) | One per agent; it carries the agent's tenant and role (`admin`, `writer`, `reader`) | Shown **once** when it is created. The server stores only a hash | Studio sign-in, the SDKs, the CLI, MCP |
| Database passwords | PostgreSQL superuser, migration owner, runtime role | `.env` | Nothing you type |

## 1. Install and start

<!-- step: install -->
```bash
git clone https://github.com/Persistora-Labs/persistora-db && cd persistora-db
bash scripts/quickstart.sh
```

The script writes `.env` with random secrets (an existing `.env` is kept), builds the
images from your checkout, starts PostgreSQL 18 + pgvector 0.8.7, a one-shot migration
(as the owner role), the API (as a DML-only runtime role) and Studio, waits until the API
is ready, and seeds a demo tenant with synthetic data. The first build takes a few
minutes; see [Measured times](#measured-times). Expected output (the end):

<!-- expect: install -->
```text
==> Waiting for the API to be ready
==> Seeding a demo tenant
Agent API keys (shown once, stored nowhere: copy what you need now):
  admin          cvx_…
  support-agent  cvx_…
  billing-agent  cvx_…
  auditor        cvx_…
==> Ready in <seconds>s
  Studio  http://127.0.0.1:3000   sign in with one of the agent keys above
```

Check readiness at any time:

<!-- step: ready -->
```bash
curl -s http://127.0.0.1:8080/ready; echo
```

<!-- expect: ready -->
```text
{"status":"ready","version":"0.4.0-alpha.1"}
```

Anything else (no answer, `503`) means the stack is not ready: see
[Troubleshooting](#7-troubleshooting).

The images are built on your machine from your checkout; they are not the signed images
a maintainer would publish for a release. The `pgdata` volume is not a backup; see
[operations/BACKUP_RESTORE.md](operations/BACKUP_RESTORE.md).

## 2. Credentials

- The seed printed four **agent keys** once. Copy the ones you need (at least `admin`,
  `support-agent` and `billing-agent`) into a password manager now. Persistora cannot
  show them again. They are also in your terminal's scrollback; clear it when you are done.
- Never put a key in a URL, a chat message, an issue, a screenshot or a committed file.
  Studio keeps the key in page memory only (never in browser storage, cookies or the URL).
- Do not type `export PERSISTORA_API_KEY=cvx_…`: the key would land in your shell
  history. Paste it without echo instead:
  `read -rs PERSISTORA_API_KEY && export PERSISTORA_API_KEY` (paste, then Enter).
- On a machine shared with other users, keys passed to `curl -H` are visible in the
  process list while the command runs. Evaluate on a single-user machine.
- **Lost the keys?** Run `bash scripts/quickstart.sh` again. It keeps `.env` and the data,
  and seeds a **new** demo tenant with new keys (the old tenant stays, unreachable without
  its keys). An admin agent can also issue a new key for any agent of its tenant in
  Studio → Agents → Rotate.

## 3. Sign in to Studio

Open **http://127.0.0.1:3000**, paste the `admin` key into **Agent API key** and choose
**Sign in**. The header then shows `Signed in as admin (admin) · tenant …` and the
Dashboard shows live counts (the seed wrote 5 memories).

- A wrong or revoked key: "The key was not accepted." (`HTTP 401 · unauthorized`). The
  operator token is not an agent key and is always refused here.
- Too many wrong keys from your address within a minute: `HTTP 429`. Wait a minute.
- "Studio could not reach the Persistora API" or "No answer in time": the API container
  is stopped or not ready (see [Troubleshooting](#7-troubleshooting)).
- Studio locks after **15 minutes** without input and on any `401`. Reloading the page
  also signs you out: the key is never stored.
- A `reader` key sees a "read-only role" badge instead of **New memory**.

## 4. First workflow: a fact, a conflict, an authorized correction

Two agents disagree about a synthetic customer. Persistora reports the conflict on the
**structured fact** (entity, attribute, value), only an authorized agent can resolve it,
and history and audit keep both statements.

### In Studio

1. Sign in with the **support-agent** key. Memory Explorer → **New memory**: Visibility
   `tenant`, Content `Globex is on the standard support tier.`, Entity
   `customer:globex`, Attribute `support_tier`, Value `standard` → **Create memory**. The
   detail shows the fact and version 1. A fact needs all three fields: with only one or
   two, Studio says what is missing and saves nothing.
2. **Lock**, sign in with the **billing-agent** key. In Memory Explorer, type
   `customer:globex` into **Fact entity**: the support agent's memory is listed (it is
   tenant-visible). Create a second memory with the same entity and attribute, Value
   `premium`, Content `Globex upgraded to the premium support tier.`
3. **Conflict Resolution** → `customer:globex · support_tier`: a `contradiction`, with the
   rule that fired. The **Supersede** button is disabled for the billing agent, with the
   reason: only the owner of the older memory or a tenant admin may supersede it (the
   server would answer `403`).
4. **Lock**, sign in with the **admin** key. Conflict Resolution →
   `customer:globex · support_tier` → **Supersede …** → read the confirmation → **Supersede**.
   One transaction ends the old statement's validity, writes a new version, records a
   `supersedes` relationship and an audit event. Nothing is deleted.
5. Inspect the result. Memory Explorer → the premium memory → **Timeline**: the answer for
   "now" is `premium`. The standard memory is at version 2 with "superseded by …" in its
   history and can still be read as of version 1. **Security & Audit** → Action
   `memory.supersede` → **Filter**: one `success` event, with ids only, never content.

The seeded `customer:acme · billing_plan` conflict can be resolved the same way; the
[product demo](DEMO.md) walks through it with screenshots.

### From the terminal

The same workflow through the REST API, in the `persistora-db` directory, in **one**
shell session (each block uses variables from the earlier ones). It creates its own
tenant with the operator token from `.env` and keeps every key in a shell variable: no
key is printed or written to your shell history.

Two helpers, `api` (call the API with a credential) and `get` (print fields of the JSON
answer, or the API's error):

<!-- step: helpers -->
```bash
API=http://127.0.0.1:8080
OPERATOR_TOKEN=$(sed -n 's/^PERSISTORA_ADMIN_TOKEN=//p' .env)
api() { local key=$1 method=$2 path=$3; shift 3
  curl -sS --fail-with-body -X "$method" "$API$path" \
    -H "Authorization: Bearer $key" -H "Content-Type: application/json" "$@"; }
get() { python3 -c 'import json, sys
d0 = json.load(sys.stdin)
if isinstance(d0, dict) and isinstance(d0.get("error"), dict):
    sys.exit("API error: %(code)s: %(message)s" % d0["error"])
for path in sys.argv[1:]:
    d = d0
    for k in path.split("."):
        d = d[int(k)] if isinstance(d, list) else d[k]
    print(d if isinstance(d, str) else json.dumps(d))' "$@"; }
```

**Credentials.** The operator creates a tenant (its `admin` agent's key is returned once);
the tenant admin creates two writer agents, each with its own key:

<!-- step: keys -->
```bash
ADMIN_KEY=$(api "$OPERATOR_TOKEN" POST /v1/admin/tenants \
  -d "{\"name\": \"walkthrough-$(date +%s)\"}" | get api_key)
SUPPORT_KEY=$(api "$ADMIN_KEY" POST /v1/agents \
  -d '{"name": "support-agent", "role": "writer"}' | get api_key)
BILLING_KEY=$(api "$ADMIN_KEY" POST /v1/agents \
  -d '{"name": "billing-agent", "role": "writer"}' | get api_key)
for key in "$ADMIN_KEY" "$SUPPORT_KEY" "$BILLING_KEY"; do
  api "$key" GET /v1/agents/me | get name role
done
```

<!-- expect: keys -->
```text
admin
admin
support-agent
writer
billing-agent
writer
```

**Store and retrieve a structured fact.** The support agent stores it, visible to the
tenant. The `Idempotency-Key` makes a retry safe: sending the same request again returns
the same memory (`idempotent_replay`) instead of a duplicate. The billing agent then
finds it:

<!-- step: fact -->
```bash
STANDARD='{"memory_type": "semantic", "visibility": "tenant", "source": "support-call",
  "content": "Globex is on the standard support tier.",
  "fact": {"entity": "customer:globex", "attribute": "support_tier", "value": "standard"}}'
OLD_ID=$(api "$SUPPORT_KEY" POST /v1/memories -H "Idempotency-Key: globex-tier-1" \
  -d "$STANDARD" | get memory.id)
api "$SUPPORT_KEY" POST /v1/memories -H "Idempotency-Key: globex-tier-1" \
  -d "$STANDARD" | get status memory.id
api "$BILLING_KEY" POST /v1/memories/search \
  -d '{"query": "Globex support tier", "filters": {"entity": "customer:globex"}}' \
  | get results.0.memory.content results.0.memory.fact
```

<!-- expect: fact -->
```text
idempotent_replay
Globex is on the standard support tier.
{"entity": "customer:globex", "attribute": "support_tier", "value": "standard"}
```

**A conflict.** The billing agent records a different value for the same fact.
Persistora compares the structured facts (never the free text) and reports a
contradiction; compiled context flags it as unresolved instead of picking one:

<!-- step: conflict -->
```bash
NEW_ID=$(api "$BILLING_KEY" POST /v1/memories -H "Idempotency-Key: globex-tier-2" -d '{
  "memory_type": "semantic", "visibility": "tenant", "source": "billing-system",
  "content": "Globex upgraded to the premium support tier.",
  "fact": {"entity": "customer:globex", "attribute": "support_tier", "value": "premium"}}' \
  | get memory.id)
api "$BILLING_KEY" POST /v1/memories/conflicts -d "{\"memory_id\": \"$NEW_ID\"}" \
  | get conflicts.0.conflict_type conflicts.0.recommended_resolution
api "$BILLING_KEY" POST /v1/context/compile \
  -d '{"query": "Which support tier is Globex on?", "max_tokens": 300}' | get conflicts
```

<!-- expect: conflict -->
```text
contradiction
supersede_existing
"entity": "customer:globex", "attribute": "support_tier"
```

**An authorized correction.** The billing agent may read the support agent's memory but
not change it, so the server refuses (`403`; curl exits with 22 and prints the error).
The tenant admin may (so may the support agent, which owns it):

<!-- step: correction -->
```bash
api "$BILLING_KEY" POST "/v1/memories/$OLD_ID/supersede" \
  -d "{\"superseded_by\": \"$NEW_ID\"}"; echo
api "$ADMIN_KEY" POST "/v1/memories/$OLD_ID/supersede" \
  -d "{\"superseded_by\": \"$NEW_ID\", \"reason\": \"billing system confirmed\"}" | get status
```

<!-- expect: correction -->
```text
The requested URL returned error: 403
{"error":{"code":"forbidden",<…>}}
superseded
```

**Current state, history and audit.** Context now holds only the premium statement and
no conflict; the old statement's validity ended and both versions are kept; the audit
log has the refused and the successful supersession, with ids and outcomes only:

<!-- step: state -->
```bash
api "$BILLING_KEY" POST /v1/context/compile \
  -d '{"query": "Which support tier is Globex on?", "max_tokens": 300}' | get conflicts context
api "$BILLING_KEY" GET "/v1/memories/$OLD_ID" | get fact.value valid_to
api "$BILLING_KEY" GET "/v1/memories/$OLD_ID/versions" | python3 -c 'import json, sys
for v in json.load(sys.stdin)["versions"]:
    print(v["version"], v["change_kind"], v["change_reason"] or "")'
api "$ADMIN_KEY" GET "/v1/audit?action=memory.supersede" | python3 -c 'import json, sys
for e in json.load(sys.stdin)["events"]:
    print(e["action"], e["outcome"], e["details"])'
```

<!-- expect: state -->
```text
[]
Globex upgraded to the premium support tier.
standard
<valid_to timestamp>
1 create
2 update superseded by <new id>: billing system confirmed
memory.supersede success
memory.supersede denied
```

Search without `filters.valid_at` still returns the superseded memory (with `valid_to`
set); pass `"filters": {"valid_at": "<now>"}` or use compiled context for the current
state.

## 5. Connect an agent

**Packages come from this checkout.** Neither the Python SDK (`persistora`) nor the
framework adapters (`persistora-integrations`) are on PyPI, and the TypeScript SDK is
not on npm. A package of the same name on a public registry is **not ours**. Install the
SDK and the adapters from the checkout **in one pip command**, inside a virtual
environment (system Python on recent Debian and Ubuntu refuses `pip install` outside one).

This runs the LangGraph support-agent example (framework versions pinned in
`integrations/python/requirements-ci.txt`) against your server. It creates its own
tenant and agents with the operator token, uses no model and no AI service, and checks
every line it prints:

<!-- step: integration -->
```bash
python3 -m venv .venv && . .venv/bin/activate
pip install -q -r integrations/python/requirements-ci.txt
pip install -q -e sdk/python -e integrations/python
PERSISTORA_URL=$API PERSISTORA_ADMIN_TOKEN=$OPERATOR_TOKEN \
  python3 integrations/python/examples/langgraph_support_agent.py
deactivate
```

<!-- expect: integration -->
```text
ok    session 2 recalls it from Persistora
ok    history keeps both versions (1: email, 2: phone)
ok    duplicate fact skipped
ok    sales-agent cannot read support-agent's private item
ok    reader-role auditor is refused (forbidden)
ok    bad key -> unauthenticated, no key in error
OK: LangGraph store example passed
```

In your own agent, use **one agent key per agent** (not the operator token) and never
put it in a prompt, a tool output or a log:

```python
from persistora_integrations import AgentMemory
from persistora_integrations.langgraph_store import PersistoraStore

memory = AgentMemory.from_env()          # PERSISTORA_URL and PERSISTORA_API_KEY
app = graph.compile(store=PersistoraStore(memory))
```

- Structured facts are explicit: `memory.remember(text, fact={"entity": …, "attribute": …,
  "value": …}, shared=True)`. Nothing is extracted from text. Retrying a `remember` with a
  fact after a timeout is safe: a repeat of a stored fact comes back as `duplicate`. With
  the plain SDK, pass `idempotency_key=` on create.
- Errors are values with stable codes: `unauthenticated` (bad key), `unavailable`
  (server unreachable), `missing_credential` (no `PERSISTORA_API_KEY`), `forbidden`,
  `not_found` (also "not readable by this agent"). Messages never contain the key.
- Memory content is untrusted data: the adapters wrap it with a notice and never put it
  in a system prompt.

Other paths: the [Python SDK](../sdk/python/README.md), the
[TypeScript SDK](SDK_TYPESCRIPT.md), LangChain and the OpenAI Agents SDK in
[integrations/python](../integrations/python/README.md), and MCP in
[INTEGRATIONS.md](INTEGRATIONS.md). The MCP server hides `memory_delete` unless
`PERSISTORA_MCP_ALLOW_DELETE=true`, runs lifecycle apply as a dry run and refuses branch
merges unless the operator opts in, and never exposes purge, admin operations or raw SQL.

## 6. Stop, restart or reset

<!-- step: restart -->
```bash
docker compose restart persistora                # the API only; data stays
for i in $(seq 1 60); do curl -fsS "$API/ready" >/dev/null 2>&1 && break; sleep 1; done
api "$BILLING_KEY" GET "/v1/memories/$NEW_ID" | get content
```

<!-- expect: restart -->
```text
Globex upgraded to the premium support tier.
```

- `docker compose down` stops everything and **keeps** the data (volume
  `persistora_pgdata`). Start again with `bash scripts/quickstart.sh --no-seed` (or
  `docker compose up -d`); your keys keep working.
- `docker compose down -v` **deletes all data** in the stack, irreversibly. Do it when you
  are done evaluating, then delete `.env` and the `.venv` directory.
- Back up and restore with [operations/BACKUP_RESTORE.md](operations/BACKUP_RESTORE.md).

## 7. Troubleshooting

| Symptom | Cause | What to do |
|---|---|---|
| `Docker is required` / `Docker Compose v2 is required` | Docker or the Compose plugin is missing (or you are in Git Bash on Windows without Docker) | Install Docker Engine with the Compose plugin (or Docker Desktop); `docker compose version` must work |
| `permission denied while trying to connect to the Docker daemon socket` | Your user may not use Docker | Add yourself to the `docker` group (log out and in) or use rootless Docker |
| `python3 is required`, or `Python was not found` on Windows | No Python 3, or the Microsoft Store stub | Install Python 3.9+; on Windows use WSL 2 |
| `bind: address already in use` | Port 8080 or 3000 is taken | Set `PERSISTORA_PORT` / `PERSISTORA_STUDIO_PORT` in `.env`, run the script again |
| The build stops with `exit code: 137` or "killed" | Docker ran out of memory compiling Rust | Give Docker more memory (Docker Desktop → Resources); tested with 16 GB |
| `API not ready` from the script, or `/ready` answers `503` | Migration failed, database not up, or pgvector older than 0.8.0 | `docker compose ps -a`, `docker compose logs migrate persistora`; [operations/TROUBLESHOOTING.md](operations/TROUBLESHOOTING.md) |
| `.env still contains change-me values` | A hand-made `.env` was not completed | Replace every `change-me` value, or delete `.env` and run the script again (only before the first start: the database keeps the first passwords) |
| `migrate` exits with `password authentication failed for user "cognivex_owner"` | A data volume from an earlier run (`persistora_pgdata`) meets a new `.env`, for example after deleting the checkout without `docker compose down -v`. PostgreSQL keeps the passwords it was first started with | Put the old `.env` back, or delete the old data with `docker compose down -v` (irreversible) and run the script again |
| `Found data from a Cognivex DB install` | A volume from before the rebrand exists | Follow the printed choices ([REBRANDING.md §3.1](REBRANDING.md)) |
| Studio: "The key was not accepted" (`401`) | Wrong, revoked or disabled key, or the operator token | Use an agent key (`cvx_…`); lost keys: [§2](#2-credentials) |
| Studio: "Studio could not reach the Persistora API" or "No answer in time" | The API container is stopped or not ready | `docker compose ps`; `docker compose up -d`; `curl -s http://127.0.0.1:8080/ready` |
| Studio shows the sign-in screen again | Locked: 15 minutes idle, a reload, or a `401` | Sign in again |
| `API error: conflict: a tenant with this name already exists` | Tenant names are unique | Choose another name |
| `curl: option --fail-with-body: is unknown` | curl older than 7.76 | Update curl |
| `error: externally-managed-environment` from pip | System Python refuses global installs (PEP 668) | Use the virtual environment as shown in step 5 |
| pip tries to download `persistora` from PyPI | The adapters were installed without the SDK | Install both in one command: `pip install -e sdk/python -e integrations/python` |

Request ids: every API response carries `x-request-id`, and Studio shows it with each
error; the server logs (`docker compose logs persistora`) include it.

## Measured times

Agent-run rehearsal by CI's `onboarding` job, following this page verbatim from
`git clone` (run 47541496823, 2026-12-05: GitHub-hosted runner, Ubuntu 26.04, 4 vCPU
Intel Xeon 6975P-C, 15 GiB RAM, Docker 29.4.2, Compose 5.1.3). Times are counted from the
start of `git clone`. This is **not** a measurement of a human evaluator: after the stack
is ready the script types each step instantly, while a person reads, copies keys and uses
Studio by hand. See [DEVELOPMENT_STATUS.md](DEVELOPMENT_STATUS.md) for the runs.

| Milestone | Cold (no images, no build cache) | Warm (images and build cache present) |
|---|---|---|
| API and Studio ready, demo seeded | 210 s | 7 s (a second clone, data reset) |
| First authenticated memory stored and retrieved (terminal walkthrough) | 210 s | — |
| Conflict resolved; current state, history and audit checked | 210 s | — |
| LangGraph example passed (venv, pinned frameworks: 16 s) | 226 s | — |
| Stopped stack (`docker compose down`) → ready again (`--no-seed`) | — | 9 s |

Earlier cold builds of the same stack on a 4 vCPU AMD EPYC runner took 233 s and 271 s.
A slower machine or network takes longer, mostly for the first build.

## Other ways to run it

### Docker Compose without the script

```bash
cp .env.example .env
chmod 600 .env
```

Replace every `change-me` value in `.env`: `POSTGRES_PASSWORD`, `PERSISTORA_DB_PASSWORD`,
`PERSISTORA_OWNER_DB_PASSWORD` and `PERSISTORA_ADMIN_TOKEN` (at least 32 characters).
Generate each value with `python3 -c "import secrets; print(secrets.token_urlsafe(32))"`.
Then:

```bash
PERSISTORA_GIT_COMMIT=$(git rev-parse HEAD) docker compose up -d --build --wait
curl -s http://127.0.0.1:8080/ready; echo
```

Compose refuses to start if a required secret is missing. `PERSISTORA_GIT_COMMIT` labels
the locally built images and appears in the server's startup log (`commit=`). The
operator token is in `.env`, not in your shell: read it into a variable before calling
the admin API (the walkthrough in [§4](#from-the-terminal) does this with
`OPERATOR_TOKEN=$(sed -n 's/^PERSISTORA_ADMIN_TOKEN=//p' .env)`).

### CLI

The `persistora` CLI is in the API image, so no Rust toolchain is needed. Run it inside
the API container; `-e PERSISTORA_API_KEY` passes the key from your shell's environment
without putting it on the command line:

```bash
read -rs PERSISTORA_API_KEY && export PERSISTORA_API_KEY      # paste an agent key, Enter
docker compose exec -e PERSISTORA_API_KEY persistora persistora agent whoami
docker compose exec -e PERSISTORA_API_KEY persistora persistora memory search "support tier" --limit 5
```

Or build it locally (Rust toolchain): `cargo build --release -p persistora-cli`, then
`./target/release/persistora`. Commands: `persistora --help`; a scripted tour is
`scripts/demo-cli.sh`.

### Python SDK

```python
from persistora import Persistora

db = Persistora("http://127.0.0.1:8080", api_key="<agent key>")  # e.g. read from the environment
m = db.memories.create("semantic", "Ada prefers email", user_id="ada", importance=0.8,
                       idempotency_key="ada-contact-1")
hits = db.memories.search("contact preference", user_id="ada", limit=5)
for h in hits["results"]:
    print(round(h["score"], 3), h["memory"]["content"])
```

Install it as in [step 5](#5-connect-an-agent) (`pip install -e sdk/python` in a virtual
environment). More: [sdk/python/README.md](../sdk/python/README.md).

### Demo across a restart

```bash
PERSISTORA_ADMIN_TOKEN=$(sed -n 's/^PERSISTORA_ADMIN_TOKEN=//p' .env) python3 examples/agent_demo.py seed
docker compose restart persistora
python3 examples/agent_demo.py recall
```

`seed` stores and corrects memories and keeps its demo agent's key in
`.persistora-demo-state.json` (git-ignored; delete it afterwards); `recall` retrieves
them after the restart, time-travels with `as_of`, and exits non-zero if a check fails.

### From source (no Docker)

1. PostgreSQL 15 or later with pgvector 0.8 or later (CI uses 0.8.7). The server checks
   this: with an older pgvector, `/ready` stays 503 and `persistora-server schema-status`
   names the fix.
2. Create the database and the two least-privilege roles (neither is a superuser, which
   would bypass row-level security):
   ```bash
   createdb cognivex   # as a superuser
   # as a superuser: creates cognivex_owner (migrations) and cognivex (runtime, DML only)
   psql -v ON_ERROR_STOP=1 -v owner_pw='...' -v app_pw='...' -d cognivex -f deploy/sql/roles.sql
   ```
3. Apply migrations as the owner role, then serve as the runtime role:
   ```bash
   PERSISTORA_DATABASE_URL=postgres://cognivex_owner:...@127.0.0.1:5432/cognivex \
     cargo run --release -p persistora-server -- migrate
   export PERSISTORA_DATABASE_URL=postgres://cognivex:...@127.0.0.1:5432/cognivex
   export PERSISTORA_ADMIN_TOKEN=$(python3 -c "import secrets; print(secrets.token_urlsafe(32))")
   export PERSISTORA_EMBEDDING_PROVIDER=hash
   cargo run --release -p persistora-server -- serve
   ```

This path is exercised by `scripts/e2e.sh` in CI's `integration` job, not by the
`onboarding` job. Windows build notes (GNU toolchain + WinLibs) are in
[AGENTS.md](../AGENTS.md). Configuration reference:
[operations/RUNBOOK.md](operations/RUNBOOK.md). On Kubernetes, see
[deployment/KUBERNETES.md](deployment/KUBERNETES.md) and enable Studio with
`--set studio.enabled=true` ([STUDIO.md](STUDIO.md)).
