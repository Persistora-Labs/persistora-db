# Persistora Studio

Studio is the browser console for Persistora DB. It is a static React + TypeScript
application served by unprivileged nginx, which also proxies the API to the Persistora
server, so the browser talks to **one origin**. Studio has no backend of its own and no
database access: every screen calls the public `/v1` API through the TypeScript SDK
(`sdk/typescript`, compiled from source into the bundle) with the signed-in agent's key,
and sees exactly what that key may read.

> Status: alpha (0.x). Exercised by Playwright against a real server and the real
> container image in CI (`live clients` job); see `docs/DEVELOPMENT_STATUS.md` for the
> latest evidence. Not a production-ready enterprise console.

## Run it

| How | Command | URL |
|---|---|---|
| Five-minute quickstart (Compose: PostgreSQL, Persistora, Studio, demo seed) | `bash scripts/quickstart.sh` | http://127.0.0.1:3000 |
| Container against an existing server | `docker build -f studio/Dockerfile -t persistora-studio .` then `docker run --read-only --tmpfs /tmp --cap-drop ALL -p 127.0.0.1:3000:8080 -e PERSISTORA_API_UPSTREAM=http://<api-host>:8080 persistora-studio` | http://127.0.0.1:3000 |
| Kubernetes (Helm, disabled by default) | `--set studio.enabled=true` (see below) | your Ingress host |
| Development | `cd studio && npm ci && PERSISTORA_STUDIO_API=http://127.0.0.1:8080 npm run dev` | http://127.0.0.1:5173 |

Sign in with an **agent API key** (`cvx_…`). An admin agent sees the whole tenant and can
manage agents; writers and readers see what their role and visibility rules allow. The
operator token (`PERSISTORA_ADMIN_TOKEN`) is never used by Studio.

## Screens

| Screen | What it shows | API |
|---|---|---|
| Dashboard | Live memory counts by type, visibility, facts, supersession, expiring soon; versions; relationships by type; agents (admin); audit outcomes in the last 24 h; health and readiness | `GET /v1/stats`, `/health`, `/ready` |
| Memory Explorer | Paginated list with type/owner/fact filters, hybrid search with the per-result score explanation, retrieval options (whole memories or segments, `cover_density` or `bm25` keyword ranking, `auto`/`exact`/`approximate` vectors) and the server's retrieval diagnostics, segment hits with their offsets, detail with full version history and the segment explorer (strategy, current/stale, each segment's `[start_char, end_char)` marked inside the parent content), create / edit (optimistic concurrency) / soft delete | `GET/POST /v1/memories`, `POST /v1/memories/search`, `GET/PATCH/DELETE /v1/memories/{id}`, `/versions`, `/segments` |
| Batch Import (writer, admin) | JSONL (paste or local file, read in the browser) of up to 500 create requests; lines that are not JSON objects are reported before anything is sent; atomic (all or nothing) or partial mode behind a confirmation; per-record result with the server's error code and the source line | `POST /v1/memories/batch` |
| Temporal Intelligence | Valid-time timeline of one fact (entity, attribute), "what was true at T?", transaction-time history and read-as-of any recorded version | search with `valid_at`, `GET /v1/memories/{id}?as_of=` |
| Conflict Resolution | Groups current fact memories by (entity, attribute), the deterministic assessment of every pair (rule, explanation, recommendation), check a proposed fact before writing it, resolve by supersession or by recording a `contradicts` relation, both behind a confirmation | `POST /v1/memories/conflicts`, `/v1/memories/{id}/supersede`, `/relationships` |
| Context Playground | Compile context for a query under a token budget: included items with reasons, omitted items, unresolved conflicts, approximate token usage; `rank` or `utility` selection, whole memories or segment excerpts (with their offsets and merged segments), `bm25`, formats `text`/`json`/`messages`/`compact` | `POST /v1/context/compile` |
| Consolidation | Read-only proposals (same fact, overlapping validity) with the canonical memory; a proposal the server marks `can_apply` is approved behind a confirmation by recording `duplicate_of` as the signed-in agent; nothing is merged or deleted | `POST /v1/memories/consolidation`, `POST /v1/memories/{id}/relationships` |
| Lifecycle | Policies (admins create, enable/disable, delete behind a confirmation); a preview that lists every recommendation with its reasons and whether this agent may apply it; **Dry run** (changes nothing) and **Apply…** (confirmation, then the server re-checks each selected item and records a new audited version) | `GET/POST /v1/lifecycle/policies`, `PATCH/DELETE /v1/lifecycle/policies/{id}`, `POST /v1/lifecycle/preview`, `POST /v1/lifecycle/apply` |
| Snapshots & Branches (**experimental**) | Snapshots (create, list, diff against current memory, delete behind a confirmation) and your branches; a branch screen shows the branch view (captured memories with the branch's changes), its changes (add, override, hide, revert behind a confirmation) and a three-way **Compare & merge** where you approve individual changes and merge them behind a confirmation, token-checked by the server; nothing outside a confirmed merge changes authoritative memory | `/v1/snapshots…`, `/v1/branches…` (compare, merge) |
| Memory Graph | React Flow view of typed relationships up to three hops, filtered by type; add a relationship (never `supersedes`, which only supersession creates) | `GET/POST /v1/memories/{id}/relationships` |
| SQL Playground | Read-only SQL subset over the authorized virtual tables, typed result grid, examples, the server's error code with a caret at its position; history of the last 25 queries in memory only (cleared on lock or reload) | `POST /v1/query` |
| Agent Management (admin) | Agents, roles, limits, enable/disable, API keys: create (key shown once), rotate, revoke — each behind a confirmation | `/v1/agents…` |
| Event Monitor | Live change feed over Server-Sent Events: content-free events (created, updated, deleted, expired, purged, relationship) that this agent may read, filtered by type, from now or from the oldest retained event; pause / resume from the last cursor; kept in page memory only | `GET /v1/events/stream` |
| Security & Audit | Audit events (whole tenant for admins, own events otherwise) filtered by action, outcome, agent, resource; session security summary | `GET /v1/audit` |

Studio never invents data: an operation that fails shows the server's error (status,
code, request id); nothing is retried optimistically or shown as done before the server
confirms it. Prometheus metrics are not shown because `/metrics` is deliberately not
reachable from browsers (it is never routed through the API Service or Ingress).

Three read-only endpoints were added for Studio (and are available to every client):
`GET /v1/memories` (keyset-paginated listing), `GET /v1/stats` and `GET /v1/audit`. All
three run in one snapshot, see only what the caller can read, and never count what the
caller cannot read (tested in `tests/integration/insights.rs`).

## Threat model

Assets: agent API keys; memory content; the tenant's agent and audit metadata.

| Threat | Control |
|---|---|
| Key theft from browser storage (XSS, shared machine, malware reading the profile) | The key is held in React state only. Studio never writes `localStorage`, `sessionStorage`, IndexedDB or cookies (ESLint bans these APIs in `src/`; Playwright asserts all four are empty after a session). Reloading the page discards the key. |
| Key leak through URLs, referrers, logs | Keys travel only in the `Authorization` header. Routes contain ids, never keys. `Referrer-Policy: no-referrer`. nginx's log format has no headers. `no-console` in `src/`; Playwright asserts the key never appears in the DOM, URL, request URLs or console. |
| Key shipped in the bundle | `scripts/check-bundle.mjs` fails the build on a `cvx_` key pattern, the operator token's value or name, `VITE_*KEY/TOKEN/SECRET`, or any source map. CI re-checks the built image. |
| Script injection | React escapes all rendered content; no `dangerouslySetInnerHTML`; no inline scripts. CSP: `default-src 'self'; script-src 'self'; connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'`. |
| Clickjacking | `X-Frame-Options: DENY`, `frame-ancestors 'none'`. |
| Data sent to third parties | `connect-src 'self'`: the browser can only call Studio's own origin, which proxies `/v1`, `/health`, `/ready` to the configured API. No analytics, fonts or CDNs. |
| Unattended session | Locks after 15 minutes without input and immediately on any 401 (revoked key, disabled agent), including a 401 from the live event stream; locking clears every cached response. |
| Losing the only copy of a rotated key | Rotating the signed-in agent's own keys revokes the key the session holds. Studio locks at once, before any request can go out with the revoked key, and the lock screen shows the new key once with "Sign in with the new key". The new key is held in React state only and discarded when used or dismissed. |
| Privilege escalation through the UI | Studio holds no privileges of its own. Authorization is enforced by the server for every request (roles, visibility, tenant isolation, per-hop graph checks). Hiding a button is convenience only; Playwright verifies a reader gets 404 for another agent's private memory. |
| Destructive actions by mistake | Delete, supersede, contradiction, consolidation approval, batch import, agent disable, key rotate/revoke all require an explicit confirmation that states the consequence. Supersession keeps full history; delete is a soft delete. |
| Compromised Studio container | Read-only root filesystem, uid 101, all capabilities dropped, no service-account token, NetworkPolicy allowing only DNS and the API pods. The container has no credentials to steal. |

Accepted residual risks:

- `style-src 'unsafe-inline'`: React Flow positions nodes with inline styles. Script
  execution is still restricted to same-origin files.
- A key typed into Studio is exposed to anything that can read the page's memory
  (malicious browser extensions, a compromised workstation). Use least-privilege agents
  for routine viewing (a `reader` sees only tenant-visible and its own memories).
- Keys reach nginx and the API over the transport you configure. Use TLS at the Ingress
  (`studio.ingress.tls`) or Compose behind a TLS proxy for anything but localhost.
- Idle lock and rate limits are per browser tab / per API replica respectively.
- Playwright keeps a trace when a test fails (`trace: "retain-on-failure"`), and a trace
  contains request headers. In CI the keys and the operator token belong to a throwaway
  server; if you run `npm run e2e` against a real server, treat `studio/test-results/`
  as secret (it is git-ignored).

## Kubernetes

```bash
helm upgrade --install persistora-db charts/persistora-db -n persistora -f my-values.yaml \
  --set studio.enabled=true \
  --set studio.ingress.enabled=true --set studio.ingress.host=studio.example.com \
  --set 'studio.ingress.tls[0].secretName=studio-tls' --set 'studio.ingress.tls[0].hosts[0]=studio.example.com'
```

Renders a Deployment (restricted Pod Security profile, read-only root, `/tmp` emptyDir,
`/healthz` probes, resource limits), a ClusterIP Service, an optional Ingress (TLS from
an **existing** Secret; the chart never creates secrets) and, when
`networkPolicy.enabled`, a NetworkPolicy: ingress only on the HTTP port (from
`studio.networkPolicy.from`, required in strict mode), egress only to DNS and the API
pods. The API's own policy admits the Studio pods. `studio.apiUpstream` overrides the
default upstream (this release's API Service). The image is
`ghcr.io/persistora-labs/persistora-studio` (tag defaults to the chart appVersion; pin
`studio.image.digest` in production). Images are published only by the maintainer's
release workflow (both architectures, scanned, signed, with provenance; the released
chart pins both image digests).

### Rate limits behind Studio

Studio's nginx proxies browser requests to the API and appends the client address to
`X-Forwarded-For`. Unless the API trusts that header, it sees every Studio user as the
Studio pod's address, and the pre-authentication limiter (`config.authFailuresPerMinute`,
failed key checks per client per minute) becomes **one shared budget**: anyone who can
reach Studio and sends invalid keys gets every Studio user rejected with 429 until the
budget refills. Set:

```yaml
config:
  clientIpHeader: x-forwarded-for
  trustedProxies: ["10.244.0.0/16"]   # your cluster's pod network CIDR(s)
```

The API walks the header from the right, skipping trusted hops, so a browser behind an
Ingress and Studio is identified correctly and an address forged by the browser further
left is ignored. Trusting the whole pod network also trusts the header from any pod in
it; the API's NetworkPolicy (`networkPolicy.ingress.from`) limits which pods can connect
at all. The chart prints a warning when Studio is enabled without these settings. The
Kind e2e (step 15) proves the separation: one client exhausting its budget through Studio
gets 429 while another client behind the same Studio gets 401. The Compose quickstart
binds Studio to 127.0.0.1 only, so there the shared budget is the local user's.

## Tests

| Layer | Where | Runs in CI |
|---|---|---|
| Lint (incl. storage/console bans), types, unit tests (stored XSS on every screen; session handling: self-rotation key handoff, lock on a 401 from the event stream), build + bundle credential check, `npm audit` | `studio/` | `studio` job |
| Image: amd64 + arm64 build, read-only/no-capability smoke test, CSP and security headers, SPA fallback, proxy, no keys or source maps, SBOM, grype | `studio/Dockerfile` | `studio-container` job |
| Playwright against the real container and a real server: credential handling, lock, disabled-agent lock, reader isolation, explorer CRUD with history, dashboard = `/v1/stats`, axe WCAG 2 A/AA on every screen in light and dark, keyboard skip link, the 11-step demo | `studio/e2e/` | `live clients` job (screenshots in the `studio-e2e` artifact) |
| Helm: defaults off, restricted pod, image/digest, Ingress TLS, NetworkPolicy, strict mode | `charts/persistora-db/unittests/studio_test.yaml` | `helm` job |
| Compose quickstart incl. Studio | `scripts/quickstart.sh` | `quickstart` job |
| Kubernetes: Studio from the chart in Kind (pod security context, uid 101, read-only root, CSP, same-origin proxy, NetworkPolicy both ways, pre-auth limiter per client behind Studio) and the Playwright suite against the Kind deployment | `scripts/k8s-e2e.sh` step 15 | `kubernetes e2e (kind)`; with the **packaged** chart and the scanned image in the release dry run |
| Release: amd64 + arm64 images pushed by digest, smoke test, critical-CVE gate, SBOM, provenance, cosign signature, chart pins the Studio digest, anonymous pull + signature verification | `.github/workflows/release.yml` | on a maintainer's tag only |

Local Playwright run (needs a running server and the operator token in the environment):

```bash
cd studio && npm ci && npx playwright install chromium
PERSISTORA_TEST_URL=http://127.0.0.1:8080 PERSISTORA_TEST_ADMIN_TOKEN=... npm run build && npm run e2e
```
