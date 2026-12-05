# persistora-integrations (pre-release)

Adapters that give agents built with **LangGraph**, **LangChain** and the **OpenAI Agents
SDK** persistent, per-agent, audited memory in Persistora DB. Not published to PyPI yet
(version `0.1.0.dev0`); use it from this repository. Status: **experimental**, post
v0.4.0-alpha.1.

| Framework | What you get | Module |
|---|---|---|
| LangGraph | `PersistoraStore`, a `BaseStore` for `graph.compile(store=...)`: `get`/`put`/`delete`/`search`/`list_namespaces` (+ async). `put` on an existing key is a versioned update; `delete` is a soft delete | `persistora_integrations.langgraph_store` |
| LangChain | `PersistoraRetriever` (search or compiled-context mode), `PersistoraChatMessageHistory`, `persistora_tools()` (`recall`, `memory_context`, `remember`) | `persistora_integrations.langchain_components` |
| OpenAI Agents SDK | `persistora_function_tools()` (`recall`, `memory_context`, `remember`, and `forget` behind human approval) and `ScriptedModel` for offline runs | `persistora_integrations.openai_agents_tools`, `.offline_model` |
| Any framework | `AgentMemory`: `remember` (with the deterministic conflict check), `recall`, `context`, `history`, `update`, `forget` | `persistora_integrations` |

The rules are the same in every adapter:

- **One API key per agent.** Identity, visibility and audit are per agent; nothing takes
  a tenant or agent id. Memories are private unless you pass `shared=True`.
- **Facts are checked before they are written.** Duplicates are skipped, an agent
  supersedes only its own earlier statements, and a contradiction with another agent's
  memory comes back as `needs_review`, never as an overwrite.
- **Memory content is untrusted data.** Tool outputs carry a notice and content is never
  placed in a system prompt.
- **Errors are values for models, exceptions for code.** Tools return
  `error: <code>: <message>`; Python code gets `MemoryError_` with a stable `code`
  (`unauthenticated`, `forbidden`, `not_found`, `conflict`, `rate_limited`,
  `invalid_request`, `unavailable`, `server_error`, `missing_credential`). Messages never
  contain keys; `not_found` also means "not readable by this agent".
- **No paid AI service.** Everything runs with the server's `hash` or `none` embedding
  provider; examples use deterministic stand-ins for the model.

## Install

```bash
# a server: see docs/QUICKSTART.md (Docker Compose, offline hash embeddings)
bash scripts/quickstart.sh --no-seed
export PERSISTORA_URL=http://127.0.0.1:8080
export PERSISTORA_ADMIN_TOKEN="$(sed -n 's/^PERSISTORA_ADMIN_TOKEN=//p' .env | tail -1)"

python3 -m venv .venv && . .venv/bin/activate
pip install -r integrations/python/requirements-ci.txt     # or only the framework you use
pip install -e sdk/python -e integrations/python
```

Neither `persistora` nor `persistora-integrations` is on PyPI (publishing `persistora`
0.4.0a1 is planned with the v0.4.0-alpha.1 release). Install both from the checkout **in
one pip command**, as above: installing the adapters alone makes pip look for `persistora`
on PyPI, where a package of that name would not be ours. The
[quickstart](../../docs/QUICKSTART.md#5-connect-an-agent) runs exactly these commands with
the LangGraph example in CI.

## Use

```python
from persistora import Persistora
from persistora_integrations import AgentMemory
from persistora_integrations.langgraph_store import PersistoraStore

memory = AgentMemory(Persistora("http://127.0.0.1:8080", api_key="<this agent's key>"))
app = graph.compile(store=PersistoraStore(memory))            # LangGraph

from persistora_integrations.langchain_components import PersistoraRetriever
chain = PersistoraRetriever(memory=memory, k=4) | prompt | llm  # LangChain

from agents import Agent
from persistora_integrations.openai_agents_tools import persistora_function_tools
agent = Agent(name="assistant", tools=persistora_function_tools(memory))  # OpenAI Agents SDK
```

`AgentMemory.from_env()` reads `PERSISTORA_URL` and `PERSISTORA_API_KEY`.

## Runnable examples (synthetic data; each checks what it prints)

```bash
cd integrations/python/examples
python3 langgraph_support_agent.py          # durable preferences, versioned updates, isolation
python3 langchain_runbook_assistant.py      # chat history across restarts, shared runbooks, tools
python3 openai_agents_account_manager.py    # tools, conflict review, forget behind human approval
```

Each creates its own tenant and agents with the operator token and exits non-zero at
the first failed check. With a local model instead of the scripted one:
`OLLAMA_MODEL=qwen2.5:7b python3 openai_agents_account_manager.py` (Ollama's
OpenAI-compatible endpoint, `OLLAMA_URL` defaults to `http://127.0.0.1:11434/v1`; wording
checks are then skipped).

## Tests

```bash
python3 -m unittest discover -s integrations/python/tests -v
```

`test_adapters.py` runs without a server against `tests/fake_persistora.py`, an
in-memory **test double** that models the visibility, role and versioning rules the
adapters depend on. It is not Persistora: the examples above, run by CI's `live clients`
job against a real server on PostgreSQL + pgvector, are the evidence that the adapters
work with the real API. Framework tests are skipped when that framework is not installed.

## Cleanup

Examples soft-delete what they created where the API allows (history and audit stay, by
design). To remove everything, delete the demo database: `docker compose down -v` (this
deletes **all** data in that Compose project). Unset `PERSISTORA_ADMIN_TOKEN` afterwards.
The examples keep agent keys in memory only.

## Limits (documented, by design)

- LangGraph search returns at most 100 items (`offset + limit <= 100`); `filter` is
  top-level equality; TTLs are not supported (use lifecycle policies);
  `list_namespaces` scans the agent's readable memories.
- `get`/`put`/`delete` address the store agent's own items; `search` returns everything
  the agent may read, including items other agents shared with the tenant.
- Chat history keeps at most 100 messages per session in `messages`.

## Other frameworks

| Framework | Status |
|---|---|
| MCP clients (Claude Desktop, Cursor, goose, …) | Supported by `persistora-mcp` (stdio and Streamable HTTP); see docs/INTEGRATIONS.md |
| Ollama | Embeddings through the server's `openai` provider; chat through the OpenAI Agents example above. No Ollama run in CI |
| CrewAI | Planned (through CrewAI's pluggable memory storage); not implemented |
| LlamaIndex | Planned (a memory block / retriever over `AgentMemory`); not implemented |
