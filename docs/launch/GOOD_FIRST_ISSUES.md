# Good first issues (ready to paste)

Status: drafts, 2026-12-02. **No GitHub issue has been created.** The maintainer
creates them (suggested labels: `good first issue`, plus the area label shown), after
checking each against `main` at that time.

Each issue below is self-contained: copy everything from its `###` heading to the next
`---` into a new issue. File pointers were checked against `main` at `d2bd008`.

Common acceptance criteria for every issue (from [AGENTS.md](../../AGENTS.md)):

- `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings`
  pass; new behaviour has a test at the right layer.
- Never log, print or echo an API key; never add `tenant_id`/`agent_id` inputs that
  select identity (invariant 1).
- PR description follows the task template (`.github/pull_request_template.md`).

---

### CLI: add `persistora audit` to list audit events

**Area:** `cli` · **Size:** small

The server exposes `GET /v1/audit` and the Rust client already has
`Client::list_audit` (`crates/persistora-client/src/lib.rs`), but the CLI has no audit
command. The demo script has to fall back to `curl` for this
(`docs/business/DEMO_SCRIPT.md`, track B, "The audit call uses curl").

**Where:** `crates/persistora-cli/src/main.rs` (`enum Cmd`, `run()`);
`ListAuditParams` in `crates/persistora-core/src/api.rs`.

**Acceptance criteria**
- `persistora audit [--action A] [--outcome O] [--actor UUID] [--resource-id UUID] [--limit N] [--before-id N]` prints the JSON response.
- Flags map one to one onto `ListAuditParams`; invalid UUIDs fail in argument parsing.
- A parse test using `Cli::try_parse_from` (or equivalent) covers the flags.
- `scripts/e2e.sh` runs `persistora audit --action memory.create --limit 1` and checks the output is valid JSON.
- The audit call in `docs/business/DEMO_SCRIPT.md` track B is replaced by the new command.

---

### CLI: add `persistora stats`

**Area:** `cli` · **Size:** small

`GET /v1/stats` and `Client::stats` exist; the CLI does not expose them.

**Where:** `crates/persistora-cli/src/main.rs`; `StatsResponse` in `crates/persistora-core/src/api.rs`.

**Acceptance criteria**
- `persistora stats` prints the JSON response for the calling agent.
- `scripts/e2e.sh` runs it once and checks it is valid JSON.
- `docs/api/README.md` or the CLI section of the README mentions the command (coordinate the README change with the maintainer).

---

### CLI: add `persistora memory list` with keyset pagination

**Area:** `cli` · **Size:** small

`GET /v1/memories` (`Client::list_memories`, `ListMemoriesParams`) supports
`limit`, `cursor`, `memory_type`, `owner`, `has_fact`, `fact_entity`, `fact_attribute`.

**Where:** `crates/persistora-cli/src/main.rs` (`enum MemoryCmd`).

**Acceptance criteria**
- `persistora memory list [--limit N] [--cursor C] [--type T] [--owner UUID] [--has-fact true|false] [--entity E] [--attribute A]`.
- Output includes `next_cursor` so a script can page; an `--all` flag is optional and must stop when `next_cursor` is absent.
- Parse test plus one `scripts/e2e.sh` call.

---

### CLI: add `--entity` and `--attribute` filters to `persistora memory search`

**Area:** `cli` · **Size:** small

`SearchFilters` in `crates/persistora-core/src/api.rs` has `entity` and `attribute`
(fact filters), but `MemoryCmd::Search` in `crates/persistora-cli/src/main.rs` only
exposes `--type`, `--metadata`, `--as-of` and `--valid-at`.

**Acceptance criteria**
- `persistora memory search "…" --entity customer:acme --attribute billing_plan` sends both filters.
- Without the flags the request body is unchanged (no empty strings sent).
- Parse test; the CLI section of `docs/INTEGRATIONS.md` or `docs/QUICKSTART.md` shows one example.

---

### CLI: add `persistora memory consolidation` (read-only proposals)

**Area:** `cli`, `intelligence` · **Size:** small

`POST /v1/memories/consolidation` returns read-only duplicate proposals
(`Client::consolidation`, `ConsolidationRequest { entity, attribute, limit }`).

**Where:** `crates/persistora-cli/src/main.rs`; background in `docs/MEMORY_INTELLIGENCE.md`.

**Acceptance criteria**
- `persistora memory consolidation [--entity E] [--attribute A] [--limit N]` prints the proposals, including `can_apply`.
- The command never applies anything (invariant 22: intelligence proposes, agents decide); the help text says how to apply a proposal (`persistora memory relate SOURCE TARGET --type duplicate_of`).
- Parse test plus one `scripts/e2e.sh` call on data that has a duplicate.

---

### CLI: agent governance commands (`agent list`, `agent disable`, `agent enable`)

**Area:** `cli`, `governance` · **Size:** medium

The governance API exists (`GET /v1/agents`, `PATCH /v1/agents/{id}`; `Client::list_agents`,
`Client::update_agent`), but the CLI only has `agent whoami` and `agent create`.

**Where:** `crates/persistora-cli/src/main.rs` (`enum AgentCmd`); rules in
`docs/SECURITY_MODEL.md` §2.

**Acceptance criteria**
- `persistora agent list [--limit N] [--after UUID]`, `persistora agent disable ID`, `persistora agent enable ID`.
- Server errors such as `409 last_admin` and `409 self_lockout` are printed as `API error <status> <code>` and exit non-zero.
- Key rotation and revocation are **out of scope** (they print a new key and need a separate design for safe output).
- Parse tests; one `scripts/e2e.sh` step disables and re-enables a throwaway agent and checks that its key gets 401 while disabled.

---

### MCP: add a read-only `memory_consolidation` tool

**Area:** `mcp`, `intelligence` · **Size:** medium

The roadmap lists "consolidation in Studio and MCP" (`docs/ROADMAP.md`, Phase 5 next).
The MCP server exposes conflicts, supersede and context, but not consolidation proposals.

**Where:** `crates/persistora-mcp/src/lib.rs`: `tool_definitions`, `parse_tool`,
`HttpBackend::call`, and the unit tests at the bottom of the file;
`tests/e2e/mcp_smoke.py`.

**Acceptance criteria**
- Tool `memory_consolidation` with optional `entity`, `attribute`, `limit`; strict argument parsing (unknown fields rejected), like the other intelligence tools.
- The result is wrapped as untrusted data, like other tool results (`wrap_untrusted`).
- The tool never writes; applying a proposal stays an explicit `memory_supersede`-style decision by the agent (invariant 22). No apply tool is added in this issue.
- Unit tests for parsing; `tests/e2e/mcp_smoke.py` lists the tool and calls it once.
- `docs/INTEGRATIONS.md` tool list updated.

---

### Studio: add a stored-XSS regression test

**Area:** `studio`, `security` · **Size:** small

`docs/TEST_REPORT.md` §6 and §8 record that Studio renders memory content as React text
and has no `dangerouslySetInnerHTML`, but no dedicated XSS test exists (P3).

**Where:** `studio/e2e/` (see `security.spec.ts`, `api.ts` for `createMemory`, `helpers.ts`).

**Acceptance criteria**
- A Playwright test stores memories whose content, source, metadata values and fact fields contain payloads such as `<img src=x onerror=…>`, `<script>…</script>` and `javascript:` URLs, then opens Memory Explorer, the memory detail, Timeline, Graph, Context Playground and Conflict Resolution.
- The test fails if any `dialog` event fires, any payload element exists in the DOM as an element, or any console error is logged.
- It runs in the existing `live clients` CI job without new dependencies.
- `docs/TEST_REPORT.md` is **not** edited in the PR (the maintainer records evidence); mention the test in the PR description.

---

### Docs: refresh the status legend in `docs/ARCHITECTURE.md`

**Area:** `docs` · **Size:** small

`docs/ARCHITECTURE.md` still says "code exists in 0.2.0-alpha.1", lists the TypeScript
SDK as Planned, and has no row for Studio or the v0.3 memory-intelligence layer
(facts, conflicts, supersession, relationships, context compilation, consolidation).

**Where:** `docs/ARCHITECTURE.md` §1 diagram and §6; facts from `README.md` and
`docs/DEVELOPMENT_STATUS.md`.

**Acceptance criteria**
- The legend refers to `0.3.0-alpha.1`; every row's status matches the README feature table.
- Studio, the TypeScript SDK and the intelligence features appear as Implemented, with links to `docs/STUDIO.md`, `docs/SDK_TYPESCRIPT.md` and `docs/MEMORY_INTELLIGENCE.md`.
- Nothing is marked Implemented that the README does not mark Implemented; ADR list includes 0008 and 0009.

---

### Python SDK: typed response shapes with `TypedDict`

**Area:** `sdk/python` · **Size:** medium

Responses are plain dicts; DEVELOPMENT_STATUS lists "typed Python response models" as
not done. The SDK is stdlib-only and must stay that way.

**Where:** `sdk/python/persistora/client.py` (already ships `py.typed`);
`sdk/python/tests/`; wire shapes in `docs/api/openapi.json`.

**Acceptance criteria**
- `TypedDict` definitions for at least `Memory`, `SearchHit`, `SearchResponse`, `ConflictAssessment` and the context-compile response, in a new `persistora/types.py`, exported from `persistora/__init__.py`.
- Method return annotations use them; runtime behaviour is unchanged (still dicts).
- No new runtime dependency; `python -m unittest discover -s sdk/python/tests -v` passes; the `python sdk package` CI job passes.

---

### Docs: run `persistora-mcp` from the container image in MCP hosts

**Area:** `docs`, `mcp` · **Size:** small

The image `ghcr.io/persistora-labs/persistora-db` contains `persistora-mcp`, but its entrypoint is
`persistora-server`. MCP hosts can still run it with Docker, which avoids building Rust
locally. This is also the basis for an MCP Registry listing (`docs/launch/REGISTRIES.md`).

**Where:** `docs/INTEGRATIONS.md` (MCP section).

**Acceptance criteria**
- A host configuration using `docker run -i --rm --entrypoint persistora-mcp -e PERSISTORA_URL -e PERSISTORA_API_KEY <image>:<tag>`, with the key passed through the environment, never as an argument.
- Explains that `127.0.0.1` inside the container is not the host: use `host.docker.internal` (Docker Desktop) or `--network host` (Linux), and that the image exists only after a tagged release.
- Tested by hand against the quickstart stack (`tools/list` returns the eight tools); the PR says how it was tested.
