# Three-minute live demo: Persistora Studio (A) and offline CLI fallback (B)

Status: script for Persistora DB **`v0.4.0-alpha.1`** (proposed first public alpha; not
tagged, nothing published), 2026-12-04. For the maintainer and anyone presenting.

Two self-contained demos of three minutes each. Run **A** when you can share a browser;
switch to **B** when the browser, Studio or the network fails, or for a developer
audience. B needs no browser and no external AI service (`embedding_provider=none`).

Both cover the same story on **synthetic data**: agent memory ingestion, shared vs
private memory, temporal history, conflict detection, supersession, hybrid retrieval,
context compilation, agent permissions and audit (core alpha scope), the SQL query
interface, event streaming, snapshots, branches and lifecycle proposals (all
**experimental**), and persistence after a server restart.

Rules (from [DEMO_SCRIPT.md](../DEMO_SCRIPT.md)):

- **Synthetic data only.** Acme and Globex are invented.
- **Never show a key.** Keys are printed once; capture them off screen. The `cvx` helper
  passes keys through the environment, never as arguments.
- **If something fails, say so** and show the error (Studio shows the error code and
  request id; the CLI prints `error: API error <status> <code>: <message>`). Never
  pretend an operation succeeded.
- **Say "experimental"** whenever you show SQL, events, lifecycle, snapshots or branches.
- **Close on the status:** alpha, not production-ready, no external security audit;
  [DEVELOPMENT_STATUS.md](../../DEVELOPMENT_STATUS.md) lists what is tested.

## Evidence: what CI runs, and what it does not

Demo B is also an executable script, [`scripts/demo-cli.sh`](../../../scripts/demo-cli.sh):
the same commands as the table below, in the same order, with an assertion on each beat's
expected outcome (conflict reported, 403/403/404, version 1 at `T0`, two history versions,
current context without the superseded statement, change feed without the private note,
branch change `ready` and invisible to authoritative search, lifecycle apply a dry run,
audit with `denied` and `success`, history intact after a restart). CI's `quickstart`
job runs it against the Compose stack with `PERSISTORA_EMBEDDING_PROVIDER=none` (step
"Live demo B"; first green run: [47413272572](https://github.com/Persistora-Labs/persistora-db/actions/runs/47413272572) on `c5913c8`, ending
`demo-cli: all beats passed`). Demo A's Studio beats were checked against the source (table at the end)
and the Playwright specs below:

| Demo step | CI job (`.github/workflows/ci.yml`) | What it proves | Gap |
|---|---|---|---|
| `scripts/quickstart.sh` + `scripts/seed-demo.py` | `quickstart` (Compose from a clean checkout, generated secrets, seed, Studio proxy) | The stack starts, seeds and serves Studio | Uses the default `hash` provider |
| Studio beats of demo A | `live clients`: Playwright `studio/e2e/demo.spec.ts` (the 11 steps and screenshots `01`–`11b`), `sql.spec.ts`, `events.spec.ts`, `lifecycle.spec.ts`, `branches.spec.ts` (screenshot `branch-compare`, published as `12-branch-compare.png`) | Same UI labels as below | The tests create their own data, not the seeded tenant |
| Flagship example (optional opener of A) | `live clients`: "Flagship agent platform (five agents, deterministic, offline)" | Five agents, conflicts, snapshots, lifecycle dry run, SQL, change feed, audit; report must equal `EXPECTED` | — |
| Restart persistence | `integration`: `scripts/e2e.sh` (seed → restart → recall); `live clients`: `enterprise_multi_agent.py` across a server restart | Data and history survive a server restart | Not a database crash test |
| Demo B, whole sequence | `quickstart`: step "Live demo B" runs `scripts/demo-cli.sh` with `embedding_provider=none`, including `docker compose restart persistora` | Every CLI beat of demo B, in order, with its expected outcome | A debug build of the CLI; timing on stage is not measured. Rehearse on the build you show |

---

## Demo A: Persistora Studio (3:00)

### Setup (15 minutes before, off screen)

```bash
git clone https://github.com/Persistora-Labs/persistora-db && cd persistora-db
bash scripts/quickstart.sh                 # PostgreSQL + Persistora DB + Studio, then scripts/seed-demo.py
```

The seed creates tenant `demo-<timestamp>`, agents `support-agent` and `billing-agent`
(writers) and `auditor` (reader), and five memories: Acme's **shared** monthly-plan fact
(support), a **private** note "Private: Acme's CFO prefers phone calls on Fridays."
(support), a billing-contact fact, a procedure, and the conflicting **shared** annual-plan
fact (billing), linked `related_to` the contact. It prints four keys **once**: put them in
your password manager.

Create one lifecycle policy (experimental) so the Lifecycle screen has something to show,
and the CLI for the restart beat:

```bash
cargo build --release -p persistora-cli && export PATH="$PWD/target/release:$PATH"
read -rsp 'admin key: ' ADMIN_KEY; echo
printf '%s' '{"name":"superseded-lower","action":"lower_importance","importance_factor":0.5,"match":{"unchanged_for_hours":0,"superseded":true}}' \
  | PERSISTORA_API_KEY="$ADMIN_KEY" persistora lifecycle create-policy -
```

Browser window 1: http://127.0.0.1:3000, field "Agent API key", **admin** key, "Sign in";
zoom 125%. Window 2 (private window): the **auditor** key, on "Memory Explorer". Optional
terminal opener (prints five agents' steps; it uses its own tenant, so it does not appear
in Studio):

```bash
PERSISTORA_URL=http://127.0.0.1:8080 \
PERSISTORA_ADMIN_TOKEN="$(sed -n 's/^PERSISTORA_ADMIN_TOKEN=//p' .env)" \
  python3 examples/persistora-agent-platform/agent_platform.py
```

Rehearse once, then re-seed (`PERSISTORA_URL=http://127.0.0.1:8080 PERSISTORA_ADMIN_TOKEN=… python3 scripts/seed-demo.py`)
so the conflict is unresolved again; recreate the policy with the new admin key.

### Script

| Time | Screen | Say | Do (exact labels) |
|---|---|---|---|
| 0:00 | **Dashboard** | "Persistora DB is open-source, governed memory for AI agents. Each agent has its own key; this console sees exactly what my key may read. It is an alpha." | Point at the live counts. |
| 0:10 | **Memory Explorer** | "Three agents wrote these through the API: that is ingestion. Some memories are shared with the tenant, one is private to the support agent." | Click "Memory Explorer". Point at "monthly billing plan", "annual billing plan" and the private note. |
| 0:25 | **Context Playground** | "Ask the obvious question. Persistora does not pick one statement: it flags the conflict. Retrieval is hybrid keyword + vector, and context is packed into a token budget." | Click "Context Playground". "Query": `Which billing plan is Acme on?`; "Fact entity (optional)": `customer:acme`; "Compile context". Point at "Unresolved conflicts in this context". |
| 0:45 | **Conflict Resolution** | "The assessment is deterministic: same entity and attribute, different values, overlapping validity, newer and at least as confident. No model decides." | Click "Conflict Resolution", open the `billing_plan` group, read "contradiction". |
| 1:00 | Confirmation dialog | "Supersession needs modify rights. One transaction: a new version, a `supersedes` edge, an audit event. Nothing is deleted." | Click "Supersede …", then "Supersede" in the dialog ("Nothing is deleted"). |
| 1:15 | Memory **Timeline** | "Valid time: monthly was true until the renewal, annual now. Transaction time: we can still read what we knew before." | Memory Explorer → "annual billing plan" → "Timeline". Then "monthly billing plan" → "Timeline" → first entry of the transaction timeline: "version 1". |
| 1:35 | Memory **Graph** | "The supersession is a typed, append-only relationship." | "annual billing plan" → "Graph". Point at `supersedes`. |
| 1:45 | **SQL Playground** (experimental) | "Experimental: a read-only SQL subset over virtual tables, with the same permissions. It never runs my SQL directly." | "SQL": `SELECT memory_id, version, change_kind FROM memory_versions WHERE entity = 'customer:acme' ORDER BY recorded_at`; "Run query". |
| 1:55 | **Event Monitor** (experimental) | "Experimental: a transactional change feed, content-free and authorized per event." | "Start". Point at `memory.updated` and `relation.created`. |
| 2:05 | **Snapshots & Branches** (experimental) | "Experimental: snapshot the Acme facts, branch it, try a what-if. Nothing reaches live memory until an explicit, token-checked merge." | "New snapshot" → "Name" `acme-review`, "Only facts about entity (optional)" `customer:acme`, "Capture snapshot". "New branch name" `what-if`, "Create branch". "Add branch memory" → "Content" `Acme asked about an invoice portal (what-if)`, "Add to branch". "Compare with memory". (Screenshot fallback: `12-branch-compare.png`.) Do **not** merge on stage. |
| 2:20 | **Lifecycle** (experimental) | "Experimental: lifecycle policies propose; they never act on their own. Dry run changes nothing." | "Run preview": the superseded monthly memory is recommended, with its reasons. Select it, "Dry run". |
| 2:30 | **Agents**, then **Security & Audit** | "Roles: admin, writer, reader. Every change is audited with ids and outcomes, never content." | Click "Agents" (roles). Click "Security & Audit"; "Action" `memory.supersede`; "Filter". |
| 2:40 | Window 2 (auditor) | "Isolation is the server's job: the reader cannot even learn the private note exists." | Reload "Memory Explorer": no "CFO prefers phone calls". |
| 2:45 | Terminal | "Restart the server: everything is in PostgreSQL." | `docker compose restart persistora`, then reload window 1 (sign in again with the admin key if Studio locked): the timeline still shows both versions. |
| 2:55 | — | "Apache-2.0, PostgreSQL underneath, works offline. Alpha, not production-ready; this page lists exactly what is tested." | Show `docs/DEVELOPMENT_STATUS.md`. |

Notes: the seeded graph also shows the `related_to` edge to the billing contact, so it
differs from the CI screenshot. If Studio locks after the restart, that is expected: it
never stores the key.

---

## Demo B: offline CLI fallback, no browser (3:00)

### Setup (off screen)

```bash
git clone https://github.com/Persistora-Labs/persistora-db && cd persistora-db
PERSISTORA_EMBEDDING_PROVIDER=none bash scripts/quickstart.sh --no-seed   # no external AI service; no embeddings
cargo build --release -p persistora-cli
export PATH="$PWD/target/release:$PATH" PERSISTORA_URL=http://127.0.0.1:8080

# Create a fresh tenant and three agents. Keys go into variables only; nothing is echoed.
ADMIN_KEY=$(PERSISTORA_ADMIN_TOKEN="$(sed -n 's/^PERSISTORA_ADMIN_TOKEN=//p' .env)" \
  persistora admin create-tenant --name "cli-demo-$(date +%s)" | jq -r .api_key)
SUPPORT_KEY=$(PERSISTORA_API_KEY="$ADMIN_KEY" persistora agent create --name support-agent --role writer | jq -r .api_key)
BILLING_KEY=$(PERSISTORA_API_KEY="$ADMIN_KEY" persistora agent create --name billing-agent --role writer | jq -r .api_key)
AUDITOR_KEY=$(PERSISTORA_API_KEY="$ADMIN_KEY" persistora agent create --name auditor --role reader | jq -r .api_key)

cvx() {   # run the CLI as one agent: cvx support memory ...
  local k
  case $1 in admin) k=$ADMIN_KEY ;; support) k=$SUPPORT_KEY ;; billing) k=$BILLING_KEY ;; auditor) k=$AUDITOR_KEY ;;
    *) echo "unknown agent: $1" >&2; return 2 ;; esac
  shift; PERSISTORA_API_KEY="$k" persistora "$@"
}
clear
```

Rehearse the whole of demo B unattended first (it creates its own tenant, asserts every
beat and ends with `demo-cli: all beats passed`; it restarts the API server near the end,
so set `DEMO_RESTART=skip` if you are about to present from the same stack):

```bash
PERSISTORA_ADMIN_TOKEN="$(sed -n 's/^PERSISTORA_ADMIN_TOKEN=//p' .env)" bash scripts/demo-cli.sh
```

`PERSISTORA_EMBEDDING_PROVIDER=none` in the shell overrides the `hash` default in `.env`
for Docker Compose. With `none`, retrieval is keyword and recency only: say so at the
retrieval beat. Keep the commands in a local file and paste one beat at a time; three
minutes leaves no time to type.

### Script

| Time | Say | Paste |
|---|---|---|
| 0:00 | "Persistora DB, no browser, no AI service. Each agent has its own key and role." | `persistora health` |
| 0:08 | "Ingestion: the support agent stores a structured fact, **shared** with the tenant, and a **private** note." | `MONTHLY=$(cvx support memory add "Globex is on the monthly billing plan (onboarding call)." --shared --source support-call --confidence 0.9 --entity customer:globex --attribute billing_plan --value monthly \| jq -r .memory.id)`<br>`PRIVATE=$(cvx support memory add --type episodic "Private: Globex's CFO prefers calls on Fridays." \| jq -r .memory.id)` |
| 0:20 | "Weeks later the billing agent sees a renewal. Before writing, it checks for conflicts. Deterministic, no model." | `cvx billing memory conflicts --entity customer:globex --attribute billing_plan --value annual --confidence 0.95 \| jq '.conflicts[] \| {conflict_type, recommended_resolution, basis}'` |
| 0:32 | "It records its statement; both are on record." | `ANNUAL=$(cvx billing memory add "Globex switched to the annual billing plan (signed renewal)." --shared --source billing-system --confidence 0.95 --entity customer:globex --attribute billing_plan --value annual \| jq -r .memory.id)` |
| 0:40 | "Retrieval: hybrid search. With no embedding provider it ranks by keyword and recency." | `cvx billing memory search "Globex billing plan" --limit 3 \| jq '.results[] \| {score, content: .memory.content}'` |
| 0:50 | "Context compilation flags the conflict instead of guessing." | `cvx billing context "Which billing plan is Globex on?" --entity customer:globex --max-tokens 200 \| jq '{conflicts}'` |
| 1:00 | "Experimental: snapshot the Globex facts before anyone resolves anything." | `SNAP=$(cvx admin snapshot create --name globex-before --entity customer:globex --shared \| jq -r .id)` |
| 1:08 | "Permissions: the billing agent may read the support agent's memory, not modify it: 403. The reader may not write: 403. And it cannot even see the private note: 404." | `cvx billing memory supersede "$MONTHLY" --by "$ANNUAL"` → `403 forbidden`<br>`cvx auditor memory add "test"` → `403 forbidden`<br>`cvx auditor memory get "$PRIVATE"` → `404 not_found` |
| 1:22 | "An admin resolves it. One transaction: version, `supersedes` edge, audit event; nothing deleted." | `T0=$(date -u +%Y-%m-%dT%H:%M:%SZ); cvx admin memory supersede "$MONTHLY" --by "$ANNUAL" --reason "signed renewal" \| jq '{status, superseded_by}'` |
| 1:32 | "Temporal history: as we knew it before, version 1; and the full version list." | `cvx admin memory get "$MONTHLY" --as-of "$T0" \| jq '{version, valid_to}'`<br>`cvx admin memory history "$MONTHLY" \| jq -c '.versions[] \| {version, change_kind}'` |
| 1:45 | "Same question, current answer only." | `cvx billing context "Which billing plan is Globex on?" --entity customer:globex --max-tokens 200 --text` |
| 1:52 | "Experimental SQL: a read-only subset with the same permissions." | `cvx admin query 'SELECT version, change_kind, valid_to FROM memory_versions WHERE memory_id = $1 ORDER BY version' -p "$MONTHLY"` |
| 2:02 | "Experimental change feed: content-free events. The auditor sees the shared memories' events, not the private note's." | `cvx auditor events \| jq -c '{event_type, memory_id, version}'` |
| 2:12 | "Experimental snapshots and branches: the snapshot still holds version 1; a branch holds a what-if that live memory never sees until a token-checked merge." | `cvx admin snapshot diff "$SNAP" \| jq -c '.entries[]'`<br>`BR=$(cvx admin branch create --snapshot "$SNAP" --name what-if \| jq -r .id)`<br>`cvx admin branch add "$BR" --type semantic --content "Globex asked about an invoice portal (what-if)." --shared > /dev/null`<br>`cvx admin branch compare "$BR" \| jq -c '.entries[] \| {action, state}'` |
| 2:30 | "Experimental lifecycle: a policy proposes; apply is a dry run unless I say `--execute`." | `printf '%s' '{"name":"superseded-lower","action":"lower_importance","importance_factor":0.5,"match":{"unchanged_for_hours":0,"superseded":true}}' \| cvx admin lifecycle create-policy - > /dev/null`<br>`cvx admin lifecycle preview > preview.json; jq -c '.recommendations[] \| {memory_id, reasons}' preview.json`<br>`cvx admin lifecycle apply --from-preview preview.json \| jq '{dry_run, would_apply}'` |
| 2:42 | "Audit: who did what, with outcomes, never content: the denied attempt and the supersession." | `cvx admin query "SELECT created_at, action, outcome FROM audit_events WHERE action = 'memory.supersede' ORDER BY created_at DESC LIMIT 5"` |
| 2:50 | "Restart the server. Everything is in PostgreSQL." | `docker compose restart persistora && until curl -fsS "$PERSISTORA_URL/ready" > /dev/null 2>&1; do sleep 1; done`<br>`cvx admin memory history "$MONTHLY" \| jq '.versions \| length'` → `2` |
| 2:57 | "Apache-2.0, alpha, not production-ready. `docs/DEVELOPMENT_STATUS.md` lists what is tested." | — |

Optional, if time allows (not in the 3:00): merge the branch explicitly, as `scripts/e2e.sh`
does in CI:

```bash
ITEM=$(cvx admin branch compare "$BR" | jq -r '.entries[] | select(.state == "ready") | "\(.change_id):\(.token)"')
cvx admin branch merge "$BR" --item "$ITEM" --reason "approved what-if" | jq -c '.applied'
```

Notes for B:

- **Why the conflict check recommends superseding:** the proposal has no `valid_from`, so
  it starts now, later than the stored statement, and 0.95 ≥ 0.9 in confidence
  ([MEMORY_INTELLIGENCE.md](../../MEMORY_INTELLIGENCE.md) §2). Run it before storing the
  annual statement, or the output also contains a `duplicate` entry.
- **Default visibility is private**, which is why the note needs no flag and the facts use
  `--shared`.
- **The 403s and the 404 are expected output.** The CLI exits with status 1 on them;
  don't run the beats with `set -e`.
- **`lifecycle create-policy` fails if the name exists** (one tenant per run, so this only
  happens on a re-run in the same tenant: re-create the tenant in setup).
- `preview.json` holds memory ids only, no content. Delete it afterwards.

---

## Fallbacks

| Failure | Fallback |
|---|---|
| Stack does not start (`scripts/quickstart.sh` prints "API not ready" or "Studio not ready") | Show the deck's screenshot slides (CI captures in `docs/images/studio/`) and narrate the beats |
| Studio fails mid-demo | Switch to demo B in the same stack (create the CLI tenant off screen first, or keep a second terminal ready) |
| A Studio step shows something unexpected | Show it as it is; continue with the next beat; file an issue afterwards with synthetic data and no keys |
| Conflict already resolved (rehearsal not reset) | Re-seed off screen (new tenant, fresh conflict, new keys) |
| A CLI variable is empty (`$MONTHLY`, `$ANNUAL`, `$SNAP`, `$BR`) | Say so, skip the dependent beats, continue; never retry on stage |
| Network or projector problems | Use the deck only |

## After the demo

- `clear`, close the terminal (the keys are in shell variables), delete `preview.json`.
- `docker compose down -v` removes the demo database if you do not need it.
- Anything that misbehaved goes into a GitHub issue with synthetic data and no keys
  (template: `.github/ISSUE_TEMPLATE/bug_report.yml`).

## Command verification (checked against the source on 2026-12-04)

| Command or flag | Source |
|---|---|
| `bash scripts/quickstart.sh`, `--no-seed`, seeding via `scripts/seed-demo.py`, `.env` `PERSISTORA_ADMIN_TOKEN` | `scripts/quickstart.sh:13-14, 28, 90-93` |
| Seeded agents, roles, memories, visibility, private note text | `scripts/seed-demo.py:46-84` |
| `PERSISTORA_EMBEDDING_PROVIDER` override in Compose; default `none` in the server | `docker-compose.yml:64`; `crates/persistora-server/src/config.rs:95-101` |
| `docker compose restart persistora` (service name) | `docker-compose.yml:44` |
| Global `--url`/`PERSISTORA_URL`, `PERSISTORA_API_KEY`, `PERSISTORA_ADMIN_TOKEN` | `crates/persistora-cli/src/main.rs:19-42` |
| `persistora health` | `main.rs:50, 684-694` |
| `admin create-tenant --name` → `.api_key` | `main.rs:374-381`; `crates/persistora-core/src/api.rs:34-39`; `scripts/e2e.sh:55` |
| `agent create --name --role writer\|reader` → `.api_key` | `main.rs:389-398`; `api.rs:54-57`; `crates/persistora-core/src/model.rs:119-128` |
| `memory add CONTENT --type --shared --source --confidence --entity --attribute --value` → `.memory.id` | `main.rs:418-447, 352-361`; `api.rs:236-238` |
| `memory conflicts --entity --attribute --value --confidence` → `.conflicts[]` with `conflict_type`, `basis`, `recommended_resolution` | `main.rs:475-487`; `api.rs:985-1007` |
| `memory search QUERY --limit` → `.results[].memory`, `.score` | `main.rs:549-562`; `api.rs:851-906` |
| `context QUERY --entity --max-tokens --text` → `conflicts` | `main.rs:80-95, 1026-1050`; `api.rs:1381-1392` |
| `memory supersede ID --by --reason` → `status`, `superseded_by` | `main.rs:489-497`; `api.rs:1101-1106` |
| `memory get ID --as-of` → `version`, `valid_to` | `main.rs:521-525`; `model.rs:359-397` |
| `memory history ID` → `.versions[].version`, `.change_kind` | `main.rs:564-570`; `api.rs:431-434`; `model.rs:402-414` |
| `query SQL -p VALUE`; `memory_versions` and `audit_events` columns | `main.rs:69-78`; `docs/SQL.md` tables |
| `events` (one JSON object per line: `event_type`, `memory_id`, `version`) | `main.rs:98-114, 1051-1080`; `api.rs:1493-1505`; `docs/EVENTS.md` |
| `snapshot create --name --entity --shared` → `.id`; `snapshot diff ID` → `.entries` | `main.rs:237-291`; `scripts/e2e.sh:83-85` |
| `branch create --snapshot --name` → `.id`; `branch add ID --type --content --shared`; `branch compare ID` → `.entries[].state/.change_id/.token`; `branch merge ID --item CHANGE:TOKEN --reason` | `main.rs:137-225`; `api.rs:2195-2220`; `scripts/e2e.sh:88-96` |
| `lifecycle create-policy -` (stdin), `preview`, `apply --from-preview FILE` (dry run without `--execute`) → `dry_run`, `would_apply` | `main.rs:295-328, 1298-1366`; `api.rs:1580-1620, 1747-1754` |
| Policy JSON (`lower_importance`, `importance_factor`, `unchanged_for_hours: 0`, `superseded: true`) | `api.rs:1580-1625`; same shape as `studio/e2e/lifecycle.spec.ts` |
| Error output `API error <status> <code>: <message>` | `crates/persistora-client/src/lib.rs:18`; `main.rs:666-671` |
| Studio labels (demo A) | `studio/e2e/demo.spec.ts`, `sql.spec.ts`, `events.spec.ts`, `lifecycle.spec.ts`, `branches.spec.ts`; navigation in `studio/src/App.tsx:28-41` |
| Flagship example and its env | `examples/persistora-agent-platform/agent_platform.py:45, 101-103`; README |

Not verified: the exact rendering of each Studio screen with the **seeded** data (CI uses
its own data). Demo B's sequence is verified by `scripts/demo-cli.sh` in CI (above). The reader's `memory add` is refused with
`403 forbidden` ("the reader role cannot create memories",
`crates/persistora-storage/src/memories.rs:174`, mapped in
`crates/persistora-server/src/error.rs:84`).
