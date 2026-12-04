# Intelligent agent memory demo

This demo has two agents sharing one memory database while a customer fact changes
under them. It runs offline and deterministically: no model, no API key from any AI
vendor. CI runs it on every change, across a real server restart
(`scripts/e2e.sh`).

## What it shows

| Step | What happens | Persistora feature |
|---|---|---|
| 1 | `intake-agent` stores "Acme Corp prefers **monthly** billing" as a shared memory with the fact `customer:acme-corp / billing_preference = monthly`. It also stores a private note. | Structured facts, visibility |
| 2 | `billing-agent` retrieves the preference. | Context compilation, entity filter |
| 3–4 | `intake-agent` hears "**annual**" and checks for conflicts before writing. Persistora reports a contradiction with the stored memory and recommends `supersede_existing`: the proposal is newer and at least as confident. | `POST /v1/memories/conflicts` |
| 5 | `billing-agent` tries to supersede `intake-agent`'s memory and gets **403**. The owner approves it. | `POST /v1/memories/{id}/supersede`, authorization |
| 6 | `billing-agent` now sees only "annual". | Valid-time filtering |
| 7 | A query at a point between the two facts returns "monthly", and the version history records why the fact changed. | Bitemporal history |
| 8 | `analytics-bot` (reader) gets **404** for the private note, and the note is absent from its compiled context. | Per-agent authorization, no existence leak |
| 9 | Relevant memory is compiled into 120 approximate tokens. The output lists what was omitted and why, and every included memory appears whole. | `POST /v1/context/compile` |
| 10 | After a server restart, all of the above still holds. | PostgreSQL persistence |

## Run it

1. Start PostgreSQL and the server ([docs/QUICKSTART.md](../../docs/QUICKSTART.md)). For
   example, run `docker compose up -d` with the repository's `docker-compose.yml`.
2. Run the setup phase (steps 1–9):

   ```bash
   export PERSISTORA_URL=http://127.0.0.1:8080
   export PERSISTORA_ADMIN_TOKEN=...            # the operator token you configured
   python3 examples/intelligent-agent-memory/demo.py setup
   ```

3. Restart the server, for example with `docker compose restart persistora`.
4. Run the verify phase (step 10):

   ```bash
   python3 examples/intelligent-agent-memory/demo.py verify
   rm .persistora-intel-demo.json               # it holds the demo agents' API keys
   ```

`demo.py all` runs both phases without a restart. The script exits non-zero at the
first failed check.

## Optional: a real model proposes facts

`llm_extract.py` asks an OpenAI-compatible endpoint to turn free text into a fact. A
local Ollama works, so no paid API is needed. The model's answer is treated as an
untrusted proposal:

1. It is parsed strictly and its fields are validated.
2. It is checked for conflicts deterministically.
3. It is stored, and recommended supersessions are applied, only with `--apply`. The
   server still checks that the agent key may modify the old memory.

```bash
LLM_BASE_URL=http://127.0.0.1:11434/v1 LLM_MODEL=llama3.1 PERSISTORA_API_KEY=cvx_... \
  python3 examples/intelligent-agent-memory/llm_extract.py "Acme now wants annual billing"
```

This example is not run in CI, and no result from it is claimed anywhere.

## Notes

- Scores in conflict assessments are rule-based heuristics, not probabilities
  ([docs/MEMORY_INTELLIGENCE.md](../../docs/MEMORY_INTELLIGENCE.md)).
- Token counts are approximate: characters ÷ 4
  ([docs/CONTEXT_ENGINE.md](../../docs/CONTEXT_ENGINE.md)).
- "Acme Corp" and all data in the demo are synthetic.
