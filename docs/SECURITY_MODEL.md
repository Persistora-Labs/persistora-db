# Security Model

Reporting vulnerabilities: [SECURITY.md](../SECURITY.md). Threats and mitigations:
[THREAT_MODEL.md](THREAT_MODEL.md). Decision record:
[ADR 0003](adr/0003-api-key-auth-and-tenant-isolation-rls.md).

## 1. Principals

| Principal | Credential | Can do |
|---|---|---|
| Operator | `COGNIVEX_ADMIN_TOKEN` (≥32 chars; admin API disabled if unset) | `POST /v1/admin/tenants` only |
| Agent (role `admin`) | API key | Everything in its tenant: create agents, read/modify any memory, purge |
| Agent (role `writer`) | API key | Create memories; read own + `tenant` memories; modify/delete own |
| Agent (role `reader`) | API key | Read own + `tenant` memories; search; no writes |
| Metrics scraper | `COGNIVEX_METRICS_TOKEN` (≥16 chars) if set | `GET /metrics` |

Disabled agents and revoked keys are rejected on the next request (no caching).

## 2. API keys

- Format `cvx_` + 64 hex chars (256 bits from the OS CSPRNG).
- Stored as SHA-256 only; the plaintext is returned once at creation and never logged.
  A fast hash is appropriate because keys are high-entropy random values, not passwords.
- `key_prefix` (first 12 chars) is stored for display/identification.
- The operator token is compared in constant time; the metrics token is compared via its SHA-256 hash.
- No key rotation/revocation endpoint yet (Planned); revoke by setting
  `api_keys.revoked_at` in SQL — see the [runbook](operations/RUNBOOK.md).

## 3. Authorization rules

1. Tenant isolation: every memory query runs with `cognivex.tenant_id` set; RLS (FORCEd)
   enforces it in the database as defense in depth beyond the explicit `WHERE` clauses.
2. Readability (current state): `agent_id = me OR visibility = 'tenant' OR role = admin`.
   Historical versions (`GET /versions`, `as_of` reads and searches): owners and admins
   read every version; any other agent reads a version only if it was `tenant`-visible
   **when recorded** AND the memory is `tenant`-visible **now**. So content written while
   private is never disclosed retroactively, and making a memory private revokes peers'
   access to its whole history (`Principal::can_read_version`).
3. Modifiability: `agent_id = me OR role = admin`, and role ≠ reader.
4. Unreadable resources return **404** (no existence oracle); readable but not modifiable
   return **403**.
5. Purge requires role admin.

The application database role must **not** be a superuser or have `BYPASSRLS`
(superusers bypass RLS even when FORCEd). `cognivex-server serve` checks the connected
role at startup and refuses to run if it is either.

### Database roles (least privilege)

[`deploy/sql/roles.sql`](../deploy/sql/roles.sql) creates two roles; Compose and CI use it:

| Role | Used by | Privileges |
|---|---|---|
| `cognivex_owner` | `cognivex-server migrate` only | Owns all tables (CREATE on schema) |
| `cognivex` | `cognivex-server serve` | CONNECT, schema USAGE, SELECT/INSERT/UPDATE/DELETE on tables, `audit_events` INSERT/SELECT only |

The runtime role does not own any table, so it cannot disable or drop RLS policies,
drop the audit trigger or create objects. There is **no RLS bypass** of any kind:
migration `20261202000002_rls_harden.sql` removed the former `cognivex.bypass_rls`
session flag (any session can set a custom setting, so trusting one let the runtime role
switch isolation off for itself). The expiry reaper and every other job run inside
tenant-scoped transactions; no maintenance role is needed. If one role both migrates
and serves (development), the server logs a warning at startup.

## 4. Input handling

Strict JSON (`deny_unknown_fields`), size/depth/range limits validated before any I/O
(content 64 KiB, metadata 16 KiB/depth 16, embeddings ≤4096 finite non-zero values,
query ≤1024 chars, limit ≤100, body ≤1 MiB), NUL bytes rejected, all SQL parameterized.

## 5. Abuse controls

Per-agent token bucket (`rate_limit_per_minute`, default 600) → 429 with `Retry-After`;
per-agent `statement_timeout`; request deadline; body limit. Limits are per server
process. There is no pre-authentication rate limiting (e.g. per IP) — place a reverse
proxy in front of internet-facing deployments.

## 6. Audit

`audit_events` records creates, reads (if `COGNIVEX_AUDIT_READS=true`), searches,
updates, deletes, purges, expiry, tenant/agent creation and denials, with the request id.
Details never include memory content. A trigger blocks UPDATE/DELETE on the table;
a database superuser can still alter it — ship audit rows to external storage if you
need tamper evidence.

## 7. Transport and secrets

- TLS: optional `tls` cargo feature (`COGNIVEX_TLS_CERT`/`COGNIVEX_TLS_KEY`); untested in
  v0.1. Recommended: terminate TLS at a reverse proxy.
- Compose binds the API to 127.0.0.1 and does not publish PostgreSQL.
- No default credentials: Compose refuses to start without secrets in `.env`.
- CI runs `cargo deny` (RustSec advisories, licenses, bans, sources), gitleaks secret
  scanning, and a container build with SBOM generation and image scan.

## 8. Not provided in v0.1

SSO/OIDC, mTLS, encryption at rest managed by Cognivex (use disk/PostgreSQL-level
encryption), field-level encryption, key rotation API, fine-grained ACLs beyond
private/tenant, external audit sinks.
