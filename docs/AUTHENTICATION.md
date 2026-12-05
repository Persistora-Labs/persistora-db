# Authentication: API keys and OIDC access tokens

Status: API keys since v0.1. OIDC / OAuth 2.0 bearer tokens are new in Phase 10
(experimental during v0.4 development). Design: [ADR 0016](adr/0016-oidc-resource-server.md).

Persistora authenticates **agents**. Every request runs as exactly one agent of one tenant,
with that agent's role, rate limit, query budget and audit identity. There are two ways to
present that identity, and both use `Authorization: Bearer ...`:

| Credential | Issued by | Maps to an agent by |
|---|---|---|
| Agent API key `cvx_...` | Persistora (`POST /v1/agents`, key rotation) | its SHA-256 hash in `api_keys` |
| JWT access token | your identity provider (Keycloak, Entra ID, Okta, Auth0, ...) | an admin-created **identity binding** of (issuer, subject) |

API keys always work. OIDC is **off by default**; nothing changes until an operator sets
`PERSISTORA_OIDC_CONFIG`.

## What Persistora is, and is not

- Persistora is an OAuth 2.0 **resource server**. It validates access tokens that your
  authorization server issued. It never issues, refreshes, exchanges or introspects tokens,
  has no login page, and runs no authorization server.
- **Claims never select a tenant or an agent.** A token's `sub` reaches an agent only
  through a binding that a tenant admin created. Claims such as `tenant_id`, `agent_id`,
  `roles` or `groups` are ignored. The tenant is the bound agent's tenant.
- The agent's role comes from Persistora (`PATCH /v1/agents/{id}`), not from the token.
  Scopes are a gate on top: a token without the required scopes is refused even if the
  agent is an admin.

## Configure the server

`PERSISTORA_OIDC_CONFIG` holds JSON, inline or as `@/path/to/file.json`:

```json
{
  "issuers": [
    {
      "issuer": "https://login.example.com/realms/agents",
      "jwks_uri": "https://login.example.com/realms/agents/protocol/openid-connect/certs",
      "audiences": ["https://persistora.example.com"],
      "required_scopes": ["persistora"],
      "algorithms": ["RS256", "ES256"],
      "leeway_seconds": 60
    }
  ],
  "resource": "https://persistora.example.com",
  "jwks_cache_seconds": 600,
  "jwks_min_refresh_seconds": 30
}
```

| Field | Meaning | Default / bounds |
|---|---|---|
| `issuers[]` | trusted issuers (exact `iss` match) | 1..=16 |
| `issuer` | the issuer identifier | https URL, ≤512 bytes |
| `jwks_uri` | where this issuer's signing keys are published; the **only** URL Persistora fetches (no discovery) | https URL |
| `audiences` | accepted `aud` values; at least one must be in the token | 1..=16 |
| `required_scopes` | every one must be in `scope` (space-separated) or `scp` (array) | may be empty |
| `algorithms` | accepted `alg` | `RS256`, `ES256`; allowed: `RS256/384/512`, `PS256/384/512`, `ES256`, `ES384`, `EdDSA`. `HS*` and `none` are refused at startup |
| `leeway_seconds` | clock skew for `exp` / `nbf` | 60, ≤300 |
| `resource` | this API's resource identifier for RFC 9728 metadata and challenges | none |
| `jwks_cache_seconds` | how long fetched keys are used | 600, 60..=86400 |
| `jwks_min_refresh_seconds` | least time between two fetches per issuer | 30, 1..=300 |
| `allow_private_networks` | allow JWKS hosts on private, loopback or link-local addresses (an in-cluster IdP) | false |
| `allow_insecure_http` | allow `http://` URLs; needs `allow_private_networks`; for local tests only | false |

The server refuses to start on an invalid configuration. HTTPS JWKS needs a server built
with `--features tls`; the release images are.

### Token checks

A token is accepted only if all of these hold:

1. It is a compact JWS of at most 8 KiB whose `iss` is a configured issuer.
2. Its `alg` is in that issuer's `algorithms`, and the key named by `kid` (or the only
   matching key, when there is no `kid`) is in the issuer's JWKS with a matching `alg`
   and `use` (encryption keys are ignored).
3. The signature verifies.
4. `exp` is present and in the future, `nbf` (if present) is not in the future, both
   with `leeway_seconds`.
5. `aud` contains one of `audiences`, and `sub` is present (1..=256 bytes).
6. An **active binding** of (`iss`, `sub`) exists, and its agent is not disabled.
7. The token has every `required_scopes` entry.

Failures 1–6 answer `401` with
`WWW-Authenticate: Bearer realm="persistora", error="invalid_token", resource_metadata="..."`.
Failure 7 answers `403` with `error="insufficient_scope", scope="..."`. Error bodies do not
say which check failed; metrics (`persistora_auth_failures_total{reason}`) and logs do.

### Signing keys and rotation

- Keys are fetched on first use and cached for `jwks_cache_seconds`.
- A token whose `kid` is not in the cache triggers one refresh, at most once per
  `jwks_min_refresh_seconds` per issuer, and one fetch at a time (single flight). Random
  key ids cannot make Persistora hammer the identity provider.
- If a refresh fails, the last keys stay in use for at most one hour after they were
  fetched; then tokens from that issuer are refused (fail closed) until a fetch succeeds.
- **Rotation**: publish the new key in the JWKS next to the old one, then start signing
  with it. Remove the old key when its tokens have expired. Persistora picks up the new key
  on the first token that names it.

### SSRF protection

`jwks_uri` is fixed by the operator; tokens cannot name a URL. Fetches resolve the host
first and refuse non-public addresses (loopback, private, link-local, CGNAT,
documentation, multicast, unique-local, site-local and similar, also when an IPv4
address is wrapped in IPv6: mapped, NAT64 `64:ff9b::/32`, 6to4 `2002::/16` and Teredo
`2001::/32` are refused) unless `allow_private_networks` is set. The connection is pinned to the resolved addresses (no second DNS lookup), redirects
are not followed, proxies are not used, the request times out after 5 s, and the response
is limited to 64 KiB and 32 keys.

## Bind identities to agents

A tenant admin binds an identity to one of the tenant's agents. The issuer must be in the
server's configuration (`400 issuer_not_trusted` otherwise):

```bash
persistora agent bind-identity <agent-id> \
  --issuer https://login.example.com/realms/agents --subject 5f1c...e2
persistora agent identities <agent-id>
persistora agent revoke-identity <agent-id> <identity-id>
```

REST: `POST /v1/agents/{id}/identities` `{"issuer", "subject"}`,
`GET /v1/agents/{id}/identities`, `DELETE /v1/agents/{id}/identities/{identity_id}`.
Python: `db.agents.bind_identity / identities / revoke_identity`. TypeScript:
`agents.bindIdentity / listIdentities / revokeIdentity`.

- Admin role only (`403` otherwise); another tenant's agent is `404`.
- One **active** binding per (issuer, subject) across all tenants: a second one is
  `409 identity_taken`, so a subject can never be ambiguous. (A tenant admin can learn
  from that 409 that some other tenant bound this subject at this issuer; use subjects
  that are not guessable, such as IdP-generated ids, if that matters.)
- Revocation is immediate on every replica (bindings are read from PostgreSQL on each
  request) and idempotent. Revoked bindings stay listed. The runtime database role cannot
  delete bindings; deleting the agent removes them.
- Use the IdP's stable, opaque subject (a user or service-account id), not an email
  address that can be reassigned.

## Discovery (RFC 9728)

With `resource` set, `GET /.well-known/oauth-protected-resource` (no authentication)
returns:

```json
{"resource": "https://persistora.example.com",
 "authorization_servers": ["https://login.example.com/realms/agents"],
 "bearer_methods_supported": ["header"],
 "scopes_supported": ["persistora"],
 "resource_name": "Persistora DB"}
```

and every `401` names it in `resource_metadata`. Without `resource` the endpoint is `404`.

## Auditing

Valid tokens that are still refused (checks 6–7) are written to the audit log as
`auth.oidc` / `denied`:

| reason | tenant | details |
|---|---|---|
| `unmapped_identity` | none (no tenant is known) | `issuer`, `subject_sha256` (first 8 bytes of SHA-256, hex) |
| `agent_disabled` | the bound agent's | `identity_id`, `issuer` |
| `insufficient_scope` | the bound agent's | `identity_id`, `issuer`, `missing_scopes` |

Audit events never contain tokens or raw subjects. Tokens that fail checks 1–5
(malformed, unknown issuer or key, bad signature, expired, wrong audience) are counted in
metrics and logged with a reason code only: they are unauthenticated input and are not
attributed to any tenant. Binding changes are audited as
`agent.identity.create` / `agent.identity.revoke`.

## MCP over Streamable HTTP with OAuth

`persistora-mcp --http` can act as an OAuth protected resource for MCP clients that expect
the MCP authorization flow:

```bash
PERSISTORA_URL=https://persistora.example.com \
PERSISTORA_MCP_RESOURCE=https://mcp.example.com/mcp \
PERSISTORA_MCP_AUTHORIZATION_SERVERS=https://login.example.com/realms/agents \
PERSISTORA_MCP_SCOPES=persistora \
PERSISTORA_MCP_ALLOW_NON_LOOPBACK=true \
persistora-mcp --http 0.0.0.0:8765    # behind a TLS-terminating proxy
```

- `GET /.well-known/oauth-protected-resource/mcp` (and without `/mcp`) serves RFC 9728
  metadata for the MCP resource.
- A request without a credential gets `401` with
  `WWW-Authenticate: Bearer realm="persistora-mcp", resource_metadata="https://mcp.example.com/.well-known/oauth-protected-resource/mcp"`;
  the client discovers the authorization server from there and obtains a token itself.
- Each credential is checked with the API (`GET /v1/agents/me`) before the request is
  served: a rejection is `401 invalid_token`, a scope failure `403 insufficient_scope`, an
  unreachable API `503`. Acceptances are cached for 30 s as SHA-256 digests; every tool call
  is still authorized by the API. Only a successful check is cached: a `429` is let
  through without caching, because it can come from the API's pre-authentication
  limiter, which answers before it looks at the credential.
- **Audience.** Tokens for MCP name the MCP resource as their audience. Add it to the
  issuer's `audiences` in the API's `PERSISTORA_OIDC_CONFIG`
  (`["https://persistora.example.com", "https://mcp.example.com/mcp"]`). The adapter forwards
  the token to the API it fronts, and the API performs every check above. The adapter and
  the API are one protected resource split across two processes; ADR 0016 explains why
  this is not the "token passthrough" that the MCP specification forbids, and when to
  prefer separate audiences.
- Agent API keys keep working in this mode. Without `PERSISTORA_MCP_RESOURCE` the adapter
  behaves as before (API keys, plain `Bearer` challenge, no metadata).

## Operations checklist

- Use a dedicated scope (for example `persistora`) and audience for Persistora.
- Keep token lifetimes short (minutes); Persistora does not check revocation at the IdP.
  Revoke the **binding** (or disable the agent) for immediate effect.
- Watch `persistora_auth_failures_total{reason=~"jwt_.*"}` and the `auth.oidc` audit
  events. `jwt_keys_unavailable` means the JWKS cannot be fetched.
- The pre-authentication limiter (`PERSISTORA_AUTH_FAILURES_PER_MINUTE`) counts failed
  tokens like failed API keys.

## Limitations

- No token introspection (RFC 7662), no opaque tokens, no encrypted tokens (JWE), no
  DPoP or mTLS-bound tokens, no OIDC discovery (the JWKS URI is configured).
- Identity bindings are per (issuer, subject); there is no group-to-agent mapping and no
  just-in-time agent creation. Both would widen what a token can reach and need their
  own design.
- Studio still signs in with an agent API key.
- The MCP adapter's credential check is cached for 30 s (only the pre-check; tool calls
  are authorized by the API on every call).
- Behind `persistora-mcp --http` the API sees one client address, the adapter's, so all
  MCP users of one adapter share one pre-authentication failure budget: a client that
  sends many invalid credentials can make the API answer `429` to every user of that
  adapter for up to a minute. Expose the adapter only to clients you trust (loopback or
  a private network), or run one adapter per trust domain.
- Interoperability is tested with tokens signed in the test suite (Ed25519, P-256) and a
  local JWKS server, and with the MCP smoke client in OAuth resource mode. It has not yet
  been run against a hosted IdP or against third-party MCP clients' OAuth flows in CI.
