# Cognivex agent platform (flagship example)

Five agents, each with its own key, role and audit trail, share one governed memory to
handle a customer escalation. Every decision is a deterministic rule, so the whole run
works offline with no model, and CI checks that every outcome is exactly as expected.
All data is **synthetic** (`data/`). "Tessellate Robotics" and "Lumenfield Cloud" are invented.

```text
              CRM records + support-call transcript (data/)
                                   │
                    ┌──────────────▼──────────────┐
                    │ intake (writer)             │ atomic batch, turn segments
                    └──────────────┬──────────────┘
                                   │
                    ┌──────────────▼──────────────┐
                    │ researcher (writer)         │ segment context → rule extraction →
                    │                             │ conflict check → store / skip / review,
                    └──────────────┬──────────────┘ derived_from the transcript
                                   │
   ┌───────────────────────────────▼────────────────────────────────┐
   │                    Cognivex (one tenant)                       │
   │ versions · facts · relations · snapshots · change feed · audit │
   └───────▲───────────────────────▲─────────────────────▲──────────┘
           │                       │                     │
┌──────────┴──────────┐ ┌──────────┴──────────┐ ┌────────┴────────────┐
│ planner (writer)    │ │ steward (admin)     │ │ auditor (reader)    │
│ snapshot → plan →   │ │ explicit decisions: │ │ change feed, SQL    │
│ replay, diff, plan  │ │ supersede, link     │ │ report, refused     │
│ again               │ │ duplicates,         │ │ writes              │
│                     │ │ lifecycle dry run   │ │                     │
└─────────────────────┘ └─────────────────────┘ └─────────────────────┘
```

## Run it

```bash
bash scripts/quickstart.sh --no-seed        # or any running server (hash or none embeddings)
COGNIVEX_URL=http://127.0.0.1:8080 \
COGNIVEX_ADMIN_TOKEN="$(sed -n 's/^COGNIVEX_ADMIN_TOKEN=//p' .env)" \
  python3 examples/cognivex-agent-platform/agent_platform.py --report /tmp/platform-report.json

python3 -m unittest discover -s examples/cognivex-agent-platform -v   # offline, no server
```

It creates its own tenant (the operator token is used once, for that), prints each
agent's steps, then prints a report with no ids or timestamps. The report must equal
`EXPECTED` in `agent_platform.py`; otherwise the script exits with status 1. The
`live clients` CI job runs it against a real server, and the offline tests run in
the same job.

## What each agent shows

| Agent | Role | Cognivex capabilities | Checked outcome |
|---|---|---|---|
| intake | writer | `POST /v1/memories/batch` (atomic), `segmentation: turn`, `GET …/segments` | 3 records committed together; the transcript is split into turns |
| researcher | writer | segment-level context (`granularity: segment`), `POST /v1/memories/conflicts`, `derived_from` relations | `data_region` contradicts **another agent's** record, so it is stored and left for review, never overwritten. `plan_tier` is a duplicate and is skipped. `renewal_owner` is new and stored. Each stored fact cites the transcript |
| planner | writer | snapshots: create (tenant-visible, entity filter), context from the snapshot, diff; a branch of the snapshot: add, search, compare, merge | The plan from the snapshot is `HOLD` (unresolved conflict). Replaying the snapshot after the fix gives the **same** plan. The diff shows the resolved record as `changed`. The live plan routes to the EU queue. A what-if escalation note added in a branch is found by branch search but not by authoritative search; the comparison shows one `ready` change; merging that one approved token makes it live, then the branch is deleted |
| steward | admin | consolidation proposals → explicit `duplicate_of`, supersede after a conflict review, lifecycle preview + **dry-run** apply, audit | 1 duplicate group is linked and none remain. 1 conflict is resolved by an authorized supersede. 1 lifecycle recommendation is not applied, because applying is left to a human. The audit trail has the actions and no content |
| auditor | reader | change feed, SQL subset over `memories` and `memory_versions`, snapshot read | It sees the relation events but not the planner's private note. SQL shows one current region and two versions of the old record. A write gets 403. Reading the private note gets 404. The tenant snapshot is readable, but its `captured_count` is hidden from non-creators |

## Why it is built this way

- **Decisions live in `brains.py`**, pure functions with offline unit tests. To put
  a model in the loop, replace one function, for example `extract_facts`. Its output
  is then an untrusted proposal, and it still goes through the conflict check, the
  caller's rights and the audit (AGENTS.md invariants 18, 21 and 22).
- **No agent rewrites another's memory.** The researcher defers to the steward, and
  the steward's supersede is an explicit, versioned, audited call.
- **Snapshots make plans reproducible.** The planner can always show what it planned
  from, and the diff explains what changed since.
- **Nothing acts on its own.** Lifecycle is previewed and dry-run only, and
  consolidation only proposes.

## Limitations

- The reasoning is rule-based on purpose. It is not a benchmark of agent quality.
- The script runs the five agents in one process, one after another, so it shows the
  data flow and governance, not concurrency. Concurrency is covered by the DB tests.
- The change feed is read by polling, with a 30 s deadline.
