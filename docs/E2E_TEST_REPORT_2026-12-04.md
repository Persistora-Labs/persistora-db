# Pre-release end-to-end test report — Persistora DB v0.4.0-alpha.1 (2026-12-04)

Audit run on the evening of 2026-12-04 (US Eastern), 00:30–01:40 UTC 2026-12-05. Everything
below was **executed**: on a Windows 11 workstation against a real server, in a real browser,
or on GitHub Actions at the exact SHA (linked). Nothing is claimed from source reading alone.
Statuses use only PASS, FAIL, BLOCKED and NOT IMPLEMENTED.

## 1. What was tested

| Item | Value |
|---|---|
| Release candidate (frozen, not modified) | `168b6ce984654fea58bfd3fc2d6c406f2621d08e` (merge of PR #42) |
| `main` at audit time | `666c9a98f1499bfb68ae092589f85eabe1be2fbf` (merge of PR #50, Phase 13). Newer than `31fe48a` |
| Product code RC → `main` | identical except one unit-test fix (`git diff 168b6ce 666c9a9 -- crates migrations studio sdk website scripts charts`: `intelligence.rs` test only, `scripts/test.sh`, one SDK test). `main` adds `integrations/python`, three use-case demos and docs |
| Fix branch | `fix/pre-release-e2e-validation` (from `main`), separate PR, not merged |
| Open issues | none (`gh issue list`) |
| Tags / releases | none; nothing published |

### Test environments

| Environment | Used for |
|---|---|
| Windows 11 Home, Rust 1.100.1 (GNU toolchain + WinLibs MinGW), Node 26.13, Python 3.12.10, Microsoft Edge (Playwright `channel: msedge`) | local build, unit tests, server, Studio, SDKs, CLI, MCP, demos, website build |
| Throwaway PostgreSQL 16.2 + **pgvector 0.6.2** from the PyPI package `pgserver` 0.1.4 (approved by the maintainer for this audit), 127.0.0.1:55432, new data directory in a temp folder, roles from `deploy/sql/roles.sql` (owner + DML-only runtime role, no superuser for the app) | local DB tests and a live server |
| GitHub Actions, `ubuntu-latest` + native arm64, PostgreSQL 18 + pgvector 0.8.7 | CI rerun at the RC SHA, release dry run, Kind, Docker, Helm |
| Public website `https://persistora-labs.github.io/persistora-db/` and a local build of `website/` | crawl, browser checks |

**Not available locally:** Docker, Kubernetes tools (helm, kind, kubectl), WSL distribution, `jq`,
`cargo-deny`. Everything that needs them was run on GitHub Actions at the exact SHA instead.

## 2. Exact-SHA CI evidence (re-executed tonight)

| Workflow | Run (attempt) | SHA | Result |
|---|---|---|---|
| CI (18 jobs) | [47415355545](https://github.com/Persistora-Labs/persistora-db/actions/runs/47415355545) attempt 2, 00:38–00:50 UTC | `168b6ce` | **18/18 success** |
| Release dry run (7 jobs, publishes nothing) | [47415892210](https://github.com/Persistora-Labs/persistora-db/actions/runs/47415892210) attempt 2 | `168b6ce` | **7/7 success** |
| CI on `main` | [47446339300](https://github.com/Persistora-Labs/persistora-db/actions/runs/47446339300) | `666c9a9` | 18/18 success |
| CI on `main` (earlier) | [47422327701](https://github.com/Persistora-Labs/persistora-db/actions/runs/47422327701) | `31fe48a` | **failure**: flaky unit test `segment_excerpts_merge_overlaps_and_never_repeat_text` (a random UUIDv7 contained `567`). Test-only; fixed by PR #47 in `main`. The RC passed this test in both attempts |
| Scale benchmarks | [47427728195](https://github.com/Persistora-Labs/persistora-db/actions/runs/47427728195), [47427722412](https://github.com/Persistora-Labs/persistora-db/actions/runs/47427722412) | `31fe48a` (crates identical to RC) | success |
| Semantic evaluations (Ollama) | last 3 runs **cancelled** (47384201257, 47384005790, 47382867627); last success [47189699669](https://github.com/Persistora-Labs/persistora-db/actions/runs/47189699669) on `999ae1a` (2026-12-03) | — | dispatched tonight: [47461143817](https://github.com/Persistora-Labs/persistora-db/actions/runs/47461143817) on `666c9a9`, **in progress (~3.5 h) when this report was written: not counted as passed** |
| Website deploy | [47415863576](https://github.com/Persistora-Labs/persistora-db/actions/runs/47415863576) | `168b6ce` | success (live site matches; §6) |

Cancelled runs found and inspected: CI on several PR heads were cancelled by newer pushes to the same PR
(concurrency groups); each PR's last head has a successful run. None is counted as passed.

Per-job durations of the RC rerun: fmt/clippy/unit 75 s, integration 124 s, live clients 118 s, quickstart
262 s, release drills 80 s, Kind e2e 692 s, container amd64 294 s, arm64 native 214 s, Studio container
(amd64+arm64) 122 s, TLS 58 s, benchmark smoke 554 s, Qdrant comparison 293 s, evaluations 312 s.

## 3. Commands executed locally (abridged)

```bash
git fetch --all --prune; git worktree add ../persistora-rc 168b6ce…      # RC tested in a detached worktree
cargo fmt --all -- --check; cargo clippy --workspace --all-targets -- -D warnings; cargo test --workspace
initdb … ; psql -f deploy/sql/roles.sql                                    # throwaway PG16 + pgvector 0.6.2
cargo test -p persistora-tests --no-fail-fast -- --include-ignored          # owner migrates, runtime role serves
bash scripts/e2e.sh                                                         # seed, restart, recall, CLI, export/import,
                                                                            # snapshots, branches, Python live tests
python tests/e2e/mcp_smoke.py <abs path>\persistora-mcp.exe                 # stdio, Streamable HTTP, OAuth resource mode
persistora-server serve                                                     # 127.0.0.1:18080, metrics on :19090
python scripts/seed-demo.py; npm --prefix studio run preview               # Studio against the live server
npx playwright test -c playwright.local.config.ts                           # Studio E2E in Microsoft Edge
python -m unittest discover -s sdk/python/tests                             # offline and live
(cd sdk/typescript && npm ci && npm run lint typecheck test build && npm run test:live && node examples/agents-that-remember.mjs)
npm pack → install tarball in a clean project → tsc --strict → run          # TypeScript SDK as a consumer
pip install ./sdk/python into a fresh venv → documented snippet              # Python SDK as a consumer
python examples/use-cases/*.py; enterprise_multi_agent --phase write → restart → --phase verify
python examples/persistora-agent-platform/agent_platform.py; offline_agent.py; integrations/python/examples/*.py
(cd website && npm ci && npm run build); python crawl.py <live site> ext     # site crawl incl. external links
npm audit --omit=dev (sdk/typescript, studio, website)
```

## 4. Test totals

| Suite | Where | Passed | Failed | Skipped | Notes |
|---|---|---|---|---|---|
| fmt + clippy `-D warnings` | local, RC | clean | — | — | |
| Rust unit/property tests (`cargo test --workspace`) | local, RC | 180 | 0 | 130 ignored (DB tests, run below) | |
| Rust DB-backed integration/security/concurrency tests | CI, RC | **130** | 0 | 0 | pgvector 0.8.7 |
| Same | local, RC | 121 | 9 | 0 | all 9 are vector searches on the approximate path; root cause: local pgvector 0.6.2 has no `hnsw.iterative_scan` (needs ≥ 0.8, documented). Environment, see D4 |
| `scripts/e2e.sh` (seed → restart → recall, CLI, export/import round trip, snapshots, branches, Python live) | local, RC | all steps | 0 | — | MCP step: harness can't start `persistora-mcp` without `.exe` on Windows (D5), run separately below |
| MCP smoke (stdio, Streamable HTTP, OAuth protected-resource) | local, RC + CI | 3/3 | 0 | 0 | |
| Python SDK tests (offline + live) | local, RC | 36 | 0 | 0 (3 skip only without a server) | + 1 new docs test on the fix branch |
| TypeScript SDK unit / live | local, RC | 39 / 7 | 0 | 0 | lint, typecheck, build, `npm pack`, generated OpenAPI types unchanged |
| Studio unit (vitest) | local | 16 | 0 | 0 | lint, typecheck, build, bundle check |
| Studio Playwright E2E (real server, Edge) | local, fix branch UI + RC server | **26** | 0 | 0 | 24 existing + 2 new (§5) |
| Studio Playwright E2E | CI, RC | 24 | 0 | 0 | + 24 against the Kind deployment |
| Framework adapters (LangGraph, LangChain, OpenAI Agents SDK) | local, `main` | 16 + 3 examples | 0 | 0 | pinned versions from `requirements-ci.txt` |
| Flagship agent platform | local | run + 14 unit | 0 | 0 | "every outcome matches EXPECTED" |
| Use-case demos (8 scripts + restart verify) | local | 9/9 | 0 | 0 | output matches `expected/*.txt` except relative dates and ids |
| Release drills (upgrade from v0.2, mixed versions, replicas, HTTPS, backup/restore, PG TLS) | CI, RC | 6/6 | 0 | 0 | |
| Kind e2e (install, restart, upgrade, rollback, outage, NetworkPolicy, uninstall, Studio) | CI, RC + packaged chart in dry run | all checks | 0 | 0 | "ALL KUBERNETES E2E CHECKS PASSED" |
| Website pages × widths | live / local fixed | 80 of 84 / 80 of 80 | live: `/api/` overflows at 390 and 768 px (D3) | 0 | + 404 page × 4 |

**Blocked by unavailable local infrastructure** (covered on CI at the RC SHA, not locally): Docker
build/Compose/quickstart/legacy-volume guard/uninstall, Kubernetes and Helm, arm64, graceful SIGTERM on
Linux, the scripted CLI demo (`scripts/demo-cli.sh` needs `jq`), `cargo deny`, gitleaks, image scans.

## 5. Confirmed defects

No P0 or P1 defect was found.

| ID | Sev | Area | Reproduction | Root cause | Fix (branch `fix/pre-release-e2e-validation`) | Regression coverage | Status |
|---|---|---|---|---|---|---|---|
| D1 | P2 | Studio | Sign in, set the viewport to 390 px, open Security & Audit: page is 1,200 px wide (scrolls 810 px sideways); Agents scrolls 8–22 px | page layouts are `grid` with a column template only from `lg`/`xl`; the implicit `auto` track grows to the wide table's min-content, so the table's scroll region never engages | base `grid-cols-1` (`minmax(0,1fr)`) on the 13 page-level grids; desktop unchanged (`ca04c01`) | `studio/e2e/responsive.spec.ts`: all 14 screens at 390 px. Fails on the old build (`Agents: 8px, Security & Audit: 810px`), passes now; full suite 26/26 | **fixed in PR** |
| D2 | P2 | Docs | First command of `docs/QUICKSTART.md` and `examples/use-cases/README.md`: `git clone …/persistora-db && cd PERSISTORA` → `cd` fails | rebrand search-and-replace leftover | `cd persistora-db`; verified on a fresh clone (`ee0d00f`) | `sdk/python/tests/test_docs_commands.py` scans every documented clone-then-cd (README, docs, examples, integrations, website); fails on the old text | **fixed in PR** |
| D3 | P3 | Website | `https://persistora-labs.github.io/persistora-db/api/` at 390 px: document 468 px wide, header cut off; 5 px at 768 px | long endpoint paths are flex items (`min-width: auto`) in operation headings and the index | `min-width: 0; overflow-wrap: anywhere` on those `<code>` (`dcbb826`) | local build re-checked: 20 pages × 390/768/1440/1920 px, 0 overflow, 0 broken images, 0 script errors | **fixed in PR**; live site unchanged until the maintainer redeploys |
| D4 | P2 | Server / ops | Run against pgvector < 0.8 (e.g. 0.6.2): `/ready` is 200, but approximate/adaptive vector search returns HTTP 500 (`invalid configuration parameter name "hnsw.iterative_scan"`) | the requirement pgvector ≥ 0.8 is documented (QUICKSTART, website) but not checked at startup or readiness | AGENTS.md build notes now state ≥ 0.8. A startup/readiness version check is recommended **after** the release (changes readiness behaviour) | the 9 local DB tests above fail on 0.6.2 and pass on 0.8.7 | **fixed** on `main` by PR [#52](https://github.com/Persistora-Labs/persistora-db/pull/52) (`2606901`), see the update below |
| D5 | P3 | Dev harness | `bash scripts/e2e.sh` on Windows/Git Bash: `mcp_smoke.py target/debug/persistora-mcp` → `FileNotFoundError` | Python `subprocess` on Windows needs the `.exe` path | none (Linux CI unaffected; Windows DB testing is documented as Docker/WSL) | — | **open** |

**Update 2026-12-05 (Phase 1, PR [#52](https://github.com/Persistora-Labs/persistora-db/pull/52), merged as `2606901`).** D4 was reproduced in CI before any server change: run [47482551697](https://github.com/Persistora-Labs/persistora-db/actions/runs/47482551697) on `952d3d8` (new drill `scripts/drills/pgvector-compat.sh`, unchanged server). On pgvector 0.7.4, `schema-status` reported ready, `/ready` returned 200 and approximate search returned `[500, 500, 500]`. The fix makes readiness require pgvector >= 0.8.0 with `hnsw.iterative_scan` defined; evidence for the fixed commit is in [DEVELOPMENT_STATUS.md](DEVELOPMENT_STATUS.md#phase-1-core-product-correctness-2026-12-05-pr-52-merged-as-2606901). This report's release decision for `168b6ce` is unchanged: that SHA does not contain the fix.

Observation, not a confirmed defect: after the API process was killed, Studio's Event Monitor still
showed "Live" 4 s later. Reconnection after restart was not verified in the UI. The SSE resume and
ordering tests in the DB suite pass.

Environment issues met during the audit (not product defects): `pgserver` 0.1.4 on Windows ships without
IANA tz data (`TimeZone "UTC"` rejected), which was fixed locally by copying `tzdata`'s zoneinfo.

## 6. Website

| Check | Live site (`168b6ce` deploy) | Local build (fix branch) |
|---|---|---|
| Pages crawled (all reachable from `/`) | 20, all HTTP 200 over HTTPS (Pages `https_enforced=true`) | 21 HTML incl. 404; `check-site.mjs` passed |
| Same-site assets (CSS, JS, images, favicon) | 22, all 200 | — |
| Internal links and `#anchors` | 0 broken | 0 broken |
| External links | 82 checked, 81 OK; `http://127.0.0.1:3000` is the documented local Studio URL | — |
| Titles, meta description, canonical, `og:title`, `og:image`, one `h1`, `lang=en`, image `alt` | present on all 20 pages | — |
| `robots.txt`, `sitemap-index.xml` (20 URLs), `404.html`, `favicon.svg` | 200 | — |
| Search (Pagefind) | "snapshot" → 7 results | — |
| Themes (dark / light / auto) | switch correctly | — |
| Widths 390 / 768 / 1440 / 1920 px | `/api/` overflows at 390 and 768 (D3); everything else OK; no script errors; no broken images | 80/80 OK |
| Version shown | 0.4.0-alpha.1 with "proposed alpha, not yet released" banner on every page | same |
| Unpublished artifacts | Docker images, Helm OCI chart, PyPI and npm packages all labelled "available after the first release is published"; install from a checkout is shown as what works today | same |
| Cognivex branding | only stored identifiers kept by design (DB name `cognivex`, roles `cognivex`/`cognivex_owner` in connection strings; REBRANDING.md §3) | same |
| Browser console | no errors on the live pages | only the expected 404 for `/` outside the base path |

Website installation commands: the clone command was executed (fresh clone, 1.6 s). Docker/Compose
commands could not run locally (BLOCKED); the CI `quickstart` job ran `scripts/quickstart.sh` from a clean
checkout at the RC SHA in 3 min 47 s, including image builds.

## 7. Studio (browser, real server)

Hands-on in the in-app browser against the RC server (seeded demo tenant), then the Playwright suite.

- **All 14 screens** render with data and one `h1`. No JavaScript exceptions. Every API call returned
  200 except the intentional invalid-key sign-in (401).
- **Sign-in and keys.** A bad key gives a 401 message with the request id. After sign-in, localStorage,
  sessionStorage, cookies, the URL and the DOM contain no key. A full reload discards the session by design.
  Lock discards the key.
- **Session expiry.** The agent was disabled server-side while Studio was open. Its next request returned
  Studio to sign-in with "The server rejected the key (revoked, or the agent was disabled)".
- **Roles.** A writer sees only its own agent ("Managing other agents requires the admin role").
- **Key rotation.** Confirmation dialog, then the new key is shown once. The old key gets **401** at the API.
  The audit log records `agent.key.rotate`.
- **Conflict resolution.** Supersede asks for confirmation, then the open conflicts drop to 0, history is kept,
  and the context then shows only the current value.
- **Memory edit.** Saving creates version 2 (API `versions` returns 1, 2), audited as `memory.update`.
- **SQL Playground.** The allowlisted example returns 3 rows. A stacked `DELETE` gives HTTP 400
  `invalid_query` with a caret at byte 25.
- **Context Playground.** ≈246/400 tokens (labelled approximate), with the "untrusted data, not instructions"
  framing.
- **Snapshots & Branches.** Capture → compare with now (0 differences) → branch → add → three-way compare →
  approve → confirmation → merged, recorded as one audited create.
- **Event Monitor.** 3 `memory.created` events delivered live, without content.
- **XSS.** `<img onerror>`, `<script>`, `javascript:` links and `<svg onload>` in content, metadata and fact
  fields render as text on every screen. Nothing executes.
- **Backend outage.** With the API killed, the Dashboard shows "Bad Gateway HTTP 502" over the last data.
  After restart, Studio recovers without signing in again.
- **Accessibility.** axe-core (WCAG 2.1 A/AA) finds no serious or critical violations on any screen in either
  theme. The skip link and keyboard focus work. All inputs are labelled.
- **Responsive.** D1 above.

Screenshots (real captures from tonight's local run, desktop 1440 px, fix branch UI against the RC server):
[`docs/images/e2e-2026-12-04/`](images/e2e-2026-12-04/), one per screen
(`screen-01-dashboard.png` … `screen-14-security-audit.png`). The CI run at the RC SHA also uploaded its
13 demo screenshots (artifact `studio-e2e`). Existing screenshots in the docs were not replaced.

## 8. Security results

| Check | Result |
|---|---|
| Cross-tenant GET / history / PATCH / DELETE of another tenant's memory | 404 / 404 / 404 / 404; owner's row unchanged (version 1) |
| Cross-tenant search and SQL `count(*)` | 0 hits / 0 rows |
| `tenant_id` in a request body | 400 `unknown field tenant_id` |
| SQL interface: stacked `DROP`, `UNION`, `pg_roles` | 400 `invalid_query` / `unsupported_query` / unknown table; never reaches PostgreSQL |
| Body > limit (3 MB) | 413 |
| No credential, operator token used as agent key, agent key on admin route | 401 / 401 / 401 |
| Optimistic concurrency (stale `expected_version`) | 409 `version_conflict` |
| Revoked (rotated) key, disabled agent | 401; Studio session locked |
| Stored XSS | stored verbatim, rendered as text (Studio, all screens) |
| Audit events | ids, actions and outcomes only; no memory content found |
| Server logs (393 lines of tonight's run) | no `cvx_` key, admin token, DB password, memory content, `Authorization` or `Bearer` |
| `/metrics` | 404 on the API port; served only on the metrics bind |
| Liveness vs readiness during a PostgreSQL outage | `/health` 200, `/ready` 503, writes 503 `database unavailable` (nothing written), recovery about 1 s after PostgreSQL returns |
| DB roles | app runs as `cognivex` (no superuser, no BYPASSRLS); negative tests produced the expected `permission denied` errors in the PostgreSQL log |
| Dependency and secret scans (CI, RC) | `cargo deny` advisories/bans/licenses/sources ok; gitleaks: 217 commits, no leaks; server and Studio images: no vulnerabilities at the critical cutoff |
| `npm audit --omit=dev` (local) | 0 vulnerabilities in sdk/typescript, studio, website |
| OIDC, MCP OAuth resource mode, RLS, NetworkPolicy, restricted PSS, multi-replica | DB tests (CI 130/130), MCP OAuth smoke, Kind e2e: pass |

## 9. Benchmarks and evaluations (CI smoke, shared runners, labelled `smoke`)

| Metric (RC, run 47415355545) | Value | Baseline / spread | Assessment |
|---|---|---|---|
| Single-record ingest, 20k records, 8 workers | 647 records/s, p50 11.9 ms | recent `main` runs: 346, 358, 375, 521, 712, 727, 929; 1,169 on 2026-12-03 | within runner variance; no regression attributable to the RC (product code identical to `666c9a9`, which measured 929) |
| Batch ingest 10 / 50 / 100 / 500 | 2,083 / 2,592 / 2,725 / 2,446 records/s; every row verified (memories, versions, audit = 20,000 each) | 1,344–3,364 / 2,017–3,875 / … across the same runs | within variance |
| Write latency p50/p95/p99 (10k, 384-d) | 12.9 / 17.9 / 21.5 ms | — | |
| Vector search top-10, approximate p50/p95/p99 | 5.09 / 6.01 / 7.32 ms, recall@10 = 1.0 | 4.27–5.49 ms documented | consistent |
| Vector search exact p50 | 29.2 ms | — | |
| Hybrid search p50/p95/p99 | 31.2 / 32.9 / 34.7 ms | — | |
| LoCoMo retrieval (1,982 q, recall@10 / hit@10 / context coverage) | 0.588 / 0.644 / 0.603 | 0.588 / 0.644 / 0.603 documented | identical |
| LongMemEval-S retrieval (50 q) recall@10 | 0.98 | 0.98 documented | identical |
| Synthetic evals: conflicts / temporal / access leaks | 0.80 (16/16 well-formed, 0/4 documented limitations) / 16/16 / 0 leaks in 127 checks | same | |
| Semantic profile (Ollama embeddings) | not completed since 2026-12-03 | run 47461143817 in progress | BLOCKED (pending) |

Unfavourable results stay as recorded in docs/BENCHMARKS.md (Persistora slower than Qdrant on throughput
and latency in the same-runner comparison).

## 10. AI framework integrations

| Integration | Exists | Result |
|---|---|---|
| LangGraph (store adapter) | yes, `integrations/python` (on `main`, **not in RC 168b6ce**) | PASS: adapter tests and the support-agent example against the live server |
| LangChain (components) | yes, same | PASS: runbook assistant example |
| OpenAI Agents SDK (tools) | yes, same | PASS: account-manager example; `forget` not exposed unless `allow_forget=True` |
| MCP-compatible clients | yes (`persistora-mcp`) | PASS: stdio, Streamable HTTP, OAuth resource mode |
| Ollama | as an OpenAI-compatible embedding provider; used by the semantic eval workflow | BLOCKED (eval run pending; no local Ollama) |
| CrewAI | no | NOT IMPLEMENTED |
| LlamaIndex | no | NOT IMPLEMENTED |

Persistence across restart: the multi-agent enterprise demo wrote, the server restarted, and the verify
phase passed. The integration examples each use fresh tenants and check retrieval and isolation.

## 11. Final acceptance matrix

| Area | Status | Evidence |
|---|---|---|
| Database engine | PASS | CI 130/130 DB tests at RC; local 121/130 with the 9 failures root-caused to unsupported pgvector 0.6.2 (D4); e2e.sh |
| Memory intelligence | PASS | conflicts, supersession, temporal as-of, context budget, consolidation (Studio, demos, evals) |
| Authentication | PASS | API keys, rotation, revocation, disabled agents, OIDC tests, MCP OAuth |
| Authorization | PASS | cross-tenant 404s, roles, private vs shared, SQL allowlist, branch/snapshot re-checks |
| Experimental APIs (SQL, events, lifecycle, snapshots, branches, OIDC, MCP HTTP) | PASS | DB tests, CLI e2e, Studio flows |
| Studio: functionality, security, accessibility | PASS | 26/26 Playwright (local) + 24/24 (CI) + hands-on pass |
| Studio: phone layout on the RC | FAIL | D1 (P2), fixed in PR |
| Website: content, links, SEO, search, themes, versions | PASS | §6 |
| Website: phone layout of `/api/` (live) | FAIL | D3 (P3), fixed in PR; needs a redeploy |
| Python SDK | PASS | 36/36 incl. live; pip install + documented snippet |
| TypeScript SDK | PASS | 39 unit + 7 live; packed tarball compiles under `--strict` and runs |
| Rust SDK (`persistora-client`) | PASS | used by the 130 DB tests; build + clippy |
| CLI | PASS | e2e.sh CLI steps; help, invalid args, auth and transport errors; CI demo B "all beats passed" |
| MCP | PASS | 3 transports/modes |
| AI integrations | PASS (LangGraph, LangChain, OpenAI Agents SDK, MCP; on `main` only) / NOT IMPLEMENTED (CrewAI, LlamaIndex) / BLOCKED (Ollama eval pending) | §10 |
| Docker | PASS | CI at RC: image builds amd64/arm64, SBOM, scan, Compose quickstart, legacy `cognivex_pgdata` guard, `down -v`; local BLOCKED |
| Kubernetes | PASS | CI Kind e2e at RC; dry-run Kind of the packaged chart |
| Helm | PASS | lint/template/kubeconform/unittest; packaged chart installed in dry run |
| Data persistence | PASS | server hard-kill and restart, PostgreSQL restart, restart-verify demo, drills |
| Backup and recovery | PASS | CI drill: dump/restore, checksums of 8 tables equal, RLS forced |
| Security | PASS | §8 |
| Performance | PASS (smoke only, not authoritative) | §9 |
| Documentation | FAIL | D2 (P2) on the RC, fixed in PR; D4 documented |
| Customer demonstrations | PASS | 8/8 + restart verify + flagship; 3 of the 8 demos exist only on `main` |
| Release pipeline | PASS (dry run 7/7 at RC) / FAIL (environments) | `release` and `github-pages` have no required reviewers; `pypi` and `npm` environments do not exist (re-checked tonight); release pre-flight fails closed on this |

## 12. Release decision: **CONDITIONAL GO** for `168b6ce`

- No P0 or P1 defect. No security, data-integrity or installation failure on the documented primary path.
  The website quickstart and README are correct. D2 affects the repository copy of QUICKSTART.md.
- The P2/P3 defects found are cosmetic, layout or documentation issues. They are fixed and regression-tested
  in a separate PR, which does not have to block the tag.
- Conditions:
  1. the maintainer adds required reviewers to the environments (the only FAIL in the release pipeline);
  2. the release notes mention D1, D2 and D4 as known issues if the RC is tagged without the fix PR.

**Alternative:** if the maintainer wants D1–D3 in the release, merge the fix PR first, then rerun CI and the
release dry run on the new merge SHA and tag that SHA instead. That changes the RC, so the evidence above
then applies only to the previous SHA.

### Steps for the release (2026-12-05), in order

1. Environments (RELEASE_RUNBOOK §1): add required reviewers to `release` and `github-pages`, and create
   `pypi` and `npm` with required reviewers. Re-check with
   `gh api repos/Persistora-Labs/persistora-db/environments`.
2. Decide on the fix PR (keep `168b6ce`, or merge and re-validate as above).
3. Release pre-flight on the chosen SHA (`bash scripts/ci/release-preflight.sh`, needs `jq`).
4. Signed tag of the **explicit SHA**, not `origin/main`: `git tag -s v0.4.0-alpha.1 <SHA>`, then push
   the tag (RELEASE_CHECKLIST §3).
5. Approve the Release workflow in Actions. Make the three GHCR packages public (first release).
6. Verify anonymously: pull images and chart, run `cosign verify` and `gh attestation verify`
   (RELEASE_RUNBOOK §6).
7. GitHub prerelease with `docs/launch/RELEASE_NOTES_v0.4.0-alpha.1.md`, adding the known issues above.
8. SDKs (optional, may be deferred): PyPI and npm (`next` tag) through the protected environments.
9. Website: redeploy from `main` after the fix PR merges (D3), via the Website workflow `workflow_dispatch`.
10. Smoke-test on a clean machine with Docker (RELEASE_RUNBOOK §10).
11. Check whether semantic-evaluation run 47461143817 finished. Record its result, favourable or not.

## 13. PRs and links

- Fix PR: https://github.com/Persistora-Labs/persistora-db/pull/51 (`fix/pre-release-e2e-validation`), not merged.
- RC CI rerun: https://github.com/Persistora-Labs/persistora-db/actions/runs/47415355545 (attempt 2)
- RC release dry run rerun: https://github.com/Persistora-Labs/persistora-db/actions/runs/47415892210 (attempt 2)
- Semantic evaluations (pending): https://github.com/Persistora-Labs/persistora-db/actions/runs/47461143817
