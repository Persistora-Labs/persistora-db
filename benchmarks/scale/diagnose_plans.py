#!/usr/bin/env python3
"""Query-plan diagnostics for the filtered `auto` search path (scale benchmark data).

Run after benchmarks/scale/scale_persistora.py has loaded the clustered dataset (its last
repeat stays in the database). For the benchmark tenant's `filtered` workload (admin
reader, filters.agent_ids = [agent scale-0]) it runs the two statements of the
filtered `auto` exact path exactly as crates/persistora-storage/src/search.rs builds them:

  E  the bounded candidate estimate  SELECT count(*) FROM (SELECT 1 ... LIMIT cap + 1)
  X  the exact vector query          WITH c AS MATERIALIZED (... ORDER BY dist, id LIMIT 50)

as server-side prepared statements (what sqlx sends), once with
plan_cache_mode = force_generic_plan (what PostgreSQL may switch to after five
executions) and once with force_custom_plan (what every search statement uses since
perf/adaptive-search-optimization). For each it prints EXPLAIN (ANALYZE, BUFFERS) and
the mean / p50 execution time of --runs executions. Statements run as the runtime role
(SET ROLE cognivex) inside a tenant-scoped transaction, so RLS applies as in production.

With --stat-statements it instead prints the top statements from pg_stat_statements
(needs shared_preload_libraries = pg_stat_statements and the extension in the
database); --reset clears them.

Environment: PERSISTORA_MAINT_DATABASE_URL (a superuser, CI only; read-only use here).
"""

import argparse
import os
import statistics
import sys
import time

import psycopg

MODEL = "bench-clustered-384"
EST = ("SELECT count(*) FROM (SELECT 1 FROM memories m WHERE m.tenant_id = $1 AND m.deleted_at IS NULL "
       "AND (m.expires_at IS NULL OR m.expires_at > $2) AND m.agent_id = ANY($3) "
       "AND m.embedding_dim = $4 AND m.embedding_model = $5 LIMIT $6) e")
EXACT = ("WITH c AS MATERIALIZED (SELECT m.id AS id, (m.embedding <=> $1::vector(384)) AS dist "
         "FROM memories m WHERE m.tenant_id = $2 AND m.deleted_at IS NULL "
         "AND (m.expires_at IS NULL OR m.expires_at > $3) AND m.agent_id = ANY($4) "
         "AND m.embedding_dim = $5 AND m.embedding_model = $6 ORDER BY dist, id LIMIT $7) "
         "SELECT id, (1 - dist)::float8 AS sim FROM c ORDER BY dist + 0, id")


def plans(conn, runs, threshold):
    cur = psycopg.ClientCursor(conn)
    cur.execute("SELECT version()")
    print(cur.fetchone()[0])
    cur.execute(
        "SELECT a.tenant_id, a.id FROM agents a WHERE a.name = 'scale-0' AND EXISTS ("
        "SELECT 1 FROM memories m WHERE m.tenant_id = a.tenant_id AND m.embedding_model = %s) "
        "ORDER BY a.created_at DESC LIMIT 1", (MODEL,))
    row = cur.fetchone()
    if row is None:
        sys.exit(f"no benchmark tenant with model {MODEL}: run scale_persistora.py first")
    tenant, agent = row
    cur.execute("SELECT count(*), count(*) FILTER (WHERE agent_id = %s) FROM memories "
                "WHERE tenant_id = %s AND deleted_at IS NULL", (agent, tenant))
    total, mine = cur.fetchone()
    cur.execute("SELECT embedding::text FROM memories WHERE tenant_id = %s AND embedding_model = %s "
                "ORDER BY created_at LIMIT 1", (tenant, MODEL))
    qv = cur.fetchone()[0]
    cur.execute("SELECT pg_size_pretty(pg_relation_size('memories')), "
                "(SELECT relpages FROM pg_class WHERE relname = 'memories')")
    heap, pages = cur.fetchone()
    print(f"tenant rows {total}, agent scale-0 rows {mine}, memories heap {heap} ({pages} pages), "
          f"estimate cap {threshold} + 1")
    print("pg_stats agent_id:")
    cur.execute("SELECT n_distinct, correlation, cardinality(most_common_vals::text::text[]) "
                "FROM pg_stats WHERE tablename = 'memories' AND attname = 'agent_id'")
    print("  n_distinct, correlation, #MCV =", cur.fetchone())

    conn.execute("BEGIN")
    cur.execute("SET LOCAL ROLE cognivex")
    cur.execute("SELECT set_config('cognivex.tenant_id', %s, true)", (str(tenant),))
    cur.execute(f"PREPARE est(uuid, timestamptz, uuid[], int4, text, int8) AS {EST}")
    cur.execute(f"PREPARE exact(vector, uuid, timestamptz, uuid[], int4, text, int8) AS {EXACT}")
    est_args = "(%s, now(), ARRAY[%s]::uuid[], 384, %s, %s)"
    exact_args = "(%s::vector, %s, now(), ARRAY[%s]::uuid[], 384, %s, 50)"
    cases = [("E estimate", "est", est_args, (tenant, agent, MODEL, threshold + 1)),
             ("X exact", "exact", exact_args, (qv, tenant, agent, MODEL))]
    summary = []
    for mode in ("force_generic_plan", "force_custom_plan"):
        cur.execute(f"SET LOCAL plan_cache_mode = {mode}")
        for label, name, args, vals in cases:
            print(f"\n=== {label}, plan_cache_mode = {mode} ===")
            cur.execute(f"EXPLAIN (ANALYZE, BUFFERS) EXECUTE {name}{args}", vals)
            for (line,) in cur.fetchall():
                print(line)
            times = []
            for _ in range(runs):
                t = time.perf_counter()
                cur.execute(f"EXECUTE {name}{args}", vals)
                cur.fetchall()
                times.append((time.perf_counter() - t) * 1000)
            summary.append((label, mode, statistics.mean(times), statistics.median(times)))
    conn.execute("ROLLBACK")
    print(f"\n=== client-side time per execution, {runs} runs (ms) ===")
    print("| statement | plan_cache_mode | mean | p50 |\n|---|---|---|---|")
    for label, mode, mean, p50 in summary:
        print(f"| {label} | {mode} | {mean:.2f} | {p50:.2f} |")


def stat_statements(conn, reset, top):
    if reset:
        conn.execute("SELECT pg_stat_statements_reset()")
        print("pg_stat_statements reset")
        return
    # PostgreSQL 18 counts, per statement, the executions that used the cached generic
    # plan and those that used a custom plan; older versions lack the columns.
    has_plan_calls = conn.execute(
        "SELECT count(*) = 2 FROM information_schema.columns WHERE table_name = 'pg_stat_statements' "
        "AND column_name IN ('generic_plan_calls', 'custom_plan_calls')").fetchone()[0]
    plan_cols = "generic_plan_calls, custom_plan_calls" if has_plan_calls else "NULL::bigint, NULL::bigint"
    rows = conn.execute(
        "SELECT calls, round(total_exec_time::numeric, 1), round(mean_exec_time::numeric, 3), "
        f"round(mean_plan_time::numeric, 3), rows, {plan_cols}, "
        "regexp_replace(left(query, 240), '\\s+', ' ', 'g') "
        "FROM pg_stat_statements WHERE dbid = (SELECT oid FROM pg_database WHERE datname = current_database()) "
        "ORDER BY total_exec_time DESC LIMIT %s", (top,)).fetchall()
    print("| calls | total ms | mean exec ms | mean plan ms | rows | generic plans | custom plans "
          "| query (first 240 chars) |")
    print("|---|---|---|---|---|---|---|---|")
    for calls, total, mean, plan, nrows, generic, custom, q in rows:
        q = q.replace("|", "\\|")
        print(f"| {calls} | {total} | {mean} | {plan} | {nrows} | {generic} | {custom} | `{q}` |")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--runs", type=int, default=30)
    ap.add_argument("--threshold", type=int, default=2000, help="exact_search_max_rows")
    ap.add_argument("--stat-statements", action="store_true")
    ap.add_argument("--reset", action="store_true")
    ap.add_argument("--top", type=int, default=15)
    args = ap.parse_args()
    with psycopg.connect(os.environ["PERSISTORA_MAINT_DATABASE_URL"], autocommit=True) as conn:
        if args.stat_statements:
            stat_statements(conn, args.reset, args.top)
        else:
            plans(conn, args.runs, args.threshold)


if __name__ == "__main__":
    main()
