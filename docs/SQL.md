# SQL read interface (`POST /v1/query`)

Status: experimental (v0.4 development). A documented **subset** of `SELECT` over
virtual, authorized tables. It is **not** PostgreSQL and not a PostgreSQL wire-protocol
endpoint: it is an HTTP API that accepts familiar SQL text.

```bash
persistora query "SELECT content, confidence, valid_from FROM memories
                WHERE entity = \$1 AND attribute = 'billing_preference'
                ORDER BY valid_from DESC LIMIT 10" -p customer-123
```

```python
db.query_objects("SELECT content FROM memories WHERE entity = $1", ["customer-123"])
```

```ts
await client.query.objects("SELECT content FROM memories WHERE entity = $1", ["customer-123"]);
```

Design and alternatives: [ADR 0012](adr/0012-sql-read-interface.md). Studio has a SQL playground (query history kept only in the page's memory).

## How it is safe

The query text is **never executed**. Persistora tokenizes and parses it
(`persistora-core::query`), checks every table, column, operator and value against an
allowlist and the column types, and builds a typed plan. Storage then generates its own
SQL from compile-time constant fragments, binds every value as a parameter and adds the
table's authorization predicates. There is no syntax for joins, subqueries, CTEs,
`UNION`, casts, operators on columns, functions other than the five aggregates and
`NOW()`, DDL, DML, `COPY`, `SET` or transaction control. PostgreSQL system catalogs,
`information_schema`, `api_keys`, `tenants` and every column not listed below do not
exist for a query.

| Control | How |
|---|---|
| Tenant isolation | The tenant comes from the API key; every generated statement filters `tenant_id` and runs under row-level security in the tenant's scoped transaction |
| Agent permissions | The same read rules as the REST endpoints (table below) |
| Historical visibility | `memory_versions` follows `Principal::can_read_version`: making a memory private revokes peers' access to its whole history; versions recorded while private are never shown to peers |
| Read-only | Only `SELECT` is parsed; generated statements are `SELECT`s; one statement per request |
| Bound parameters | Literals and `$n` parameters are typed by their column and bound; injection payloads are plain values (tested) |
| Time limit | The agent's `query_timeout_ms` (statement timeout) → 504 `query_timeout` |
| Result limit | `LIMIT` 1–1000 (default 100), `OFFSET` ≤ 10,000; `has_more` / `next_offset` |
| Complexity limits | 8 KiB of text, 1,024 tokens, 64 conditions, nesting depth 16, IN lists ≤ 100, 32 result columns, 4 ORDER BY and 4 GROUP BY terms, LIKE patterns ≤ 256 characters, 32 parameters |
| Bounded aggregation | Aggregates first check (in the same snapshot) that at most 100,000 rows match; otherwise 400 `query_too_broad` |
| Determinism | One `REPEATABLE READ` snapshot; `NOW()` is the snapshot's time (returned as `snapshot_time`); every ORDER BY ends with the table key (or the group columns), so pages never overlap or skip |
| Audit | Each query writes `query.execute` (when read auditing is on) with the table, column count, row count and aggregate flag — never the SQL text or values |
| Nothing internal exposed | Errors name only the allowlisted tables and columns; database errors map to the usual codes |

## Tables

| Table | Rows the caller sees | Columns |
|---|---|---|
| `memories` | live (not deleted, not expired) and readable: admin the tenant, others own + tenant-visible | `id`, `agent_id`, `user_id`, `memory_type`, `content`, `entity`, `attribute`, `value`, `source`, `confidence`, `importance`, `visibility`, `occurred_at`, `valid_from`, `valid_to`, `expires_at`, `version`, `embedding_model`, `embedding_dim`, `created_at`, `updated_at` |
| `memory_versions` | admin and owner: every version; peers: versions tenant-visible when recorded, of memories tenant-visible now (deleted memories keep their history, as with `GET …/versions`) | `memory_id`, `version`, `change_kind`, `changed_by`, `change_reason`, `agent_id`, `user_id`, `memory_type`, `content`, `entity`, `attribute`, `value`, `source`, `confidence`, `importance`, `visibility`, `occurred_at`, `valid_from`, `valid_to`, `expires_at`, `created_at`, `recorded_at`, `superseded_at` |
| `memory_relationships` | both endpoints live and readable | `id`, `source_id`, `target_id`, `relation_type`, `created_by`, `reason`, `confidence`, `created_at` |
| `memory_segments` | current segments of live, readable parents | `id`, `memory_id`, `seq`, `start_char`, `end_char`, `content`, `approx_tokens`, `strategy`, `embedding_model`, `created_at` |
| `agents` | admin: the tenant's agents; others: themselves | `id`, `name`, `role`, `disabled`, `rate_limit_per_minute`, `query_timeout_ms`, `created_by`, `created_at` |
| `audit_events` | admin: the tenant's events; others: their own | `id`, `agent_id`, `action`, `resource_type`, `resource_id`, `outcome`, `request_id`, `created_at` |

Never exposed: tenant ids, embeddings, content hashes, idempotency keys, API keys and
key hashes, `metadata` / `provenance` JSON, audit `details`.

## Grammar

```text
SELECT item {, item} | *
FROM table [[AS] alias]
[WHERE condition]
[GROUP BY column {, column}]
[ORDER BY column | alias | position [ASC | DESC] {, …}]
[LIMIT n] [OFFSET n] [;]

item      := column [[AS] alias] | COUNT(*) | COUNT(col) | MIN(col) | MAX(col) | SUM(col) | AVG(col)
condition := NOT condition | condition AND condition | condition OR condition | ( condition )
           | column (= | <> | != | < | <= | > | >=) value
           | column [NOT] IN (value, …)
           | column IS [NOT] NULL
           | column [NOT] LIKE | ILIKE 'pattern'          -- text columns; \ escapes % and _
           | column [NOT] BETWEEN value AND value
value     := 'text' | number | TRUE | FALSE | $n | NOW() | CURRENT_TIMESTAMP | TIMESTAMP '…'
```

- Keywords are case-insensitive; `"quoted"` identifiers are exact. `--` and `/* */`
  comments are allowed.
- Values are typed by their column: UUIDs and timestamps may be given as strings
  (RFC 3339; `2026-01-02` and `2026-01-02 03:04:05` are read as UTC). Enumerated
  columns (`memory_type`, `visibility`, `relation_type`, `role`, `outcome`,
  `change_kind`, `strategy`) reject unknown values. `= NULL` is refused (use `IS NULL`).
- Ordering comparisons are refused on UUID and boolean columns.
- Results: `columns` (`name`, `type`: `uuid`, `text`, `integer`, `float`, `boolean`,
  `timestamp`) and `rows` (arrays). `SUM` of integers is an integer; `AVG` is a float;
  `COUNT` is an integer.

## Examples

```sql
-- What is currently believed about a customer?
SELECT attribute, value, confidence, valid_from FROM memories
WHERE entity = 'customer:acme' AND (valid_to IS NULL OR valid_to > NOW())
ORDER BY attribute, valid_from DESC;

-- Transaction-time "as of": the version of a memory that was current at T.
SELECT version, content FROM memory_versions
WHERE memory_id = $1 AND recorded_at <= $2 AND (superseded_at IS NULL OR superseded_at > $2);

-- Memory mix by type (bounded aggregation).
SELECT memory_type, count(*) AS n, avg(confidence) FROM memories GROUP BY memory_type ORDER BY n DESC;

-- Who denied what in the last day (admins: tenant-wide; others: own events)?
SELECT created_at, agent_id, action FROM audit_events
WHERE outcome = 'denied' AND created_at > TIMESTAMP '2026-12-02' ORDER BY created_at DESC LIMIT 50;
```

## Errors

| HTTP | `code` | When |
|---|---|---|
| 400 | `invalid_query` | Syntax, unknown table/column, type mismatch, bad parameter (message includes the byte position) |
| 400 | `unsupported_query` | Valid SQL outside the subset (DML/DDL, joins, subqueries, functions, DISTINCT, HAVING, …) |
| 400 | `query_too_complex` | A complexity limit |
| 400 | `query_too_broad` | An aggregate over more than 100,000 matching rows |
| 504 | `query_timeout` | The agent's statement timeout |

## Not supported (by design, for now)

Joins and subqueries (use the REST API's relationship traversal or several queries),
full-text and vector predicates (use `/v1/memories/search`), `metadata` filters,
`DISTINCT`, `HAVING`, window functions, expressions in the select list, keyset cursors,
and the PostgreSQL wire protocol.
