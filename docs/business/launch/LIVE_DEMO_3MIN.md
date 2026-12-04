# Three-minute live demo: Studio + CLI (track C)

Status: draft for `v0.3.0-alpha.1`, 2026-12-02. For the maintainer and anyone presenting.

This extends the two tracks in [DEMO_SCRIPT.md](../DEMO_SCRIPT.md) and does not replace
them:

| Track | What it is | Verification |
|---|---|---|
| A. Studio | The 11-step flow of [DEMO.md](../../DEMO.md) | Same flow as the Playwright test `studio/e2e/demo.spec.ts`, run in CI |
| B. Terminal | CLI only, on a new entity (`customer:globex`) | Commands checked against the CLI source; the sequence is **not** run in CI |
| **C. Studio + CLI (this page)** | Track A's Studio beats on the seeded Acme data, plus one CLI beat that shows a **403** for a writer who may read but not modify | Studio beats: same UI labels as the CI test. CLI beat: **not** run in CI. Rehearse both on the build you will show |

Use track C when the audience includes both developers and operators and you can share
a browser and a terminal side by side. All rules of [DEMO_SCRIPT.md](../DEMO_SCRIPT.md)
apply: synthetic data only, never show a key, say it if something fails, close on
the status.

## Setup (15 minutes before, off screen)

1. Start the stack and seed it:

   ```bash
   bash scripts/quickstart.sh
   ```

   The seed creates a tenant `demo-<timestamp>`, agents `support-agent` and
   `billing-agent` (writers) and `auditor` (reader), plus five memories, including the
   conflicting Acme billing-plan statements. It prints four keys **once**.
2. Put the four keys into your password manager. Do not paste them anywhere visible.
3. Browser window 1: http://127.0.0.1:3000, signed in with the **admin** key
   (field "Agent API key", button "Sign in"). Zoom to 125%.
4. Browser window 2 (private window): http://127.0.0.1:3000, signed in with the
   **auditor** key. Leave it on "Memory Explorer".
5. Terminal: define the `cvx` helper from DEMO_SCRIPT.md track B (setup block), then
   load the two seeded memory ids **off screen**:

   ```bash
   cvx billing memory conflicts --entity customer:acme --attribute billing_plan \
     --value annual --confidence 0.95 > /tmp/acme.json
   MONTHLY=$(jq -r '.conflicts[] | select(.existing_fact.value=="monthly") | .existing_memory_id' /tmp/acme.json)
   ANNUAL=$(jq -r '.conflicts[] | select(.existing_fact.value=="annual") | .existing_memory_id' /tmp/acme.json)
   echo "$MONTHLY $ANNUAL"   # two UUIDs; if either is empty, re-seed (see Fallbacks)
   ```

   Increase the terminal font size. Clear the screen.
6. Rehearse once end to end, then re-seed (`python3 scripts/seed-demo.py` with
   `PERSISTORA_URL` and `PERSISTORA_ADMIN_TOKEN` set, as in `scripts/quickstart.sh`) so the
   conflict is unresolved again. Re-load the keys and ids from the new output.

## The script (3:00)

| Time | Screen | Say | Do (exact labels) |
|---|---|---|---|
| 0:00 | Studio: **Dashboard** | "Persistora is open-source, governed memory infrastructure for AI agents. Every agent has its own key. This console sees exactly what my key may read." | Point at the live counts. |
| 0:15 | Studio: **Memory Explorer** | "Our support agent heard that Acme is on the monthly plan. Weeks later the billing agent saw a signed renewal: annual. Both are structured facts, with source and confidence." | Click "Memory Explorer" in the main navigation. Point at "monthly billing plan" and "annual billing plan". |
| 0:35 | Studio: **Context Playground** | "An agent asks the obvious question. Persistora does not pick one: it flags the conflict." | Click "Context Playground". Query: `Which billing plan is Acme on?`. "Fact entity (optional)": `customer:acme`. Click "Compile context". Point at "Unresolved conflicts in this context". |
| 0:55 | Terminal | "Can the billing agent just overwrite the support agent's memory? It can read it, but not modify it." | `cvx billing memory supersede "$MONTHLY" --by "$ANNUAL"` → `API error 403 forbidden` |
| 1:10 | Studio: **Conflict Resolution** | "The assessment is deterministic: same entity and attribute, different values, overlapping validity, newer and at least as confident. No model decides." | Click "Conflict Resolution". Open the `billing_plan` group. Read "contradiction" and "Supersede the existing statement". |
| 1:30 | Studio: confirmation dialog | "Resolution needs modify rights. It is one transaction, and nothing is deleted." | Click the button "Supersede …xxxxxxxx with …yyyyyyyy". The dialog says "Nothing is deleted". Click "Supersede". |
| 1:45 | Studio: memory **Timeline** | "Now time works. Monthly was true until the renewal; annual is true now. And we can still read what we knew before." | Memory Explorer → click "annual billing plan" → "Timeline": the valid-at answer is annual. Then Memory Explorer → "monthly billing plan" → "Timeline" → click the first entry in the transaction timeline: the as-of result shows "version 1". |
| 2:10 | Studio: **Context Playground** | "Same question: only the current answer, inside the token budget." | Same query and entity, "Compile context". No conflict warning. |
| 2:25 | Studio: memory **Graph** | "The supersession is a typed, append-only relationship." | Memory Explorer → "annual billing plan" → "Graph". Point at `supersedes`. |
| 2:35 | Studio: **Security & Audit**, then window 2 | "Every change is audited, without content. And isolation is the server's job: the auditor cannot even learn that the support agent's private note exists." | "Action": `memory.supersede`, click "Filter". Switch to window 2, reload "Memory Explorer": no "CFO prefers phone calls". |
| 2:55 | — | "PostgreSQL underneath, Apache-2.0, works offline. It is an alpha; this page lists exactly what is tested." | Show `docs/DEVELOPMENT_STATUS.md`. |

Notes:

- **The graph differs from the CI screenshot.** The seed also links the annual statement
  to the billing-contact memory (`related_to`), so the seeded graph shows two related
  memories. The CI test creates its own data and shows one.
- **Why the CLI beat returns 403, not 404.** Acme's monthly statement is tenant-visible,
  so the billing agent may read it; it may not modify another agent's memory
  ([AGENTS.md](../../../AGENTS.md) invariant 6). A private memory would return 404.
- **`cvx` passes keys through the environment**, never as arguments, so they do not
  appear in the process list or shell history.

## Fallbacks

Say what failed, show the error (Studio shows the error code and request id; the CLI
prints `API error <status> <code>`), then continue with the fallback. Never pretend an
operation succeeded.

| Failure | Fallback |
|---|---|
| The stack does not start (`scripts/quickstart.sh` prints "API not ready" or "Studio not ready") | Switch to the screenshots: [DEMO.md](../../DEMO.md#screenshots) (taken by CI) or deck slides 4–6. Narrate the same beats |
| Studio locks (idle timeout, or the key was rejected) | Sign in again with the admin key from the password manager, off screen. Studio never stores the key, so this is expected behaviour: say so |
| The conflict was already resolved (rehearsal not reset) | Re-seed off screen (setup step 6): a new tenant with a fresh conflict, new keys and ids. Takes seconds |
| `$MONTHLY` or `$ANNUAL` is empty | Skip the CLI beat and say "a writer that can read but not modify another agent's memory gets 403; that is covered by DB tests in CI". Continue in Studio |
| The CLI beat returns something other than 403 | Show it as it is. Do not retry on stage. Continue in Studio and note it for an issue afterwards |
| Context does not show "Unresolved conflicts" | Check the entity is exactly `customer:acme`. If it still does not, go straight to Conflict Resolution |
| Network or projector problems | Use the deck only. It is built from the same CI screenshots |

## After the demo

- Do not leave the seeded keys in the terminal scrollback: `clear`, close the window.
- `docker compose down -v` removes the demo database if you do not need it.
- Anything that misbehaved goes into a GitHub issue with synthetic data and no keys
  (template: `.github/ISSUE_TEMPLATE/bug_report.yml`).
