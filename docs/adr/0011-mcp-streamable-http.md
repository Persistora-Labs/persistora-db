# ADR 0011: MCP Streamable HTTP with per-request agent keys

- Status: Accepted
- Date: 2026-12-03
- Extends: ADR 0006

## Context

ADR 0006 shipped `persistora-mcp` over stdio with one agent key per process. It deferred
Streamable HTTP "once auth for remote MCP is designed". MCP clients increasingly connect
to a URL. Identity must still come only from credentials (AGENTS.md invariant 1).

## Decision

`persistora-mcp --http ADDR` serves the MCP Streamable HTTP transport at `POST /mcp`:

- **Per-request identity.** Every request carries the caller's own agent key as
  `Authorization: Bearer cvx_...`. The process holds no key and builds the REST client
  for each request with that key, so tool calls run as that agent: tenant, role, rate
  limit and audit. A missing key gets `401` with `WWW-Authenticate: Bearer`. An invalid
  key fails at the API, and the result is a tool error.
- **Stateless.** No `Mcp-Session-Id`. JSON responses only, with no SSE stream: `GET` and
  `DELETE` get `405`. Notifications and client responses get `202`. Batches are rejected
  (2025-06-18 and later). Bodies are capped at 4 MiB, as stdio lines are.
- **Protocol version.** An `MCP-Protocol-Version` header outside the supported list gets `400`.
- **DNS rebinding.** A request with `Origin` is served only if the origin is in
  `PERSISTORA_MCP_ALLOWED_ORIGINS` (none by default).
- **Network.** Loopback bind only, unless `PERSISTORA_MCP_ALLOW_NON_LOOPBACK=true`.
  Plain HTTP; TLS belongs to a proxy in front.
- The transport sits in the MCP binary, not in `persistora-server`. Auth, rate limiting and
  audit stay on the one REST path (ADR 0006's reasoning holds).

## Alternatives considered

- **One server-side key for all HTTP callers.** Every caller would act as that agent,
  so identity would not come from the caller's credentials. Rejected.
- **MCP OAuth authorization (protected resource metadata, token exchange).** This is the
  standard for remote MCP, but it needs an authorization server that Persistora does not
  have. Bearer agent keys come first; OAuth stays on the roadmap.
- **Sessions with SSE streams.** Persistora tools are request/response and the server
  sends no requests or notifications, so sessions would add state without a use.

## Consequences

- One HTTP endpoint can serve several agents and tenants. Each request is isolated by
  its key, and a unit test checks that consecutive requests with different keys reach
  different backends.
- Clients that require OAuth discovery cannot connect yet.
- Per-request client construction reuses one HTTP connection pool.
