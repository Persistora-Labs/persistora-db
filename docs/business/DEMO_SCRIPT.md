# Demo script: "AI agents that remember correctly" (3 minutes)

Setup before the call: `bash scripts/quickstart.sh`, Studio open at
http://127.0.0.1:3000 signed in with the seeded **admin** key, a second browser window
ready for the **auditor** key. Dark or light theme, as the audience prefers. All data is
synthetic. The same flow runs as an automated test in CI (`docs/DEMO.md`), so what you
show is what is tested.

| Time | Screen | Say | Do |
|---|---|---|---|
| 0:00 | Dashboard | "Cognivex is open-source memory infrastructure for autonomous AI agents. Every agent has its own key; this console sees exactly what my key may read." | Point at live memories, facts, agents, audit outcomes. |
| 0:20 | Memory Explorer | "Our support agent heard on a call that Acme is on the monthly plan. Weeks later, the billing agent saw a signed renewal: annual. Both are stored as structured facts, with who said it and how confident they were." | Open both memories; show the fact, source, confidence. |
| 0:45 | Context Playground | "Ask the question an agent would ask. A naive memory returns whichever is most similar. Cognivex refuses to guess: it flags the conflict." | Query "Which billing plan is Acme on?", entity `customer:acme`, Compile. Point at "Unresolved conflicts". |
| 1:05 | Conflict Resolution | "The assessment is deterministic: same entity and attribute, different values, overlapping validity; the new statement is later and at least as confident, so it recommends superseding, and says why. No model decides this." | Open the `billing_plan` group, read the explanation. |
| 1:25 | (confirm dialog) | "Resolution needs someone with the right to change that memory. It is one transaction: nothing is deleted." | Supersede → Confirm. |
| 1:40 | Temporal Intelligence | "Now time works. Monthly was true until the renewal; annual is true now. And we can still read exactly what we knew before." | Fact timeline; click version 1 in the transaction timeline to read as-of. |
| 2:05 | Context Playground | "The same question now gets only the current answer, inside the token budget." | Compile again. |
| 2:20 | Memory Graph | "The supersession is a typed, append-only relationship." | Show `supersedes`. |
| 2:35 | Security & Audit, then the auditor window | "Every change is audited, without content. And isolation is the server's job, not the UI's: the auditor cannot even learn that the support agent's private note exists." | Filter `memory.supersede`; in the auditor window, the note is absent from the list. |
| 2:55 | — | "PostgreSQL underneath, Apache-2.0, works offline. It is alpha: here is exactly what is tested." | Link `docs/DEVELOPMENT_STATUS.md`. |

If something fails live, say so and show the error panel: Studio shows the server's error
code and request id rather than pretending an operation succeeded.
