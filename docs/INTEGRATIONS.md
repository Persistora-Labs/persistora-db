# Integrations

Persistora is a service that agents call; it does not embed an agent framework. Every
integration below uses the public `/v1` API with an **agent API key** (one key per
agent, so identity, visibility and audit are per agent). Nothing requires an external
AI service.

| Integration | What it is | Verified how |
|---|---|---|
| Offline agent loop (Python) | `examples/integrations/offline_agent.py`: conflict check before write, supersede own memories, leave cross-agent conflicts for review, answer from compiled context | Runs in CI against a real server (`live clients` job), asserts every outcome |
| TypeScript agents | `@persistora-labs/sdk` (`sdk/typescript`), example `sdk/typescript/examples/agents-that-remember.mjs` | Unit + live tests and the example in CI |
| Python agents | `persistora` package (`sdk/python`, standard library only) | Unit tests; live tests in CI |
| MCP (Claude Desktop and other MCP clients) | `persistora-mcp` stdio or Streamable HTTP (`--http`) server: the core memory tools plus batch, segments, SQL subset, change feed, consolidation, lifecycle (dry run by default) and snapshot tools (list below) | Driven end to end by `scripts/e2e.sh` in the CI `integration` job. Not tested inside the Claude Desktop app itself |
| OpenAI-compatible embeddings (incl. Ollama, vLLM, LM Studio) | Server-side embedding provider `openai` | The wire protocol is unit-tested against a local stub (request shape, bearer key only when set, dimension and value validation, no key or URL in errors). No real Ollama or hosted model runs in CI; the server tests use the offline `hash` provider. Configuration is validated at startup |
| OpenAI-compatible chat models | `compile_context(format="messages")` returns chat messages ready for any `/v1/chat/completions` endpoint (recipe below) | The `messages` format is tested (DB test, escaping unit tests); the recipe's model call is not run in CI |
| LangGraph | `PersistoraStore` (`BaseStore` for `graph.compile(store=...)`) in [`integrations/python`](../integrations/python/README.md), plus the recipe below | Adapter unit tests (job `integrations`, pinned `langgraph`) and `examples/langgraph_support_agent.py` against a real server (`live clients`) |
| LangChain | `PersistoraRetriever`, `PersistoraChatMessageHistory`, `persistora_tools()` in [`integrations/python`](../integrations/python/README.md) | Same jobs; `examples/langchain_runbook_assistant.py` |
| OpenAI Agents SDK | `persistora_function_tools()` (`forget` behind human approval) and an offline `ScriptedModel`; Ollama through `OpenAIChatCompletionsModel` | Same jobs; `examples/openai_agents_account_manager.py` with the scripted model (no Ollama in CI) |
| CrewAI, LlamaIndex | Planned | Not implemented |

## Offline agent (runs anywhere)

```bash
bash scripts/quickstart.sh --no-seed      # or any running server
PERSISTORA_URL=http://127.0.0.1:8080 PERSISTORA_ADMIN_TOKEN="$(sed -n 's/^PERSISTORA_ADMIN_TOKEN=//p' .env)" \
  python3 examples/integrations/offline_agent.py
```

It creates its own tenant and two agents, then shows the three outcomes an agent must
handle: a duplicate is skipped, a change to the agent's own fact supersedes it
(transactionally, history kept), and a contradiction with **another** agent's memory is
left for an operator (Studio > Conflict Resolution) while both agents answer "unsure"
instead of guessing.

## MCP: Claude Desktop

Build or install `persistora-mcp` (`cargo install --path crates/persistora-mcp`, or use the
binary from the container image), create an agent for the assistant, then add to the
client's MCP configuration (for Claude Desktop, `claude_desktop_config.json`):

```json
{ "mcpServers": { "persistora": {
    "command": "persistora-mcp",
    "env": { "PERSISTORA_URL": "http://127.0.0.1:8080", "PERSISTORA_API_KEY": "<agent key>" } } } }
```

Use a dedicated `writer` agent (not the tenant admin) so the assistant's memories are
attributable and its reach is limited. `memory_delete` is hidden unless
`PERSISTORA_MCP_ALLOW_DELETE=true`. The key stays in the client's local configuration;
treat that file as a secret.

## MCP tools

| Tool | Calls | Notes |
|---|---|---|
| `memory_store`, `memory_search`, `memory_get`, `memory_update`, `memory_history` | `/v1/memories…` | `memory_store` accepts `fact` and `segmentation` |
| `memory_context`, `memory_conflicts`, `memory_supersede` | context compile, conflict check, supersede | |
| `memory_store_batch` | `POST /v1/memories/batch` | At most 100 items per call (`atomic` optional) |
| `memory_segments` | `GET /v1/memories/{id}/segments` | |
| `memory_query` | `POST /v1/query` | Only the allowlisted read-only SQL subset ([SQL.md](SQL.md)); values via `params` |
| `memory_events` | `GET /v1/events` | Content-free change feed; resume with `after` |
| `memory_consolidation` | `POST /v1/memories/consolidation` | Proposals only; nothing is merged |
| `lifecycle_policies`, `lifecycle_preview` | lifecycle policies and preview | Read-only |
| `lifecycle_apply` | `POST /v1/lifecycle/apply` | **Dry run by default.** `dry_run: false` is refused unless the operator sets `PERSISTORA_MCP_ALLOW_LIFECYCLE_APPLY=true`; the server still re-checks every item and the agent's rights |
| `snapshot_create`, `snapshot_list`, `snapshot_get`, `snapshot_search`, `snapshot_context`, `snapshot_diff` | `/v1/snapshots…` ([SNAPSHOTS.md](SNAPSHOTS.md)) | No snapshot delete over MCP |
| `branch_create`, `branch_list`, `branch_changes`, `branch_add`, `branch_override`, `branch_hide`, `branch_revert`, `branch_search`, `branch_context`, `branch_compare` | `/v1/branches…` ([BRANCHES.md](BRANCHES.md)) | Branch writes never touch authoritative memory. No branch delete over MCP. |
| `branch_merge` | `POST /v1/branches/{id}/merge` | **Refused unless the operator sets `PERSISTORA_MCP_ALLOW_BRANCH_MERGE=true`.** Each item needs the token from `branch_compare`. |
| `memory_delete` | soft delete | Only when `PERSISTORA_MCP_ALLOW_DELETE=true` |

Tools that return memory content wrap it as untrusted data (`notice` + `data`). Every
argument object is strict: unknown fields such as `tenant_id` or `agent_id` are
rejected, and identity always comes from the key. Purge, admin operations and raw SQL
are not exposed.

## MCP over Streamable HTTP

For MCP clients that connect to a URL instead of starting a process:

```bash
PERSISTORA_URL=http://127.0.0.1:8080 persistora-mcp --http 127.0.0.1:8765
# endpoint: http://127.0.0.1:8765/mcp
```

The client sends its own agent key on every request, `Authorization: Bearer <agent key>`.
The process holds no key (`PERSISTORA_API_KEY` is not used in this mode), so one endpoint
can serve several agents, and each request runs as the agent of its key (ADR 0011).

- **Stateless.** `POST /mcp` answers with `application/json`; notifications get `202`.
  There is no `Mcp-Session-Id` and no SSE stream, so `GET` and `DELETE` return `405`.
  Batches are rejected.
- **Browsers.** A request with an `Origin` header is served only if the origin is listed
  in `PERSISTORA_MCP_ALLOWED_ORIGINS` (comma-separated, exact match; none by default). This
  protects against DNS rebinding.
- **Network.** The process binds only loopback addresses unless
  `PERSISTORA_MCP_ALLOW_NON_LOOPBACK=true`. Keys travel in plain HTTP, so expose it beyond the
  host only behind a TLS-terminating proxy.
- **Shared failure budget.** The API sees every request from the adapter as coming from
  the adapter's address, so all of its users share the API's pre-authentication failure
  budget (`PERSISTORA_AUTH_FAILURES_PER_MINUTE`): one client sending many invalid keys can
  make the API answer `429` to the adapter's other users for up to a minute. Serve one
  trust domain per adapter. Without OAuth mode, `initialize` and `tools/list` answer any
  bearer (they return no data); every tool call is authenticated by the API.
- **Authorization.** By default this is bearer API-key authentication. With
  `PERSISTORA_MCP_RESOURCE` and `PERSISTORA_MCP_AUTHORIZATION_SERVERS` set, the endpoint is an
  OAuth protected resource for the MCP authorization flow: RFC 9728 metadata at
  `/.well-known/oauth-protected-resource/mcp`, `401` challenges with `resource_metadata`,
  and IdP access tokens bound to agents by a tenant admin
  ([AUTHENTICATION.md](AUTHENTICATION.md#mcp-over-streamable-http-with-oauth), ADR 0016).
  API keys keep working.

`tests/e2e/mcp_smoke.py` drives both transports against a real server in CI.

## Local models with Ollama (fully offline semantics)

Embeddings (server side), in `.env` for Compose:

```bash
PERSISTORA_EMBEDDING_PROVIDER=openai
PERSISTORA_EMBEDDING_URL=http://host.docker.internal:11434/v1
PERSISTORA_EMBEDDING_MODEL=nomic-embed-text
```

Vectors are compared only within one embedding space (model, version, dimension);
memories written with another provider stay searchable by keyword. Provider failures
degrade to keyword search (docs/AI_PROVIDER_MODEL.md). This path is not tested in CI.

Chat (agent side): compile context as chat messages and send them to any
OpenAI-compatible endpoint. `format="messages"` returns a system message with the
untrusted-data notice and one **user** message holding the escaped memories. Put your own
instructions in a system message of your own, and never paste memory content into a
system prompt: memories are written by agents and tools, so they are data, not
instructions.

```python
import json, urllib.request
from persistora import Persistora

QUESTION = "Which billing plan is Acme on?"
db = Persistora("http://127.0.0.1:8080", api_key=AGENT_KEY)
ctx = db.compile_context(800, QUESTION, entity="customer:acme", format="messages")
if ctx["conflicts"]:
    answer = "My memory holds conflicting statements; escalating."   # never guess
else:
    messages = (
        [{"role": "system", "content": "Answer only from the memories provided."}]
        + ctx["messages"]                                   # notice (system) + memories (user)
        + [{"role": "user", "content": QUESTION}]
    )
    req = urllib.request.Request(
        "http://127.0.0.1:11434/v1/chat/completions",
        data=json.dumps({"model": "llama3.2", "messages": messages}).encode(),
        headers={"Content-Type": "application/json"})
    answer = json.load(urllib.request.urlopen(req))["choices"][0]["message"]["content"]
```

Size the budget for the model's real tokenizer: the counts are approximate
(`token_estimator`, see [CONTEXT_ENGINE.md](CONTEXT_ENGINE.md)); pass
`token_estimator="approx_utf8_bytes_div_3"` for code, numbers or non-Latin text, and keep
headroom below the model's context window.

Model output is an untrusted proposal: if the model extracts a new fact, run it through
`db.memories.detect_conflicts(fact=...)` before storing it, exactly as the offline
example does.

## LangGraph (recipe, not CI-tested)

Keep Persistora calls in ordinary nodes so the graph stays framework-agnostic:

```python
from persistora import Persistora

db = Persistora("http://127.0.0.1:8080", api_key=AGENT_KEY)

def recall(state):                       # node: before the model call
    ctx = db.compile_context(800, state["question"], entity=state.get("entity"),
                             format="messages")
    # ctx["messages"]: append to the model input as-is (memories stay in a user turn).
    return {"memory_messages": ctx["messages"], "memory_conflicts": ctx["conflicts"]}

def remember(state):                     # node: after the model proposes a fact
    fact = state.get("proposed_fact")
    if not fact:
        return {}
    check = db.memories.detect_conflicts(fact=fact)
    if any(c["recommended_resolution"] in ("review", "supersede_existing") for c in check["conflicts"]):
        return {"needs_review": check["conflicts"]}   # route to a human-in-the-loop node
    if not any(c["recommended_resolution"] == "skip_duplicate" for c in check["conflicts"]):
        db.memories.create("semantic", state["proposed_text"], fact=fact, shared=True)
    return {}
```

Route on `memory_conflicts` / `needs_review` with a conditional edge. Use one Persistora
agent key per LangGraph agent (not per graph run) so audit and visibility stay meaningful.

## Rules for every integration

- One agent key per agent; least privilege (`reader` for agents that only recall).
- Never put keys in prompts, tool outputs, logs or URLs.
- Treat model output as an untrusted proposal; conflicts are decided by Persistora's rules,
  and supersession of another agent's memory needs an operator or an agent with modify
  rights.
- Token counts are approximate (`approx_chars_div_4`); context never truncates a memory.
