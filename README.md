# Persistora DB

**The database for autonomous intelligence.** Open-source, governed memory
infrastructure for autonomous AI agents, by Persistora Labs.

> Persistora DB was called **Cognivex DB** until December 2026. On 2026-12-04 the
> repository moved to [`Persistora-Labs/persistora-db`](https://github.com/Persistora-Labs/persistora-db)
> (same repository, history, issues and pull requests; links to the old
> `vsakati6691/COGNIVEX` address redirect). Old `COGNIVEX_*` settings and the `cognivex`
> Python import still work. See [docs/REBRANDING.md](docs/REBRANDING.md).

Persistora DB is open-source (Apache-2.0) memory infrastructure for autonomous AI agents.
It is a **persistent agent-memory service** written in Rust and built on top of
PostgreSQL + pgvector: stateless API replicas in front of one PostgreSQL database. It gives every agent an authenticated identity,
stores its memories with full bitemporal version history, and retrieves them with
deterministic, explainable hybrid search — over a REST API, TypeScript and Python SDKs,
a CLI, an MCP server and **Studio**, a browser console for operators.

> **Status: 0.4.0-alpha.1, the proposed first public alpha (not tagged or published
> until a maintainer approves it).** Not production-ready: a working Kubernetes install is
> not a production-readiness claim. Some features are
> [**experimental**](#experimental-in-040-alpha1).
> See [Verification status](#verification-status) for exactly what has and has not been tested.

## What Persistora is — and is not

| Persistora **is** | Persistora is **not** (yet) |
|---|---|
| A memory service for AI agents on PostgreSQL + pgvector | A new storage engine (that is a v0.5 research goal) |
| One PostgreSQL primary + any number of stateless API replicas; durability and crash recovery are PostgreSQL's | Distributed, replicated or sharded itself (planned v0.7) |
| Tenant/agent-scoped, authenticated, audited | A general SQL database or a PostgreSQL wire endpoint |
| Fully usable offline, with no external AI provider | A semantic embedding model (bring your own, or use a local one) |

## Features

| Capability | Status |
|---|---|
| Four memory types: episodic, semantic, procedural, working | Implemented |
| Memory CRUD with partial updates and optimistic concurrency (`expected_version`) | Implemented |
| Bitemporal history: event time, valid time, transaction time; `as_of` reads and searches | Implemented |
| Hybrid retrieval: PostgreSQL full-text + pgvector cosine + metadata filters, fused by weighted sum or RRF, with per-result score breakdown | Implemented |
| Idempotent creation (`Idempotency-Key`) and content deduplication | Implemented |
| Expiry (`ttl_seconds` / `expires_at`, default TTL for working memory) with background reaper | Implemented |
| Soft delete (history kept) and admin purge (memory + history erased) | Implemented |
| Per-agent API keys (SHA-256 stored), roles (admin/writer/reader), private/tenant visibility | Implemented |
| Tenant isolation in queries **and** PostgreSQL row-level security | Implemented |
| Per-agent rate limits and query time budgets (`statement_timeout`); pre-auth failure limiter per client IP (all per replica) | Implemented |
| Agent governance API: list/get/update/disable agents, rotate/revoke API keys (audited) | Implemented |
| Embedding-space safety: vectors compared only within the same model, version and dimension | Implemented |
| Consistent search snapshots (REPEATABLE READ, bounded retry) | Implemented |
| Append-only audit log (no memory content) | Implemented |
| REST API `/v1` + OpenAPI 3.1 (`/openapi.json`, [docs/api/openapi.json](docs/api/openapi.json)) | Implemented |
| `/health`, `/ready` (DB + schema + drain), Prometheus `/metrics` (optionally on a separate listener), graceful drain | Implemented |
| CLI (`persistora`), Rust client, Python SDK (stdlib only) | Implemented |
| MCP server (`persistora-mcp`): stdio, and Streamable HTTP with per-request agent keys | Implemented |
| Structured facts + deterministic conflict detection (`POST /v1/memories/conflicts`) | Implemented; DB-tested in CI |
| Transactional, authorized supersession with history (`POST /v1/memories/{id}/supersede`) | Implemented; DB-tested in CI (incl. concurrency) |
| Typed memory relationships with bounded, per-hop authorized traversal | Implemented; DB-tested in CI |
| Context compilation into an approximate token budget (`POST /v1/context/compile`) | Implemented; DB-tested in CI |
| Optional server-side embeddings: `hash` (offline, lexical) or any OpenAI-compatible endpoint (e.g. Ollama) | Implemented |
| Native TLS (`--features tls`, enabled in the image) | Implemented; HTTPS serving tested end to end in the release drills (wrong CA, host mismatch and plaintext refused) |
| Container image `ghcr.io/persistora-labs/persistora-db` (amd64 + arm64, distroless, non-root, signed) | Implemented; published only when a maintainer tags a release |
| Helm chart `oci://ghcr.io/persistora-labs/charts/persistora-db` (migration Job, restricted PSS, NetworkPolicy, HPA/PDB, ServiceMonitor, PrometheusRule) | Implemented; Kind e2e in CI |
| Grafana dashboard, EKS guide, backup/upgrade/scaling runbooks | Implemented. Logical backup/restore, v0.2 → current upgrade, API-tier rollback, crash and outage recovery are exercised in CI ([RUNBOOK §9](docs/operations/RUNBOOK.md)); PITR and the EKS guide are not executed |
| Read-only listing, statistics and audit (`GET /v1/memories`, `/v1/stats`, `/v1/audit`): keyset-paginated, one snapshot, never count what the caller cannot read | Implemented; DB-tested in CI |
| Batch ingestion (`POST /v1/memories/batch`), transcript segmentation (`/v1/memories/{id}/segments`), consolidation proposals that never merge on their own (`POST /v1/memories/consolidation`) | Implemented; DB-tested in CI |
| TypeScript SDK (`sdk/typescript`, generated types, safe retries, credentials never logged) | Implemented; unit + live tests in CI; not published |
| **Studio** browser console: dashboard, memory explorer, temporal timelines, conflict resolution, context playground, memory graph, agent management, audit ([docs/STUDIO.md](docs/STUDIO.md)) | Implemented; Playwright (security, accessibility, 11-step demo) against the real container in CI; image not published |
| Kubernetes operator, Terraform | Planned |
| Confidence decay, time-series | Planned (see [ROADMAP](docs/ROADMAP.md)) |

Every row above was in the reviewed v0.3 feature baseline (`79906f0`) and is the core
scope of the `0.4.0-alpha.1` alpha. Nothing is released yet
([docs/RELEASE_CHECKLIST.md](docs/RELEASE_CHECKLIST.md)).

### Experimental in 0.4.0-alpha.1

These ship in `0.4.0-alpha.1` and are built, documented and DB-tested in CI, but they are
**experimental**: their APIs, wire formats and storage may change in any later release
without a deprecation period. Evaluate them; do not build production workflows on them.

| Capability | Docs |
|---|---|
| Read-only SQL subset over virtual tables (`POST /v1/query`); never runs user SQL | [SQL.md](docs/SQL.md) |
| Transactional change feed (`GET /v1/events`, SSE `/v1/events/stream`) | [EVENTS.md](docs/EVENTS.md) |
| Lifecycle policies with read-only preview and dry-run-by-default apply | [LIFECYCLE.md](docs/LIFECYCLE.md) |
| Memory snapshots (`/v1/snapshots`) | [SNAPSHOTS.md](docs/SNAPSHOTS.md) |
| Writable copy-on-write memory branches with token-checked, explicit merge (`/v1/branches`) | [BRANCHES.md](docs/BRANCHES.md) |
| OIDC / OAuth 2.0 bearer tokens bound to agents by an admin; OAuth resource mode for remote MCP | [AUTHENTICATION.md](docs/AUTHENTICATION.md) |
| MCP tools over the features above, Studio snapshot and branch screens, JSONL import/export, flagship five-agent example | [INTEGRATIONS.md](docs/INTEGRATIONS.md#mcp-tools), [IMPORT_EXPORT.md](docs/IMPORT_EXPORT.md) |

## Architecture

```
 agents / apps ──► Python SDK · Rust client · CLI ─┐
 MCP hosts ─────► persistora-mcp (stdio, 1 agent key) ┤ HTTP /v1 (Bearer cvx_…)
                                                    ▼
                    persistora-server (Axum/Tokio)
      observe (request id, deadline, metrics) → authenticate (key → principal, rate limit)
      → validate (persistora-core) → optional embedder → storage
                                                    ▼
                    persistora-storage (sqlx)
      per-request tx: SET LOCAL cognivex.tenant_id + statement_timeout
      memories ─ memory_versions ─ audit_events ─ agents ─ api_keys
                                                    ▼
                  PostgreSQL ≥15 + pgvector (RLS FORCEd)
```

Details: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Kubernetes

```bash
helm install persistora-db oci://ghcr.io/persistora-labs/charts/persistora-db --version 0.4.0-alpha.1 \
  -n persistora --create-namespace -f charts/persistora-db/examples/values-external-postgres.yaml
```

The chart deploys the API tier; PostgreSQL comes from a managed service, CloudNativePG,
or (demos only) `deploy/kubernetes/postgres-demo.yaml`. Credentials are always
pre-created Secrets. Guides: [Kubernetes](docs/deployment/KUBERNETES.md) ·
[EKS](docs/deployment/EKS.md) · [Docker](docs/deployment/DOCKER.md) ·
[chart README](charts/persistora-db/README.md). Until the first release is tagged, build the
image yourself and install the chart from the repository.

## Quickstart

Linux with Docker Engine and Compose v2 (tested in CI on every change); macOS with
Docker Desktop is untested; Windows only through WSL 2 (untested). Needs `git`, `bash`,
`curl`, `python3`, about 5 GB of disk and free ports 8080 and 3000.

```bash
git clone https://github.com/Persistora-Labs/persistora-db && cd persistora-db
bash scripts/quickstart.sh    # generates .env secrets, builds and starts PostgreSQL +
                              # Persistora + Studio, seeds a demo tenant, prints its agent keys once
```

Open Studio at http://127.0.0.1:3000 and sign in with the printed `admin` key. The first
build takes a few minutes (measured times and conditions:
[docs/QUICKSTART.md](docs/QUICKSTART.md#measured-times)).

**[docs/QUICKSTART.md](docs/QUICKSTART.md) is the one guide to follow**: prerequisites,
which credential is which, the Studio and terminal walkthrough (store a customer fact,
see the conflict, supersede it with authorization, inspect history and audit), connecting
a LangGraph agent, restart and reset, and troubleshooting. CI's `onboarding` job runs it
verbatim from `git clone` on every change and checks its outputs.

### CLI

The `persistora` CLI ships in the API image (`docker compose exec -e PERSISTORA_API_KEY
persistora persistora …`) or builds with `cargo build --release -p persistora-cli`. With
`PERSISTORA_URL` and `PERSISTORA_API_KEY` set ([without echoing the key](docs/QUICKSTART.md#2-credentials)):

```bash
persistora agent create --name support-bot --role writer      # admin key required
persistora memory add --type semantic "The user prefers dark mode" --importance 0.8
persistora memory search "what theme does the user like?" --limit 5
persistora memory update <id> --content "The user prefers light mode" --reason "corrected"
persistora memory history <id>
persistora memory get <id> --as-of 2026-12-01T00:00:00Z
```

### Python

Installed from the checkout (`pip install -e sdk/python` in a virtual environment); not
on PyPI, and a package of that name there is not ours.

```python
import os
from persistora import Persistora
db = Persistora("http://127.0.0.1:8080", api_key=os.environ["PERSISTORA_API_KEY"])
m = db.memories.create("semantic", "Alice's team runs PostgreSQL 18", user_id="alice")
db.memories.update(m["memory"]["id"], content="Alice's team runs PostgreSQL 17",
                   change_reason="user corrected", expected_version=1)
hits = db.memories.search("which PostgreSQL version?", user_id="alice")["results"]
```

### MCP

```json
{ "mcpServers": { "persistora": {
    "command": "persistora-mcp",
    "env": { "PERSISTORA_URL": "http://127.0.0.1:8080", "PERSISTORA_API_KEY": "cvx_..." } } } }
```

Tools: `memory_store`, `memory_search`, `memory_get`, `memory_update`, `memory_history`,
`memory_context`, `memory_conflicts`, `memory_supersede`, plus (experimental, on `main`
only) batch, segments, the read-only SQL subset, change feed, consolidation, lifecycle
(dry run unless the operator allows apply), snapshot and branch tools; `memory_delete` only with
`PERSISTORA_MCP_ALLOW_DELETE=true`. Full list: [docs/INTEGRATIONS.md](docs/INTEGRATIONS.md#mcp-tools).
No raw SQL, purge or admin operations are exposed to models.

### Studio

![Conflict Resolution in Studio](docs/images/studio/05-conflict-assessment.png)

Studio holds the agent key in memory only (never in browser storage, URLs or logs), locks
when idle or when the key is rejected, and sees exactly what that key may read. Threat
model and screens: [docs/STUDIO.md](docs/STUDIO.md).

### Demo

**AI agents that remember correctly** ([docs/DEMO.md](docs/DEMO.md)): two agents record
contradictory facts; Persistora flags the conflict instead of guessing, an operator
supersedes in Studio, and timelines, as-of reads, context, graph and audit all reflect
it, while a reader agent cannot see another agent's private note. It is an automated
Playwright test in CI with a screenshot per step.

[`examples/agent_demo.py`](examples/agent_demo.py) shows an agent storing memories,
correcting a fact, surviving a server restart, and answering "what did I believe before
the correction?" (`seed` → restart → `recall`). `scripts/e2e.sh` runs it in CI.

## Verification status

| Check | Status |
|---|---|
| `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings` | Passed locally (Windows) and in CI (Linux) |
| `cargo test --workspace`: 42 unit + property tests | Passed locally and in CI |
| 42 database-backed integration / security / concurrency / governance / P1-regression tests (PostgreSQL 18 + pgvector 0.8.7, separate owner and runtime roles) | Passed in CI ([run 46922781068](https://github.com/Persistora-Labs/persistora-db/actions/runs/46922781068)) |
| Python SDK tests (mocked + live) | Passed in CI |
| End-to-end restart demo, CLI and MCP smoke tests | Passed in CI |
| Container build, SBOM, vulnerability scan, cargo-deny, gitleaks | Passed in CI |
| Helm lint / unittest / kubeconform, Kind end-to-end (install → outage → NetworkPolicy → rollback → reinstall), TLS feature tests, arm64 image | Passed in CI ([run 46934938827](https://github.com/Persistora-Labs/persistora-db/actions/runs/46934938827)); details in [DEVELOPMENT_STATUS](docs/DEVELOPMENT_STATUS.md) |
| `0.4.0-alpha.1` readiness (after the move to `Persistora-Labs`) | CI 18/18 and release dry run 7/7 on PR #41 ([47406211721](https://github.com/Persistora-Labs/persistora-db/actions/runs/47406211721), [47406211687](https://github.com/Persistora-Labs/persistora-db/actions/runs/47406211687)); not tagged or published ([FINAL_STATUS](docs/FINAL_STATUS_2026-12-05.md)) |
| Benchmarks | CI smoke runs only, **not comparable** — see [BENCHMARKS.md](docs/BENCHMARKS.md); 10K representative-workload recall@10 = 1.0 in CI; no performance claims are made |

Persistora makes no ACID, durability or zero-data-loss claims beyond what PostgreSQL
provides and what the test suite verifies.

## Documentation

[Architecture](docs/ARCHITECTURE.md) · [Data model](docs/DATA_MODEL.md) ·
[Transactions](docs/TRANSACTION_MODEL.md) · [Storage](docs/STORAGE_ENGINE.md) ·
[Query engine](docs/QUERY_ENGINE.md) · [AI memory](docs/AI_MEMORY.md) ·
[API reference](docs/api/README.md) · [Security model](docs/SECURITY_MODEL.md) ·
[Threat model](docs/THREAT_MODEL.md) · [Operations runbook](docs/operations/RUNBOOK.md) ·
[Docker](docs/deployment/DOCKER.md) · [Kubernetes](docs/deployment/KUBERNETES.md) ·
[EKS](docs/deployment/EKS.md) · [Backup/restore](docs/operations/BACKUP_RESTORE.md) ·
[Scaling](docs/operations/SCALING.md) · [Upgrades](docs/operations/UPGRADES.md) ·
[Troubleshooting](docs/operations/TROUBLESHOOTING.md) · [Release process](docs/RELEASE_PROCESS.md) ·
[Changelog](CHANGELOG.md) ·
[Distributed design](docs/DISTRIBUTED_DESIGN.md) · [Benchmarks](docs/BENCHMARKS.md) ·
[Competitive analysis](docs/COMPETITIVE_ANALYSIS.md) · [Roadmap](docs/ROADMAP.md) ·
[Development status](docs/DEVELOPMENT_STATUS.md) · [ADRs](docs/adr/) ·
[Studio](docs/STUDIO.md) · [TypeScript SDK](docs/SDK_TYPESCRIPT.md) · [Integrations](docs/INTEGRATIONS.md) ·
[Demo](docs/DEMO.md) · [Positioning](docs/business/PRODUCT_POSITIONING.md) ·
[Competitive positioning](docs/business/COMPETITIVE_POSITIONING.md) ·
[Contributing](CONTRIBUTING.md) · [Security policy](SECURITY.md) · [AGENTS.md](AGENTS.md)

## License

Apache License 2.0. See [LICENSE](LICENSE) and [NOTICE](NOTICE).
