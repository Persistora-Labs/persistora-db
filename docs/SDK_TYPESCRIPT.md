# TypeScript SDK

Source: [`sdk/typescript/`](../sdk/typescript/) · Status: `0.4.0-alpha.1`, unpublished
(proposed npm name `@persistora-labs/sdk`; see the package README for name availability and
how to install from source).

## Design

| Concern | Decision |
|---|---|
| Wire types | Generated from `docs/api/openapi.json` with `openapi-typescript` (`npm run generate`); CI job `typescript` fails when they drift (`check:generated`). The server's Rust types stay the single source of truth |
| Runtime | No dependencies; platform `fetch`; ESM with `.d.ts`; Node.js 20+, browsers, Deno, Bun |
| Errors | `PersistoraApiError` carries the server's stable `code` (`ErrorBody.error.code`), HTTP status and `x-request-id`; timeouts, aborts and network failures are distinct classes |
| Timeouts / cancellation | Per-client default (30 s), per-call override, caller `AbortSignal`; a timeout aborts the underlying request |
| Retries | Only requests that cannot change state twice: GET, the read-only POSTs (`search`, `detectConflicts`, `context.compile`) and `memories.create` **with** an `idempotency_key`. Only on network errors and 429/502/503/504 (honoring `Retry-After`, capped at 10 s), with exponential backoff and jitter. Never after a timeout. Updates, deletes, supersession, relationship creation, agent creation and key rotation are never retried automatically |
| Pagination | `agents.iterate()` and `memories.iterateVersions()` async iterators over the server's keyset cursors |
| Credentials | Private class fields; `toJSON()` reports only `hasApiKey`; `Authorization` in custom headers is refused; the SDK never logs |
| Browser use | Same-origin `baseUrl: ""` (Persistora Studio). Keys are held in memory by the caller; see [STUDIO.md](STUDIO.md) |

## Coverage

All `/v1` operations in the OpenAPI document: tenant creation (operator token), agent
identity and governance (list/create/get/update incl. disable, key list/rotate/revoke),
memory CRUD with optimistic concurrency, idempotency, soft delete and purge, historical
reads (`asOf`) and version history, hybrid search with filters and fusion options,
deterministic conflict detection, supersession, typed relationships and bounded graph
traversal, and context compilation.

## Verification

| Check | Where |
|---|---|
| ESLint (typescript-eslint strict), `tsc --noEmit`, generated-type drift, 22 unit tests (mocked fetch: auth, errors, timeouts, aborts, retry policy incl. "never retry writes", pagination, credential hygiene), `publint`, tarball install + import smoke, `npm audit --audit-level=high` | CI job `typescript` |
| Live tests against a real server + PostgreSQL (CRUD + OCC + history + `asOf`, idempotency, 404/403 authorization, conflicts → supersession → current-only context, graph, governance rotate/revoke/disable, soft delete, cancellation) and the example `examples/agents-that-remember.mjs` | CI job `live-clients` |

Results of record are in [DEVELOPMENT_STATUS.md](DEVELOPMENT_STATUS.md).

## Limitations

- ESM only (CommonJS projects can `await import("@persistora-labs/sdk")`).
- No streaming endpoints exist yet, so none are wrapped.
- Rate limits are per server replica; a 429 retry may land on another replica.
- Not published to npm; publishing needs the maintainer (npm scope, provenance).
