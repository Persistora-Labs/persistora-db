#!/usr/bin/env python3
"""Scale benchmark: Persistora over HTTP, measured by the shared driver (harness.py).

Same dataset, workloads and phases as benchmarks/compare_pgvector.py and
scale_qdrant.py. Setup (once): a fresh tenant, --agents writer agents (record i is
private to agent i % agents) and one admin reader, all with rate limit 1,000,000/min
and a 60 s query timeout, so the limiter does not distort results.

Per repeat the memory tables are emptied (TRUNCATE memories, memory_versions,
memory_relations, audit_events and, when the schema has them, memory_segments and the
snapshot and branch tables through a maintenance connection, then CHECKPOINT), so
every repeat loads into an empty HNSW index, as the plain-pgvector and Qdrant runs do.
Loads are POST /v1/memories, one memory per request, client-supplied embedding,
deduplicate=false. Queries are POST /v1/memories/search by the admin reader with
weights vector=1 (others 0), limit k, vector_strategy approximate / exact / auto; the
`filtered` workload adds filters.agent_ids = [agent 0]. ANALYZE memories after each load.

History phase (after the repeats): --history-records memories are updated
--history-rounds times each (PATCH content + the same embedding), and the growth of
memory_versions (append-only history), memories (MVCC) and audit_events is reported
per update.

Environment: PERSISTORA_URL, PERSISTORA_ADMIN_TOKEN, PERSISTORA_MAINT_DATABASE_URL (a role
that may TRUNCATE/ANALYZE/CHECKPOINT and read across tenants; the CI superuser — the
server itself keeps its least-privilege role).
"""

import os
import sys
import time
import uuid

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.join(HERE, "..", "..", "sdk", "python"))
import harness  # noqa: E402
from persistora import Persistora  # noqa: E402

VECTOR_ONLY = {"keyword": 0, "vector": 1, "recency": 0, "importance": 0, "confidence": 0}
TABLES = ("memories", "memory_versions", "audit_events", "memory_relations")
# Tables of newer schemas that reference memories: emptied with them when present
# (memory_segments: migration 20261206000001; snapshots and their items: 20261209000001;
# branches and branch changes, which reference snapshot items: 20261210000001).
# Older schemas (a baseline) lack them.
OPTIONAL_TABLES = ("memory_segments", "memory_snapshots", "memory_snapshot_items",
                   "memory_branches", "memory_branch_changes")


class PersistoraAdapter(harness.Adapter):
    system = "persistora"

    def __init__(self, args, ds):
        super().__init__(args, ds)
        import psycopg  # noqa: F401
        self.url = os.environ.get("PERSISTORA_URL", "http://127.0.0.1:8080")
        self.maint_url = os.environ["PERSISTORA_MAINT_DATABASE_URL"]
        self.model = f"bench-{args.distribution}-{args.dim}"
        op = Persistora(self.url, admin_token=os.environ["PERSISTORA_ADMIN_TOKEN"], timeout=120)
        self.health = op.health()
        tenant = op.create_tenant(f"scale-{uuid.uuid4().hex[:8]}")
        admin = Persistora(self.url, api_key=tenant["api_key"], timeout=120)

        def agent(name, role):
            a = admin.agents.create(name, role=role, rate_limit_per_minute=1_000_000, query_timeout_ms=60000)
            return a["agent"]["id"], a["api_key"]

        self.writers = [agent(f"scale-{i}", "writer") for i in range(max(1, args.agents))]
        self.reader_id, self.reader_key = agent("scale-reader", "admin")
        self.http = {}
        self.id_to_idx, self.idx_to_id = {}, {}
        self.db = self._db()

    def _db(self):
        import psycopg
        return psycopg.connect(self.maint_url, autocommit=True)

    def _client(self, key):
        c = self.http.get(key)
        if c is None:
            c = self.http[key] = harness.JsonHttp(self.url, {"Authorization": f"Bearer {key}"})
        return c

    def in_child(self):
        harness._INHERITED.extend([self.db, self.http])  # inherited sockets: never closed here
        self.http = {}
        self.db = None

    def describe(self):
        with self.db.cursor() as cur:
            cur.execute("SELECT version(), (SELECT extversion FROM pg_extension WHERE extname = 'vector')")
            version, ext = cur.fetchone()
            settings = {}
            for name in ("shared_buffers", "work_mem", "maintenance_work_mem", "effective_cache_size",
                         "max_parallel_workers", "max_parallel_workers_per_gather", "max_connections",
                         "synchronous_commit"):
                cur.execute("SELECT current_setting(%s, true)", (name,))
                settings[name] = cur.fetchone()[0]
        env = {k: os.environ.get(k) for k in ("PERSISTORA_AUDIT_READS", "PERSISTORA_READ_AUDIT_ASYNC_COMMIT",
                                              "PERSISTORA_HNSW_EF_SEARCH",
                                              "PERSISTORA_DB_MAX_CONNECTIONS", "PERSISTORA_EXACT_SEARCH_MAX_ROWS")}
        return {"server": self.health, "postgres": version, "pgvector": ext, "settings": settings,
                "server_env": env, "agents": len(self.writers), "embedding_model": self.model,
                "hnsw": {"m": 16, "ef_construction": 64, "ops": "vector_cosine_ops",
                         "ef_search": "max(PERSISTORA_HNSW_EF_SEARCH (default 100), clamp(4*limit, 50, 400))"},
                "insert": "POST /v1/memories, one memory per request, deduplicate=false",
                "client": "http.client keep-alive, one connection per process and agent key"}

    def strategies(self):
        return ["approximate", "exact", "auto"]

    def reset(self):
        with self.db.cursor() as cur:
            cur.execute("SELECT t FROM unnest(%s::text[]) t WHERE to_regclass(t) IS NOT NULL",
                        (list(OPTIONAL_TABLES),))
            present = [r[0] for r in cur.fetchall()]
            cur.execute("TRUNCATE " + ", ".join(TABLES + tuple(present)))
            cur.execute("SELECT rolsuper FROM pg_roles WHERE rolname = current_user")
            if cur.fetchone()[0]:
                cur.execute("CHECKPOINT")
        self.id_to_idx, self.idx_to_id = {}, {}

    def insert(self, i):
        _, key = self.writers[i % len(self.writers)]
        r = self._client(key).request("POST", "/v1/memories", {
            "memory_type": "semantic", "content": self.ds.texts[i], "embedding": self.ds.vec(i),
            "embedding_model": self.model, "deduplicate": False})
        return r["memory"]["id"]

    def register_ids(self, pairs):
        self.idx_to_id = dict(pairs)
        self.id_to_idx = {sid: i for i, sid in pairs}

    def after_load(self):
        self.db.execute("ANALYZE memories")
        return "ANALYZE memories"

    def count(self):
        return self.db.execute("SELECT count(*) FROM memories").fetchone()[0]

    def search(self, workload, strategy, q):
        body = {"embedding": q, "embedding_model": self.model, "limit": self.args.k,
                "weights": VECTOR_ONLY, "vector_strategy": strategy}
        if workload == "filtered":
            body["filters"] = {"agent_ids": [self.writers[0][0]]}
        r = self._client(self.reader_key).request("POST", "/v1/memories/search", body)
        got = [self.id_to_idx.get(h["memory"]["id"], -1) for h in r["results"]]
        d = r.get("retrieval") or {}
        return got, f"{d.get('vector_path')}/{d.get('reason')}"

    def sizes(self):
        out, total = {}, 0
        for t in TABLES:
            b, rows = self.db.execute(
                f"SELECT pg_total_relation_size('{t}'), (SELECT count(*) FROM {t})").fetchone()
            out[f"{t}_bytes"], out[f"{t}_rows"] = b, rows
            total += b
        heap, idx, hnsw = self.db.execute(
            "SELECT pg_relation_size('memories'), pg_indexes_size('memories'), "
            "pg_relation_size('memories_hnsw_384')").fetchone()
        out.update({"total_bytes": total, "memories_heap_bytes": heap, "memories_indexes_bytes": idx,
                    "hnsw_bytes": hnsw})
        return out

    # ---- history growth
    def update_chunk(self, item):
        rnd, idxs = item
        lat = []
        for i in idxs:
            _, key = self.writers[i % len(self.writers)]
            t = time.perf_counter()
            self._client(key).request("PATCH", f"/v1/memories/{self.idx_to_id[i]}", {
                "content": f"{self.ds.texts[i]} (rev {rnd})", "embedding": self.ds.vec(i),
                "embedding_model": self.model, "change_reason": "scale benchmark"})
            lat.append(time.perf_counter() - t)
        return lat

    def _hist(self):
        s = self.sizes()
        return {k: s[k] for k in ("memory_versions_bytes", "memory_versions_rows", "memories_bytes",
                                  "audit_events_bytes", "audit_events_rows", "total_bytes")}

    def update_phase(self, pool_map):
        n, rounds = min(self.args.history_records, self.args.records), self.args.history_rounds
        idxs = list(range(n))
        start = self._hist()
        per_round, all_lat = [], []
        t0 = time.perf_counter()
        for rnd in range(1, rounds + 1):
            before = self._hist()
            lat = [x for part in pool_map(harness.adapter_call,
                                          [("update_chunk", (rnd, c)) for c in harness.chunks(idxs, 50)])
                   for x in part]
            all_lat += lat
            after = self._hist()
            per_round.append({"round": rnd, **{f"{k}_growth": after[k] - before[k] for k in after}})
        secs = time.perf_counter() - t0
        end = self._hist()
        upd = n * rounds
        growth = {k: end[k] - start[k] for k in end}
        return {"kind": "PATCH content + same embedding; every update appends a memory_versions row "
                        "and an audit row in the same transaction",
                "records": n, "rounds": rounds, "updates": upd, "seconds": round(secs, 3),
                "updates_per_s": round(upd / secs, 1), "latency_ms": harness.lat_ms(all_lat),
                "start": start, "end": end, "growth": growth,
                "memory_versions_bytes_per_update": round(growth["memory_versions_bytes"] / upd, 1),
                "memory_versions_rows_per_update": round(growth["memory_versions_rows"] / upd, 3),
                "memories_bytes_per_update": round(growth["memories_bytes"] / upd, 1),
                "audit_bytes_per_update": round(growth["audit_events_bytes"] / upd, 1),
                "total_bytes_per_update": round(growth["total_bytes"] / upd, 1),
                "per_round": per_round}


def main():
    args = harness.parse(__doc__)
    harness.run(PersistoraAdapter, args,
                extra_notes="Persistora HTTP API: API-key auth, RLS, audit write per request "
                            "(PERSISTORA_AUDIT_READS as recorded), hybrid ranking with vector weight only, "
                            "full memory JSON in responses.")


if __name__ == "__main__":
    main()
