#!/usr/bin/env python3
"""Same-host comparison baseline: the run_bench.py dataset in Qdrant (standard library only).

Loads exactly the seeded corpus and queries of benchmarks/run_bench.py (same arguments
=> same vectors) into a Qdrant collection configured like Persistora's pgvector index
(HNSW m=16, ef_construct=64, cosine) and measures, over Qdrant's REST API:

  * upsert throughput (batches of --batch points, wait=true),
  * vector query latency p50/p95/p99 and recall@k versus brute force, for
      approximate  params.hnsw_ef = --ef (default 100, Persistora's default ef_search)
      exact        params.exact = true
    on the workloads `all` and, with --agents > 1, `filtered` (payload `agent` = 0, a
    keyword index with is_tenant=true, Qdrant's documented multitenancy setup).

What differs from Persistora and must be stated with any result: Qdrant here runs
without API keys, TLS, audit logging or ranking; Persistora's numbers include
authentication, row-level security, an audit write per search, hybrid ranking and JSON
of full memories. This measures the cost of those features as much as the engines.
Runs on shared CI runners are smoke tests (docs/BENCHMARKS.md rule 4).

Usage:
  QDRANT_URL=http://127.0.0.1:6333 python benchmarks/compare_qdrant.py \\
      --distribution clustered --records 10000 --dim 384 --queries 200 --agents 50 --out qdrant.json
"""

import argparse
import json
import os
import platform
import statistics
import sys
import time
import urllib.request
from datetime import datetime, timezone

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from run_bench import add_dataset_args, dataset, exact_top_k, pct  # noqa: E402

COLLECTION = "persistora_bench"


def call(base, method, path, body=None, timeout=300):
    data = None if body is None else json.dumps(body).encode()
    req = urllib.request.Request(base + path, data=data, method=method,
                                 headers={"Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=timeout) as r:
        return json.loads(r.read() or b"{}")


def main():
    ap = argparse.ArgumentParser()
    add_dataset_args(ap)
    ap.add_argument("--ef", type=int, default=100)
    ap.add_argument("--batch", type=int, default=256)
    ap.add_argument("--full-scan-kb", type=int, default=1000,
                    help="hnsw full_scan_threshold and optimizer indexing_threshold (KB)")
    ap.add_argument("--out", default="")
    args = ap.parse_args()
    base = os.environ.get("QDRANT_URL", "http://127.0.0.1:6333").rstrip("/")
    info = call(base, "GET", "/")

    _, corpus, queries, warm = dataset(args)
    agents = max(1, args.agents)
    try:
        call(base, "DELETE", f"/collections/{COLLECTION}")
    except Exception:  # noqa: BLE001 - absent collection
        pass
    # Qdrant searches small segments by full scan (hnsw_config.full_scan_threshold, and
    # no HNSW below optimizers_config.indexing_threshold, both 10 000 KB by default); a
    # 10K x 384-d collection would then never use HNSW. Lower both so "approximate"
    # really measures HNSW, as on the Persistora side. Reported in the output.
    call(base, "PUT", f"/collections/{COLLECTION}", {
        "vectors": {"size": args.dim, "distance": "Cosine"},
        "hnsw_config": {"m": 16, "ef_construct": 64, "full_scan_threshold": args.full_scan_kb},
        "optimizers_config": {"indexing_threshold": args.full_scan_kb},
    })
    if agents > 1:
        call(base, "PUT", f"/collections/{COLLECTION}/index?wait=true", {
            "field_name": "agent", "field_schema": {"type": "keyword", "is_tenant": True}})

    t0 = time.perf_counter()
    for start in range(0, len(corpus), args.batch):
        points = [{"id": i, "vector": corpus[i][1], "payload": {"agent": str(i % agents), "text": corpus[i][0]}}
                  for i in range(start, min(start + args.batch, len(corpus)))]
        call(base, "PUT", f"/collections/{COLLECTION}/points?wait=true", {"points": points})
    upsert_secs = time.perf_counter() - t0
    # Wait until the optimizer has built the index (status green, nothing pending).
    t1 = time.perf_counter()
    while True:
        c = call(base, "GET", f"/collections/{COLLECTION}")["result"]
        if c.get("status") == "green" and c.get("optimizer_status") == "ok":
            break
        if time.perf_counter() - t1 > 600:
            sys.exit(f"collection not ready: {c}")
        time.sleep(1)
    index_wait = time.perf_counter() - t1
    collection = call(base, "GET", f"/collections/{COLLECTION}")["result"]

    everything = range(len(corpus))
    mine = [j for j in everything if j % agents == 0]
    workloads = [("all", everything, None)]
    if agents > 1:
        workloads.append(("filtered", mine, {"must": [{"key": "agent", "match": {"value": "0"}}]}))
    ms = lambda xs: {f"p{p}": round(pct(xs, p) * 1000, 2) for p in (50, 95, 99)}  # noqa: E731
    vector, raw = {}, {}
    for name, subset, flt in workloads:
        exact_sets = [set(exact_top_k(q, corpus, subset, args.k)) for q in queries]
        for strategy, params in (("approximate", {"hnsw_ef": args.ef}), ("exact", {"exact": True})):
            for q in warm:  # untimed, as on the Persistora side
                body = {"query": q, "limit": args.k, "params": params, "with_payload": False}
                if flt:
                    body["filter"] = flt
                call(base, "POST", f"/collections/{COLLECTION}/points/query", body)
            lat, recalls = [], []
            for q, ex in zip(queries, exact_sets):
                body = {"query": q, "limit": args.k, "params": params, "with_payload": False}
                if flt:
                    body["filter"] = flt
                t = time.perf_counter()
                r = call(base, "POST", f"/collections/{COLLECTION}/points/query", body)
                lat.append(time.perf_counter() - t)
                got = {p["id"] for p in r["result"]["points"]}
                recalls.append(len(got & ex) / min(args.k, len(ex)))
            vector.setdefault(name, {})[strategy] = {
                "queries": len(lat), "latency_ms": ms(lat),
                "recall_at_k_mean": round(statistics.mean(recalls), 4),
                "recall_at_k_min": min(recalls), "recall_at_k_p05": pct(recalls, 5)}
            raw.setdefault(name, {})[strategy] = {"latency_s": [round(x, 6) for x in lat], "recall_at_k": recalls}

    result = {
        "label": "smoke" if os.environ.get("GITHUB_ACTIONS") == "true" else "local",
        "system": "qdrant", "qdrant": {"version": info.get("version"), "commit": info.get("commit")},
        "timestamp": datetime.now(timezone.utc).isoformat(), "params": vars(args),
        "environment": {"python": platform.python_version(), "machine": platform.machine(),
                        "system": platform.system()},
        "collection": {"points": collection.get("points_count"),
                       "indexed_vectors": collection.get("indexed_vectors_count"),
                       "hnsw_config": collection.get("config", {}).get("hnsw_config"),
                       "optimizer_config": collection.get("config", {}).get("optimizer_config"),
                       "segments": collection.get("segments_count")},
        "write": {"records": len(corpus), "seconds": round(upsert_secs, 3),
                  "throughput_per_s": round(len(corpus) / upsert_secs, 1), "index_wait_s": round(index_wait, 3)},
        "workload_rows": {name: len(subset) for name, subset, _ in workloads},
        "search_vector": vector, "raw": raw,
        "notes": "Qdrant REST, no auth/TLS/audit/ranking, batched upserts; Persistora numbers include auth, "
                 "RLS, audit and ranking, with one HTTP request per memory written.",
    }
    print(json.dumps({k: v for k, v in result.items() if k != "raw"}, indent=2))
    if args.out:
        with open(args.out, "w", encoding="utf-8") as f:
            json.dump(result, f, indent=2)


if __name__ == "__main__":
    main()
