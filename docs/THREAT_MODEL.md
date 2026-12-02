# Threat Model (v0.1)

Method: STRIDE over the assets and trust boundaries of a single-node deployment.
Status values: **Mitigated** (control implemented), **Partial**, **Accepted** (documented
residual risk), **Planned**.

## Assets

Memory content and metadata (may contain personal data), API keys, operator token,
audit trail, availability of the service.

## Trust boundaries

1. Network client → Cognivex HTTP API.
2. LLM / MCP host → `cognivex-mcp` (stdio) → HTTP API.
3. Cognivex → PostgreSQL.
4. Cognivex → external embedding provider (`openai` provider only).
5. Stored memory content → LLM prompt (data crossing back into a model).

## Threats

| # | Threat (STRIDE) | Control | Status |
|---|---|---|---|
| T1 | Spoofing: forged or guessed API key | 256-bit random keys, SHA-256 lookup, revocation/disable checked per request | Mitigated |
| T2 | Spoofing: brute force of keys/admin token | Key space makes guessing infeasible; constant-time token compare; auth failures counted in metrics | Partial — no per-IP lockout |
| T3 | Tampering: cross-tenant read/write via id guessing | Tenant filter in every query + FORCEd RLS; 404 for unreadable ids | Mitigated (DB tests in CI) |
| T4 | Tampering: lost or interleaved updates | Row locks, `expected_version`, transactional versioning | Mitigated (DB tests in CI) |
| T5 | Repudiation: agent denies an action | Audit events with agent id + request id, append-only trigger | Partial — superuser can alter |
| T6 | Information disclosure: secrets in logs | Keys never logged; audit excludes content; `include_embedding` opt-in | Mitigated |
| T7 | Information disclosure: existence oracle | 404 instead of 403 for unreadable memories | Mitigated |
| T7a | Information disclosure: version history of a memory whose visibility changed | Peers read a version only if it was `tenant` when recorded and the memory is `tenant` now; regression tests for both transitions | Mitigated |
| T8 | Information disclosure: content sent to third-party embedder | `openai` provider is opt-in; `none`/`hash` keep data local | Accepted (operator choice) |
| T9 | DoS: oversized payloads / deep JSON / huge vectors | Body limit, content/metadata/depth/dim limits | Mitigated |
| T10 | DoS: expensive queries | Per-agent statement timeout, limit ≤100, candidate cap 400 | Partial — `as_of` search scans history |
| T11 | DoS: request floods | Per-agent token bucket (per process) | Partial — no pre-auth limiting; use a proxy |
| T12 | Elevation: reader writes, writer modifies others' memories | Role and ownership checks in storage layer | Mitigated |
| T13 | Elevation: app DB role bypasses RLS | Server refuses superuser/BYPASSRLS roles; no session-flag bypass in policies; runtime role is DML-only and does not own tables (`deploy/sql/roles.sql`); CI tests that it cannot alter RLS | Mitigated (single-role dev setups only warned) |
| T14 | Prompt injection via stored memories | MCP results wrapped with untrusted-data notice; delete tool off by default | Partial — inherent to LLM use |
| T15 | Memory poisoning by a compromised agent writing `tenant` memories | Provenance/source fields, per-agent ownership, audit | Accepted — trust model is per tenant |
| T16 | Supply chain | `Cargo.lock`, cargo-deny (RustSec advisories), gitleaks, SHA-pinned CI actions, SBOM + image scan | Partial |
| T17 | Data remanence after deletion request | `purge=true` erases memory + versions | Partial — PostgreSQL backups/WAL retain data until rotated |
| T18 | Plaintext transport | Compose binds to localhost; TLS feature/proxy | Partial — TLS feature untested |

## Out of scope for v0.1

Malicious database administrators, host compromise, side channels, multi-region
attacks, compliance certifications.

## Review triggers

Revisit this document when adding: a new endpoint, a new principal type, network-facing
protocols (gRPC, PG wire), plugins/WASM, distributed replication, or new data egress.
