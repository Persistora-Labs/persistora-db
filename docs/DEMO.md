# Demo: AI agents that remember correctly

Persistora DB `v0.4.0-alpha.1` (proposed first public alpha; not tagged, nothing
published; alpha, not production-ready).

Two agents learn contradictory facts about a customer. Persistora does not guess: it flags
the conflict, an operator resolves it in Studio, history is kept, and every later
answer, timeline, context and graph reflects the resolution. Private memories stay
private throughout.

Everything below is real: the steps are the automated Playwright test
`studio/e2e/demo.spec.ts`, run in CI against the real Studio container and a real server
(`live clients` job), which saves a screenshot of every step (artifact `studio-e2e`).
The screenshots in `docs/images/studio/` are genuine Persistora Studio captures from that
CI run; none is mocked or edited. All data is synthetic.

## Run it yourself

```bash
bash scripts/quickstart.sh      # PostgreSQL + Persistora + Studio, then seeds this scenario
```

Open http://127.0.0.1:3000 and sign in with the **admin** key the seed printed. The seed
creates steps 2–3 for you (the conflicting statements); continue from step 4. To replay
the whole automated run, see "Tests" in `docs/STUDIO.md`.

## The 11 steps

| # | What happens | Where | Checked by the test |
|---|---|---|---|
| 1 | The operator signs in with an admin agent key; the dashboard shows live counts. | Dashboard | counts visible |
| 2 | The **support agent** records "Acme is on the monthly billing plan" (fact `customer:acme` · `billing_plan` = `monthly`, tenant-visible) and a **private** note. | API (as an agent framework would), Memory Explorer | memory listed |
| 3 | Later the **billing agent** records "Acme switched to the annual plan" (`billing_plan` = `annual`). | API, Memory Explorer | memory listed |
| 4 | Before anyone resolves anything, compiled context for "Which billing plan is Acme on?" **flags the conflict** instead of picking one. | Context Playground | "Unresolved conflicts" shown |
| 5 | Conflict Resolution groups the two statements and shows the deterministic assessment: `contradiction`, recommendation "Supersede the existing statement", with the rule that fired. | Conflict Resolution | assessment text |
| 6 | The operator confirms: supersede monthly with annual. One transaction: the old memory's validity ends where the new one's begins, a new version is written, a `supersedes` edge and an audit event are recorded. Nothing is deleted. | Conflict Resolution (confirmation dialog) | API: old `valid_to` = new `valid_from`, version 2 |
| 7 | The fact timeline shows monthly, then annual; "what is true now?" answers **annual**. | Temporal Intelligence | answer = annual |
| 8 | History is append-only: reading the old memory **as of** its first version still shows "monthly", version 1. | Temporal Intelligence | as-of result |
| 9 | Compiled context now contains only the current plan, within the token budget, with no conflict warning. | Context Playground | no "monthly", no conflict |
| 10 | The graph shows the `supersedes` relationship. | Memory Graph | 1 related memory, `supersedes` |
| 11 | Audit lists `memory.supersede`. A **reader** agent opening the private note's URL gets "Not found, or not readable" (404, not 403), and the note never appears in its list. | Security & Audit, Memory Explorer | audit row; 404; list |

## Screenshots

| | |
|---|---|
| ![1 Dashboard](images/studio/01-dashboard.png) | ![4 Context flags the conflict](images/studio/04-context-flags-conflict.png) |
| ![5 Conflict assessment](images/studio/05-conflict-assessment.png) | ![6 Confirm supersession](images/studio/06-confirm-supersede.png) |
| ![7 Fact timeline](images/studio/07-fact-timeline.png) | ![8 Read as of version 1](images/studio/08-read-as-of.png) |
| ![9 Context, current only](images/studio/09-context-current-only.png) | ![10 Memory graph](images/studio/10-memory-graph.png) |
| ![11a Audit](images/studio/11a-audit.png) | ![11b Reader isolation](images/studio/11b-reader-isolation.png) |

**Experimental in `v0.4.0-alpha.1`: writable memory branches.** Not one of the 11 steps:
`12-branch-compare.png` comes from the Playwright test `studio/e2e/branches.spec.ts` in
the same CI job. A branch of a snapshot holds an override and an added memory; "Compare
with memory" shows the three-way comparison, and only the approved, still-valid changes
are merged, in one explicit, token-checked transaction
([BRANCHES.md](BRANCHES.md)).

![12 Branch comparison (experimental)](images/studio/12-branch-compare.png)

A three-minute script with exact clicks, plus an offline CLI fallback that needs no
browser and no AI service, is in
[business/launch/LIVE_DEMO_3MIN.md](business/launch/LIVE_DEMO_3MIN.md).

## What this demonstrates, and what it does not

- Conflicts are decided by structured facts and explicit rules, not by vector similarity
  or a model's opinion; resolution needs an authorized operator (or agent with modify
  rights) and is never automatic.
- Bitemporal history: valid time ("when was it true") and transaction time ("what did we
  know when") are both queryable after the change.
- Isolation is enforced by the server for every request; Studio cannot show more than
  the signed-in key may read.
- It does not demonstrate scale, high availability or semantic (model-based) embeddings:
  the demo uses the offline `hash` embedding provider. See `docs/BENCHMARKS.md` for
  measured numbers and their limits.
