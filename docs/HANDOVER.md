# Handover (Phase 9, 2026-12-03)

One page for whoever picks this up next, human or agent. The rules are in
[AGENTS.md](../AGENTS.md), the evidence is in [DEVELOPMENT_STATUS.md](DEVELOPMENT_STATUS.md),
and releases are in [RELEASE_CHECKLIST.md](RELEASE_CHECKLIST.md).

## Where things are

- **`main`** is `f938229` (Phase 8, PR #33). CI is green:
  [47257193118](https://github.com/vsakati6691/COGNIVEX/actions/runs/47257193118).
  Nothing is tagged or published.
- **Release:** `v0.3.0-alpha.1` is not tagged yet. The recommended commit is `79906f0`
  (Phase 7). It needs a `release/v0.3` branch and a dry run on that exact SHA, and
  only the maintainer does that. Exact commands: RELEASE_CHECKLIST.md §0.
- **Phase 9** is one draft PR, [#36](https://github.com/vsakati6691/COGNIVEX/pull/36),
  from `phase9/combined`. The step branches are draft PRs #34 (snapshots, against `main`)
  and #35 (MCP, stacked on #34), plus `feat/agent-platform`. Merge #36 only, then close
  #34 and #35 unmerged. Agents never merge.

## What Phase 9 added (all v0.4 experimental)

| Piece | Where | Tests |
|---|---|---|
| Memory snapshots | ADR 0015, docs/SNAPSHOTS.md, `crates/cognivex-storage/src/snapshots.rs`, migration `20261209000001` | `tests/integration/snapshots.rs` (6 DB tests, CI) and core validation unit tests |
| MCP tools for batch, segments, SQL subset, events, consolidation, lifecycle, snapshots | `crates/cognivex-mcp/src/extended.rs`, docs/INTEGRATIONS.md#mcp-tools | 12 unit tests; `tests/e2e/mcp_smoke.py` against a real server (CI `integration`) |
| Flagship five-agent app | `examples/cognivex-agent-platform/` | 14 offline unit tests and a full run against a real server (CI `live clients`) |
| Test entrypoint, dev container | `scripts/test.sh`, `.devcontainer/` | `quick` tier run locally; `db` tier untested locally (no Docker on the dev machine) |

## Build and test

```bash
bash scripts/test.sh quick   # no database: fmt, clippy, Rust unit tests, Python and example tests
bash scripts/test.sh db      # + DB tests, e2e and the OpenAPI diff, on a throwaway pgvector container
bash scripts/test.sh all     # + TypeScript SDK and Studio
```

After changing routes or wire types, run `make openapi`, then
`cd sdk/typescript && npm run generate`. CI checks both.

## Things that bit us

- **Search is hybrid.** The vector channel ranks every candidate in the embedding
  space, including items that share no keyword with the query. Assert rank and
  membership, never "empty result". Two snapshot tests failed in CI on exactly this
  (fixed in `1865adf`).
- On Windows, DB tests cannot run without Docker or a native PostgreSQL with pgvector.
  CI is the source of truth for them.
- A script named after a stdlib module, such as `platform.py`, breaks imports of that
  module when its directory is on `sys.path`.

## Not done (brief items carried over)

1. OAuth protected-resource metadata and JWT validation for remote MCP. The MCP
   endpoint still takes API keys only (INTEGRATIONS.md).
2. Writable branches: overlays, merge proposals and explicit approval (ADR 0015 §5).
3. Data import/export (`feat/data-import-export`).
4. Read-throughput v2 and history-storage efficiency (`perf/*`).
5. Studio views for snapshots and the new MCP surface, with Playwright.
6. Knowledge extraction (P2), retrieval-quality experiments, enterprise operations.

## Next five priorities

1. Get #36 green and reviewed, then merge it (maintainer).
2. Make the `v0.3.0-alpha.1` decision and run the dry run on `79906f0`
   (RELEASE_CHECKLIST §0–§3), then bump `main` to `0.4.0-alpha.1`.
3. Data import/export: JSONL in and out, round-trip tested, purge-aware.
4. OAuth/JWT for remote MCP, behind a flag that is off by default, keeping API keys.
5. Studio snapshot browser and diff view, with Playwright coverage.
