#!/usr/bin/env python3
"""Scale benchmark: Qdrant over REST, measured by the shared driver (harness.py).

Same dataset, workloads and phases as benchmarks/compare_pgvector.py and
scale_persistora.py; collection configured as in benchmarks/compare_qdrant.py (cosine,
HNSW m=16, ef_construct=64, full_scan_threshold and indexing_threshold --full-scan-kb,
keyword payload index `agent` with is_tenant=true). Per repeat the collection is deleted
and re-created. Loads are one point per request (PUT points?wait=true), --load-workers
processes, so the operation matches Persistora's one memory per request; after the load
the driver waits until the collection is green with the optimizer idle. Queries are
POST points/query with params.hnsw_ef = --ef (approximate) or params.exact = true,
with_payload false, plus a filter agent = "0" on `filtered`.

Disk: `du -sb` of the collection directory inside the container (--container qdrant=ID).

What differs from Persistora: no API keys, TLS, audit, history or ranking; responses carry
ids and scores only.

Environment: QDRANT_URL (default http://127.0.0.1:6333).
"""

import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import harness  # noqa: E402

COLLECTION = "persistora_scale"


class QdrantAdapter(harness.Adapter):
    system = "qdrant"

    def __init__(self, args, ds):
        super().__init__(args, ds)
        self.url = os.environ.get("QDRANT_URL", "http://127.0.0.1:6333").rstrip("/")
        self.http = harness.JsonHttp(self.url)
        self.container = harness.kv_list(args.container).get("qdrant")
        self.index_wait = None

    def in_child(self):
        harness._INHERITED.append(self.http)
        self.http = harness.JsonHttp(self.url)

    def describe(self):
        info = self.http.request("GET", "/")
        return {"qdrant": {"version": info.get("version"), "commit": info.get("commit")},
                "collection": COLLECTION,
                "hnsw": {"m": 16, "ef_construct": 64, "full_scan_threshold_kb": self.args.full_scan_kb,
                         "indexing_threshold_kb": self.args.full_scan_kb},
                "insert": "PUT points?wait=true, one point per request",
                "client": "http.client keep-alive, one connection per process"}

    def reset(self):
        try:
            self.http.request("DELETE", f"/collections/{COLLECTION}")
        except RuntimeError:
            pass
        self.http.request("PUT", f"/collections/{COLLECTION}", {
            "vectors": {"size": self.args.dim, "distance": "Cosine"},
            "hnsw_config": {"m": 16, "ef_construct": 64, "full_scan_threshold": self.args.full_scan_kb},
            "optimizers_config": {"indexing_threshold": self.args.full_scan_kb},
        })
        if self.args.agents > 1:
            self.http.request("PUT", f"/collections/{COLLECTION}/index?wait=true", {
                "field_name": "agent", "field_schema": {"type": "keyword", "is_tenant": True}})

    def insert(self, i):
        agents = max(1, self.args.agents)
        self.http.request("PUT", f"/collections/{COLLECTION}/points?wait=true", {"points": [
            {"id": i, "vector": self.ds.vec(i), "payload": {"agent": str(i % agents), "text": self.ds.texts[i]}}]})
        return i

    def _collection(self):
        return self.http.request("GET", f"/collections/{COLLECTION}")["result"]

    def after_load(self):
        t = time.perf_counter()
        while True:
            c = self._collection()
            if c.get("status") == "green" and c.get("optimizer_status") == "ok":
                break
            if time.perf_counter() - t > 1800:
                raise RuntimeError(f"collection not ready: {c}")
            time.sleep(1)
        self.index_wait = round(time.perf_counter() - t, 3)
        return f"wait for status green / optimizer ok ({self.index_wait} s)"

    def count(self):
        return self.http.request("POST", f"/collections/{COLLECTION}/points/count", {"exact": True})["result"]["count"]

    def search(self, workload, strategy, q):
        body = {"query": q, "limit": self.args.k, "with_payload": False,
                "params": {"exact": True} if strategy == "exact" else {"hnsw_ef": self.args.ef}}
        if workload == "filtered":
            body["filter"] = {"must": [{"key": "agent", "match": {"value": "0"}}]}
        r = self.http.request("POST", f"/collections/{COLLECTION}/points/query", body)
        return [p["id"] for p in r["result"]["points"]], None

    def sizes(self):
        c = self._collection()
        out = {"points": c.get("points_count"), "indexed_vectors": c.get("indexed_vectors_count"),
               "segments": c.get("segments_count"), "index_wait_s": self.index_wait}
        if self.container:
            out["total_bytes"] = harness.docker_du(self.container, f"/qdrant/storage/collections/{COLLECTION}")
        return out


def main():
    def extra(ap):
        ap.add_argument("--full-scan-kb", type=int, default=1000,
                        help="hnsw full_scan_threshold and optimizer indexing_threshold (KB), as compare_qdrant.py")
    args = harness.parse(__doc__, extra)
    args.history_records = 0  # no history/update phase for Qdrant
    harness.run(QdrantAdapter, args,
                extra_notes="Qdrant REST without auth/TLS/audit/history/ranking; one point per upsert request.")


if __name__ == "__main__":
    main()
