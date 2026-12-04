#!/usr/bin/env python3
"""Same-host baseline: the run_bench.py dataset in a plain PostgreSQL + pgvector table.

Loads exactly the seeded corpus and queries of benchmarks/run_bench.py (same arguments
=> same vectors as run_bench.py and compare_qdrant.py) into one plain table, with no
Persistora code in the path:

    CREATE TABLE bench_items (id bigint PRIMARY KEY, agent int NOT NULL,
                              content text NOT NULL, embedding vector(DIM) NOT NULL);
    CREATE INDEX ... USING hnsw (embedding vector_cosine_ops) WITH (m = 16, ef_construction = 64);
    CREATE INDEX ... (agent);

The HNSW parameters are Persistora's (pgvector defaults, migrations/20261202000001_init.sql)
and the session runs with Persistora's search settings: hnsw.ef_search = --ef (default
100, PERSISTORA_HNSW_EF_SEARCH), hnsw.iterative_scan = relaxed_order and
plan_cache_mode = force_custom_plan. It measures, through benchmarks/scale/harness.py
(the same driver as the Persistora and Qdrant scale runs):

  * insert throughput: one INSERT per record (autocommit), --load-workers connections,
    index present during the load (as in Persistora);
  * vector top-k latency p50/p95/p99 and recall@k against exact ground truth, for
      approximate  ORDER BY embedding <=> $q LIMIT k   (HNSW)
      exact        ORDER BY (embedding <=> $q) + 0 LIMIT k   (no index: scan + top-N sort)
    on `all` and, with --agents > 1, `filtered` (WHERE agent = 0);
  * concurrent query throughput (--concurrency connections);
  * table + index size (pg_total_relation_size) and, as a contrast to Persistora's
    history, plain UPDATE growth (no history is kept; dead tuples are reclaimed by VACUUM).

What differs from Persistora and must be stated with any result: no HTTP, JSON, API keys,
row-level security, audit rows, version history, ranking, full-text column or extra
indexes. The difference to Persistora is the cost of those features plus the client.

Requires numpy and psycopg 3 (pip install numpy "psycopg[binary]"); CI installs them in a
virtualenv. run_bench.py stays standard-library only.

Usage:
  PGVECTOR_URL=postgres://postgres:...@127.0.0.1:5433/postgres python benchmarks/compare_pgvector.py \\
      --distribution clustered --records 100000 --dim 384 --queries 200 --agents 50 \\
      --repeats 3 --out pgvector.json
"""

import os
import sys
import time

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "scale"))
import harness  # noqa: E402

TABLE = "bench_items"


def vec_literal(v):
    return "[" + ",".join(repr(float(x)) for x in v) + "]"


class PgvectorAdapter(harness.Adapter):
    system = "pgvector"

    def __init__(self, args, ds):
        super().__init__(args, ds)
        import psycopg  # noqa: F401 - fail early with a clear error
        self.url = os.environ.get("PGVECTOR_URL", "postgres://postgres:postgres@127.0.0.1:5433/postgres")
        self.conn = self._connect()
        with self.conn.cursor() as cur:
            cur.execute("CREATE EXTENSION IF NOT EXISTS vector")

    def _connect(self):
        import psycopg
        conn = psycopg.connect(self.url, autocommit=True)
        with conn.cursor() as cur:
            cur.execute(f"SET hnsw.ef_search = {int(self.args.ef)}")
            cur.execute("SET hnsw.iterative_scan = relaxed_order")
            cur.execute("SET plan_cache_mode = force_custom_plan")
        return conn

    def in_child(self):
        harness._INHERITED.append(self.conn)  # never closed in the child (shared socket)
        self.conn = self._connect()

    def describe(self):
        with self.conn.cursor() as cur:
            cur.execute("SELECT version(), (SELECT extversion FROM pg_extension WHERE extname = 'vector')")
            version, ext = cur.fetchone()
            settings = {}
            for name in ("shared_buffers", "work_mem", "maintenance_work_mem", "effective_cache_size",
                         "max_parallel_workers", "max_parallel_workers_per_gather", "max_connections",
                         "hnsw.ef_search", "hnsw.iterative_scan", "plan_cache_mode", "synchronous_commit"):
                cur.execute("SELECT current_setting(%s, true)", (name,))
                settings[name] = cur.fetchone()[0]
        return {"postgres": version, "pgvector": ext, "settings": settings,
                "table": TABLE, "hnsw": {"m": 16, "ef_construction": 64, "ops": "vector_cosine_ops"},
                "insert": "one INSERT per record, autocommit", "client": "psycopg " + __import__("psycopg").__version__}

    def reset(self):
        d = int(self.args.dim)
        with self.conn.cursor() as cur:
            cur.execute(f"DROP TABLE IF EXISTS {TABLE}")
            cur.execute(f"CREATE TABLE {TABLE} (id bigint PRIMARY KEY, agent int NOT NULL, "
                        f"content text NOT NULL, embedding vector({d}) NOT NULL)")
            cur.execute(f"CREATE INDEX {TABLE}_hnsw ON {TABLE} USING hnsw (embedding vector_cosine_ops) "
                        "WITH (m = 16, ef_construction = 64)")
            cur.execute(f"CREATE INDEX {TABLE}_agent ON {TABLE} (agent)")
            cur.execute("SELECT rolsuper FROM pg_roles WHERE rolname = current_user")
            if cur.fetchone()[0]:
                cur.execute("CHECKPOINT")  # every repeat starts with a clean WAL/buffer state

    def insert(self, i):
        agents = max(1, self.args.agents)
        self.conn.execute(f"INSERT INTO {TABLE} (id, agent, content, embedding) VALUES (%s, %s, %s, %s::vector)",
                          (i, i % agents, self.ds.texts[i], vec_literal(self.ds.vectors[i])))
        return i

    def after_load(self):
        self.conn.execute(f"ANALYZE {TABLE}")
        return f"ANALYZE {TABLE}"

    def count(self):
        return self.conn.execute(f"SELECT count(*) FROM {TABLE}").fetchone()[0]

    def _sql(self, workload, strategy):
        where = "WHERE agent = %s " if workload == "filtered" else ""
        order = "(embedding <=> %s::vector) + 0" if strategy == "exact" else "embedding <=> %s::vector"
        return f"SELECT id FROM {TABLE} {where}ORDER BY {order} LIMIT %s"

    def _params(self, workload, q):
        lit = vec_literal(q)
        return ((0, lit, self.args.k) if workload == "filtered" else (lit, self.args.k))

    def search(self, workload, strategy, q):
        rows = self.conn.execute(self._sql(workload, strategy), self._params(workload, q)).fetchall()
        return [r[0] for r in rows], None

    def plans(self, workloads):
        """EXPLAIN (FORMAT JSON) of each query shape (not timed): node types and indexes used."""
        out = {}
        q = self.ds.queries[0].tolist()
        for name, _ in workloads:
            for strategy in self.strategies():
                try:
                    row = self.conn.execute("EXPLAIN (FORMAT JSON) " + self._sql(name, strategy),
                                            self._params(name, q)).fetchone()[0]
                except Exception as e:  # noqa: BLE001 - diagnostics only
                    out[f"{name}/{strategy}"] = f"error: {e}"
                    continue
                plan = row[0]["Plan"] if isinstance(row, list) else row
                nodes = []

                def walk(n):
                    nodes.append(n.get("Node Type") + (f" using {n['Index Name']}" if n.get("Index Name") else ""))
                    for c in n.get("Plans", []):
                        walk(c)
                walk(plan)
                out[f"{name}/{strategy}"] = nodes
        return out

    def sizes(self):
        r = self.conn.execute(
            f"SELECT pg_total_relation_size('{TABLE}'), pg_relation_size('{TABLE}'), "
            f"pg_indexes_size('{TABLE}'), pg_relation_size('{TABLE}_hnsw'), "
            f"pg_total_relation_size('{TABLE}') - pg_relation_size('{TABLE}') - pg_indexes_size('{TABLE}')"
        ).fetchone()
        return {"total_bytes": r[0], "table_bytes": r[1], "indexes_bytes": r[2], "hnsw_bytes": r[3],
                "toast_bytes": r[4]}

    # ---- plain UPDATE contrast (no history)
    def update_chunk(self, item):
        rnd, ids = item
        lat = []
        for i in ids:
            t = time.perf_counter()
            self.conn.execute(f"UPDATE {TABLE} SET content = %s, embedding = %s::vector WHERE id = %s",
                              (f"{self.ds.texts[i]} (rev {rnd})", vec_literal(self.ds.vectors[i]), i))
            lat.append(time.perf_counter() - t)
        return lat

    def update_phase(self, pool_map):
        n, rounds = min(self.args.history_records, self.args.records), self.args.history_rounds
        ids = list(range(n))
        size0 = self.sizes()["total_bytes"]
        per_round, all_lat = [], []
        t0 = time.perf_counter()
        for rnd in range(1, rounds + 1):
            before = self.sizes()["total_bytes"]
            lat = [x for part in pool_map(harness.adapter_call,
                                          [("update_chunk", (rnd, c)) for c in harness.chunks(ids, 50)])
                   for x in part]
            all_lat += lat
            per_round.append({"round": rnd, "growth_bytes": self.sizes()["total_bytes"] - before})
        secs = time.perf_counter() - t0
        grown = self.sizes()["total_bytes"] - size0
        return {"kind": "plain UPDATE of content + same embedding (no history kept)",
                "records": n, "rounds": rounds, "updates": n * rounds, "seconds": round(secs, 3),
                "updates_per_s": round(n * rounds / secs, 1), "latency_ms": harness.lat_ms(all_lat),
                "table_growth_bytes": grown, "growth_bytes_per_update": round(grown / (n * rounds), 1),
                "per_round": per_round,
                "note": "Growth is dead tuples and index entries until VACUUM; nothing is retained as history."}


def main():
    args = harness.parse(__doc__)
    harness.run(PgvectorAdapter, args,
                extra_notes="Plain pgvector table over psycopg (one connection per process, prepared "
                            "statements, force_custom_plan); no HTTP, auth, RLS, audit, history or ranking.")


if __name__ == "__main__":
    main()
