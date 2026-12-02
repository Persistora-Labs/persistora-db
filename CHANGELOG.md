# Changelog

All notable changes to this project are documented here. Format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow SemVer.

## [0.1.0] — Unreleased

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
- `cognivex-server serve` refuses to start with a superuser or `BYPASSRLS` DB role.
- `deny.toml`: documented exception for RUSTSEC-2026-0543 (`chrono` unmaintained).

### Verification
- Local: fmt, clippy `-D warnings`, 35 unit/property tests, 9 Python SDK mock tests pass.
- CI run 46830943082: fmt/clippy/unit, cargo-deny + gitleaks, container build/SBOM/scan
  and benchmark smoke pass; DB tests 21/22 (failure fixed since).
- CI run 46831718981 (`a4daed3`): all jobs pass, including 22/22 DB tests, e2e and
  OpenAPI drift check.

### Repository
- `main` branch protection: PR-only with 1 required approval, 5 required CI checks (strict), conversation
  resolution, no force push/deletion, enforced for admins. `.github/CODEOWNERS` added.
- See docs/DEVELOPMENT_STATUS.md for the current state.
