# ADR 0006: MCP stdio server as a REST client

- Status: Accepted
- Date: 2026-12-02

## Context

Agents increasingly use the Model Context Protocol (MCP). Embedding MCP inside the server
would duplicate auth, rate limiting and audit paths.

## Decision

`persistora-mcp` is a separate binary speaking JSON-RPC 2.0 over stdio (protocol versions
2025-11-25, 2025-06-18, 2025-03-26, 2024-11-05) that calls the REST API with one agent's
key (`PERSISTORA_API_KEY`). Tools: `memory_store`, `memory_search`, `memory_get`,
`memory_update`, `memory_history`; `memory_delete` only with
`PERSISTORA_MCP_ALLOW_DELETE=true`. Tool results are wrapped with a notice that stored
content is untrusted data. Input lines are capped at 4 MiB.

## Alternatives considered

- **MCP inside the HTTP server (Streamable HTTP):** fewer processes; planned for v0.2 once
  auth for remote MCP is designed.
- **Direct database access from MCP:** would bypass the API's authorization and audit.

## Consequences

- Every MCP call has exactly the permissions, limits and audit trail of its agent key.
- One extra network hop per call; one process per MCP host session.
- Prompt-injection risk is reduced, not eliminated (see THREAT_MODEL.md, T14).
