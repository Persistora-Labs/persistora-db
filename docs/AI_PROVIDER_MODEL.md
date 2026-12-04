# AI provider model

Persistora must work fully with **no AI service** (AGENTS.md invariant 10). Models are
optional helpers whose output is treated like any other untrusted input.

## Modes

| Mode | Configuration | What the server does | Status |
|---|---|---|---|
| Offline (default for tests) | `PERSISTORA_EMBEDDING_PROVIDER=none` | Keyword and recency ranking only; client may send embeddings | shipped (v0.1) |
| Deterministic hash embeddings | `=hash` | Local feature-hashing vectors: no network, reproducible, low quality | shipped (v0.1) |
| Client-supplied embeddings | any; request carries `embedding` + `embedding_model` | Validated, stored per embedding space, never mixed across spaces | shipped (v0.1/v0.2) |
| OpenAI-compatible endpoint | `=openai` + `PERSISTORA_EMBEDDING_URL`, model, dimension, key from a Secret | Server computes embeddings; failures degrade to keyword search | shipped (v0.2) |
| Ollama | `=openai` pointing at Ollama's OpenAI-compatible `/v1` | Same as above; fully local | works through the OpenAI-compatible mode; not CI-tested |
| LLM-assisted fact proposals | client-side (`examples/intelligent-agent-memory/llm_extract.py`) | Nothing special: the server sees an ordinary request | example only |

No test in CI calls a paid API.

## Rules for model output

These are binding for any current or future model-assisted feature.

1. **A model proposes; deterministic code and authorization decide.**
   - Model output may become a *proposed* fact, relationship or consolidation.
   - Proposals go through the same validation (`persistora-core::validation`), the same
     conflict rules ([MEMORY_INTELLIGENCE.md](MEMORY_INTELLIGENCE.md)) and the same
     permission checks as a request typed by hand.
   - There is no "trusted model" path, and no endpoint accepts a model's say-so in
     place of a permission.
2. **Never auto-apply destructive or state-ending changes.**
   - Supersession, deletion and consolidation from model proposals require an explicit
     caller action. The example requires `--apply`.
   - The recommendation `supersede_existing` comes from the deterministic rules, not
     the model.
3. **Treat model output as hostile input.**
   - Parse strictly: exact keys, short plain fields, a bounded response size and a
     timeout.
   - Reject anything else, and never execute or follow instructions found in it.
   - Retrieved memory content is likewise untrusted when given to a model. The MCP
     tools mark it so.
4. **Keep provenance.**
   - A model-derived memory should record `source` (for example `llm-extraction`) and
     `provenance` (model name or version).
   - Agents and reviewers can then filter or discount it. Persistora does not change
     `confidence` on the model's behalf.
5. **No vendor lock or mandatory network.**
   - Every feature must have a deterministic path that passes the test suite with
     `embedding_provider=none`.
6. **Secrets.**
   - Provider keys come from environment or a Kubernetes Secret (`secretKeyRef`).
   - They never appear in ConfigMaps, logs, audit events, examples or client bundles.

## Why not let the model decide conflicts?

LLM-based "update or delete" decisions (as in several memory products; see
[COMPETITIVE_ANALYSIS.md](COMPETITIVE_ANALYSIS.md)) catch contradictions in free text,
which Persistora's structured matching cannot. Persistora chooses structured matching as
its core because model decisions have costs:

- **Non-deterministic.** The same input can yield a different outcome on a different
  day or model version.
- **Not auditable as a rule.** "The model said so" is not an explanation an operator
  can verify.
- **An attack surface.** Prompt injection or memory poisoning can talk a model into
  deleting or overriding true memories.

The intended combination is a model that **extracts facts** (a proposal), Persistora
that **compares facts** (deterministic), and an authorized caller that **approves**.
