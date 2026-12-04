# Persistora DB: one page

**Governed memory for AI agents, on PostgreSQL you run.** Apache-2.0. Public alpha
`v0.4.0-alpha.1` (December 2026). Available today: the open-source database (Persistora
Community). Planned, not available: Persistora Enterprise (support and services) and
Persistora Cloud (managed).

## The problem

Agents that remember are a data system. Teams discover the hard way that agent memory
needs the same things as any shared database: who wrote this, who may read it, what was
true last Tuesday, and what happens when two agents disagree.

## What Persistora does

- **Per-agent identity and access.** One key (or OIDC identity) per agent; private or
  tenant-shared memories; tenant isolation by PostgreSQL row-level security *and* explicit
  filters; unreadable means 404.
- **History and audit by construction.** Every change writes a version and a
  content-free audit event in the same transaction; read any memory "as of" a time.
- **Deterministic conflict decisions.** Structured facts are checked by rules, not a model:
  duplicates skipped, own facts superseded, cross-agent contradictions surfaced for a
  human. No AI service is required.
- **Context compilation.** Hybrid search packed into a token budget; memory content is
  always treated as untrusted data.
- **Snapshots and writable branches.** Freeze what agents knew; try a what-if on a branch;
  merge only by explicit, token-checked approval through the audited path.
- **Fits your stack.** MCP server (stdio, Streamable HTTP), Python and TypeScript SDKs,
  LangGraph / LangChain / OpenAI Agents SDK adapters (pre-release), Helm chart with
  signed images.

## Who it is for

Platform teams and open-source projects that must self-host agent memory with
governance: multi-agent support, SRE and security automation, internal knowledge agents.

## What it is not (yet)

An alpha: one maintainer, no external security audit, no compliance certification, no
managed service, no published answer-quality benchmark results. Not a billion-vector
search engine.

## Try it

```bash
git clone https://github.com/Persistora-Labs/persistora-db && cd persistora-db
bash scripts/quickstart.sh          # PostgreSQL + Persistora + Studio, offline embeddings
```

Docs: <https://persistora-labs.github.io/persistora-db/> · Code:
<https://github.com/Persistora-Labs/persistora-db>
