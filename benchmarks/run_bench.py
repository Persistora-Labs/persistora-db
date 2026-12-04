#!/usr/bin/env python3
"""Reproducible Persistora retrieval benchmark (standard library only).

Measures, against a running server:
  * write throughput (memories/s) for N records with client-supplied embeddings,
  * search latency p50/p95/p99 for vector-only and hybrid queries,
  * vector recall@k versus exact brute-force cosine search over the same vectors,
    per vector_strategy (auto / approximate / exact) and, with --agents > 1, for a
    multi-agent tenant: all rows, one agent's private rows, and an agent_ids filter.

Vectors are deterministic (seeded), so runs are repeatable. Two distributions:

  * clustered (default, "representative"): real text embeddings concentrate near a
    low-dimensional manifold with topical clusters. Points are drawn from a Gaussian
    mixture (--clusters) in a --latent-dim space, mapped to --dim by a fixed random
    projection, plus small isotropic noise, then normalized. Queries are fresh draws
    from the same distribution (not copies of stored vectors).
  * uniform (stress test): isotropic random unit vectors and unrelated random queries.
    In high dimensions all distances concentrate, so "exact top-k" is nearly arbitrary
    and every approximate index scores poorly; it bounds the worst case only.
Results are written as JSON (see docs/BENCHMARKS.md for methodology and caveats).

Usage:
  PERSISTORA_URL=... PERSISTORA_ADMIN_TOKEN=... python benchmarks/run_bench.py \
      --records 10000 --dim 384 --queries 200 --k 10 --out benchmarks/results/run.json
"""

import argparse
import shlex
import subprocess
import json
import math
import os
import platform
import random
import statistics
import sys
import time
import uuid
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "sdk", "python"))
from persistora import Persistora  # noqa: E402

WORDS = ("alpha bravo charlie delta echo foxtrot golf hotel india juliet kilo lima mike "
         "november oscar papa quebec romeo sierra tango uniform victor whiskey xray yankee zulu").split()


def unit_vector(rng, dim):
    v = [rng.gauss(0.0, 1.0) for _ in range(dim)]
    n = math.sqrt(sum(x * x for x in v))
    return [x / n for x in v]


def make_sampler(rng, args):
    """Return a function drawing one unit vector from the chosen distribution."""
    if args.distribution == "uniform":
        return lambda: unit_vector(rng, args.dim)
    lat = args.latent_dim
    proj = [[rng.gauss(0.0, 1.0) for _ in range(lat)] for _ in range(args.dim)]
    centers = [[rng.gauss(0.0, 1.0) for _ in range(lat)] for _ in range(args.clusters)]

    def sample():
        c = centers[rng.randrange(len(centers))]
        z = [x + rng.gauss(0.0, args.spread) for x in c]
        v = [sum(r[i] * z[i] for i in range(lat)) + rng.gauss(0.0, args.noise) for r in proj]
        n = math.sqrt(sum(x * x for x in v))
        return [x / n for x in v]

    return sample


def pct(values, p):
    s = sorted(values)
    if not s:
        return None
    i = min(len(s) - 1, max(0, math.ceil(p / 100.0 * len(s)) - 1))
    return s[i]


def dataset(args):
    """The seeded corpus [(text, vector)] and query vectors; identical for every system
    compared (benchmarks/compare_qdrant.py imports it). Returns the rng for later use and
    `args.warmup` extra, untimed warm-up queries from the same distribution."""
    rng = random.Random(args.seed)
    sample = make_sampler(rng, args)
    corpus = []
    for i in range(args.records):
        text = " ".join(rng.choice(WORDS) for _ in range(12)) + f" record {i}"
        corpus.append((text, sample()))
    queries = [sample() for _ in range(args.queries)]
    warm = [sample() for _ in range(args.warmup)]
    return rng, corpus, queries, warm


def add_dataset_args(ap):
    ap.add_argument("--records", type=int, default=2000)
    ap.add_argument("--dim", type=int, default=384)
    ap.add_argument("--queries", type=int, default=100)
    ap.add_argument("--warmup", type=int, default=20,
                    help="untimed queries (not the measured ones) per workload and strategy before "
                         "timing, so the first strategy measured does not pay for cold caches")
    ap.add_argument("--k", type=int, default=10)
    ap.add_argument("--seed", type=int, default=42)
    ap.add_argument("--distribution", choices=("clustered", "uniform"), default="clustered")
    ap.add_argument("--latent-dim", type=int, default=24)
    ap.add_argument("--clusters", type=int, default=50)
    ap.add_argument("--spread", type=float, default=0.5, help="cluster std-dev in latent space")
    ap.add_argument("--noise", type=float, default=0.5, help="isotropic noise per output dimension")
    ap.add_argument("--agents", type=int, default=1,
                    help="writer agents; record i belongs (privately) to agent i %% agents. With >1, "
                         "also measures 'own' (agent 0 searching its private records among all) and "
                         "'filtered' (an admin filtering agent_ids=[agent 0])")


VECTOR_ONLY = {"keyword": 0, "vector": 1, "recency": 0, "importance": 0, "confidence": 0}


def exact_top_k(q, corpus, subset, k):
    """Indices of the exact top-k (cosine on unit vectors) among `subset`."""
    return sorted(subset, key=lambda j: (-sum(a * b for a, b in zip(q, corpus[j][1])), j))[:k]


def summarize(lat, recalls, paths):
    ms = lambda xs: {f"p{p}": round(pct(xs, p) * 1000, 2) for p in (50, 95, 99)}  # noqa: E731
    return {"queries": len(lat), "latency_ms": ms(lat),
            "recall_at_k_mean": round(statistics.mean(recalls), 4),
            "recall_at_k_min": min(recalls), "recall_at_k_p05": pct(recalls, 5),
            "paths": dict(sorted(paths.items()))}


def main():
    ap = argparse.ArgumentParser()
    add_dataset_args(ap)
    ap.add_argument("--concurrency", type=int, default=8)
    ap.add_argument("--strategies", default="auto,approximate,exact",
                    help="comma-separated vector_strategy values to measure (approximate = pre-0.3 behaviour)")
    ap.add_argument("--after-load", default="",
                    help="command run after loading and before any query, e.g. "
                         "'psql $OWNER_URL -c \"ANALYZE memories\"', so plans use current "
                         "statistics instead of racing autovacuum. Recorded in the output.")
    ap.add_argument("--out", default="")
    args = ap.parse_args()
    strategies = [x for x in args.strategies.split(",") if x]

    url = os.environ.get("PERSISTORA_URL", "http://127.0.0.1:8080")
    op = Persistora(url, admin_token=os.environ["PERSISTORA_ADMIN_TOKEN"], timeout=120)
    tenant = op.create_tenant(f"bench-{uuid.uuid4().hex[:8]}")
    admin = Persistora(url, api_key=tenant["api_key"], timeout=120)

    # Dedicated agents with a high rate limit so the limiter does not distort results.
    def agent(name, role):
        a = admin.agents.create(name, role=role, rate_limit_per_minute=1_000_000, query_timeout_ms=60000)
        return a["agent"]["id"], Persistora(url, api_key=a["api_key"], timeout=120)

    writers = [agent(f"bench-{i}", "writer") for i in range(max(1, args.agents))]
    reader_admin = agent("bench-admin", "admin")[1] if args.agents > 1 else None

    rng, corpus, queries, warm = dataset(args)
    model = f"bench-{args.distribution}-{args.dim}"

    def write(i):
        text, vec = corpus[i]
        db = writers[i % len(writers)][1]
        t = time.perf_counter()
        r = db.memories.create("semantic", text, embedding=vec, embedding_model=model, deduplicate=False)
        return r["memory"]["id"], time.perf_counter() - t

    t0 = time.perf_counter()
    with ThreadPoolExecutor(max_workers=args.concurrency) as ex:
        written = list(ex.map(write, range(len(corpus))))
    write_secs = time.perf_counter() - t0
    ids = [w[0] for w in written]
    write_lat = [w[1] for w in written]
    after_load = None
    if args.after_load:
        t = time.perf_counter()
        subprocess.run(shlex.split(args.after_load), check=True, stdout=subprocess.DEVNULL)
        after_load = {"command": args.after_load.split()[0], "seconds": round(time.perf_counter() - t, 3)}

    everything = range(len(corpus))
    mine = [j for j in everything if j % len(writers) == 0]
    # (name, client, subset the client should find, extra search kwargs)
    if args.agents > 1:
        workloads = [("all", reader_admin, everything, {}),
                     ("own", writers[0][1], mine, {}),
                     ("filtered", reader_admin, mine, {"agent_ids": [writers[0][0]]})]
    else:
        workloads = [("all", writers[0][1], everything, {})]

    vector, raw = {}, {}
    for name, client, subset, extra in workloads:
        exact_sets = [{ids[j] for j in exact_top_k(q, corpus, subset, args.k)} for q in queries]
        for strategy in strategies:
            for q in warm:
                client.memories.search(embedding=q, embedding_model=model, limit=args.k,
                                       weights=VECTOR_ONLY, vector_strategy=strategy, **extra)
            lat, recalls, paths = [], [], {}
            for q, exact_ids in zip(queries, exact_sets):
                t = time.perf_counter()
                r = client.memories.search(embedding=q, embedding_model=model, limit=args.k,
                                           weights=VECTOR_ONLY, vector_strategy=strategy, **extra)
                lat.append(time.perf_counter() - t)
                got = {h["memory"]["id"] for h in r["results"]}
                recalls.append(len(got & exact_ids) / min(args.k, len(exact_ids)))
                d = r.get("retrieval") or {}
                key = f"{d.get('vector_path')}/{d.get('reason')}"
                paths[key] = paths.get(key, 0) + 1
            vector.setdefault(name, {})[strategy] = summarize(lat, recalls, paths)
            raw.setdefault(name, {})[strategy] = {"latency_s": [round(x, 6) for x in lat],
                                                  "recall_at_k": recalls}

    hyb_lat = []
    for q in queries:
        t = time.perf_counter()
        workloads[0][1].memories.search(" ".join(rng.choice(WORDS) for _ in range(3)), embedding=q,
                                        embedding_model=model, limit=args.k)
        hyb_lat.append(time.perf_counter() - t)

    ms = lambda xs: {f"p{p}": round(pct(xs, p) * 1000, 2) for p in (50, 95, 99)}  # noqa: E731
    result = {
        "label": "smoke" if os.environ.get("GITHUB_ACTIONS") == "true" else "local",
        "timestamp": datetime.now(timezone.utc).isoformat(),
        # The after-load command may carry a connection string: record only its program.
        "params": {**vars(args), "after_load": (args.after_load.split() or [None])[0]},
        "environment": {"python": platform.python_version(), "machine": platform.machine(),
                        "system": platform.system(), "server": op.health()},
        "write": {"records": args.records, "seconds": round(write_secs, 3),
                  "throughput_per_s": round(args.records / write_secs, 1), "latency_ms": ms(write_lat)},
        "after_load": after_load,
        "workload_rows": {name: len(subset) for name, _, subset, _ in workloads},
        "search_vector": vector,
        "search_hybrid": {"latency_ms": ms(hyb_lat)},
        "raw": raw,
        "notes": "Client-side wall-clock latencies over HTTP/1.1 from one host; includes JSON encoding. "
                 "Exact baseline is brute-force cosine in Python over the vectors the caller may read. "
                 "'approximate' is the pre-0.3 behaviour (always the HNSW index). Runs on shared CI "
                 "runners are smoke tests, not comparable benchmarks.",
    }
    print(json.dumps({k: v for k, v in result.items() if k != "raw"}, indent=2))
    if args.out:
        os.makedirs(os.path.dirname(args.out) or ".", exist_ok=True)
        with open(args.out, "w", encoding="utf-8") as f:
            json.dump(result, f, indent=2)


if __name__ == "__main__":
    main()
