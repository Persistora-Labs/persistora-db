# ADR 0012: A parsed, allowlisted SQL read interface over virtual tables

- Status: Accepted (experimental API, v0.4 development)
- Date: 2026-12-03

## Context

Operators and agents want ad-hoc, structured questions over their memories ("current
facts about an entity", "memory mix by type", "what was the version as of T", "denied
requests today") without a bespoke endpoint per question. SQL is the familiar
language. But user-supplied SQL must never reach PostgreSQL: the runtime role can
read tables of every tenant guarded only by RLS and explicit filters, system catalogs
leak schema and other tenants' statistics, functions can sleep or read files, and the
storage schema contains columns (hashes, embeddings, idempotency keys, key hashes,
audit details) that are not part of the API.

## Decision

`POST /v1/query` accepts `{sql, params}` and treats the text as a **specification, not
code**:

1. **Own lexer and recursive-descent parser** in `persistora-core::query` (no I/O). Only
   `SELECT … FROM <virtual table> [WHERE] [GROUP BY] [ORDER BY] [LIMIT] [OFFSET]` with
   comparison, `IN`, `IS NULL`, `LIKE`/`ILIKE`, `BETWEEN`, boolean logic and the five
   aggregates. Everything else (joins, subqueries, CTEs, set operations, casts,
   functions, dollar quoting, escape strings, DDL/DML, transaction control, multiple
   statements) is a parse error with a position.
2. **Virtual tables with an allowlist.** Six tables (`memories`, `memory_versions`,
   `memory_relationships`, `memory_segments`, `agents`, `audit_events`) whose columns
   map to compile-time constant SQL fragments. Unlisted columns, tenants, hashes,
   embeddings, keys, metadata JSON and audit details do not exist. Enumerated columns
   accept only their known values. Every literal and parameter is type-checked against
   its column.
3. **Storage generates the SQL** from the typed plan with `QueryBuilder`: constant
   fragments plus bound values only (invariant 3), the explicit tenant filter and RLS
   (invariant 2), and the same read rules as the REST endpoints — liveness and
   visibility for memories, `Principal::can_read_version` for history, both endpoints
   readable for relationships, readable live parent for segments, self or admin for
   agents and audit.
4. **One snapshot, deterministic.** REPEATABLE READ (invariant 12); `NOW()` is the
   snapshot time; every ORDER BY ends with the table key (or group columns), so
   `LIMIT`/`OFFSET` pages are total and stable (invariant 9).
5. **Bounds.** Text, token, predicate, depth, IN-list, column, ORDER/GROUP BY,
   parameter and LIKE-pattern limits; `LIMIT` ≤ 1000, `OFFSET` ≤ 10,000; aggregates
   pre-check at most 100,000 matching rows in the same snapshot; the agent's statement
   timeout applies.
6. **Audit** `query.execute` with table, column count, row count and aggregate flag —
   never the SQL text or values (invariant 5).

## Alternatives considered

- **Execute user SQL in a restricted role / read-only transaction / views.** Still
  exposes functions (`pg_sleep`, `pg_read_file` where granted), catalogs, planner
  side channels and every future column; RLS becomes the only isolation layer,
  contradicting invariant 2.
- **A general SQL parser crate (e.g. sqlparser-rs) with an AST allowlist.** Parses far
  more than we accept, so the allowlist must reject an open-ended grammar correctly; a
  small purpose-built grammar is easier to prove closed. Reconsider if the subset grows
  (joins).
- **PostgreSQL wire protocol.** Clients would expect full PostgreSQL semantics; not
  claimed or provided.
- **A JSON query DSL.** Safer to parse but unfamiliar; SQL text that compiles to the
  same typed plan gives both.

## Consequences

- A useful but deliberately small subset; joins, subqueries, `DISTINCT`, `HAVING`,
  window functions, vector and full-text predicates are not available (documented in
  docs/SQL.md with the REST alternatives).
- Adding a column or table is a code change with a test (the allowlist is the API).
- Offset pagination costs grow with the offset (bounded at 10,000); keyset cursors are a
  later option.
