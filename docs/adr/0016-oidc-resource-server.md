# ADR 0016: OIDC access tokens through admin-bound agent identities; MCP as a protected resource

- Status: Accepted. Implemented in Phase 10; experimental during v0.4 development.
- Date: 2026-12-04
- Related: ADR 0003 (API keys, tenant isolation), ADR 0011 (MCP Streamable HTTP),
  [AUTHENTICATION.md](../AUTHENTICATION.md).

## Context

Enterprises want agents to authenticate with their identity provider (IdP) instead of
long-lived Persistora API keys. They want short-lived tokens, central revocation, and
workload or service-account identities. MCP clients that follow the MCP authorization
specification expect a protected resource. It must answer `401` with a pointer to OAuth
Protected Resource Metadata (RFC 9728). The client then finds an authorization server and
obtains a token itself.

Persistora's security model rests on one rule (AGENTS.md invariant 1): **identity comes from
credentials only**, and tenant and agent are derived server-side. A token is a credential,
but it is written by an external system that may serve many applications and tenants. A
claim such as `tenant_id` is only as trustworthy as every client that can obtain a token
with it.

## Decision

### 1. Persistora is a resource server, never an authorization server

Persistora validates JWT access tokens and does nothing else. It has:
- no login, consent, token, refresh, introspection or dynamic client registration endpoint;
- no client secrets;
- no OIDC discovery.

The operator configures each trusted issuer explicitly (`PERSISTORA_OIDC_CONFIG`) with:
- its `jwks_uri`;
- accepted audiences;
- required scopes;
- an algorithm allow-list (asymmetric only: RS*, PS*, ES256, ES384, EdDSA);
- clock leeway.

OIDC is off unless configured, and API keys keep working unchanged.

### 2. Tokens reach agents only through admin-created bindings

`agent_identities (tenant_id, agent_id, issuer, subject, created_by, created_at,
revoked_at)` binds one (issuer, subject) to one agent. A tenant admin creates and revokes
bindings for the tenant's own agents. The issuer must be configured on the server. A
partial unique index allows one **active** binding per (issuer, subject) across all
tenants, so a subject never resolves to two agents.

After verifying a token, the server looks up the active binding of (`iss`, `sub`). The
principal is the bound agent: its tenant, its role, its limits. **No claim other than
`iss`, `sub`, `aud`, `exp`, `nbf` and the scopes is read.** A token that names a tenant,
agent, role or group gains nothing from it.

Like `api_keys`, the table has no RLS: authentication runs before a tenant is known.
Administrative statements filter by `tenant_id` explicitly and lock the agent row. The
runtime role cannot `DELETE` or `TRUNCATE` bindings; revocation is an `UPDATE` that is
visible on every replica at once. The migration is additive: older binaries do not read
the table and keep accepting API keys only.

### 3. Validation and key handling

A token is accepted only if all of the following hold:

1. It is at most 8 KiB.
2. Its `iss` exactly matches a configured issuer.
3. Its `alg` is allowed for that issuer.
4. A signing key from that issuer's JWKS (by `kid`, or the only candidate) verifies it.
5. `exp` is present and not past; `nbf` is not in the future.
6. `aud` intersects the audiences, and `sub` is present.
7. An active binding exists for an enabled agent.
8. All required scopes are present (`scope` string or `scp` array).

Scopes are checked **after** the binding so that a scope denial can be audited in the
bound tenant.

Keys are fetched only from the configured `jwks_uri`, with these protections:

- **Address checks.** DNS is resolved first. Non-public addresses are refused unless
  `allow_private_networks` is set. The connection is pinned to the checked addresses, so
  a second lookup cannot be used for rebinding.
- **Request limits.** Redirects are not followed and no proxy is used. Fetches time out
  after 5 s, and responses are capped at 64 KiB and 32 keys.
- **Caching.** Keys are cached for `jwks_cache_seconds`.
- **Unknown key ids.** These trigger a single-flight refresh, at most once per
  `jwks_min_refresh_seconds`.
- **Failed refreshes.** The last keys stay in use for at most one hour after they were
  fetched, then the server fails closed.

The JWT library is `jsonwebtoken` 12 with its pure-Rust crypto backend (no C toolchain,
consistent with the default build).

### 4. Errors, challenges, audit

Failures answer `401 invalid_token` or `403 insufficient_scope` with RFC 6750
`WWW-Authenticate` challenges. When `resource` is configured, challenges include the
RFC 9728 `resource_metadata` URL and `/.well-known/oauth-protected-resource` is served.
Bodies do not reveal which check failed.

Valid tokens that are refused (no binding, disabled agent, missing scope) are audited as
`auth.oidc`. Unmapped identities have
no tenant, and the event carries only a hash prefix of the subject. Disabled-agent and
scope denials carry the bound tenant and the binding id. Tokens that fail validation itself are
unauthenticated noise: they go to metrics and logs with a reason code, never to a
tenant's audit log. They also count against the pre-authentication limiter.

### 5. MCP over Streamable HTTP as a protected resource (opt-in)

With `PERSISTORA_MCP_RESOURCE` and `PERSISTORA_MCP_AUTHORIZATION_SERVERS` set, `persistora-mcp
--http` does the following:

- It serves RFC 9728 metadata for the MCP resource and answers a missing credential with
  `401` + `resource_metadata`.
- It checks each credential with the API before serving it, so rejected tokens produce
  HTTP `401` and `403` as MCP clients expect, rather than tool errors. It caches
  acceptances for 30 s as SHA-256 digests.
- It uses the credential for that request's tool calls.

**Token passthrough.** The MCP specification forbids an MCP server from accepting tokens
not issued for it, and from passing a client's token to an *upstream* API. Two reasons:

- the upstream would see a token meant for someone else (confused deputy);
- the MCP server would lose accountability for its own calls.

Persistora avoids both, because the adapter and the API are one protected resource split
across two processes:

- **One audience.** Tokens are issued for the MCP resource, the operator adds that
  resource to the API's accepted audiences, and the API is the only consumer. No other
  service sees the token.
- **The API enforces everything.** The adapter holds no credential and no authority of
  its own. The API performs every check in §3 on every call, including the binding and
  the audience, and audits as the bound agent.
- **No exchange.** The adapter never mints, stores or exchanges tokens.

Operators who want a strict separation can use a different audience for the API and
leave the MCP audience out of it. MCP then works only with API keys, until token
exchange (RFC 8693) is supported. That trade-off is documented in AUTHENTICATION.md.

## Alternatives considered

- **Map tenants from a claim** (`tenant_id`, `org`, groups). Rejected: it trusts every
  client of the IdP to be unable to obtain a token with another tenant's claim. Many IdPs
  let users or app owners influence custom claims, and invariant 1 forbids it.
- **Just-in-time agent creation per subject.** Rejected for now: any subject the IdP
  vouches for would get an agent. A future design would need an explicit per-tenant
  policy (issuer + required claims + role) and its own review.
- **Token introspection (RFC 7662).** Deferred: it needs client credentials for the
  introspection endpoint and a network call per token, while JWT validation is local. It
  is the right tool for opaque tokens and real-time revocation and may follow.
- **OIDC discovery.** Rejected: it fetches a document whose `jwks_uri` could point
  anywhere, which widens the SSRF surface. Configuring `jwks_uri` costs operators one line.
- **Embedding an authorization server.** Rejected (brief and security scope): Persistora
  must not become an IdP.
- **HMAC (HS*) tokens.** Rejected: a shared secret would let Persistora forge tokens that
  other services accept, and `alg` confusion is a known vulnerability class.

## Consequences

- Enterprises can use short-lived IdP tokens with immediate revocation through bindings.
- Tenant admins must bind every subject explicitly, which is intended friction.
- A `409 identity_taken` tells an admin that some binding of that subject exists
  somewhere. This is inherent to global uniqueness. Opaque IdP subject ids make it
  harmless.
- Revocation at the IdP takes effect only when the token expires. Short lifetimes, or
  revoking the binding, give immediate effect.
- New attack surface: JWT parsing and verification, and the JWKS fetcher. Both are bounded
  as described above and covered by unit, DB integration and e2e tests.
