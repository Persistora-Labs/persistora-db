# Design-partner onboarding guide

Status: **draft**, 2026-12-02 (re-checked 2026-12-04). This is the partner-facing companion to the internal
proposal [DESIGN_PARTNER_PROGRAM.md](../DESIGN_PARTNER_PROGRAM.md).

> - **The program is not open yet.** There are no design partners today. Opening the
>   program, and any agreement with a partner, needs the maintainer's approval.
> - Nothing in this guide is a contract, a service-level commitment or a promise of
>   future pricing.

## 1. What this is

Persistora DB, from Persistora Labs, is open-source (Apache-2.0), governed memory
infrastructure for autonomous AI agents, running on PostgreSQL ≥15 + pgvector. The
proposed first public alpha is **`v0.4.0-alpha.1`**; it awaits the maintainer's approval
and is **not tagged or published yet**. It is **not production-ready** and has had no
external security audit. Six features in it are **experimental** (their APIs and storage
may change without deprecation): the SQL query interface, transactional event streams,
lifecycle policies, memory snapshots, writable memory branches and OIDC authentication.
Evaluate them, but do not build production workflows on them. We are looking for a small number of teams that run, or plan to
run, several AI agents sharing facts that change over time, and that will tell us
honestly what works and what blocks them.

## 2. Is it a fit?

| Good fit | Probably not yet |
|---|---|
| Several agents share changing facts about the same entities (customers, tickets, accounts) | A single agent that only needs chat-history recall |
| You self-host by policy and already run PostgreSQL | You need a managed service |
| Someone owns agent-data governance (who may see what, what changed, when) | You need a production SLA now |
| You can describe facts as entity / attribute / value, or are willing to | Your main need is large-scale vector search, or extraction from raw conversations with no structuring step |

## 3. What you get

- Direct access to the maintainers for the duration of the program (channel agreed at
  the intro call).
- Influence on the roadmap: issues are prioritized by how badly they block you.
- Help integrating Persistora with your agent framework (SDKs, MCP); generic fixes go
  upstream into the open-source repository.
- Security fixes on the **same terms as everyone else** ([SECURITY.md](../../../SECURITY.md));
  there is no private early access.
- Everything stays Apache-2.0. There are **no payments in either direction** during the
  program.

## 4. What we ask

- Run Persistora **on your own infrastructure** against **synthetic or anonymized** data.
- Three structured conversations (weeks 0, 4 and 7) and honest written feedback,
  including what you dislike.
- Permission to turn generic findings into public GitHub issues, with no identifying
  details. We never name you as a partner, user or customer without your **written
  consent**.
- Report security issues privately, as described in [SECURITY.md](../../../SECURITY.md).

## 5. Timeline (8 weeks, proposed)

| Week | Step | You will have |
|---|---|---|
| 0 | Intro call: your agents, data and governance needs | A go / no-go on fit |
| 1 | Quickstart on your machine; 3-minute demo walk-through | A running instance; quickstart issues filed |
| 2–3 | Integrate one of your agents (Python or TypeScript SDK, REST, or MCP) | Integration notes; fixes upstream |
| 4 | Interview 1: which of conflicts, history or access control matters most | — |
| 5–6 | Describe your workload's shape (counts and distributions only) | Optionally a synthetic reproduction in `benchmarks/` |
| 7 | Interview 2: blockers, operational help you would or would not pay for | Ranked blockers |
| 8 | Wrap-up: continue, pause or stop | A written decision and reasons |

## 6. Getting started (week 1)

1. Read [QUICKSTART.md](../../QUICKSTART.md) and run `bash scripts/quickstart.sh`
   (Docker Compose; PostgreSQL + Persistora + Studio with a seeded demo).
2. Follow [DEMO.md](../../DEMO.md) in Studio at http://127.0.0.1:3000.
3. Create one agent per real agent you have (`persistora agent create --name … --role writer`)
   so each gets its own key and permissions. Never share one key between agents.
4. Pick an integration path: [INTEGRATIONS.md](../../INTEGRATIONS.md) (MCP, Python,
   TypeScript, OpenAI-compatible embeddings, LangGraph recipe). Note that the LangGraph
   and Ollama recipes are **not** CI-tested yet.
5. For Kubernetes, use the Helm chart ([deployment/KUBERNETES.md](../../deployment/KUBERNETES.md)).
   Until `v0.4.0-alpha.1` is tagged and published, build the image yourself and install
   the chart from the repository. After publication the chart is
   `oci://ghcr.io/persistora-labs/charts/persistora-db --version 0.4.0-alpha.1` and the
   SDKs are `pip install persistora==0.4.0a1` and `npm install @persistora-labs/sdk@next`
   (`0.4.0-alpha.1`); none of these exist yet.

## 7. Security and data handling

- **We never receive your data.** You run Persistora yourself. We do not ask for, and
  will not accept, memories, keys, database dumps or production logs.
- **No telemetry.** Persistora, Studio and the SDKs send nothing to the maintainers.
- **Bug reports use synthetic reproductions.** Issues and messages must never contain
  API keys, tokens, real memory content or personal data. Redact request ids only if
  they could identify you; they contain no content.
- **Workload shapes** are recorded as counts and distributions only (for example,
  number of agents, entities per agent, share of private memories, fact changes per
  day), never as values.
- **Security issues** go through GitHub private vulnerability reporting
  ([SECURITY.md](../../../SECURITY.md)), never public issues. Responses are best-effort;
  there is no SLA.
- **Alpha caveats that matter for data:** no external security audit; the audit log is
  not tamper-evident against the database owner or a superuser; backups use a dedicated
  read-only role ([operations/BACKUP_RESTORE.md](../../operations/BACKUP_RESTORE.md)).
  Do not put regulated production data into an alpha.

## 8. Exit

You can leave at any time, for any reason, with no obligation.

- **Your data is already yours:** it lives only in your PostgreSQL. To remove it,
  remove the whole deployment and its database (`docker compose down -v`, or
  uninstall the chart and drop the database).
- **Your feedback:** interview notes are kept under an internal code, not your name.
  Ask, and we delete them. Public issues you filed stay public unless you ask us to
  edit them; we will remove anything identifying.
- **Your code:** integration code you wrote is yours. Generic fixes already merged
  upstream stay Apache-2.0.
- **The software:** Persistora stays Apache-2.0. Leaving the program does not change your
  right to use it.

## 9. Contact

Until the maintainer opens the program and names a contact channel, express interest
through a GitHub issue that says only "design partner interest", with no details about
your organization or data. The maintainer will follow up privately.
