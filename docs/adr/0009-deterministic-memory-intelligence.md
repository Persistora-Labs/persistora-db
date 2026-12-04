# ADR 0009: Deterministic memory intelligence in PostgreSQL

- Status: accepted (v0.3.0-alpha, unreleased)
- Date: 2026-12-02

## Context

Agents need to know when stored memories disagree, to replace outdated facts without
losing history, to link related memories, and to get a compact, current context for a
prompt. Competing memory systems mostly let an LLM decide whether to add, update or
delete (see COMPETITIVE_ANALYSIS.md). Persistora's existing guarantees include
determinism (invariant 9), no mandatory AI service (10), per-agent authorization
with no existence leaks (6), and transactional versioning plus audit (4). An LLM in
the decision path would weaken all of them.

## Decision

1. **Structured facts** (`entity`, `attribute`, `value`) are optional columns on
   `memories`. Callers supply them, whether a person, an app or a reviewed model
   proposal.
2. **Conflict detection** is a pure function over facts and validity periods, with
   fixed rules, heuristic scores and a total order. Vector or keyword similarity is
   never evidence of contradiction. The endpoint is advisory and read-only.
3. **Supersession** is one transaction:
   - an advisory lock and row locks;
   - checks for authorization, version, single successor, ordering and cycles;
   - set `valid_to`, write a version row, insert a `supersedes` edge, write an audit
     event.
   It is idempotent.
4. **Relationships** live in one append-only, tenant-closed table (`memory_relations`).
   Traversal is a bounded recursive CTE that checks readability at every hop. There is
   no graph database.
5. **Context compilation** reuses search (same authorization, snapshot and embedding
   space). It then packs whole memories greedily into an *approximate* token budget
   and reports omissions and conflicts.
6. **Models only propose.** Any model-assisted feature produces input to these
   endpoints. It is validated and authorized like any other input and never applied
   automatically.

## Consequences

- The same database state and request give the same answer, and every decision has
  a rule-based explanation an operator can check.
- No model cost, latency or vendor dependency in the decision path. All of it works
  with `embedding_provider=none`.
- Free-text contradictions without facts are **not** detected (a known gap, documented
  in MEMORY_INTELLIGENCE.md §6). Extraction quality depends on whoever supplies facts.
- Exact, case-insensitive matching means no entity resolution and no synonyms.
- One more table plus fact columns: additive (expand-only) migration
  `20261203000001_memory_intelligence.sql`. v0.2 pods stay ready against the new schema,
  because newer additive migrations are tolerated, so a rolling upgrade works. During
  the overlap there is one caveat: an update served by a v0.2 pod keeps the memory's
  fact, but writes a version row without fact columns, because v0.2 does not know
  them. Upgrade all replicas promptly. A real v0.2 → v0.3 upgrade test on a populated
  database is still outstanding.
- The graph is deliberately limited (≤3 hops). Workloads that need graph algorithms
  should use a graph database alongside.
