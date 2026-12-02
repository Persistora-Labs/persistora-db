# Development Status

Last updated: 2026-12-02 · Version: 0.1.0 (unreleased) · Branch: `feat/cognivex-v0.1-bootstrap`

This file is the single source of truth for what is done and what has been verified.
Update it in the same change as the code. Never mark an item verified without a run that
proves it.

## 1. Verification so far

| Check | Where | Result |
|---|---|---|
| `cargo fmt --all -- --check` | Local, Windows 11 (GNU toolchain) | Pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | Local, Windows | Pass |
| `cargo test --workspace` | Local, Windows | Pass: 35 unit/property tests; the 22 database integration tests compile but are `#[ignore]`d without a database |
| Python SDK unit tests (mocked HTTP) | Local, Windows | Pass: 9 tests |
| fmt, clippy, unit tests, Python SDK tests (Linux) | CI [run 46831718981](https://github.com/vsakati6691/COGNIVEX/actions/runs/46831718981) at `a4daed3` | Pass |
| cargo-deny (advisories, licenses, bans, sources), gitleaks | CI run 46831718981 | Pass (one documented advisory exception, see §3) |
| Docker image build, smoke test, SBOM, vulnerability scan | CI run 46831718981 | Pass |
| Database tests (`--include-ignored`, PostgreSQL 18 + pgvector 0.8.7, non-superuser role) | CI run 46831718981 | Pass: correctness 5/5, integration 9/9, security 8/8 |
| End-to-end script (`scripts/e2e.sh`: demo across restart, CLI, live SDK tests, MCP smoke, graceful shutdown) | CI run 46831718981 | Pass (Python SDK: 10 tests incl. live) |
| OpenAPI document up to date | CI run 46831718981 | Pass |
| Benchmark smoke run (2,000 records, dim 384) | CI run 46830943082 (`92ea00e`) | Pass; numbers in BENCHMARKS.md §5 (not comparable) |

Earlier CI runs found three defects (AND-only keyword matching, punctuation-only content
rejected, rustfmt/cargo-deny config); all are fixed (`92ea00e`, `da73f20`).

No local PostgreSQL or Docker was available in the development environment (WSL2
virtualization disabled), which is why database-backed checks rely on CI.

## 1a. Review of PR #1 (2026-12-02, commit `a4daed3`)

| Finding | Status |
|---|---|
| P1 Historical authorization: `list_versions` checked only current visibility (versions recorded while private leaked after a change to `tenant`); `as_of` reads ignored later revocation | **Fixed**: `Principal::can_read_version` (tenant-visible when recorded AND now, unless owner/admin) applied to `GET /versions`, `as_of` get and `as_of` search. Unit tests + DB tests `history_does_not_disclose_versions_recorded_while_private`, `making_a_memory_private_revokes_historical_access` |
| P1 RLS hardening: policies trusted a `cognivex.bypass_rls` session flag settable by the runtime role; runtime role owned the tables | **Fixed**: migration `20261202000002_rls_harden.sql` removes the bypass; reaper runs per tenant under RLS; `deploy/sql/roles.sql` separates owner (migrations) and DML-only runtime roles, `audit_events` narrowed to INSERT/SELECT; CI uses both roles. DB test `runtime_role_cannot_bypass_or_alter_rls`. No separate maintenance role is needed (no job bypasses RLS) |
| P2 Consistent snapshot across search channels and row load (REPEATABLE READ + retry) | Open |
| P2 Enforce embedding model/version/dimension compatibility | Open |
| P2 EXPLAIN (ANALYZE, BUFFERS) evidence of HNSW use; filtered-ANN recall/latency | Open |
| P2 Audited key rotation/revocation and agent-disable APIs | Open |
| P2 TLS test, pre-auth abuse protection, bounded historical search | Open |
| P2 Verify dedup/idempotency/expiry/concurrency (partly covered by DB tests), backup/restore, crash recovery, hard-delete/retention semantics | Open |
| Release: 10K/100K benchmarks vs. PostgreSQL+pgvector and Qdrant | Open |

DB-backed verification of the P1 fixes: **pending the CI run on the fix commit**.

## 2. Acceptance checklist

Legend: ✅ yes · ⏳ pending CI · — not applicable

| Capability | Implemented | Verified locally | Pending CI |
|---|---|---|---|
| Rust workspace, edition 2024, 7 crates + tests crate | ✅ | ✅ build/fmt/clippy | — |
| PostgreSQL schema + migrations (RLS, versions, audit, HNSW) | ✅ | — | ⏳ |
| Tenants, agents, API keys (hashed), roles | ✅ | ✅ unit (key format/hash) | ⏳ |
| Memory CRUD with validation and limits | ✅ | ✅ unit (validation) | ⏳ |
| Idempotency keys and deduplication under concurrency | ✅ | — | ⏳ |
| Optimistic concurrency (`expected_version`) | ✅ | — | ⏳ |
| Bitemporal history, `as_of` get/search, `valid_at` | ✅ | — | ⏳ |
| Soft delete, purge, TTL + reaper | ✅ | — | ⏳ |
| Tenant isolation (app checks + RLS) | ✅ | — | ⏳ |
| Hybrid search (keyword + vector + recency + importance + confidence; weighted/RRF) | ✅ | ✅ ranking unit + property tests | ⏳ (DB path) |
| Embedding providers none/hash/openai | ✅ | ✅ hash unit tests | ⏳ (openai not tested against a live provider) |
| Rate limiting, statement timeouts, request deadline, body limit | ✅ | ✅ rate limiter unit | ⏳ |
| Audit log (append-only trigger) | ✅ | — | ⏳ |
| REST API + OpenAPI 3.1 | ✅ | ✅ document generated | ⏳ (drift check) |
| Prometheus metrics, JSON logs, request ids | ✅ | — | ⏳ |
| Rust client + CLI | ✅ | ✅ build | ⏳ (e2e smoke) |
| MCP stdio server | ✅ | ✅ 5 unit tests (protocol, tool parsing, delete gating) | ⏳ (mcp_smoke.py) |
| Python SDK | ✅ | ✅ 9 mocked tests | ⏳ (live tests) |
| Agent demo (persistence across restart) | ✅ | — | ⏳ |
| Dockerfile (non-root) + Compose (no default secrets) | ✅ | — | ⏳ |
| CI workflow + `main` rulesets (5 required checks, PR review with admin merge bypass) | ✅ | — | ✅ green |
| Benchmark harness | ✅ | — | ⏳ (smoke only) |
| Documentation + ADRs | ✅ | — | — |
| TLS (`tls` feature) | ✅ (code) | — | Not tested anywhere |

## 3. Known limitations (v0.1)

- Not production-ready; no published benchmarks; no ACID claims beyond PostgreSQL's.
- Rate limits are per process; no pre-auth/IP rate limiting.
- Filtered vector recall depends on pgvector iterative scan; unmeasured.
- Filter-only search considers only the newest 400 matching memories.
- `as_of` search scans history without indexes.
- Expiry reaper visits every tenant each run (one small query per tenant); fine for
  v0.1 tenant counts, needs a due-tenant index or queue at large scale.
- Keyword search is English-only (`english` text-search config).
- No key rotation/revocation API (SQL only); no agent update/disable endpoint.
- Embeddings are stored in every version row.
- Audit table: runtime role has INSERT/SELECT only, plus an append-only trigger; the
  owner role and superusers can still alter it (ship events externally for tamper evidence).
- Single PostgreSQL primary; distributed mode is design-only.
- `chrono` is flagged unmaintained (RUSTSEC-2026-0543, not a vulnerability) and is
  ignored in `deny.toml`; sqlx also depends on it. Migrate to `jiff`/`time` in v0.2.
- Keyword channel matches ANY query term (OR), no query operator syntax.
- Content with no embeddable tokens is stored without an embedding when a server
  embedder is configured (vector search cannot find it; keyword/filter search can).

## 4. Next tasks (priority order)

1. Record first benchmark results on documented hardware (BENCHMARKS.md rules).
2. Measure filtered-ANN recall (single agent among many) and decide on mitigation.
3. Key management API: rotate/revoke keys, disable agents, list agents.
4. Index or bound `as_of` search (e.g. time-partitioned history).
5. Configurable text-search language per tenant.
6. TLS feature test, pre-auth (per-IP) rate limiting guidance.
7. Replace `chrono` (RUSTSEC-2026-0543).
8. TypeScript SDK.

See [ROADMAP.md](ROADMAP.md) for later milestones.

## 5. How to resume work

1. Read [AGENTS.md](../AGENTS.md) (invariants, commands, task template) and this file.
2. Check the latest CI run on the PR for this branch; treat red jobs as task 1.
3. Run `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` locally.
4. With a database: set `COGNIVEX_TEST_DATABASE_URL` (non-superuser role) and run
   `cargo test -p cognivex-tests --no-fail-fast -- --include-ignored`.
5. Update this file and [CHANGELOG.md](../CHANGELOG.md) with every change.
