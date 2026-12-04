# Demo script: "AI agents that remember correctly" (3 minutes)

**Persistora DB: open-source, governed memory infrastructure for autonomous AI agents.**

For Persistora DB `v0.4.0-alpha.1` (proposed first public alpha; not tagged, nothing
published). Both tracks below cover the core alpha scope only. The launch script
[launch/LIVE_DEMO_3MIN.md](launch/LIVE_DEMO_3MIN.md) extends them with the
**experimental** features (SQL, events, snapshots, branches, lifecycle), persistence
after a restart, and an offline CLI fallback with `embedding_provider=none`.

There are two tracks. Pick one per audience:

| Track | Audience | Verification status |
|---|---|---|
| **A. Studio** (browser) | Operators, platform and security teams, mixed rooms | The same flow is the Playwright test `studio/e2e/demo.spec.ts`, run in CI against the real Studio container ([DEMO.md](../DEMO.md)). What you show is what is tested. |
| **B. Terminal** (CLI) | Developers and agent-framework authors | Every command and flag was checked against `crates/persistora-cli/src/main.rs` and parses with the built CLI. **The sequence itself is not run in CI.** Rehearse it on the same build before showing it. |

Rules for both tracks:

- **All data is synthetic.** Never demo with real customer data.
- **Never show an API key on screen.** Keys are printed once by the seed. Load them into shell variables (track B) or a password manager (track A) before you share your screen.
- **If something fails live, say so.** Show the error: Studio shows the server's error code and request id, and the CLI prints `API error <status> <code>`. Never pretend an operation succeeded.
- **Close on the status.** It is an alpha. Point at [DEVELOPMENT_STATUS.md](../DEVELOPMENT_STATUS.md) for exactly what is tested, and make no performance claims ([BENCHMARKS.md](../BENCHMARKS.md) has only shared-runner CI runs, several unfavorable to Persistora).

---

## Track A: Studio (CI-tested flow)

**Setup before the call.**
1. Run `bash scripts/quickstart.sh`.
2. Open Studio at http://127.0.0.1:3000, signed in with the seeded **admin** key.
3. Have a second browser window ready for the **auditor** key.

Use the theme the audience prefers.

| Time | Screen | Say | Do |
|---|---|---|---|
| 0:00 | Dashboard | "Persistora is open-source, governed memory infrastructure for autonomous AI agents. Every agent has its own key, and this console sees exactly what my key may read." | Point at live memories, facts, agents, audit outcomes. |
| 0:20 | Memory Explorer | "Our support agent heard on a call that Acme is on the monthly plan. Weeks later, the billing agent saw a signed renewal: annual. Both are stored as structured facts, with who said it and how confident they were." | Open both memories; show the fact, source, confidence. |
| 0:45 | Context Playground | "Ask the question an agent would ask. Persistora doesn't pick one for you: it flags the conflict." | Query "Which billing plan is Acme on?", entity `customer:acme`, Compile. Point at "Unresolved conflicts". |
| 1:05 | Conflict Resolution | "The assessment is deterministic. Same entity and attribute, different values, overlapping validity, and the new statement is later and at least as confident. So it recommends superseding, and says why. No model decides this." | Open the `billing_plan` group, read the explanation. |
| 1:25 | (confirm dialog) | "Resolution needs someone with the right to change that memory. It is one transaction, and nothing is deleted." | Supersede → Confirm. |
| 1:40 | Temporal Intelligence | "Now time works. Monthly was true until the renewal; annual is true now. And we can still read exactly what we knew before." | Fact timeline; click version 1 in the transaction timeline to read as-of. |
| 2:05 | Context Playground | "The same question now gets only the current answer, inside the token budget." | Compile again. |
| 2:20 | Memory Graph | "The supersession is a typed, append-only relationship." | Show `supersedes`. |
| 2:35 | Security & Audit, then the auditor window | "Every change is audited, without content. And isolation is the server's job, not the UI's: the auditor cannot even learn that the support agent's private note exists." | Filter `memory.supersede`; in the auditor window, the note is absent from the list. |
| 2:55 | — | "PostgreSQL underneath, Apache-2.0, works offline. It is an alpha, and this page lists exactly what is tested." | Link `docs/DEVELOPMENT_STATUS.md`. |

---

## Track B: Terminal (CLI)

**Setup before the call (off screen).**

```bash
bash scripts/quickstart.sh                    # starts the stack and prints four agent keys once
cargo build --release -p persistora-cli         # or use the `persistora` binary from the image
export PATH="$PWD/target/release:$PATH" PERSISTORA_URL=http://127.0.0.1:8080

# Paste each printed key at its prompt; nothing is echoed or stored in history.
read -rsp 'admin key: ' ADMIN_KEY; echo; read -rsp 'support-agent key: ' SUPPORT_KEY; echo
read -rsp 'billing-agent key: ' BILLING_KEY; echo; read -rsp 'auditor key: ' AUDITOR_KEY; echo

# Run a command as one of the seeded agents, e.g. `cvx support memory ...`
cvx() {
  local k
  case $1 in
    admin) k=$ADMIN_KEY ;; support) k=$SUPPORT_KEY ;;
    billing) k=$BILLING_KEY ;; auditor) k=$AUDITOR_KEY ;;
    *) echo "unknown agent: $1" >&2; return 2 ;;
  esac
  shift; PERSISTORA_API_KEY="$k" persistora "$@"
}
```

The beats below need `jq` only to keep the output short.

The demo uses a new entity, `customer:globex`, created live. That way the audience sees
every id appear, and the seeded Acme conflict stays untouched for track A.

| Time | Say | Type |
|---|---|---|
| 0:00 | "Persistora is open-source, governed memory infrastructure for agents: a service on PostgreSQL. Each of these agents has its own key and role." | `persistora health` |
| 0:15 | "The support agent records a structured fact, shared with the tenant." | `MONTHLY=$(cvx support memory add "Globex is on the monthly billing plan (onboarding call)." --shared --source support-call --confidence 0.9 --entity customer:globex --attribute billing_plan --value monthly \| jq -r .memory.id)` |
| 0:35 | "Weeks later the billing agent sees a signed renewal. Before writing, it asks: does this conflict with anything I can read? No model is called." | `cvx billing memory conflicts --entity customer:globex --attribute billing_plan --value annual --confidence 0.95 \| jq '.conflicts[] \| {conflict_type, recommended_resolution, basis, explanation}'` |
| 0:55 | "It stores its statement anyway. Both are now on record." | `ANNUAL=$(cvx billing memory add "Globex switched to the annual billing plan (signed renewal)." --shared --source billing-system --confidence 0.95 --entity customer:globex --attribute billing_plan --value annual \| jq -r .memory.id)` |
| 1:05 | "An agent asking for context gets both statements flagged as a conflict, not a coin flip." | `cvx billing context "Which billing plan is Globex on?" --entity customer:globex --max-tokens 200 \| jq '{context, conflicts}'` |
| 1:20 | "Can the billing agent just overwrite the support agent's memory? No. It may read it but not modify it, so the server returns 403." | `cvx billing memory supersede $MONTHLY --by $ANNUAL` → `API error 403 forbidden` |
| 1:35 | "An admin resolves it. One transaction: the old statement's validity ends, a version row, a `supersedes` edge and an audit event are written. Nothing is deleted." | `T0=$(date -u +%Y-%m-%dT%H:%M:%SZ); cvx admin memory supersede $MONTHLY --by $ANNUAL --reason "signed renewal" \| jq '{status, superseded_by}'` |
| 1:55 | "Same question, current answer, no conflict." | `cvx billing context "Which billing plan is Globex on?" --entity customer:globex --max-tokens 200 --text` |
| 2:05 | "History is kept. Here is the support memory as we knew it before the resolution: version 1, still open-ended." | `cvx admin memory get $MONTHLY --as-of $T0 \| jq '{version, content, valid_to}'` then `cvx admin memory history $MONTHLY \| jq '.versions[] \| {version, change_kind, change_reason}'` |
| 2:25 | "Isolation: the support agent writes a private note. The read-only auditor can't read it, and gets 404 rather than 403, so it can't even learn the note exists." | `PRIVATE=$(cvx support memory add --type episodic "Private: Globex's CFO prefers calls on Fridays." \| jq -r .memory.id); cvx auditor memory get $PRIVATE` → `API error 404 not_found` |
| 2:40 | "And the audit trail: who did what, with ids and outcomes, never content." | `curl -s -H @<(printf 'Authorization: Bearer %s\n' "$ADMIN_KEY") "$PERSISTORA_URL/v1/audit?action=memory.supersede&limit=1" \| jq '.events[0] \| {action, outcome, agent_id, resource_id}'` |
| 2:55 | "PostgreSQL underneath, Apache-2.0, works offline. It is an alpha, and `docs/DEVELOPMENT_STATUS.md` lists exactly what is tested." | — |

Notes for track B:

- **Three minutes leaves no time to type.** Keep the commands in a local file and paste them one beat at a time.

- **Default visibility is private.** That is why the private note at 2:25 needs no flag and the shared facts use `--shared`.
- **Why the conflict check recommends superseding.** The proposal has no `valid_from`, so it starts now, which is later than the stored statement; and 0.95 ≥ 0.9 in confidence. That gives `supersede_existing` ([MEMORY_INTELLIGENCE.md](../MEMORY_INTELLIGENCE.md) §2). The JSON also contains a `duplicate` entry only if you run the check *after* storing the annual statement, so keep the order shown.
- **The audit call uses `curl`** because the CLI has no audit command. The endpoint is `GET /v1/audit` ([api/README.md](../api/README.md)).
- **Do not pass keys as command-line arguments**: they would show in the process list and shell history. The `cvx` helper passes them through the environment, and the `curl` call reads its header from a process substitution (`-H @file`, curl 7.55 or later).

## Related

- [DEMO.md](../DEMO.md): the 11-step scenario and its CI screenshots.
- [PITCH_DECK.md](PITCH_DECK.md): slide 5 links here.
- [COMPETITIVE_POSITIONING.md](COMPETITIVE_POSITIONING.md): what to say if asked "how is this different from Mem0 or Zep?".
