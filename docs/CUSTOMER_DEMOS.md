# Customer demonstrations

Five self-checking programs, one per customer scenario. Each uses only the stdlib Python
SDK, creates its own tenant(s) and agents, runs fully offline (server embedding
provider `hash` or `none`), uses **synthetic data only**, prints a narrated transcript
and **exits non-zero at the first claim that does not hold**.

| Scenario | Program | Expected output |
|---|---|---|
| AI customer support | [`examples/use-cases/customer_support.py`](../examples/use-cases/customer_support.py) | [`expected/customer_support.txt`](../examples/use-cases/expected/customer_support.txt) |
| AI DevOps / SRE | [`examples/use-cases/devops_sre.py`](../examples/use-cases/devops_sre.py) | [`expected/devops_sre.txt`](../examples/use-cases/expected/devops_sre.txt) |
| AI cybersecurity | [`examples/use-cases/cybersecurity_ir.py`](../examples/use-cases/cybersecurity_ir.py) | [`expected/cybersecurity_ir.txt`](../examples/use-cases/expected/cybersecurity_ir.txt) |
| AI coding assistants | [`examples/use-cases/coding_assistant.py`](../examples/use-cases/coding_assistant.py) | [`expected/coding_assistant.txt`](../examples/use-cases/expected/coding_assistant.txt) |
| Enterprise knowledge agents | [`examples/use-cases/enterprise_knowledge.py`](../examples/use-cases/enterprise_knowledge.py) | [`expected/enterprise_knowledge.txt`](../examples/use-cases/expected/enterprise_knowledge.txt) |

**Evidence.** The expected-output files are the step and check lines captured from CI
run [47426174301](https://github.com/Persistora-Labs/persistora-db/actions/runs/47426174301)
(`live clients` job, PostgreSQL 18 + pgvector 0.8.7, `hash` embeddings, 2026-12-04),
where all five passed. Ids, timestamps and dates differ on every run; the check lines do
not. The demos also run in every CI run of this branch.

## Exact commands

```bash
git clone https://github.com/Persistora-Labs/persistora-db && cd persistora-db
bash scripts/quickstart.sh --no-seed           # Docker Compose: PostgreSQL + Persistora + Studio, hash embeddings
export PERSISTORA_URL=http://127.0.0.1:8080
export PERSISTORA_ADMIN_TOKEN="$(sed -n 's/^PERSISTORA_ADMIN_TOKEN=//p' .env | tail -1)"
curl -fsS "$PERSISTORA_URL/ready"

python3 examples/use-cases/customer_support.py
python3 examples/use-cases/devops_sre.py
python3 examples/use-cases/cybersecurity_ir.py
python3 examples/use-cases/coding_assistant.py
python3 examples/use-cases/enterprise_knowledge.py
```

Compare a run with the expected checks (ids and dates removed):

```bash
python3 examples/use-cases/cybersecurity_ir.py | grep -E '^\[[0-9]\]|^    ok:' \
  | sed -E 's/[0-9a-f]{8}-[0-9a-f-]{27}//g' > /tmp/run.txt
grep -E '^\[[0-9]\]|^    ok:' examples/use-cases/expected/cybersecurity_ir.txt \
  | sed -E 's/[0-9a-f]{8}-[0-9a-f-]{27}//g' | diff - /tmp/run.txt && echo "same checks"
```

**Cleanup.** Each run creates fresh tenants and leaves them (history and audit are
append-only by design). To remove everything: `docker compose down -v` (deletes **all**
data of that Compose project). Unset `PERSISTORA_ADMIN_TOKEN` afterwards.

**Tests.** Offline: `python3 -m unittest sdk/python/tests/test_use_case_examples.py`
(imports, argument parsing, synthetic-data marker). Live: CI `live clients` job.

## Architecture of each demo

All demos talk to one Persistora server over `/v1` with **one API key per agent**; the
operator token is used only to create tenants. Arrows are API calls; boxes are agents
(role in brackets).

### 1. AI customer support

```
tenant "synthetic-support"
  support-tier1 [writer] ──facts: contact_channel=email, language=pt-BR──► memories (tenant-visible)
  support-tier2 [writer] ──conflict check (sms vs email)──► contradiction, recommend supersede
                         ──supersede tier1's fact──► 403 (not owner)
  support-tier1          ──supersede email→sms──► version 2 + audit, validity closed
  support-tier2          ──valid_at / as_of / compile_context──► past + current answers
```

Shows: changing customer preferences, conflict detection, owner-only supersession, valid
time vs transaction time, private notes (404), token-bounded context.

### 2. AI DevOps / SRE

```
tenant "synthetic-sre"
  sre-oncall [writer]     ──incidents (episodic, metadata service=…)──► memories
                          ──runbook v1 → v2 (supersede)──► history kept
  platform-agent [writer] ──search / relationships (per-hop authz)──► graph without restricted nodes
                          ──context at 2000 and 160 tokens──► omitted: duplicate / token_budget
```

Shows: incident memory, runbook evolution, `related_to` / `derived_from` with cycle
rejection, restricted procedures, multi-agent collaboration, context budgets.

### 3. AI cybersecurity

```
tenant "synthetic-secops"
  ir-lead [admin] ─────────── policy SLA 14d → 7d; private IR note; approves closure; reads audit
  triage-agent [writer] ───── finding (fact status=open) ──derived_from──► scanner evidence (provenance sha256)
  remediation-agent [writer]─ fact status=remediated ──supersede──► 403 (not owner) → context flags conflict
  contractor-agent [reader] ─ reads shared findings, follows evidence; write → 403; IR note → 404
```

Shows: security findings with evidence provenance, remediation history with human
approval, policy changes answerable by date, controlled access, content-free audit.

### 4. AI coding assistants

```
tenant "synthetic-coding"
  arch-agent [writer] ── ADRs (facts), conventions (procedural), commits (episodic)
                      ── ADR-0003 REST ──supersede──► ADR-0007 gRPC
                      ── snapshot ─► branch ─► override convention ─► compare (token) ─► merge
  ide-alice [writer] ── private preference (404 for others)
  ide-bob [writer]   ── current decisions, valid_at for old commits, context for a task
  review-bot [reader]── branch create → 403
```

Shows: persistent project knowledge, architecture decisions over time, coding
conventions, historical changes, a what-if refactor isolated on a branch until an
explicit, token-checked merge.

### 5. Enterprise knowledge agents

```
company tenant                      HR tenant                           Finance tenant
  wiki-agent [writer]                 hr-assistant-1 [writer]             finance-assistant [writer]
  hr-reader [reader] ◄─ HR holds ─►   hr-assistant-2 [writer]             (snapshot "fy2026-q3-close")
  finance-reader [reader] ◄─ Finance holds this key too ──────────────►
```

Shows: department-level memory as tenants (RLS-enforced), shared company knowledge via
reader keys, private information inside a department, historical queries (snapshot at
quarter close, valid time, version history), context assembled from the keys an
assistant holds. Limitation: Persistora has no group/department visibility inside one
tenant yet (gap E5 in `docs/business/ENTERPRISE_READINESS.md`, PR #48), so departments are tenants.
