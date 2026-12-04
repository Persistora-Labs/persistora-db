# Persistora TypeScript SDK

Typed client for [Persistora](https://github.com/Persistora-Labs/persistora-db), open-source memory
infrastructure for autonomous AI agents (PostgreSQL + pgvector underneath). Version
`0.4.0-alpha.1`: pre-release, not production-ready.

- Zero runtime dependencies; uses the platform `fetch` (Node.js 20+, browsers, Deno, Bun).
- Types are **generated from the server's OpenAPI document** (`src/generated/openapi.ts`);
  CI fails if they drift.
- Cancellation (`AbortSignal`) and per-request timeouts on every call.
- Retries only what is safe to repeat (reads, read-only POSTs, creates with an
  idempotency key) on network errors and 429/502/503/504. Never a write without an
  idempotency key, never after a timeout.
- Credentials live in private class fields: not enumerable, not serialized
  (`JSON.stringify(client)` shows only `hasApiKey`), never logged by the SDK.

**Not published yet.** The proposed npm name is `@persistora-labs/sdk` (unregistered and the
`persistora` npm scope did not exist when checked on 2026-12-02; the maintainer must create
the scope). `package.json` is `"private": true` so nothing can be published by accident.
Until then, build from source:

```bash
cd sdk/typescript && npm ci && npm run build
npm pack            # -> persistora-sdk-0.4.0-alpha.1.tgz, install it in your project
```

## Quick start

```ts
import { PersistoraClient, PersistoraApiError } from "@persistora-labs/sdk";

const cvx = new PersistoraClient({ baseUrl: "http://127.0.0.1:8080", apiKey: process.env.PERSISTORA_API_KEY });

const { memory } = await cvx.memories.create({
  memory_type: "semantic",
  content: "Acme prefers monthly invoices",
  fact: { entity: "customer:acme", attribute: "billing_preference", value: "monthly" },
  visibility: "tenant",
});

const hits = await cvx.memories.search({ query: "Acme invoices", limit: 5 });
const ctx = await cvx.context.compile({ query: "How does Acme want to be invoiced?", max_tokens: 500 });
console.log(ctx.context); // ready to paste into a prompt; counts are approximate

try {
  await cvx.memories.get("00000000-0000-0000-0000-000000000000");
} catch (e) {
  if (e instanceof PersistoraApiError && e.isNotFound) {
    // missing OR not readable by this agent (the server never distinguishes)
  }
}
```

## API

| Group | Methods |
|---|---|
| client | `health()`, `ready()`, `withApiKey(key)` |
| `memories` | `create`, `get` (`asOf`, `includeEmbedding`), `update` (`expected_version`), `delete` (`purge`), `search`, `listVersions`, `iterateVersions`, `detectConflicts`, `supersede`, `relate`, `relationships` |
| `context` | `compile` |
| `agents` | `me`, `list`, `iterate`, `create`, `get`, `update` (role, limits, `disabled`), `listKeys`, `rotateKey`, `revokeKey` |
| `admin` | `createTenant` (operator `adminToken`) |

Every method takes an optional last argument `{ signal?: AbortSignal, timeoutMs?: number }`.

Errors: `PersistoraApiError` (`status`, `code` such as `not_found`, `version_conflict`,
`already_superseded`, `superseded_validity`, `rate_limited`; `requestId`),
`PersistoraTimeoutError`, `PersistoraAbortError`, `PersistoraNetworkError`; all extend
`PersistoraError`.

## Browsers

The SDK works in browsers. Persistora Studio uses it with an in-memory key and same-origin
requests (`baseUrl: ""`). Do not put API keys in bundles, `localStorage`, `sessionStorage`
or URLs; see docs/STUDIO.md for the threat model.

## Development

```bash
npm ci
npm run generate         # after the server's OpenAPI changes
npm run lint && npm run typecheck && npm test
PERSISTORA_TEST_URL=http://127.0.0.1:8080 PERSISTORA_TEST_ADMIN_TOKEN=... npm run test:live
npm run pack:check       # build, publint, install the tarball in a scratch project
PERSISTORA_ADMIN_TOKEN=... node examples/agents-that-remember.mjs
```

License: Apache-2.0.
