# ADR 0003: API-key authentication and tenant isolation with RLS

- Status: Accepted
- Date: 2026-12-02

## Context

Many agents from many tenants share one deployment. A missing `WHERE tenant_id = …` in
any query must not leak data. Agents are programs, so interactive login flows are not
needed in v0.1.

## Decision

- Each agent authenticates with a random API key (`cvx_` + 64 hex, 256 bits); only its
  SHA-256 is stored; plaintext shown once. Roles: admin, writer, reader.
- Tenant and agent identity are derived **only** from the key, never from request bodies.
- Every memory transaction sets `cognivex.tenant_id` (transaction-local); FORCEd RLS on
  `memories` and `memory_versions` enforces the tenant in the database in addition to
  explicit filters. There is no RLS bypass: the expiry reaper runs tenant by tenant
  (the original `cognivex.bypass_rls` flag was removed after review, because any session
  can set a custom setting). Migrations run as an owner role; the server as a DML-only
  runtime role (`deploy/sql/roles.sql`).
- Memory visibility: `private` (owner + admins) or `tenant`. Historical versions are
  readable by non-owners only if tenant-visible both when recorded and now. Unreadable → 404,
  readable-but-not-modifiable → 403.
- A separate operator token (≥32 chars, constant-time compare) gates tenant creation;
  the admin API is disabled when the token is unset.

## Alternatives considered

- **JWT/OIDC:** needs an identity provider; planned for operators later.
- **Schema- or database-per-tenant:** stronger isolation but heavy migrations and
  connection fan-out; may be revisited for large tenants.
- **Argon2 for key hashing:** unnecessary for 256-bit random keys and too slow per request.

## Consequences

- The application DB role must not be superuser or `BYPASSRLS`; `persistora-server serve`
  checks this at startup and refuses to run otherwise.
- One DB lookup per request (no cache) — immediate revocation, small latency cost.
- No key rotation API yet.
