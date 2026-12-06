# Security Model

Reporting vulnerabilities: [SECURITY.md](../SECURITY.md). Threats and mitigations:
[THREAT_MODEL.md](THREAT_MODEL.md). Decision record:
[ADR 0003](adr/0003-api-key-auth-and-tenant-isolation-rls.md).

## 1. Principals

| Principal | Credential | Can do |
|---|---|---|
| Operator | `PERSISTORA_ADMIN_TOKEN` (≥32 chars; admin API disabled if unset) | `POST /v1/admin/tenants` only |
| Agent (role `admin`) | API key | Everything in its tenant: create agents, read/modify any memory, purge |
| Agent (role `writer`) | API key | Create memories; read own + `tenant` memories; modify/delete own |
| Agent (role `reader`) | API key | Read own + `tenant` memories; search; no writes |
| Metrics scraper | `PERSISTORA_METRICS_TOKEN` (≥16 chars) if set | `GET /metrics` |

Disabled agents and revoked keys are rejected on the next request (no caching).

## 2. API keys

- Format `cvx_` + 64 hex chars (256 bits from the OS CSPRNG).
- Stored as SHA-256 only; the plaintext is returned once at creation and never logged.
  A fast hash is appropriate because keys are high-entropy random values, not passwords.
- `key_prefix` (first 12 chars) is stored for display/identification.
- The operator token is compared in constant time; the metrics token is compared via its SHA-256 hash.
- Key lifecycle API (tenant admins; audited as `agent.key.rotate` / `agent.key.revoke`,
  details contain ids and counts only):
  - `GET /v1/agents/{id}/keys` lists key metadata (id, prefix, created/revoked) — never
    the key or its hash.
  - `POST /v1/agents/{id}/keys` issues a new key (returned once). With
    `revoke_existing: true` all other active keys are revoked in the same transaction;
    otherwise old and new keys overlap for a zero-downtime rollover. At most 5 active
    keys per agent (`409 too_many_keys`).
  - `DELETE /v1/agents/{id}/keys/{key_id}` revokes immediately (idempotent).
  - An admin cannot revoke its own last active key or disable/demote itself
    (`409 self_lockout`), so a tenant cannot lock out its last administrator by accident.
  - No change may leave the tenant without an enabled admin that holds an active key
    (`409 last_admin`), including two admins disabling, demoting or revoking each other
    concurrently: governance mutations lock the tenant's enabled admins in id order
    first, then re-count usable admins in a fresh statement.
  - Governance mutations re-check the caller under that lock: a request authenticated
    just before its agent was disabled or demoted fails with 403 instead of completing.
    Other in-flight requests of a disabled agent finish; its next request gets 401.
- Agent governance: `GET /v1/agents` (admin: all agents, keyset pagination),
  `GET /v1/agents/{id}` (non-admins: only themselves, otherwise 404),
  `PATCH /v1/agents/{id}` (role, `rate_limit_per_minute`, `query_timeout_ms`,
  `disabled`), audited as `agent.update` / `agent.disable` / `agent.enable` with
  from/to values.
- Revocation and disabling take effect on the next request on every replica: keys and
  agent state are looked up in the database for each request (no cache).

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
6. Memory intelligence (v0.3) reuses these rules, nothing new is trusted:
   - **Conflict detection** and **context compilation** only see memories the caller can
     read; counts and conflict lists never include unreadable memories.
   - **Supersession** needs read access to both memories and modify access to the old
     one (403 otherwise); the recommendation `supersede_existing` is advice, not a
     permission.
   - **Relationships**: modify access to the source, read access to the target; the
     schema makes cross-tenant edges impossible; traversal checks readability at every
     hop and never returns ids of unreadable memories.
   - **Model output** (optional, client-side) is an untrusted proposal and goes through
     the same validation and authorization ([AI_PROVIDER_MODEL.md](AI_PROVIDER_MODEL.md)).

The application database role must **not** be a superuser or have `BYPASSRLS`
(superusers bypass RLS even when FORCEd). `persistora-server serve` checks the connected
role at startup and refuses to run if it is either.

### Database roles (least privilege)

[`deploy/sql/roles.sql`](../deploy/sql/roles.sql) creates two roles; Compose and CI use it:

| Role | Used by | Privileges |
|---|---|---|
| `cognivex_owner` | `persistora-server migrate` only | Owns all tables (CREATE on schema) |
| `cognivex` | `persistora-server serve` | CONNECT, schema USAGE, SELECT/INSERT/UPDATE/DELETE on tables, `audit_events` INSERT/SELECT only |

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

- Per-agent token bucket (`rate_limit_per_minute`, default 600) → 429 with `Retry-After`;
  per-agent `statement_timeout`; request deadline; body limit.
- **Pre-authentication limiter**: failed authentications (malformed or unknown API keys,
  wrong operator token) are counted per client IP; after
  `PERSISTORA_AUTH_FAILURES_PER_MINUTE` (default 120) further requests from that IP get
  429 **before** any key lookup or body parsing, including on `/v1/admin/tenants`
  (metric `persistora_preauth_rejected_total`). Each attempt reserves budget atomically
  before the key lookup and is refunded unless it fails, so concurrent attempts cannot
  overshoot the budget. Tracking is bounded (100k IPs); clients without failures are not
  tracked.
- **Client IP and proxies**: the client IP is the TCP peer. `PERSISTORA_CLIENT_IP_HEADER`
  (e.g. `x-forwarded-for`) is honored only for connections whose TCP peer is in
  `PERSISTORA_TRUSTED_PROXIES` (CIDRs; required with the header, the server refuses to
  start otherwise). The header list is walked right to left skipping trusted proxies;
  the first untrusted address is the client. A client that reaches pods directly cannot
  choose its identity by sending the header (`forwarded_header_from_untrusted_peer_*`
  test). Restrict who can reach the pods (NetworkPolicy, security groups) as well.
- **All limits are per replica** (in-process). With N replicas an agent can use up to N
  × its rate limit and an attacker up to N × the failure budget. Put a gateway/WAF with
  global limits in front of internet-facing deployments (operations/SCALING.md).

## 6. Audit

`audit_events` records creates, reads (if `PERSISTORA_AUDIT_READS=true`), searches,
updates, deletes, purges, expiry, tenant/agent creation and denials, with the request id.
Details never include memory content. A trigger blocks UPDATE/DELETE on the table;
a database superuser can still alter it — ship audit rows to external storage if you
need tamper evidence.

## 7. Transport and secrets

- TLS serving: `tls` cargo feature (enabled in the container image;
  `PERSISTORA_TLS_CERT`/`PERSISTORA_TLS_KEY`). Built, linted and unit-tested in CI; HTTPS
  serving end to end is not yet covered by an automated test. Recommended: terminate TLS
  at the ingress/load balancer.
- TLS to PostgreSQL: use `sslmode=verify-full` with a CA bundle (the Helm chart mounts it
  at `/etc/persistora/db-ca/ca.crt` and adds `sslrootcert`).
- `/metrics` can be served on a separate listener (`PERSISTORA_METRICS_BIND`; the Helm
  chart always does), so it is never reachable through the API port or Ingress;
  optionally bearer-token protected.
- Kubernetes: restricted Pod Security (non-root, read-only root FS, no capabilities,
  seccomp), no service-account token, NetworkPolicy (ingress to API/metrics ports,
  egress DNS + PostgreSQL), secrets only via Secret references (CI checks ConfigMaps).
- Supply chain: digest-pinned base images (Dependabot), `--locked` builds, SBOM,
  vulnerability gate (critical, fixable), BuildKit provenance, GitHub attestations,
  keyless cosign signatures for image and chart (release workflow).
- Compose binds the API to 127.0.0.1 and does not publish PostgreSQL.
- No default credentials: Compose refuses to start without secrets in `.env`.
- CI runs `cargo deny` (RustSec advisories, licenses, bans, sources), gitleaks secret
  scanning, and a container build with SBOM generation and image scan.

## 8. Residual risks and trust boundaries

- **Session-variable trust**: RLS trusts `cognivex.tenant_id`, which the runtime role can
  set for its own session. RLS therefore protects against application bugs that forget a
  tenant filter, not against an attacker who can run arbitrary SQL as the runtime role.
  Every statement also filters by `tenant_id` explicitly (AGENTS.md invariant 2).
- **Tables without RLS**: the identity tables (`tenants`, `agents`, `api_keys`,
  `agent_identities`) because authentication must find a key or binding before a tenant
  is known, and `audit_events`. Access is through application code that filters by
  tenant. The runtime role cannot DELETE/TRUNCATE the identity tables or UPDATE `tenants`
  (migration `20261202000004_runtime_privileges.sql`, DB test
  `database_role_privileges_are_least_privilege`); `agent_identities` rows are revoked,
  never deleted; `audit_events` is INSERT/SELECT only and a trigger blocks UPDATE/DELETE.
- **History is append-only by application code.** The runtime role has UPDATE and DELETE
  on `memory_versions` (setting `superseded_at` and admin purge need them), so the
  append-only rule (AGENTS.md invariant 4) holds against application bugs that tests
  cover, not against arbitrary SQL as the runtime role (the same boundary as the
  session-variable trust above).
- **Supersession names the successor.** The superseded memory's version row records
  `superseded by <id>` and a second supersession attempt gets `409 already_superseded`
  naming the current successor. If the successor is private, a reader of the superseded
  memory learns that id (never its content: reading it is `404`). The owner or an admin
  chose that link. This conflicts with AGENTS.md invariant 6 (no existence leaks across
  visibility) and is **open, pending an owner decision** between refusing a less visible
  successor, redacting the id, or amending the invariant (PILOT_READINESS.md §4, D1).
  Until then, agents that must not learn about each other's private memories belong in
  different tenants.
- **Audit tamper evidence**: the owner role and superusers can alter `audit_events`;
  `persistora-server prune-audit` (owner role) deletes old events and records an
  `audit.prune` event. Ship events externally if you need tamper evidence.
- **Per-replica limits** (§5).
- **MCP over HTTP shares one client address.** The API sees every request relayed by
  `persistora-mcp --http` as coming from the adapter, so the adapter's users share one
  pre-authentication failure budget (INTEGRATIONS.md, "MCP over Streamable HTTP").

## 9. Not provided

Token issuance (Persistora accepts OIDC access tokens as a resource server since Phase 10,
see AUTHENTICATION.md, but is not an identity provider), mTLS, encryption at rest managed by Persistora (use disk/PostgreSQL-level
encryption), field-level encryption, fine-grained ACLs beyond private/tenant, external
audit sinks, globally shared rate limiting.
