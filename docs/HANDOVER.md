# Handover (repository migration and alpha preparation, 2026-12-04)

## Now

- **Read [FINAL_STATUS_2026-12-05.md](FINAL_STATUS_2026-12-05.md) first**, then
  [REBRANDING.md](REBRANDING.md). The rebrand to **Persistora DB** (Persistora Labs) is on
  `main` (`20fd39a`, PR #39; CI 18/18).
- **Not done, maintainer only:** the `persistora-labs` org does not exist (404); the
  repository is still `vsakati6691/COGNIVEX` (id `1480315911`); nothing is tagged,
  published or deployed. Exact steps: REBRANDING.md §4 (org, transfer, apps), §6 (Pages).
  Agents never create orgs, transfer, tag, publish or change settings.
- **Check the transfer** with `bash scripts/verify-transfer.sh` (read-only). Before the
  transfer, `--before` checks the recorded baseline.
- **First release:** no rebranded `v0.3` candidate exists. The maintainer picks path A
  (backport the rebrand to `79906f0`, measured as 252 clean / 39 conflicting / 59
  v0.4-only file patches) or path B (release `main` honestly as `0.4.0-alpha.1`):
  REBRANDING.md §5. `scripts/ci/release-scope.sh 79906f0 <candidate>` must pass for path A.
- **Unmerged work kept:** `phase10/unmerged-local-commits` holds ADR 0017 and the
  flagship planner's branch what-if (pre-rebrand names). Port it in its own PR.
- **Never rename** database roles, RLS settings, migrations, stored keys, `cvx_`, hash
  domain separators or `cognivex-hash-v1` (REBRANDING.md §3). `COGNIVEX_*` variables
  keep working; the `PERSISTORA_*` name wins when both are set (tests in
  `persistora-core` compat and `crates/*/tests/legacy_env.rs`).
- **Compose users** upgrading from a Cognivex install: REBRANDING.md §3.1
  (`COMPOSE_PROJECT_NAME=cognivex` keeps the existing data volume).

## Earlier state (Phase 9, 2026-12-03)

One page for whoever picks this up next, human or agent. The rules are in
[AGENTS.md](../AGENTS.md), the evidence is in [DEVELOPMENT_STATUS.md](DEVELOPMENT_STATUS.md),
and releases are in [RELEASE_CHECKLIST.md](RELEASE_CHECKLIST.md).

## Where things are

- **`main`** is `f938229` (Phase 8, PR #33). CI is green:
  [47257193118](https://github.com/persistora-labs/persistora-db/actions/runs/47257193118).
  Nothing is tagged or published.
- **Release:** `v0.3.0-alpha.1` is not tagged yet. The recommended commit is `79906f0`
  (Phase 7). It needs a `release/v0.3` branch and a dry run on that exact SHA, and
  only the maintainer does that. Exact commands: RELEASE_CHECKLIST.md §0.
- **Phase 9** is one PR, [#36](https://github.com/persistora-labs/persistora-db/pull/36), from
  `phase9/combined`. The step PRs #34 and #35 were closed unmerged. Their branches, and
  `feat/agent-platform`, `feat/data-import-export` and `feat/cli-snapshots`, are kept
  for reference. Agents never merge.

## What Phase 9 added (all v0.4 experimental)

| Piece | Where | Tests |
|---|---|---|
| Memory snapshots | ADR 0015, docs/SNAPSHOTS.md, `crates/persistora-storage/src/snapshots.rs`, migration `20261209000001` | `tests/integration/snapshots.rs` (6 DB tests, CI) and core validation unit tests |
| MCP tools for batch, segments, SQL subset, events, consolidation, lifecycle, snapshots | `crates/persistora-mcp/src/extended.rs`, docs/INTEGRATIONS.md#mcp-tools | 12 unit tests; `tests/e2e/mcp_smoke.py` against a real server (CI `integration`) |
| Flagship five-agent app | `examples/persistora-agent-platform/` | 14 offline unit tests and a full run against a real server (CI `live clients`) |
| JSONL import/export, CLI snapshot commands | docs/IMPORT_EXPORT.md, `crates/persistora-core/src/portable.rs`, `crates/persistora-cli` | 2 unit tests; export → import → re-import → re-export round trip in `scripts/e2e.sh` (CI `integration`) |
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
3. Read-throughput v2 and history-storage efficiency (`perf/*`).
4. Studio views for snapshots and the new MCP surface, with Playwright.
5. Knowledge extraction (P2), retrieval-quality experiments, enterprise operations.
6. Version history and relations in exports; SDK import/export helpers.

## Next five priorities (rebrand first: REBRANDING.md §7)

1. Get #36 green and reviewed, then merge it (maintainer).
2. Make the `v0.3.0-alpha.1` decision and run the dry run on `79906f0`
   (RELEASE_CHECKLIST §0–§3), then bump `main` to `0.4.0-alpha.1`.
3. Studio snapshot browser and diff view, with Playwright coverage.
4. OAuth/JWT for remote MCP, behind a flag that is off by default, keeping API keys.
5. Read-throughput v2 (`perf/*`), measured with the existing benchmark harness.
