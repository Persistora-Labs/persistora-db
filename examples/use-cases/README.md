# Use-case demos

Short, copyable programs that show what Persistora does for real agent workloads.
Each one:

- uses only the stdlib Python SDK in `sdk/python` (no `pip install`);
- creates its own fresh tenant and agents with the operator token;
- runs fully offline (server embedding provider `hash` or `none`; no AI service, no
  vendor API key);
- prints a narrated transcript and **checks every claim it prints**, exiting non-zero
  at the first mismatch;
- uses synthetic data only: every company, person, ticket, service and incident is
  invented.

| Script | Scenario | Capabilities used |
|---|---|---|
| [`customer_support.py`](customer_support.py) | Two support agents serve a customer whose contact preference changes. | Structured facts, conflict detection, supersession, valid time and `as_of`, version history, tenant vs private visibility, context compilation |
| [`devops_sre.py`](devops_sre.py) | An on-call agent and a platform agent share incidents and runbooks. | Episodic/procedural memories, metadata filters, supersession, relationships (`related_to`, `derived_from`), cycle prevention, per-hop graph authorization, token-budgeted context with `omitted` |
| [`enterprise_multi_agent.py`](enterprise_multi_agent.py) | A tenant admin runs several assistants with different roles. | Agents API (roles, disable, key rotation and revocation), shared vs private memory, `/v1/audit`, valid-time queries, persistence across a server restart |
| [`cybersecurity_ir.py`](cybersecurity_ir.py) | Triage, remediation, an IR lead and a read-only contractor handle a security finding. | Facts with evidence provenance, `derived_from`, owner-only supersession and admin approval, valid-time policy queries, private notes, reader role, content-free audit |
| [`coding_assistant.py`](coding_assistant.py) | An architecture agent and two IDE assistants share project knowledge. | ADR supersession, valid-time answers for old commits, private preferences, snapshot + writable branch + token-checked merge |
| [`enterprise_knowledge.py`](enterprise_knowledge.py) | Company and per-department knowledge agents. | Tenant-per-department isolation, reader keys for shared policy, private case notes, quarter-close snapshot and diff, version history |

All of them run in CI on every change (job `live clients`, step "Use-case demos") against
a real server on PostgreSQL + pgvector with `PERSISTORA_EMBEDDING_PROVIDER=hash`. The
multi-agent demo is split into `--phase write` and `--phase verify`, and CI restarts the
server between the two.

## Run them

### 1. Start a server (Docker Compose)

Requirements: Docker with Compose v2, `python3` 3.9+, `curl`.

```bash
git clone https://github.com/Persistora-Labs/persistora-db && cd persistora-db
bash scripts/quickstart.sh --no-seed        # writes .env with random secrets, starts everything
export PERSISTORA_URL=http://127.0.0.1:8080
export PERSISTORA_ADMIN_TOKEN="$(sed -n 's/^PERSISTORA_ADMIN_TOKEN=//p' .env | tail -1)"
curl -fsS "$PERSISTORA_URL/ready"
```

Compose uses the offline `hash` embedding provider by default. To run from source
instead, see [docs/QUICKSTART.md](../../docs/QUICKSTART.md) and start the server with
`PERSISTORA_EMBEDDING_PROVIDER=hash` (or `none`).

### 2. Run the demos

```bash
python3 examples/use-cases/customer_support.py
python3 examples/use-cases/devops_sre.py

# multi-agent: write, restart the server, verify
python3 examples/use-cases/enterprise_multi_agent.py --phase write
docker compose restart persistora
python3 examples/use-cases/enterprise_multi_agent.py --phase verify
rm .persistora-enterprise-demo.json          # it holds the demo agents' API keys
```

`enterprise_multi_agent.py` without `--phase` runs both phases without a restart.
`--state PATH` (or `PERSISTORA_ENTERPRISE_DEMO_STATE`) moves the state file; it is
created with mode 600.

PowerShell: set the variables with `$env:PERSISTORA_URL = "http://127.0.0.1:8080"` and
`$env:PERSISTORA_ADMIN_TOKEN = "..."`, then run the same `python` commands.

Each run creates a new tenant (`synthetic-support-…`, `synthetic-sre-…`,
`synthetic-enterprise-…`); nothing is shared between runs. `docker compose down -v`
removes everything.

## What each step demonstrates

### Customer support AI — `customer_support.py`

Agents: `support-tier1`, `support-tier2` (writers). Customer `C-1042` of the fictional
"Lumen & Pine Home Goods".

| # | What happens | Checked |
|---|---|---|
| 1 | tier1 stores contact channel `email` and language `pt-BR` as structured facts (tenant-visible, valid from 120 days ago), plus the ticket history. | stored tenant-visible, version 1 |
| 2 | In a later session, tier2 compiles context for the customer. | tier2 sees both preferences |
| 3 | The customer asks for SMS. tier2 checks for conflicts before writing, stores the new fact, and cannot supersede tier1's memory; tier1 (the owner) supersedes it. | `contradiction`, `supersede_existing`; context flags the disagreement until resolved; **403** for tier2; old `valid_to` = new `valid_from`; current channel = `sms` |
| 4 | "How did the customer want to be contacted 60 days ago?" | valid-time search and context for that date return `email`; history = create, update with the reason; `as_of` a moment before the change returns version 1 with no `valid_to` |
| 5 | tier1 shares a refund-policy KB article and keeps a private note. | tier2 reads the article; **404** for the note; note absent from tier2's search |
| 6 | A new ticket: tier2 compiles context to answer it. | within budget; current preference, language and KB included; superseded preference and private note excluded; no truncation; no conflicts; the reply plan uses `sms` / `pt-BR` |

### DevOps / SRE agent — `devops_sre.py`

Agents: `sre-oncall`, `platform-agent` (writers). Services `checkout-api` and
`search-api` are invented.

| # | What happens | Checked |
|---|---|---|
| 1 | sre-oncall records three incidents with service/severity metadata; both agents record the same alert. | platform-agent finds both checkout-api pool incidents; the metadata filter excludes the search-api incident |
| 2 | sre-oncall stores runbook v1 (`restart-pods`). | v1 is the current runbook |
| 3 | A postmortem makes v1 outdated; v2 (`scale-pool-and-shed-load`) replaces it. | contradiction + `supersede_existing`; **403** for platform-agent; owner supersedes; only v2 is current; v1 history kept; the runbook in force **during** INC-2041 is still v1 |
| 4 | Incidents, postmortem and runbook are linked. | `related_to` / `derived_from` created; repeating is idempotent; a `derived_from` cycle is **409** `relation_cycle` |
| 5 | sre-oncall keeps a restricted (private) procedure linked to INC-2041. | **404** for platform-agent, absent from its search, its graph and its edges; the owner's graph includes it |
| 6 | The same question compiled at 2000 and at 160 approximate tokens. | large: relevant items in, v1 and the private procedure out, the duplicate alert omitted as `duplicate`; small: within budget, `token_budget` omissions listed, nothing truncated; the conservative `approx_utf8_bytes_div_3` estimator also fits |

### Multi-agent enterprise assistant — `enterprise_multi_agent.py`

The admin `it-admin` creates `hr-assistant`, `finance-assistant`,
`contractor-assistant`, `legacy-integration` (writers) and `exec-briefing-bot` (reader)
for the fictional "Halvorsen Maritime Logistics".

| # | What happens | Checked |
|---|---|---|
| 1 | The admin creates five assistants. | each authenticates as itself with its role; keys are distinct; the admin lists them |
| 2 | hr-assistant stores a shared travel policy and a private note. | others read the policy; **404** for the note; the admin reads it; the reader's write is **403**; a writer editing another agent's memory is **403** |
| 3 | Governance. | disabled agent: **401** on its next request, its shared work stays readable; key rollover: old and new keys both work, then the old one is revoked (**401**) and the new one keeps working; key listing never returns key material; the admin disabling itself is **409** `self_lockout` |
| 4 | The per-diem policy changed 30 days ago (150 EUR to 175 EUR). | conflict + `supersede_existing`; 100 days ago = 150 EUR, 10 days ago = 175 EUR, now = 175 EUR |
| 5 | The admin reads `/v1/audit`. | the reader's refused write is a `denied` `memory.create` event; `agent.create`, `agent.disable`, `agent.key.rotate`, `agent.key.revoke`, `memory.create`, `memory.supersede` present; no event contains memory content or API keys; the disable event names the admin; a non-admin sees only its own events and cannot widen that with `actor` |
| 6 | `--phase verify`, after a restart. | keys, roles, disabled state, revoked key, private note, per-diem history, the `supersedes` edge and all pre-restart audit events persisted |

## Limitations

- Retrieval quality is not what these demos show: with the offline `hash` provider,
  "semantic" search is lexical. The assertions rely on structured facts, filters,
  validity and authorization, not on ranking.
- Token counts are approximate (`approx_chars_div_4` or `approx_utf8_bytes_div_3`), as
  every response says; no model tokenizer is involved.
- The "answer" in the support demo is a few lines of deterministic code standing in for a
  model. To use a model, send the compiled context (`format: "messages"`) to it; see
  [docs/INTEGRATIONS.md](../../docs/INTEGRATIONS.md) and
  [docs/CONTEXT_ENGINE.md](../../docs/CONTEXT_ENGINE.md).
- The demos run on a single server and PostgreSQL instance; they do not demonstrate
  scale, high availability or multi-replica behaviour.

Architecture, exact commands and expected outputs for the five customer scenarios: [docs/CUSTOMER_DEMOS.md](../../docs/CUSTOMER_DEMOS.md).
