# Changelog

All notable changes to this project are documented here. Format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow SemVer.

## [Unreleased] — Code scanning and Dependabot fixes (branch `security/codeql-dependabot-2026-12`)

### Security
- **serde_json 1.0.157** (workspace floor raised from 1.0.154): RUSTSEC-2026-0650. A body
  nesting `"$serde_json::private::RawValue"` strings escaped the 128-level depth limit and
  overflowed the stack, crashing the process. sqlx turns on serde_json's `raw_value`
  feature, so this was reachable from `POST /mcp`, which parses the body before any
  credential is checked in API-key mode, and from authenticated API requests through
  `metadata` / `provenance` fields (`serde_json::Value`). Also fixes
  RUSTSEC-2026-0649 and RUSTSEC-2026-0659.
- Yanked crates updated so `cargo deny` passes again: serde, serde_core and serde_derive
  1.0.229 → 1.0.230, ecdsa 0.17.0 → 0.17.1.
- **TypeScript SDK:** the client trims trailing `/` from `baseUrl` with a loop instead of
  `/\/+$/`, which backtracked quadratically on a long run of `/` (CodeQL
  `js/polynomial-redos`).
- **Website:** `css-what` pinned to `^8.1.0` with an npm override (GHSA-2xp8-p559-r942,
  GHSA-9j36-46c5-8qff, GHSA-4x64-245j-54h4). Astro pulls it in through svgo, whose latest
  release still asks for `^7`.

### Tests
- `crates/persistora-mcp/src/http.rs`: the advisory's 400-layer RawValue payload (1.7 MB) gets a
  400 from `POST /mcp`, and the server keeps serving.
- `sdk/typescript/test/unit/client.test.ts`: trailing slashes are dropped, and a 200 000
  `/` base URL is handled in linear time.

## [Unreleased] — Phase 4 customer onboarding (branch `codex/phase4-onboarding`)

### Fixed
- **One quickstart, executed.** docs/QUICKSTART.md is the canonical guide: prerequisites
  and tested platforms, the three credentials, Studio sign-in, a structured customer fact,
  a conflict, a writer's 403 and the admin's supersession, current state, history and
  audit, a LangGraph agent, restart and reset, troubleshooting. CI's new `onboarding` job
  runs it verbatim from `git clone` and checks every documented output. The README and the
  website link to it (the website page uses the same commands, checked in CI).
- **Published paths that failed when followed literally:** creating a tenant by hand
  returned 401 (the operator token is in `.env`, not the shell); the CLI section ran a
  binary that is not on `PATH` and reused a tenant name (409); `python` and `pip install`
  outside a virtual environment fail on stock Ubuntu 24.04 and 26.04.
- **Studio:** when the API is down, Studio explains it instead of showing nginx's raw
  504 page; a partly filled structured fact is refused with the missing fields instead of
  being dropped; a writer who may not supersede is told why; a new tenant's explorer says
  what to do next; the fact fields stack on phones.
- **Claims:** "about five minutes" removed; measured times with their conditions are in
  the guide. Warnings that the PyPI and npm package names are not ours yet.

### Tests
- `scripts/drills/onboarding.py` (runs the guide, checks outputs, redacts keys;
  `check-sync`), `studio/e2e/onboarding.spec.ts` (the Studio first run, desktop and
  390 px), `studio/src/screens/onboarding.test.tsx` (error messages, partial facts), and
  an idle-lock test in `session.test.tsx`.

## [Unreleased] — Phase 3 operations verification (PR #55, branch `codex/phase3-operations`)

### Fixed
- **Change feed after a logical restore.** The documented step only emptied the feed and
  claimed that old cursors then get 410 `cursor_expired`. That holds only while the
  restored cluster's transaction counter is below the cursor. Once the counter passes it,
  or when the target is another database of the same cluster, a pre-restore cursor was
  accepted silently. The new `deploy/sql/reset-event-feed.sql` also records a horizon for
  every tenant, so those cursors get the 410. The remaining case and the instruction to
  resynchronise every consumer are documented (EVENTS.md, BACKUP_RESTORE.md).
- **Compose builds name their commit.** `scripts/quickstart.sh` passes the git commit to
  the image builds. Before, the images' revision label and the server's startup log said
  `unknown`.
- **Operations docs.** RUNBOOK.md restored as the runtime role, which cannot work under
  FORCE ROW LEVEL SECURITY; it now links to the one procedure in BACKUP_RESTORE.md. Stale
  "untested" statements about restore and HTTPS are gone. The hard-coded table count is
  replaced by the schema inventory. UPGRADES.md separates configuration upgrades, binary
  upgrades, API-tier rollback and database recovery, each with its evidence.

### Tests
- Release drill 5 seeds every current durable surface. It checks an API crash, graceful
  drain and an API-tier rollback (v0.2 on the current schema). It restores into a fresh
  cluster and compares every table and the schema objects before any API traffic,
  reproduces and fixes the change-feed cursor gap, and re-verifies every surface and its
  access rules through the API.
- `scripts/drills/compose-ops.sh` (CI `quickstart`) covers build identity, pinned
  versions, roles, secrets in logs, an API SIGKILL, a PostgreSQL outage (readiness,
  liveness, refused writes, recovery, idempotent retry), a PostgreSQL SIGKILL, and a
  graceful stop.

## [Unreleased] — Phase 2 security review (PR #54, branch `codex/phase2-security`; also carries the Phase 1 evidence)

### Security
- **Governance mutations re-check the caller under the admin lock.** Creating an agent,
  rotating keys and binding or revoking an OIDC identity now fail with 403 when the
  calling admin was disabled or demoted after its request authenticated (agent updates
  and key revocation already did). Before, such a request could still complete, for
  example create a new admin agent.
- **Lifecycle apply locks the policy row.** A real apply reads the policy `FOR SHARE`, so
  a concurrent disable either waits for the item or is seen by it (`policy_disabled`).
- **MCP OAuth pre-check caches only successful checks.** A `429` from the API (possibly
  from its pre-authentication limiter, which answers before checking the credential) is
  no longer cached as an accepted credential for 30 s.
- **JWKS SSRF filter** also refuses IPv4 wrapped by 6to4 (`2002::/16`) and Teredo
  (`2001::/32`), site-local `fec0::/10`, discard-only `100::/64`, the IPv6 benchmarking,
  ORCHID and documentation (`3fff::/20`) blocks, and `192.88.99.0/24`.
- `PERSISTORA_EMBEDDING_URL` is no longer printed by `--help`.

### Fixed
- **Studio: rotating your own keys no longer loses the new key.** The session locks at
  once and the lock screen shows the new key once, with "Sign in with the new key".
  Before, a refetch with the revoked key locked the session and discarded the dialog
  holding the only copy (a sole admin could lose every usable key).
- **Studio: a 401 from the live event stream locks the session**, like every other 401.
- **CI: the Studio container smoke test no longer fails depending on timing.** It piped
  `docker logs` into `grep -q` under `pipefail`, so `docker logs` could get SIGPIPE after
  `grep` matched; it now captures the logs before searching them.

### Documentation
- SECURITY_MODEL §8: tables without RLS (`agent_identities`, `audit_events`),
  application-enforced append-only history, the supersession successor id, MCP over
  HTTP sharing one pre-authentication budget. AUTHENTICATION.md and INTEGRATIONS.md:
  MCP over HTTP pilot restriction. STUDIO.md: rotation handoff, stream 401, Playwright
  traces. DEVELOPMENT_STATUS.md: Phase 2 findings and evidence.

## [Unreleased] — Phase 1 core correctness (PR #52, merged 2026-12-05)

### Fixed
- **Readiness refuses pgvector older than 0.8.0 (D4).** Before, `/ready` returned 200
  and `schema-status` reported ready on pgvector 0.7.4 while approximate and adaptive
  vector search failed with HTTP 500 (`hnsw.iterative_scan` was added in pgvector
  0.8.0). The server now reads the installed extension version (parsed numerically) and
  confirms the loaded library defines `hnsw.iterative_scan`. `/ready` returns 503 until
  it does. `schema-status` reports a `pgvector` object (`status`, `version`, `minimum`,
  `remedy`) and exits 1, so the Helm migration-wait init container names the cause.
  `migrate` and `serve` log the remedy (`ALTER EXTENSION vector UPDATE;`). New gauge
  `persistora_pgvector_supported`; `persistora_schema_ready` is unchanged (schema only).
  No migration added or changed.
- **Segment context keeps evidence from a memory longer than the budget.** With
  `granularity: "segment"`, a long memory whose segments were all retrieved became one
  excerpt as long as the memory, which was always omitted. Spans now merge best first
  and only while the excerpt fits `max_tokens` on its own. When every merge fits, the
  output is unchanged.

### Added
- `scripts/drills/pgvector-compat.sh` and the CI job `pgvector compatibility (0.7.4
  refused, 0.8.0 ready)`.
- `tests/workflow/customer_conflict.rs`: the Phase 1 acceptance workflow (two agents,
  a structured conflict, operator resolution, history, audit, restart) as one DB test.

## [0.4.0-alpha.1] — Unreleased (proposed first public alpha; not tagged)

The first public alpha of Persistora DB, released from `main` (release path B,
docs/REBRANDING.md §5) once a maintainer approves and tags it. **Alpha: not
production-ready, no external security audit.** It contains everything in the
`Unreleased` sections below this one and in `0.3.0-alpha.1` (never tagged).

### Experimental
These ship in this release but may change in any later release without a deprecation
period: the **SQL query interface** (`POST /v1/query`, read-only subset over virtual
tables), **transactional event streams** (`GET /v1/events`, SSE `/v1/events/stream`),
**lifecycle policies** (preview, dry-run-by-default apply), **memory snapshots**
(`/v1/snapshots`), **writable memory branches** (`/v1/branches`, token-checked explicit
merge) and **OIDC authentication** (admin-bound bearer tokens, OAuth resource mode for
remote MCP).

### Changed
- Version `0.4.0-alpha.1` everywhere: crates, chart `version`/`appVersion`, Python SDK
  `0.4.0a1`, TypeScript SDK, Studio, website, OpenAPI `info.version`, MCP `serverInfo`
  (`scripts/check-versions.sh`). No migration added or changed.
- The repository moved to `Persistora-Labs/persistora-db` (same repository id
  `1480315911`; old URLs redirect). Links use GitHub's canonical owner spelling
  `Persistora-Labs`; GHCR and Pages names stay lower-case.
- Studio screenshots in `docs/images/studio/` are fresh Persistora Studio captures from
  CI Playwright.

### Added
- `scripts/demo-cli.sh`: the three-minute CLI demo (docs/business/launch/LIVE_DEMO_3MIN.md,
  demo B) as an executable script with an assertion on every beat; the CI `quickstart`
  job runs it with `embedding_provider=none`, including a server restart.

### Fixed
- CI secret scanning: `gitleaks-action` refuses organization repositories without a
  paid license, which failed the required check `licenses / advisories / secrets` after
  the transfer. CI now runs the gitleaks CLI (MIT, pinned 8.30.1, sha256-verified) with
  the same rules over the full history.
- Release verification compared cosign identities and attestation signer workflows
  against a lower-cased repository name that Sigstore certificates (which keep
  `Persistora-Labs`) never match; it is now derived from `GITHUB_REPOSITORY`.

### Security
- `publish-packages.yml` compares the repository name case-insensitively and also
  requires the repository id `1480315911` before publishing (fail-closed).

## [Unreleased] — Repository migration preparation

### Fixed
- README no longer says the repository has moved: it is still `vsakati6691/COGNIVEX`
  until the maintainer transfers it. The feature list separates what the first public
  alpha would contain from the experimental v0.4 work on `main` (SQL subset, change feed,
  lifecycle, snapshots, branches, OIDC), which was listed as "planned" in places.
- The website marks those features "Experimental (v0.4)" instead of "Planned", and MCP
  over Streamable HTTP as implemented.
- `scripts/quickstart.sh` stops, instead of starting on an empty database, when a
  pre-rebrand Compose volume `cognivex_pgdata` exists; REBRANDING.md §3.1 gives the
  choices (`COMPOSE_PROJECT_NAME=cognivex` keeps the data). CI checks the refusal.

### Security
- `publish-packages.yml` refuses to publish from any repository other than
  `persistora-labs/persistora-db` (fail-closed, like `release.yml`).

### Added
- `scripts/verify-transfer.sh`: read-only check that the transfer kept the repository id,
  branches, PRs, Actions history, required checks and redirects.
- `scripts/ci/release-scope.sh`: fails if a release candidate adds API paths or
  migrations over the reviewed baseline, or edits an applied migration.

## [Unreleased] — Rebrand: Cognivex DB is now Persistora DB

Nothing is tagged, published or transferred. Details, legacy identifiers and the
maintainer's migration steps: [docs/REBRANDING.md](docs/REBRANDING.md). Entries below
this one use the old names as they were written.

### Changed
- **Product, organization and repository.** The product is Persistora DB by Persistora
  Labs ("The database for autonomous intelligence."). The repository is
  `persistora-labs/persistora-db` once the maintainer transfers it; the old URLs redirect.
- **Names.** Crates `persistora-*`; binaries `persistora-server`, `persistora` (CLI) and
  `persistora-mcp`; images `ghcr.io/persistora-labs/persistora-db` and `…/persistora-studio`;
  the chart `oci://ghcr.io/persistora-labs/charts/persistora-db`; PyPI `persistora`; npm
  `@persistora-labs/sdk`; MCP Registry id `io.github.persistora-labs/persistora-db`;
  Prometheus metrics `persistora_*` and alerts `Persistora*`; the website at
  `https://persistora-labs.github.io/persistora-db/` (not deployed).
- **Environment variables** are `PERSISTORA_*`.
- **Studio** is Persistora Studio, with a new logo. Its functionality, security controls
  and accessibility are unchanged.
- **Helm.** The chart name `persistora-db` changes its selector labels, so an existing
  `cognivex` release cannot be upgraded in place (REBRANDING.md §3). The MCP OAuth
  default scope is `persistora`.

### Compatibility
- Every `COGNIVEX_*` variable is still read when its `PERSISTORA_*` name is unset
  (server, CLI, MCP, build, Compose `.env`, Studio image). Each prints a deprecation
  warning without the value. Covered by unit tests, tests on the real binaries, and a CI
  Compose check.
- `import cognivex` and the TypeScript `Cognivex*` names remain as deprecated aliases.
- Unchanged on purpose: database roles and name, RLS settings, migrations, trigger
  functions, the `cognivex-hash-v1` embedding id, hash domain separators,
  `provenance.cognivex_branch` and the `cvx_` key prefix.

## [Unreleased] — Phase 10 (one combined PR; lands when it is merged)

v0.4 development. Nothing is tagged or published.

### Added
- **Writable memory branches (experimental)** (ADR 0015 §5, docs/BRANCHES.md).
  - `POST/GET /v1/branches`, `GET/DELETE /v1/branches/{id}`, `…/changes` (add, override,
    hide; revert), `…/memories`, `…/search`, `…/context`, `…/compare`, `…/merge`.
  - A branch is a copy-on-write overlay on a snapshot. Its changes are invisible to
    authoritative reads.
  - The three-way, field-level comparison has the states ready, rebasable, conflict,
    stale, unavailable and applied. A token-checked merge applies approved changes in
    one transaction through the versioned, audited path.
  - Purge removes every change derived from a memory. A snapshot with branches cannot
    be deleted.
  - Quotas: `COGNIVEX_MAX_BRANCHES_PER_TENANT`, `COGNIVEX_MAX_BRANCH_CHANGES`,
    `COGNIVEX_MAX_BRANCH_BYTES`.
  - Clients: Rust, Python `db.branches`, TypeScript `client.branches`, CLI `cognivex branch …`.
  - MCP `branch_*` tools. `branch_merge` requires `COGNIVEX_MCP_ALLOW_BRANCH_MERGE=true`.
- **Studio: Snapshots & Branches.** Capture and compare snapshots, create branches, edit
  them (override, add, hide, revert), compare with authoritative memory and merge only
  the changes approved in a confirmation dialog. Playwright: `studio/e2e/branches.spec.ts`.
- **OIDC / OAuth 2.0 bearer authentication (experimental, off by default)** (ADR 0016,
  docs/AUTHENTICATION.md).
  - `COGNIVEX_OIDC_CONFIG`: trusted issuers with JWKS URI, audiences, required scopes,
    asymmetric algorithms and leeway. Cognivex is a resource server only.
  - Tokens act as an agent only through admin-created identity bindings:
    `POST/GET /v1/agents/{id}/identities`, `DELETE …/identities/{identity_id}`; CLI
    `cognivex agent bind-identity|identities|revoke-identity`, Python and TypeScript
    methods. Claims never select a tenant or agent.
  - JWKS fetching with SSRF guards, bounded cache, rate-limited single-flight refresh on
    unknown key ids, and fail-closed after one hour without a successful fetch.
  - RFC 6750 challenges, RFC 9728 `/.well-known/oauth-protected-resource`, `auth.oidc`
    denial audits without tokens or raw subjects.
  - Migration `20261210000002_agent_identities.sql` (additive).
- **MCP OAuth resource mode** for `cognivex-mcp --http` (`COGNIVEX_MCP_RESOURCE`,
  `COGNIVEX_MCP_AUTHORIZATION_SERVERS`, `COGNIVEX_MCP_SCOPES`): protected resource
  metadata, `401` challenges with `resource_metadata`, credentials checked with the API.

### Fixed
- Python SDK: every path segment is percent-encoded including `/`. Memory, agent and key
  ids were quoted with `/` left as is, so an id such as `../x` could address another route.
- Studio e2e: a merge whose approved change went stale is refused as
  `merge_not_approvable` (the test expected `merge_token_mismatch`; the server was right).
- OpenAPI operation ids are unique, and a unit test enforces it. A duplicate merged two
  endpoints in the generated TypeScript types.

## [Unreleased] — Phase 9 (one combined PR from `phase9/combined`; lands when it is merged)

v0.4 development. Nothing is tagged or published. The `v0.3.0-alpha.1` decision is
documented in docs/RELEASE_CHECKLIST.md §0 (recommended: `79906f0`).

### Added
- **Memory snapshots (experimental)** (ADR 0015, docs/SNAPSHOTS.md).
  - `POST/GET /v1/snapshots`, `GET/DELETE /v1/snapshots/{id}`, `…/memories`,
    `…/memories/{memory_id}`, `…/search`, `…/context`, `…/diff`.
  - A snapshot references immutable versions captured in one statement. Every item is
    authorized at read time, so a snapshot never restores revoked access. Purge removes
    memories from snapshots. Quotas hold under concurrency (`COGNIVEX_MAX_SNAPSHOTS_PER_TENANT`,
    `COGNIVEX_MAX_SNAPSHOT_ITEMS`). Create and delete are audited.
  - Clients: Rust, Python `db.snapshots`, TypeScript `client.snapshots`.
  - Writable branches are designed (ADR 0015 §5) but not built.
- **MCP tools for existing capabilities**: `memory_store_batch`, `memory_segments`,
  `memory_query`, `memory_events`, `memory_consolidation`, `lifecycle_policies`,
  `lifecycle_preview`, `lifecycle_apply` (a dry run unless
  `COGNIVEX_MCP_ALLOW_LIFECYCLE_APPLY=true` and `dry_run: false`), and `snapshot_create`,
  `snapshot_list`, `snapshot_get`, `snapshot_search`, `snapshot_context`, `snapshot_diff`.
  `memory_store` accepts `segmentation`.
- **Flagship example** `examples/cognivex-agent-platform/`: five agents (intake,
  researcher, planner, steward, auditor), deterministic and offline. It runs in CI and
  its report must match exactly.
- `scripts/test.sh` (test tiers mirroring CI), `.devcontainer/`, `docs/HANDOVER.md`.

### Not done in this phase (see docs/HANDOVER.md)
- OAuth protected-resource metadata and JWT validation for remote MCP.
- Writable branches.
- Knowledge extraction.
- Read-throughput and history-storage work.
- Import/export.
- Studio snapshot views.

## [Unreleased] — Phase 8 (one combined PR from `phase8/combined`; lands when it is merged)

v0.4 development. Nothing is tagged or published; the `v0.3.0-alpha.1` candidate on
`main` is unchanged by this phase.

### Added
- **`POST /v1/query`: a read-only SQL subset over authorized virtual tables** (ADR 0012,
  docs/SQL.md).
  - User SQL is never sent to PostgreSQL. It is parsed by its own lexer and parser,
    checked against an allowlist, and rewritten into bound, tenant-scoped SQL.
  - REST read rules apply, including history and revocation. Row, time and size
    limits.
  - Not PostgreSQL wire-compatible.
  - Clients: CLI `cognivex query`, Rust, Python, TypeScript `QueryApi`, and a Studio
    SQL Playground.
- **Transactional change feed: `GET /v1/events` and SSE `GET /v1/events/stream`** (ADR 0013,
  docs/EVENTS.md).
  - Trigger-written outbox in the mutating transaction.
  - Commit-order-safe `xid8` cursors (late commits are never skipped).
  - At-least-once delivery with stable ids, resume (`Last-Event-ID`) and backpressure.
  - Per-event authorization at delivery; content-free.
  - Retention with 410 `cursor_expired`; a stream cap per replica; key re-validation.
  - No broker.
  - Clients: CLI `cognivex events --follow`, Rust, Python `db.events`, TypeScript
    `client.events`, and a Studio Event Monitor.
  - Two-agent example `examples/use-cases/event_feed_two_agents.py`.
- **Memory lifecycle: `/v1/lifecycle/{policies,preview,apply}`** (ADR 0014,
  docs/LIFECYCLE.md).
  - Admin-managed policies with structured criteria and one action each: expire, soft
    delete or lower importance.
  - Preview is deterministic and read-only, with one reason per criterion.
  - Apply is a **dry run unless `dry_run: false`**. It re-checks each item (readable,
    modifiable, expected version, still matching) and writes version, audit and event
    atomically.
  - No server-side auto-apply.
  - Clients: CLI `cognivex lifecycle`, Rust, Python, TypeScript `LifecycleApi`, and a
    Studio Lifecycle screen.
  - Example `examples/use-cases/lifecycle_janitor.py`.
- **Studio support for Phase 7:**
  - batch import;
  - segments and segment search;
  - retrieval diagnostics;
  - consolidation proposals with confirmed approval.
- **Migrations** (additive):
  - `20261207000001_memory_events.sql`;
  - `20261208000001_lifecycle_policies.sql`.
- **Configuration:**
  - `COGNIVEX_EVENT_RETENTION_HOURS`;
  - `COGNIVEX_EVENTS_POLL_MS`;
  - `COGNIVEX_EVENTS_MAX_STREAM_SECS`;
  - `COGNIVEX_EVENTS_MAX_STREAMS`.
- **Metrics:**
  - `cognivex_event_streams_open`;
  - `cognivex_events_delivered_total`;
  - `cognivex_events_pruned_total`;
  - `cognivex_lifecycle_items_total`.

### Fixed
- **Feed cursors after a logical restore:** a cursor from before the restore is
  answered with 410 instead of waiting forever. The runbook now truncates the feed.

## [Unreleased] — Phase 7 (merged to `main` as PR #29, `79906f0`; not released)

### Fixed
- **Filtered `auto` vector search latency** (G4).
  - Cause: sqlx caches prepared statements, and after five executions PostgreSQL may
    switch a search statement to a generic plan. Such a plan knows neither the tenant,
    the filter values nor the LIMIT. auto_explain showed the candidate estimate running
    as a sequential scan.
  - Fix: every search transaction now sets `plan_cache_mode = force_custom_plan`. A DB
    test checks `pg_prepared_statements` for generic plans.
  - Result: on the 100K scale data, filtered `auto` exceeded `exact` by 53.5 ms (mean
    p50) on `main` and by 1.0 ms with the fix. These are cross-run figures; see
    DEVELOPMENT_STATUS.md, Phase 7.
- **Scale benchmark harness.**
  - The baseline-vs-candidate mode built both servers in one target dir, so the
    "candidate" binary was the baseline binary and every comparison measured one build
    twice. The baseline now builds in its own target dir, and the job fails on identical
    binaries.
  - The filtered-auto gate's failure was lost in a pipe (`pipefail`).
- **Evaluation labels:** the CI LoCoMo/LongMemEval figures were recorded as "hash
  embedder". The CI job sets no embedding provider, so they are keyword + filter
  retrieval.

### Added
- **`POST /v1/memories/batch`**.
  - Up to `COGNIVEX_MAX_BATCH_ITEMS` (500, hard cap 1000) creates in one transaction,
    with the per-item semantics of single creates: validation, idempotency keys,
    deduplication, one version row and one audit row each.
  - Modes: `atomic` (default) or partial. Locks are taken in lock-id order. One
    rate-limit token is charged per item.
  - Clients: Rust, Python `create_batch`, TypeScript `createBatch`, and the CLI
    `memory import --batch-size`.
  - Measured on a shared runner (smoke): 2.9×–3.6× the single-record API without keys,
    4.2×–7.3× with keys and deduplication.
- **Memory segmentation** (ADR 0010).
  - Opt-in `segmentation` on create: `sentence`, `paragraph` or `turn`, with token
    limits and overlap.
  - Segments are derived rows read only through their parent, so access and lifecycle
    are inherited.
  - `granularity: segment` on search and context compilation; context merges
    overlapping excerpts.
  - `GET /v1/memories/{id}/segments`.
  - Additive migration `20261206000001`. Its trigger-maintained
    `memories.content_sha256` keeps segments from older-binary edits from being served.
- **MCP Streamable HTTP** (ADR 0011).
  - `cognivex-mcp --http ADDR` serves stateless `POST /mcp`. Each request carries its own
    agent key as a bearer token.
  - Origin allow-list (`COGNIVEX_MCP_ALLOWED_ORIGINS`).
  - Loopback only unless `COGNIVEX_MCP_ALLOW_NON_LOOPBACK=true`.
  - 202 for notifications; 405 for GET/DELETE.
- **`COGNIVEX_READ_AUDIT_ASYNC_COMMIT`** (default `false`, chart
  `config.readAuditAsyncCommit`). Read-audit-only transactions commit with
  `synchronous_commit = off`: reads stay audited, and writes are unaffected. Concurrent
  read QPS rose +8.9% on one runner, against +4.2% for the default one-round-trip
  setup.
- **Semantic evaluation workflow** (`.github/workflows/semantic-evals.yml`). It runs
  LoCoMo and LongMemEval-S with no provider and with a local open-weights model
  (`nomic-embed-text:v1.5` in a pinned Ollama container) on the same runner.
  `public_retrieval.py` gains `--segmentation`, segment configurations and LongMemEval
  answer-turn coverage. First run: LoCoMo recall@10 0.588 → 0.655 and context coverage
  0.603 → 0.693 with the model (target 0.75 not met); LongMemEval-S context coverage
  0 → 0.43–0.57 with segments (30 questions). Retrieval only.

### Changed
- Snapshot reads (search, context, conflicts, segments) set up isolation, tenant,
  statement timeout, plan mode and `now()` in one round trip after `BEGIN`.

### Docs
- `docs/STORAGE_EFFICIENCY.md` (bytes per record and options) and
  `docs/NATIVE_ENGINE_FEASIBILITY.md` (recommendation: stay on PostgreSQL).
- Release checklist §0: which commit to tag.

## [0.3.0-alpha.1] — Unreleased (merged to `main` as `1ce3f22`; not tagged)

### Phase 6 (draft PRs #14–#20; each entry lands when its PR is merged)

#### Added
- **Opt-in BM25 keyword ranking** (`keyword_ranking: "bm25"` on search and context compile, PR #16):
  - Okapi BM25 with k1 1.2 and b 0.75.
  - Term statistics come only from memories the caller can read.
  - Ties are deterministic.
  - Default remains `cover_density`.
- **Context selection and compact format** (PR #16):
  - `selection: "utility"`: budgeted coverage with fact priority and diversity.
  - `format: "compact"`: numbered lines with fact, source and validity.
  - Defaults remain `rank` and `text`.
- Python SDK `keyword_ranking` and `selection` parameters; regenerated OpenAPI and TypeScript types (PR #16).
- **Evaluation harness** (PR #16):
  - A/B runs over search and context strategies with dev and held-out splits.
  - Recall@5/10/20, MRR, nDCG and p50/p95/p99 latency.
  - LongMemEval-S (50 questions) and a LoCoMo recall gate in CI.
- **Scale benchmark** (PR #19): Cognivex vs plain pgvector vs Qdrant at 100K records on one runner, in the new workflow `benchmarks-scale.yml`, with results in `docs/benchmarks/SCALE_RESULTS.md`.
- **Use-case demos** (PR #15): customer support, DevOps/SRE and multi-agent enterprise. They are offline, use synthetic data and are tested in CI.
- **Website** (PR #18): Astro + Starlight. The GitHub Pages workflow deploys only on manual dispatch.
- **Launch kit** (PR #17): deck, demo script, overviews, distribution drafts, issue forms and PR template.
- **Release** (PR #14):
  - fail-closed pre-flight (`scripts/ci/release-preflight.sh`);
  - Helm chart provenance attestation;
  - `gh attestation verify` in the release verification;
  - npm publish guards;
  - rewritten RELEASE_CHECKLIST and RELEASE_PROCESS.

#### Fixed
- A terminated database backend now returns 503 instead of 500 (PR #20).
- Compiled context escapes VT, FF, FS, GS and RS in text lines, and U+0085, U+2028 and U+2029 in JSON (PR #20).

#### Tests
- Adversarial tests (PR #20) for:
  - Studio stored XSS;
  - DB interruption;
  - concurrent visibility changes;
  - revocation during operations;
  - consolidation authorization;
  - context framing in every format;
  - selective vector search across tenants.
- A DB test showing that BM25 statistics ignore unreadable memories (PR #16).

### Added (Phase 5, branch `perf/adaptive-retrieval`)
- **Adaptive vector retrieval**: `SearchRequest.vector_strategy` (`auto` default,
  `exact`, `approximate`) and `ef_search` (1..1000). `auto` runs exact nearest-neighbour
  search when the caller's readable candidates (bounded estimate, no full count) are at
  most `COGNIVEX_EXACT_SEARCH_MAX_ROWS` (default 2000, Helm
  `config.exactSearchMaxRows`), the HNSW index above it, and falls back to exact search
  when a filtered index scan under-fills. Responses carry `retrieval` diagnostics
  (path, reason, estimate of rows the caller can read); metric
  `cognivex_search_vector_path_total{path,reason}`; audit `vector_path`.
- Benchmark harness measures each strategy and multi-agent / selective-filter
  workloads (`--strategies`, `--agents`), stores raw per-query results, labels CI runs
  `smoke`.
- `scripts/explain-plans.sh`: exact vector (E1), candidate estimate (E2) and conflict
  candidate (C1, C2) plans.

- **Context formats**: `POST /v1/context/compile` takes `format` (`text` default,
  `json`, `messages`) and `token_estimator` (`approx_chars_div_4` default,
  `approx_utf8_bytes_div_3`). `messages` returns a system notice plus one user message
  with the memories as JSON inside `<memories>` (needs `max_tokens` >= 128). Studio's
  Context Playground, the Python SDK and TS types expose both.
- **Consolidation proposals** (`POST /v1/memories/consolidation`, read-only): groups
  readable memories that state the same fact with overlapping validity and proposes
  `duplicate_of` links to a canonical memory, with `can_apply` per caller. Nothing is
  written; an authorized agent applies a proposal by creating the relationship. Rust
  client, Python `memories.consolidation()`, TypeScript `memories.consolidation()`.
- OpenAI-compatible embedding provider (Ollama, vLLM, hosted APIs): unit tests against a
  local stub cover the request shape, the optional bearer key, dimension and value
  validation of provider output, and error messages without the key or URL.
- `docs/INTEGRATIONS.md`: the Ollama / OpenAI-compatible chat and LangGraph recipes use
  `format="messages"`, so memories stay in a user turn instead of a system prompt.

### Security
- **Compiled context: memory content can no longer forge lines.** In the text format,
  line breaks inside content, facts and sources are escaped (`\n`), so a stored memory
  cannot start a line that reads as another memory or as an instruction header. The
  header labels memories as untrusted data when the budget allows. JSON and messages
  formats escape `</` so content cannot close the `</memories>` delimiter.

### Fixed (Phase 5)
- **Context compilation could drop content as a "duplicate" of a memory that was not in
  the context.** With `deduplicate`, a higher-ranked copy that did not fit the budget
  still suppressed a later identical copy that would have fit. Only packed items now
  count as seen. Found by the synthetic context evaluation
  (`benchmarks/evaluations`), regression test in `cognivex-core`.
- **Context deduplication kept a later re-import instead of the original statement.**
  Identical copies tie on relevance and the newer won the tie-break. Copies of one
  content are now visited together at the best copy's position, earliest
  `(valid_from, created_at, id)` first (the consolidation canonical rule); items keep
  their own rank. Unit and DB regression tests (stabilization PR #13).
- PRs #10 (evaluations) and #12 (consolidation proposals) were merged into
  `perf/adaptive-retrieval` after it had been merged into `main`; PR #13 lands them.
- Kind e2e: wait for terminating server pods before `helm test` after a rollback.

### Changed
- **Conflict detection no longer reads only the newest 500 statements.** Candidates are
  generated per validity class on the fact-key index: every overlapping statement (up
  to 1000, `candidates_truncated` beyond), up to 50 same-value statements, and the 25
  nearest non-overlapping statements on each side. An old but still valid
  contradiction is found however many newer, closed statements exist.

### Fixed (release readiness, branch `fix/alpha-release-readiness`)
- **P1 mixed-version fact-history loss**: during a v0.2 → v0.3 rolling update, v0.2 pods
  snapshot versions with a column list that predates the fact columns, so their
  versions silently recorded "no fact". Migration
  `20261204000001_version_fact_guard.sql` (additive) adds a `BEFORE INSERT` trigger that
  fills a new version's fact from the memory row, and repairs current versions written
  that way. DB test `v02_writers_cannot_drop_fact_history` replays the exact v0.2 SQL.
- **P2 superseded validity could be reopened by PATCH**: editing `valid_to`/`valid_from`
  of a superseded memory past its successor's `valid_from` made two contradictory facts
  current again. Now `409 superseded_validity`.
- **P3 graph traversal** silently cut the edge list at 1000; `truncated` is now set.
- **Backups**: the documented `pg_dump` as the owner role cannot work with FORCE RLS
  (pg_dump refuses, or dumps nothing with `--enable-row-security`). New
  `deploy/sql/backup-role.sql` (read-only `BYPASSRLS` role); BACKUP_RESTORE.md updated.

### Added (release readiness)
- `scripts/release-drills.sh` + CI job `release-drills`: real v0.2 → HEAD upgrade with
  populated data, v0.2/HEAD side by side on one database, two-replica concurrency and
  governance, HTTPS (trusted/untrusted CA, host mismatch, plaintext), backup and restore
  into a fresh cluster with per-table checksums, PostgreSQL TLS `verify-full` with three
  negative cases.
- Kind e2e step 12b: the migration Job's NetworkPolicy is enforced (database reachable,
  API not).
- `scripts/check-versions.sh`: Cargo, chart, appVersion and SDK versions must agree (CI,
  release dry run, release). Versions bumped to `0.3.0-alpha.1` / Python `0.3.0a1`.

Memory intelligence. Pre-release; not production-ready. Design: docs/MEMORY_INTELLIGENCE.md,
docs/CONTEXT_ENGINE.md, docs/MEMORY_GRAPH.md, docs/AI_PROVIDER_MODEL.md, ADR 0009.

### Added
- Structured facts on memories (`fact: {entity, attribute, value}`), stored canonically,
  compared case-insensitively, kept in history; `filters.entity` / `filters.attribute`.
- `POST /v1/memories/conflicts`: deterministic conflict detection (contradiction,
  duplicate, temporal change) over the caller's readable memories, with heuristic
  scores (not probabilities), explanations and a recommended resolution.
- `POST /v1/memories/{id}/supersede`: transactional supersession (ends validity, writes
  a version and a `supersedes` edge, audited), idempotent (`already_applied`), one
  successor per memory, cycle-free, `expected_version`; 403 for non-modifiers.
- `POST|GET /v1/memories/{id}/relationships`: typed relationships (`contradicts`,
  `supports`, `derived_from`, `related_to`, `duplicate_of`; `supersedes` via
  `/supersede`), idempotent, acyclic where required; bounded traversal (depth ≤3,
  ≤200 nodes) that checks readability at every hop.
- `POST /v1/context/compile`: authorized, currently valid memories packed whole into an
  approximate token budget (`approx_chars_div_4`), with omissions (budget, duplicate),
  unresolved fact conflicts and per-item explanations.
- Migration `20261203000001_memory_intelligence.sql` (additive): fact columns,
  `memory_relations` (FORCEd RLS, append-only for the runtime role, composite FKs).
- Rust client, CLI (`cognivex context`, `memory conflicts|supersede|relate|graph`,
  `memory add --entity/--attribute/--value`), MCP tools (`memory_context`,
  `memory_conflicts`, `memory_supersede`, `fact` on `memory_store`), Python SDK
  (`memories.detect_conflicts|supersede|relate|relationships`, `compile_context`).
- `examples/intelligent-agent-memory/`: offline two-agent demo (run in e2e across a
  server restart) and an optional model-assisted extraction example that treats model
  output as an untrusted proposal.
- DB tests: 11 memory-intelligence tests (authorization, history, concurrency, budgets);
  P1 regression extended to `memory_relations` privileges.

### Added — Phase 4: Studio, developer experience (PRs #6, #7)
- `GET /v1/memories` (keyset-paginated listing with type/owner/fact filters),
  `GET /v1/stats` and `GET /v1/audit`: read-only, one snapshot, scoped to what the caller
  can read (admins: the tenant), never counting unreadable records; 3 DB tests.
- TypeScript SDK `@cognivex/sdk` (`sdk/typescript`): types generated from the OpenAPI
  document, safe-only retries, cursors as async iterators, credentials in private fields.
  Not published.
- **Cognivex Studio** (`studio/`): React + TypeScript console on the TypeScript SDK with
  dashboard, memory explorer, temporal intelligence, conflict resolution, context
  playground, memory graph, agent management and security/audit. In-memory credentials
  only, idle and 401 lock, strict CSP, same-origin proxy. Container
  (`studio/Dockerfile`: nginx-unprivileged, read-only root, amd64 + arm64) and an optional
  Helm component (`studio.enabled`, default off). Playwright suites (security,
  accessibility in both themes, explorer, 11-step demo) run in CI against the container.
- Five-minute quickstart: `scripts/quickstart.sh` (generated secrets, Compose with Studio,
  `scripts/seed-demo.py`), exercised in CI.
- Python SDK: `memories.list/iter_all`, `stats`, `audit/iter_audit`, `py.typed`, package
  build and `twine check` in CI (not published).
- `examples/integrations/offline_agent.py` (no external AI service), docs/STUDIO.md,
  docs/DEMO.md, docs/INTEGRATIONS.md, docs/business/.

### Fixed — Phase 4
- `Store::connect` kept the cause of a failed connection (TLS certificate or host-name
  rejection, pg_hba refusal) instead of reporting only "database unavailable" (PR #5).

### Known gaps
- No consolidation proposals or confidence decay yet; free-text contradictions without
  facts are not detected; no evaluation results yet (see BENCHMARKS.md §3c).

## [0.2.0-alpha.1] — Unreleased

Kubernetes, security and performance hardening. Pre-release; not production-ready.

### Added
- Agent governance API (tenant admins): `GET /v1/agents` (keyset pagination),
  `GET/PATCH /v1/agents/{id}` (role, rate limit, query timeout, disable/enable),
  `GET/POST /v1/agents/{id}/keys` (rotation with optional overlap, max 5 active keys),
  `DELETE /v1/agents/{id}/keys/{key_id}` (idempotent revocation). Every change is
  audited; keys are shown only once; self-lockout is refused. Rust client, CLI-ready
  client methods and Python SDK (`agents.list/iter_all/get/update/disable/enable/keys/
  rotate_key/revoke_key`).
- Pre-authentication abuse limiter: failed authentications per client IP
  (`COGNIVEX_AUTH_FAILURES_PER_MINUTE`, default 120) → 429 before key lookup or body
  parsing, including the admin endpoint; atomic per-attempt reservation (concurrent
  attempts cannot overshoot); optional proxy header (`COGNIVEX_CLIENT_IP_HEADER`)
  honored only from `COGNIVEX_TRUSTED_PROXIES` (required with it).
- `409 last_admin`: no governance change (also concurrent ones) may leave a tenant
  without an enabled admin holding an active key; governance mutations re-check the
  caller under lock.
- Readiness verifies applied migration checksums (`modified`) and refuses newer
  migrations explicitly marked breaking (`incompatible`).
- `cognivex-mcp --version/--help`.
- Embedding spaces: `embedding_model_version` on search; vectors are compared only within
  the same model, version and dimension; server-side query embedding only when the
  request's model matches the server's; `COGNIVEX_EMBEDDING_MODEL_VERSION`,
  `COGNIVEX_EMBEDDING_DIM` enforced for OpenAI-compatible providers.
- Separate metrics listener (`COGNIVEX_METRICS_BIND`); many new metrics (in-flight,
  pre-auth rejections, search duration/candidates, reaper runs/duration/last success,
  pool in-use/max/acquire time, schema readiness, embedding failures/latency,
  build info, process CPU/memory/fds).
- `cognivex-server schema-status [--wait-secs N]` (exit code + JSON) and
  `prune-audit --older-than-days N` (owner role; audited).
- Graceful shutdown: readiness fails on SIGTERM, `COGNIVEX_SHUTDOWN_DELAY_SECS`, then
  drain. Startup connection retry (`COGNIVEX_DB_CONNECT_RETRY_SECS`), pool acquire
  timeout (`COGNIVEX_DB_ACQUIRE_TIMEOUT_MS`).
- Helm chart (`charts/cognivex`) with migration Job, wait-for-schema init container,
  NetworkPolicy (with `strict` mode and a separate migration-Job policy), HPA, PDB,
  Ingress, ServiceMonitor, PrometheusRule, `helm test`,
  values schema, examples (local, external PostgreSQL, HA, EKS), helm-unittest suites.
- `deploy/kubernetes/postgres-demo.yaml`, `deploy/kubernetes/cnpg-cluster.yaml`,
  `deploy/grafana/cognivex-dashboard.json`.
- CI: TLS feature build/tests, native arm64 image build, Helm lint/unittest/kubeconform,
  Kind end-to-end (`scripts/k8s-e2e.sh`), 10,000-record benchmark with
  `scripts/explain-plans.sh` (EXPLAIN ANALYZE, BUFFERS). Release workflow publishing
  multi-arch images to GHCR and the chart to `oci://ghcr.io/vsakati6691/charts`
  with SBOM, provenance, attestations and cosign signatures (tag-triggered only).
- Docs: deployment (Docker, Kubernetes, EKS), operations (backup/restore, scaling,
  upgrades, troubleshooting), release process, ADR 0008.
- Tests: P1 regression suite (visibility transitions on every historical path,
  cross-tenant history, purge vs. soft delete, role privileges, pooled tenant-context
  leakage, pool recovery after backend termination), governance suite, snapshot
  consistency, concurrent reapers, purge races, embedding-space isolation, readiness
  while draining.

### Changed
- Get, version listing and search run in one REPEATABLE READ snapshot with a single
  bound `now()`; serialization failures/deadlocks retried at most 3 times.
- A search `embedding` now requires `embedding_model` (400 otherwise).
- Embedding-provider failures during search are counted and degrade to non-vector
  channels instead of being silently ignored.
- `/ready` checks that every migration the binary expects is applied (not just a count)
  and fails while draining.
- Expiry reaper bounded to 40 batches per pass and instrumented.
- Container image: digest-pinned builder and distroless runtime, `--locked`, TLS
  enabled, OCI labels, commit in `--version`, read-only root FS, no shell.
- Version 0.2.0-alpha.1 (Python SDK 0.2.0a1).
- Release dry run (`release-dry-run.yml`, no publication): native amd64/arm64 builds
  and smoke tests, SBOM, critical-CVE gate, digest-pin check, `helm package`, and the
  full Kind e2e installing the packaged chart. `scripts/k8s-e2e.sh` accepts `CHART`,
  `IMAGE_REPO` and `VALUES_FILE`.
- The draft GitHub release attaches only the SBOM and the chart (previously also the
  per-arch digest marker files).
- CI negative checks (no shell in the image, schema rejects unknown keys, no secret
  literals in rendered manifests) now fail the job: `! cmd` is ignored by `set -e`.

### Security
- Migration `20261202000004_runtime_privileges.sql`: the runtime role can no longer
  UPDATE/DELETE/TRUNCATE `tenants`, DELETE/TRUNCATE `agents`/`api_keys`, or write
  `_sqlx_migrations`.
- Migration `20261202000003_governance_indexes.sql`: indexes for key listing and audit
  retention.
- Search could compare a server-embedded query against memories of a different
  client-specified model, and client embeddings without a model mixed embedding spaces;
  both fixed.

## [0.1.0] — Unreleased (merged in PR #1)

### Added
- Rust workspace: `cognivex-core`, `-auth`, `-storage`, `-server`, `-client`, `-cli`, `-mcp`.
- PostgreSQL + pgvector schema (`migrations/20261202000001_init.sql`): tenants, agents,
  API keys, memories, bitemporal `memory_versions`, append-only `audit_events`, forced
  row-level security, partial HNSW indexes for 384/768/1024/1536 dimensions.
- REST API `/v1`: agents, memory CRUD, hybrid search, version history, admin tenant
  creation; `/health`, `/ready`, `/metrics`, `/openapi.json`.
- Idempotent creates, content deduplication, optimistic concurrency, expiry + reaper,
  soft delete and admin purge, point-in-time (`as_of`) reads and searches.
- Per-agent API keys (SHA-256 stored), roles, visibility, rate limits, query timeouts.
- Optional embedding providers: offline `hash`, OpenAI-compatible HTTP.
- CLI `cognivex`, MCP stdio server `cognivex-mcp`, Python SDK, agent demo.
- Docker image, Docker Compose stack, GitHub Actions (fmt, clippy, tests, DB tests,
  e2e, cargo-deny, gitleaks, container build/SBOM/scan).
- Architecture, security, operations docs, ADRs 0001–0007, competitive analysis.

### Fixed (found by the first CI runs)
- Keyword search required every query term (AND); it now matches any term and ranks
  by coverage. User text is never parsed as `tsquery` syntax.
- Content with no embeddable tokens was rejected (400) when a server embedder was
  configured; it is now stored without an embedding.
- Authorization-denial audit events always recorded `resource_type = "memory"`.

### Security
- Review P1: historical versions (`GET /versions`, `as_of` reads and searches) are
  readable by non-owners only if tenant-visible both when recorded and now; previously
  content recorded while private could leak after a change to `tenant`, and making a
  memory private did not revoke access to its history.
- Review P1: removed the `cognivex.bypass_rls` RLS escape hatch (migration
  `20261202000002_rls_harden.sql`); the expiry reaper now runs per tenant under RLS.
  New `deploy/sql/roles.sql`: owner role for migrations, DML-only runtime role
  (`audit_events` INSERT/SELECT). Compose adds a one-shot `migrate` service; CI runs
  tests and e2e with separate roles. The server warns if its role owns the tables.
- `cognivex-server serve` refuses to start with a superuser or `BYPASSRLS` DB role.
- `deny.toml`: documented exception for RUSTSEC-2026-0543 (`chrono` unmaintained).

### Verification
- Local: fmt, clippy `-D warnings`, 35 unit/property tests, 9 Python SDK mock tests pass.
- CI run 46830943082: fmt/clippy/unit, cargo-deny + gitleaks, container build/SBOM/scan
  and benchmark smoke pass; DB tests 21/22 (failure fixed since).
- CI run 46831718981 (`a4daed3`): all jobs pass, including 22/22 DB tests, e2e and
  OpenAPI drift check.

### Repository
- `main` protected by two rulesets: (1) 5 required CI checks (strict), no force
  push/deletion, no bypass; (2) PR-only, 1 approval, conversation resolution, which
  repository admins may bypass when merging a PR (single-maintainer self-merge).
  Replaces the earlier classic branch protection. `.github/CODEOWNERS` added.
- See docs/DEVELOPMENT_STATUS.md for the current state.
