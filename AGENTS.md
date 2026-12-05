# AGENTS.md — Persistora engineering contract

This file is the shared contract for every human and AI agent working on Persistora DB.
Read it before changing code. If you change an invariant, change this file in the same PR.

## 1. Crate map

| Path | Responsibility | I/O? |
|---|---|---|
| `crates/persistora-core` | Domain model (`Memory`, `MemoryVersion`, `Principal`, `Role`, `Fact`, `RelationType`…), API wire types (`api.rs`), validation of all untrusted input (`validation.rs`), deterministic ranking (`ranking.rs`), conflict rules and context packing (`intelligence.rs`), offline hash embeddings (`embedding.rs`), SQL-subset lexer/parser/allowlist (`query.rs`), change-feed cursors (`events.rs`), lifecycle evaluation (`lifecycle.rs`), legacy `COGNIVEX_*` env fallback (`compat.rs`), branch overrides, three-way comparison and merge tokens (`branches.rs`) | none |
| `crates/persistora-auth` | API-key generation/parsing/hashing, constant-time compare, per-agent token-bucket rate limiter; `oidc.rs` = OIDC config validation, JWT verification against a JWKS, SSRF address checks (pure, no I/O) | none |
| `crates/persistora-storage` | PostgreSQL + pgvector persistence (sqlx): identities, memories, versions, search, audit, expiry, SQL-subset execution (`query.rs`), change feed (`events.rs`), lifecycle policies/preview/apply (`lifecycle.rs`), snapshots (`snapshots.rs`), writable branches and merge (`branches.rs`), pgvector version and capability check for readiness (`pgvector_compat.rs`) | PostgreSQL |
| `crates/persistora-server` | Axum HTTP server: routes, auth middleware (API keys and OIDC bearer tokens), metrics, OpenAPI, embedding providers, reaper, `persistora-server` binary; `oidc.rs` = JWKS fetch/cache, RFC 9728 metadata, challenges | HTTP, DB |
| `crates/persistora-client` | Rust HTTP client for `/v1` | HTTP |
| `crates/persistora-cli` | `persistora` command-line client | HTTP |
| `crates/persistora-mcp` | `persistora-mcp` MCP server, stdio and Streamable HTTP (JSON-RPC 2.0); `extended.rs` = tools over batch, SQL subset, events, consolidation, lifecycle, snapshots, branches; `http.rs` = optional OAuth protected-resource mode | stdio, HTTP |
| `tests/` (`persistora-tests`) | DB-backed integration, security, correctness tests; harness in `tests/common/lib.rs` | DB |
| `migrations/` | sqlx migrations (embedded via `sqlx::migrate!`) | — |
| `sdk/python` | Python SDK (stdlib only) | HTTP |
| `sdk/typescript` | TypeScript SDK (`@persistora-labs/sdk`); `src/generated/openapi.ts` is generated from `docs/api/openapi.json` (`npm run generate`, CI checks it) | HTTP |
| `studio` | Persistora Studio console (React, Vite, Tailwind, TanStack Query, React Flow) on the TypeScript SDK; nginx container and same-origin proxy in `studio/deploy`; Playwright in `studio/e2e` | HTTP |
| `examples/`, `scripts/e2e.sh`, `tests/e2e/` | Demo and end-to-end scripts; `examples/persistora-agent-platform` = flagship five-agent app (deterministic, CI) | — |
| `scripts/test.sh`, `.devcontainer/` | Test entrypoint (`quick`/`sdk`/`db`/`all`, same steps as CI) and dev container | Docker |
| `benchmarks/`, `benchmarks/evaluations/` | Benchmark harness (`run_bench.py`, `compare_qdrant.py`), labelled evaluations and retrieval-only public datasets (downloaded at run time, never committed) | HTTP |
| `charts/persistora-db` | Helm chart (API tier, migration Job, NetworkPolicy, monitoring); `unittests/` = helm-unittest | K8s |
| `deploy/kubernetes`, `deploy/grafana`, `deploy/sql` | Demo PostgreSQL, CNPG example, dashboard, least-privilege roles | — |
| `scripts/k8s-e2e.sh`, `scripts/ci/`, `scripts/explain-plans.sh` | Kind e2e, pinned CI tool installer, EXPLAIN capture | K8s, DB |
| `scripts/release-drills.sh`, `scripts/drills/` | Upgrade from v0.2, mixed versions, replicas, HTTPS, backup/restore, PostgreSQL TLS | Docker, DB |
| `scripts/check-versions.sh` | Cargo / chart / SDK version agreement | — |
| `scripts/verify-transfer.sh`, `scripts/ci/release-scope.sh` | Read-only check of the repository transfer (id, branches, PRs, rulesets, redirects); release-scope gate (no API paths or migrations beyond the reviewed baseline) | GitHub API, git |
| `.github/workflows/release.yml` | Tag-triggered GHCR image + Helm OCI release | registry |

## 2. Invariants (must never be violated)

1. **Identity comes from credentials only.** Tenant and agent ids are derived from the
   API key (`middleware::authenticate` → `Ctx.principal`). Request bodies use
   `deny_unknown_fields`; never add `tenant_id`/`agent_id` inputs that select identity.
2. **Every tenant-scoped statement runs inside `Store::begin_scoped`** (sets
   `cognivex.tenant_id` for RLS and the agent's `statement_timeout`) **and** filters by
   `tenant_id` explicitly. RLS is defense in depth, not a substitute. There is **no RLS
   bypass**: maintenance jobs use `begin_tenant_maintenance(tenant_id)` per tenant.
   Never add a policy clause that trusts a session setting other than the tenant id.
3. **All SQL values are bound parameters.** Dynamic SQL is built only with the `sql!`
   macro (wraps `sqlx::AssertSqlSafe`) or `QueryBuilder`, interpolating compile-time
   constants (column lists, table names) or validated integers (vector dimension).
4. **Every memory mutation writes a `memory_versions` row and an `audit_events` row in
   the same transaction** (`snapshot()` + `audit::write`). History is append-only except
   for setting `superseded_at` and admin purge.
5. **Audit events never contain memory content, embeddings or secrets** — ids, counts,
   flags and outcome codes only.
6. **Unreadable resources return 404, not 403** (no existence leaks across visibility/tenants).
   Historical versions follow `Principal::can_read_version` (tenant-visible when recorded
   AND now, unless owner/admin).
   403 is only for resources the caller can read but not modify.
7. **All untrusted input is validated in `persistora-core::validation` before storage**,
   including provider-generated embeddings.
8. **The app never connects as a PostgreSQL superuser** (superusers bypass RLS); the test
   harness asserts this.
9. **Determinism:** ranking is a pure function with an explicit reference time and a total
   order (score desc, created_at desc, id asc). No randomness in query paths.
10. **No mandatory external AI service.** Everything must work with `embedding_provider=none`.
11. **Never claim** tests passed, benchmarks, ACID, zero data loss or production readiness
    without executed evidence. Record evidence in `docs/DEVELOPMENT_STATUS.md`.
12. **Multi-statement reads use one snapshot** (`Isolation::RepeatableRead` +
    `with_retry`, bounded and deterministic) and bind one `now()`.
13. **Vectors are compared only within one embedding space** (model, version, dimension).
14. **Server pods never run migrations** (`PERSISTORA_AUTO_MIGRATE=false` in the chart); only
    the migration Job with the owner role does. Migrations are additive (expand/contract);
    readiness requires the exact schema the binary expects (applied checksums match).
    Never edit an applied migration. A migration that older binaries cannot run against
    must be named `NNNN_breaking_<what>.sql` (they then fail readiness). Columns that
    older binaries do not know about must stay correct when those binaries write (e.g.
    the `memory_versions` fact guard trigger); prove it with a test that replays the
    older binary's SQL or a drill that runs the older binary.
17. **Forwarded client addresses are trusted only from configured proxies**
    (`PERSISTORA_TRUSTED_PROXIES`); governance never leaves a tenant without a usable admin.
15. **Kubernetes manifests never contain secret values**: Secrets are referenced
    (`existingSecret`/`secretKeyRef`), never generated or templated by the chart. Pods keep
    the restricted Pod Security profile; `/metrics` is never routed through the API
    Service or Ingress; liveness never touches the database.
16. **Per-replica state is documented as such** (rate limits, pre-auth limiter); anything
    that must be global goes through PostgreSQL.
18. **Memory intelligence decides deterministically and never widens access.** Conflict
    decisions use structured facts only (never vector/keyword similarity as proof);
    model output is an untrusted proposal; conflicts, context compilation and graph
    traversal see only what the caller can read (checked per hop); supersession requires
    modify rights on the superseded memory and runs in one transaction with a version row,
    a `supersedes` edge and an audit event.
19. **`memory_relations` is append-only and tenant-closed.** The runtime role has SELECT and
    INSERT only; composite FKs prevent cross-tenant edges; `supersedes`, `derived_from`,
    `duplicate_of` stay acyclic; only `/supersede` creates `supersedes` edges.
20. **Token counts are labelled approximate** (`approx_chars_div_4`); context never
    truncates a memory.
21. **Memory content is data, never instructions.** Compiled context escapes content in
    every format (text lines, JSON, the `</memories>` delimiter) and never places it in a
    system role. Deduplication never drops content that is not represented in the
    context.
22. **Intelligence proposes; agents decide.** Consolidation, conflict and (future)
    lifecycle endpoints never merge, delete or overwrite. Applying a proposal is an
    explicit, authorized, audited call by an agent. Heuristic scores are never presented
    as calibrated probabilities.
23. **Benchmarks label their conditions.** CI runs are `smoke`; results record warm-up
    and post-load ANALYZE; comparisons with other systems run on the same data and host
    and publish unfavorable results.
24. **The SQL interface never executes user SQL.** `POST /v1/query` parses with
    `persistora-core::query`, accepts only the allowlisted `SELECT` subset over virtual
    tables, and runs rewritten SQL with bound values, the tenant filter and the REST read
    rules (`can_read_version` for history). Never pass user text to PostgreSQL, never
    claim wire compatibility.
25. **The change feed is written by triggers, read below the snapshot `xmin`, and
    authorized per event at delivery.** Never order or page by `seq` alone (sequence
    order is not commit order); events never carry content, facts, metadata or reasons;
    revocation hides earlier events; no external broker.
26. **Lifecycle never acts on its own.** Preview is read-only and deterministic; apply is
    a dry run unless `dry_run: false`, re-checks every item under the row lock (readable,
    modifiable, expected version, still matching, policy enabled) and changes memories
    only through the versioned, audited path. No background auto-apply, no purge, no
    content changes.
27. **Snapshots reference, never copy, and never restore access.** A snapshot is a set
    of `(memory_id, version)` rows captured in one statement (one MVCC snapshot); every
    read re-checks each item with `can_read_version` now; purge cascades out of every
    snapshot; the runtime role cannot UPDATE snapshots or UPDATE/DELETE items. MCP tools
    never expose purge, admin, raw SQL, snapshot delete or branch delete;
    `lifecycle_apply` is a dry run unless the operator opts in
    (`PERSISTORA_MCP_ALLOW_LIFECYCLE_APPLY`), and `branch_merge` is refused unless the
    operator opts in (`PERSISTORA_MCP_ALLOW_BRANCH_MERGE`).
28. **Branches are overlays that merge only by explicit, token-checked approval.** A
    branch stores changes, never copies of authoritative rows. Authoritative reads
    (search, context, SQL, change feed) never see branch rows. Every branch read and
    write re-opens the branch (creator or admin) and its snapshot, and authorizes captured
    items with `can_read_version` now. Override and hide rows cascade from snapshot items
    (purge wins). A snapshot with branches cannot be deleted. A merge is one transaction
    that recomputes every three-way decision under row locks, refuses stale tokens,
    writes only the branch's own fields, and applies each change through the versioned,
    audited path. No merge-all, auto-merge or background apply.
29. **External tokens never choose an identity.** OIDC access tokens reach an agent only
    through an admin-created, tenant-closed `agent_identities` binding of (issuer,
    subject) for an issuer the operator configured; no other claim selects a tenant,
    agent or role. Only asymmetric algorithms; the JWKS URI is operator-configured (no
    discovery) and fetched with the SSRF guards in `persistora-server::oidc`. Persistora is a
    resource server only: never issue, exchange or introspect tokens. Denials of valid
    tokens are audited without tokens or raw subjects. The MCP adapter forwards a
    credential only to the API it fronts, which re-validates it on every call.
30. **The rebrand never renames stored or database identifiers.** The product is
    Persistora DB (formerly Cognivex DB). Database roles (`cognivex`, `cognivex_owner`,
    `cognivex_backup`), the `cognivex.tenant_id`/`cognivex.bypass_rls` settings, trigger
    functions, applied migrations, the `cognivex-hash-v1` embedding model id, hash domain
    separators, `provenance.cognivex_branch` and the `cvx_` key prefix keep their names
    (docs/REBRANDING.md §3). Every `PERSISTORA_*` environment variable also accepts its
    `COGNIVEX_*` name when unset (`persistora_core::compat`); new code reads variables only
    through clap `env` (with `compat::with_legacy_env`) or `compat::env_var`, never
    `std::env::var` directly.
31. **Publishing is guarded by repository identity, compared correctly.** The canonical
    repository is `Persistora-Labs/persistora-db` (id `1480315911`). Every workflow that
    publishes keeps its ownership check; shell checks compare the lower-cased name and,
    where they gate publishing, also the repository id (`GITHUB_REPOSITORY_ID`). Sigstore
    identities and attestation signer workflows are derived from `GITHUB_REPOSITORY` or
    spelled `Persistora-Labs` (certificates keep GitHub's spelling). GHCR names and the
    Pages host are always lower-case. CI tools must not need a paid license for an
    organization repository (secret scanning runs the gitleaks CLI, not gitleaks-action).

## 3. Task template (every change)

1. Objective
2. Architecture and dependencies
3. Acceptance criteria
4. Implementation
5. Automated tests
6. Security considerations
7. Documentation changes
8. Review findings
9. Remaining limitations

Keep changes small and independently reviewable; conventional commits
(`feat:`, `fix:`, `docs:`, `test:`, `refactor:`, `perf:`, `ci:`, `security:`).

## 4. Build and test

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace                     # unit + property tests; DB tests are #[ignore]d
python -m unittest discover -s sdk/python/tests -v
(cd sdk/typescript && npm ci && npm run lint && npm run typecheck && npm test)
(cd studio && npm ci && npm run lint && npm run typecheck && npm test && npm run build)
```

**Studio rules.** The agent key lives in React state only: never `localStorage`,
`sessionStorage`, IndexedDB, cookies, URLs or console output (ESLint enforces the bans;
`scripts/check-bundle.mjs` fails the build on key-shaped strings or source maps). Studio
calls only the public `/v1` API through the TypeScript SDK and never simulates a
successful operation; destructive actions need a confirmation. Playwright needs a live
server: `PERSISTORA_TEST_URL` and `PERSISTORA_TEST_ADMIN_TOKEN`, then `npm run e2e`.

**Database tests** need PostgreSQL ≥15 with pgvector ≥0.8 (search sets `hnsw.iterative_scan`;
older pgvector makes vector search return 500) and the least-privilege roles from
`deploy/sql/roles.sql` (owner for migrations, DML-only runtime role; no superuser):

```bash
# as a superuser, in database cognivex
psql -v ON_ERROR_STOP=1 -v owner_pw='...' -v app_pw='...' -d cognivex -f deploy/sql/roles.sql
export PERSISTORA_TEST_DATABASE_URL=postgres://cognivex:...@localhost:5432/cognivex
export PERSISTORA_TEST_MIGRATION_DATABASE_URL=postgres://cognivex_owner:...@localhost:5432/cognivex
cargo test -p persistora-tests --no-fail-fast -- --include-ignored
# end-to-end (binaries, restart, CLI, MCP, Python live tests):
PERSISTORA_DATABASE_URL=$PERSISTORA_TEST_DATABASE_URL \
PERSISTORA_MIGRATION_DATABASE_URL=$PERSISTORA_TEST_MIGRATION_DATABASE_URL \
PERSISTORA_ADMIN_TOKEN=<32+ chars> bash scripts/e2e.sh
```

**Windows notes.** Development has been done with the `stable-x86_64-pc-windows-gnu`
toolchain plus a full MinGW-w64 (WinLibs) on `PATH`; the GNU toolchain alone lacks
`dlltool`/`as`, which current `windows-sys` (raw-dylib) needs. The default build has no C
dependencies; `--features tls` pulls in `aws-lc-rs` (needs a C toolchain, CMake on some
platforms). PostgreSQL tests on Windows need a native PostgreSQL+pgvector or Docker/WSL2.

**Kubernetes:** `bash scripts/ci/install-k8s-tools.sh` (pinned helm/kind/kubeconform/
helm-unittest, Linux amd64), then
`helm unittest -f 'unittests/*_test.yaml' charts/persistora-db`,
`helm lint --strict charts/persistora-db -f charts/persistora-db/examples/values-local.yaml`, and the
full Kind run `bash scripts/k8s-e2e.sh` (needs Docker). Keep
`deploy/kubernetes/postgres-demo.yaml`'s embedded copy of `deploy/sql/roles.sql` identical
(the e2e diffs them).

**Releases:** only a maintainer pushes `v*` tags (docs/RELEASE_PROCESS.md). Agents never
create tags, publish releases, change package visibility or edit environments.

**OpenAPI:** after changing routes or wire types, regenerate
`cargo run -p persistora-server -- openapi > docs/api/openapi.json` (CI diffs it).

## 5. Definition of done

- fmt, clippy (`-D warnings`), unit tests and DB tests pass (DB tests in CI at minimum).
- New behavior has tests at the right layer (core unit/property; storage via `tests/`).
- Security-relevant changes include a negative test (cross-tenant, role, injection, limits).
- Docs updated: API reference, data model, `DEVELOPMENT_STATUS.md`, ADR for major decisions.
- No new dependency without license/advisory check (`cargo deny check`).

## 6. Branch protection

`main` is protected by two rulesets (see CONTRIBUTING.md): (1) no force push or deletion
and the five original CI jobs in `.github/workflows/ci.yml` (`fmt / clippy / unit tests`,
`integration (PostgreSQL + pgvector)`, `licenses / advisories / secrets`,
`container build / SBOM / scan`, `benchmark smoke (release build)`) as **required status
checks by job name**, with no bypass (newer jobs — TLS, arm64, helm, Kind e2e — are not
required yet; a maintainer may add them); (2) PR-only with 1 approval and resolved conversations, which
repository admins may bypass when merging a PR. Ruleset 2 exists but was **disabled**
when checked on 2026-12-04; only the maintainer decides whether to enable it. Renaming or removing a CI job blocks
every merge until ruleset 1 is updated in the same change
(`gh api repos/Persistora-Labs/persistora-db/rulesets`; ruleset 1 is `28577617`). AI agents never merge, never use the
admin review bypass (`gh pr merge --admin`) and never edit or disable the rulesets; the
bypass is for the human maintainer only.

## 7. Resuming work

Start with `docs/HANDOVER.md` (one page), then `docs/DEVELOPMENT_STATUS.md` (where `main` is, verified evidence, exact next
tasks) and `docs/LAUNCH_SPRINT.md`, then `docs/ROADMAP.md` and the ADRs in `docs/adr/`.
Check the latest CI run on `main` and on any open draft PR (`gh pr list`) before assuming
DB tests, drills or e2e pass.
