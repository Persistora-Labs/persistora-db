#!/usr/bin/env python3
"""Reproducible Cognivex retrieval benchmark (standard library only).

Measures, against a running server:
  * write throughput (memories/s) for N records with client-supplied embeddings,
  * search latency p50/p95/p99 for vector-only and hybrid queries,
  * vector recall@k versus exact brute-force cosine search over the same vectors.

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
  COGNIVEX_URL=... COGNIVEX_ADMIN_TOKEN=... python benchmarks/run_bench.py \
      --records 10000 --dim 384 --queries 200 --k 10 --out benchmarks/results/run.json
"""

import argparse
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
from cognivex import Cognivex  # noqa: E402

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


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--records", type=int, default=2000)
    ap.add_argument("--dim", type=int, default=384)
    ap.add_argument("--queries", type=int, default=100)
    ap.add_argument("--k", type=int, default=10)
    ap.add_argument("--concurrency", type=int, default=8)
    ap.add_argument("--seed", type=int, default=42)
    ap.add_argument("--distribution", choices=("clustered", "uniform"), default="clustered")
    ap.add_argument("--latent-dim", type=int, default=24)
    ap.add_argument("--clusters", type=int, default=50)
    ap.add_argument("--spread", type=float, default=0.5, help="cluster std-dev in latent space")
    ap.add_argument("--noise", type=float, default=0.5, help="isotropic noise per output dimension")
    ap.add_argument("--out", default="")
    args = ap.parse_args()

    url = os.environ.get("COGNIVEX_URL", "http://127.0.0.1:8080")
    op = Cognivex(url, admin_token=os.environ["COGNIVEX_ADMIN_TOKEN"], timeout=120)
    tenant = op.create_tenant(f"bench-{uuid.uuid4().hex[:8]}")
    admin = Cognivex(url, api_key=tenant["api_key"], timeout=120)
    # A dedicated agent with a high rate limit so the limiter does not distort results.
    agent = admin.agents.create("bench", role="writer", rate_limit_per_minute=1_000_000, query_timeout_ms=60000)
    db = Cognivex(url, api_key=agent["api_key"], timeout=120)

    rng = random.Random(args.seed)
    model = f"bench-{args.distribution}-{args.dim}"
    sample = make_sampler(rng, args)
    corpus = []
    for i in range(args.records):
        text = " ".join(rng.choice(WORDS) for _ in range(12)) + f" record {i}"
        corpus.append((text, sample()))

    def write(item):
        text, vec = item
        t = time.perf_counter()
        r = db.memories.create("semantic", text, embedding=vec, embedding_model=model, deduplicate=False)
        return r["memory"]["id"], time.perf_counter() - t

    t0 = time.perf_counter()
    with ThreadPoolExecutor(max_workers=args.concurrency) as ex:
        written = list(ex.map(write, corpus))
    write_secs = time.perf_counter() - t0
    ids = [w[0] for w in written]
    write_lat = [w[1] for w in written]

    queries = [sample() for _ in range(args.queries)]
    vec_lat, hyb_lat, recalls = [], [], []
    for q in queries:
        exact = sorted(range(len(corpus)), key=lambda j: -sum(a * b for a, b in zip(q, corpus[j][1])))[: args.k]
        exact_ids = {ids[j] for j in exact}
        t = time.perf_counter()
        r = db.memories.search(embedding=q, embedding_model=model, limit=args.k,
                               weights={"keyword": 0, "vector": 1, "recency": 0, "importance": 0, "confidence": 0})
        vec_lat.append(time.perf_counter() - t)
        got = {h["memory"]["id"] for h in r["results"]}
        recalls.append(len(got & exact_ids) / args.k)
        t = time.perf_counter()
        db.memories.search(" ".join(rng.choice(WORDS) for _ in range(3)), embedding=q,
                           embedding_model=model, limit=args.k)
        hyb_lat.append(time.perf_counter() - t)

    ms = lambda xs: {f"p{p}": round(pct(xs, p) * 1000, 2) for p in (50, 95, 99)}  # noqa: E731
    result = {
        "timestamp": datetime.now(timezone.utc).isoformat(),
        "params": vars(args),
        "environment": {"python": platform.python_version(), "machine": platform.machine(),
                        "system": platform.system(), "server": op.health()},
        "write": {"records": args.records, "seconds": round(write_secs, 3),
                  "throughput_per_s": round(args.records / write_secs, 1), "latency_ms": ms(write_lat)},
        "search_vector": {"latency_ms": ms(vec_lat), "recall_at_k_mean": round(statistics.mean(recalls), 4),
                          "recall_at_k_min": min(recalls),
                          "recall_at_k_p05": pct(recalls, 5)},
        "search_hybrid": {"latency_ms": ms(hyb_lat)},
        "notes": "Client-side wall-clock latencies over HTTP/1.1 from one host; includes JSON encoding. "
                 "Exact baseline is brute-force cosine in Python over the same vectors.",
    }
    print(json.dumps(result, indent=2))
    if args.out:
        os.makedirs(os.path.dirname(args.out) or ".", exist_ok=True)
        with open(args.out, "w", encoding="utf-8") as f:
            json.dump(result, f, indent=2)


if __name__ == "__main__":
    main()
