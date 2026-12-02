# Launch sprint: 2026-12-02 to 2026-12-10

The target is a **public alpha** (`v0.2.0-alpha.1`) on 2026-12-10. It is not a stable or
production release.

Every item below is backed by a merged change and a CI run, or it is marked open. Do not
mark an item done without the evidence named in its row. Evidence goes in
[DEVELOPMENT_STATUS.md](DEVELOPMENT_STATUS.md).

## Rules for the sprint

These rules are restated from [AGENTS.md](../AGENTS.md) and the launch brief:

- **The maintainer decides releases and merges.** Agents never merge, tag, publish
  packages or releases, change package visibility, or edit rulesets. Promotional content is
  never posted automatically.
- **Storage is honest.** Cognivex runs on PostgreSQL + pgvector. It is not an independent
  storage engine. This sprint has no custom engine, no Raft and no distributed
  transactions.
- **Claims need evidence.** Never claim customers, revenue, funding, SOC 2, production
  readiness, zero data loss, logos or testimonials without evidence. Benchmarks are
  published with their hardware and their unfavorable results.
- **AI stays optional.** Every AI feature is optional and works offline with
  `embedding_provider=none`. AI output never bypasses authorization, validation or
  transactions.
- **No credentials in the browser.** Studio never stores operator credentials in bundles
  or persistent browser storage.

Status values used below: `done` (merged, with evidence), `in review` (PR open),
`open`, `blocked (maintainer)`, and `deferred` (after Dec 10).

## P0: release blockers for the alpha

| # | Item | Status | Evidence / next action |
|---|---|---|---|
| 0.1 | PR #2 review fixes: trusted proxies, pre-auth race, last-admin race, schema readiness, NetworkPolicy strict mode, Kind e2e steps 1–14 | done | Merged as `de75741`; CI [run 46934938827](https://github.com/vsakati6691/COGNIVEX/actions/runs/46934938827) |
| 0.2 | **Release dry run**: native amd64/arm64 builds, smoke tests, SBOM, CVE gate, digest pin, `helm package`, Kind e2e of the **packaged** chart. Also fixes draft-release assets (the per-arch digest markers were uploaded as assets) | in review | Branch `ci/release-dry-run`; needs a green dry run |
| 0.3 | CI negative guards were ineffective: bash `set -e` ignores `! cmd`. This affected "no shell", "schema rejects unknown keys" and "no secret literals" | in review | Same branch; needs a green CI run with the explicit `exit 1` guards |
| 0.4 | Tag `v0.2.0-alpha.1` and run `release.yml` (push, attest, sign, chart OCI, anonymous pull) | blocked (maintainer) | After 0.2 is green and merged. Then make the GHCR packages public and re-run `verify` ([RELEASE_PROCESS.md](RELEASE_PROCESS.md)) |
| 0.5 | Fresh install of the published chart from `oci://ghcr.io/vsakati6691/charts/cognivex` with the published image | open | After 0.4: run `scripts/k8s-e2e.sh` with `CHART=oci://…`, using the registry image instead of a loaded one |

## P1: Phase 1 remainders (correctness and operations)

| # | Item | Status | Plan |
|---|---|---|---|
| 1.1 | Real version-to-version upgrade with populated data | open | Kind e2e: install the image built from v0.1 `af858cd` (no v0.1 tag exists), write memories, upgrade to HEAD, then assert data, versions, audit and search |
| 1.2 | Backup/restore drill | open | CI job: populate, `pg_dump -Fc` as the owner role, restore into a fresh database, migrate, then compare counts and checksums and run search |
| 1.3 | Database TLS: `verify-full` connects, and a wrong CA or hostname is rejected | open | CI job with a PostgreSQL service using a generated CA. Positive test plus two negative tests |
| 1.4 | HTTPS serving end to end (`--features tls`) | open | Extend the TLS job: curl with the CA passes; without it, the request fails |
| 1.5 | Migration NetworkPolicy enforcement probe in Kind | open | Step 12 extension |
| 1.6 | GitOps Job mode and external PostgreSQL in Kind | deferred | |

## P2: intelligent memory engine (Phase 3, separate PR)

Deterministic rules run first. An AI provider is an optional extra stage on top.

| # | Item | Status |
|---|---|---|
| 2.1 | Design ADR: supersession, validity intervals, provenance, confidence, conflict model | open |
| 2.2 | Explicit supersession and temporal validity (`valid_from`/`valid_to`) with history | open |
| 2.3 | Provenance: source, agent, derived-from links | open |
| 2.4 | Conflict detection: same subject and key with contradictory values; deterministic rules | open |
| 2.5 | Confidence-aware retrieval and explainable scoring (per-channel score breakdown in responses) | open |
| 2.6 | Token-budget context assembly (deterministic packing) | open |
| 2.7 | Consolidation, retention policies, controlled forgetting (audited, reversible within retention) | open |

## P3: developer experience (Phase 4)

| # | Item | Status |
|---|---|---|
| 3.1 | TypeScript SDK with tests against the live server in CI | open |
| 3.2 | Python SDK packaging workflow (build only, no publishing without approval) | open |
| 3.3 | Docker Compose and Helm quickstarts, each verified by a CI run | open |
| 3.4 | Examples: LangGraph-style agent loop, MCP client config | open |

## P4: Studio (Phase 5)

| # | Item | Status |
|---|---|---|
| 4.1 | React/TS Studio on the real `/v1` API. Keys stay in memory only (no `localStorage`) | open |
| 4.2 | Browser e2e tests (Playwright) against a live server in CI | open |

## P5: evidence and outreach (Phases 6–10)

| # | Item | Status |
|---|---|---|
| 5.1 | 100K benchmarks on documented hardware; plain pgvector baseline; unfavorable results included | open |
| 5.2 | Competitive analysis refresh, sourced and dated | open |
| 5.3 | Static GitHub Pages site (deploying it needs maintainer approval) | open |
| 5.4 | `docs/business/*` (pitch, model, positioning, GTM, demo script, pricing hypotheses, design partners, launch announcement): drafts, with no invented figures | open |
| 5.5 | README refresh, community files, publication drafts (not posted) | open |
| 5.6 | Long-term roadmap update | open |

## Day plan

The plan is intent, not commitment. It is re-planned daily from CI results.

| Day | Focus |
|---|---|
| Dec 2 | 0.2 and 0.3: dry run green and the PR open for review |
| Dec 3 | 1.2 backup/restore drill, 1.3 database TLS tests |
| Dec 4 | 1.1 upgrade from v0.1 with data; maintainer tags the alpha if P0 is green |
| Dec 5–7 | P2 memory engine: ADR, supersession, validity, provenance, explainable scoring, token budget |
| Dec 8 | P3 TypeScript SDK and quickstarts; 0.5 fresh install from the registry |
| Dec 9 | P4 Studio minimum (search, inspect, history), with browser e2e |
| Dec 10 | Docs, site and business drafts; launch checklist review with the maintainer |

Items that are not green by Dec 10 ship as documented limitations. They are not
claimed.

## Progress log

- **2026-12-02:**
  - PR #2 was merged by the maintainer (`de75741`).
  - Started the release dry run (0.2).
  - Found and fixed ineffective negated CI guards (0.3).
  - Fixed draft-release asset selection in `release.yml`.
