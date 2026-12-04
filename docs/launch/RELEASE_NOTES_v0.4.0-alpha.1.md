# Draft release notes: Persistora DB v0.4.0-alpha.1

> **Draft for the maintainer.** Paste the text below the line into the draft GitHub
> release that `release.yml` creates, **above** the generated image, chart and verification
> block. Replace nothing in that block: it carries the real digests. Do not publish before
> RELEASE_CHECKLIST.md §4–§5 pass. If the npm package is published by hand for this first
> version (RELEASE_CHECKLIST.md §1.4), keep the provenance sentence below.

---

**Persistora DB `v0.4.0-alpha.1` — public alpha. Not production-ready.**

Persistora DB is open-source (Apache-2.0), governed memory infrastructure for autonomous
AI agents, built on PostgreSQL + pgvector. *The database for autonomous intelligence.*

This is the first public release. It is an **alpha**: APIs may change, there has been no
external security audit, and nothing here is a production-readiness, durability or
performance claim beyond what PostgreSQL provides and what the test suite verifies
([DEVELOPMENT_STATUS.md](https://github.com/Persistora-Labs/persistora-db/blob/v0.4.0-alpha.1/docs/DEVELOPMENT_STATUS.md)).

### What is in it

- Agent memories (episodic, semantic, procedural, working) with private and tenant-shared
  visibility, per-agent API keys and roles (admin, writer, reader), tenant isolation in
  queries and PostgreSQL row-level security, and an append-only audit log without content.
- Bitemporal history: every change is a version; `as_of` reads and searches.
- Hybrid retrieval: full-text + pgvector + metadata filters, deterministic and explainable
  (per-result score breakdown). Works offline with no external AI service.
- Memory intelligence: structured facts, deterministic conflict detection, transactional
  supersession with history, a typed relationship graph, token-budgeted context
  compilation, and consolidation proposals that never merge on their own.
- Batch ingestion and transcript segmentation.
- Interfaces: REST `/v1` + OpenAPI 3.1, `persistora` CLI, Rust client, Python SDK,
  TypeScript SDK, MCP server (`persistora-mcp`, stdio and Streamable HTTP), and
  **Persistora Studio**, a browser console for operators.
- Deployment: multi-arch images (amd64 + arm64, distroless, non-root, signed, with SBOM
  and provenance) and a Helm chart with both image digests pinned.

### Experimental

Included, built, documented and DB-tested in CI, but **experimental**: APIs, wire
formats and storage may change in any later release without a deprecation period.

- **SQL query interface** (`POST /v1/query`): a read-only, allowlisted `SELECT` subset
  over virtual tables. It never runs user SQL and is not PostgreSQL wire-compatible.
- **Transactional event streams** (`GET /v1/events`, SSE `/v1/events/stream`).
- **Lifecycle policies**: read-only preview; apply is a dry run unless asked otherwise.
- **Memory snapshots** (`/v1/snapshots`).
- **Writable memory branches** (`/v1/branches`) with token-checked, explicit merge.
- **OIDC authentication**: bearer tokens bound to agents by an admin; OAuth
  protected-resource mode for remote MCP.

### Install

```bash
helm install persistora-db oci://ghcr.io/persistora-labs/charts/persistora-db --version 0.4.0-alpha.1 \
  -n persistora --create-namespace -f values.yaml          # PostgreSQL ≥15 + pgvector is yours
pip install persistora==0.4.0a1                            # if published (see below)
npm install @persistora-labs/sdk@next                      # if published (see below)
```

Quickstart with Docker Compose, Studio included: `bash scripts/quickstart.sh`
([QUICKSTART.md](https://github.com/Persistora-Labs/persistora-db/blob/v0.4.0-alpha.1/docs/QUICKSTART.md)).

### Upgrading from a Cognivex build

The project was called Cognivex DB until December 2026 and was never released under that
name. `COGNIVEX_*` settings and `import cognivex` still work (deprecated). Database roles,
migrations and the `cvx_` key prefix are unchanged. Compose installs keep their data with
`COMPOSE_PROJECT_NAME=cognivex`; Helm installs are installed next to the old release
([REBRANDING.md §3](https://github.com/Persistora-Labs/persistora-db/blob/v0.4.0-alpha.1/docs/REBRANDING.md)).

### Known limitations

See [DEVELOPMENT_STATUS.md](https://github.com/Persistora-Labs/persistora-db/blob/v0.4.0-alpha.1/docs/DEVELOPMENT_STATUS.md)
and [ROADMAP.md](https://github.com/Persistora-Labs/persistora-db/blob/v0.4.0-alpha.1/docs/ROADMAP.md). In short:
single PostgreSQL primary (no built-in replication or sharding); rate limits are per API
replica; benchmarks in CI are smoke runs, not comparable performance claims; the EKS guide
was not executed on AWS.

**SDK packages:** [state for this release: published / not yet published — maintainer
fills in]. The npm package `0.4.0-alpha.1` was published by hand and has no npm
provenance; provenance applies from the next version on.

Full changes: [CHANGELOG.md](https://github.com/Persistora-Labs/persistora-db/blob/v0.4.0-alpha.1/CHANGELOG.md).
