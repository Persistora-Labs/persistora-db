#!/usr/bin/env python3
"""Print a Markdown table of vector-search results from run_bench.py / compare_qdrant.py JSON files.

  python benchmarks/summarize.py bench.json qdrant.json [...]
"""

import json
import sys


def main(paths):
    print("| File | System | Label | Dataset | Workload (rows) | Strategy | p50 ms | p95 ms | p99 ms | Recall@k mean / p05 / min | Writes/s |")
    print("|---|---|---|---|---|---|---|---|---|---|---|")
    for p in paths:
        with open(p, encoding="utf-8") as f:
            r = json.load(f)
        system = r.get("system", "persistora")
        dist = r["params"].get("distribution")
        for w, strategies in r["search_vector"].items():
            for s, v in strategies.items():
                lat = v["latency_ms"]
                print(f"| {p} | {system} | {r.get('label', '?')} | {dist} | {w} ({r['workload_rows'][w]}) | {s} "
                      f"| {lat['p50']} | {lat['p95']} | {lat['p99']} "
                      f"| {v['recall_at_k_mean']} / {v['recall_at_k_p05']} / {v['recall_at_k_min']} "
                      f"| {r['write']['throughput_per_s']} |")


if __name__ == "__main__":
    main(sys.argv[1:])
