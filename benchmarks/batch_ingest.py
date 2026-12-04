#!/usr/bin/env python3
"""Ingestion throughput: POST /v1/memories (one per request) vs POST /v1/memories/batch.

Same seeded records as benchmarks/run_bench.py (texts + client-supplied embeddings), the
same number of client workers (threads, one keep-alive connection each) and the same
per-record guarantees in every mode: each memory is validated, written with one
`memory_versions` row and one `audit_events` row in the transaction that creates it,
under the agent's RLS scope. Each mode loads into a fresh tenant (so deduplication and
idempotency state never carry over); the tables are not emptied between modes, so later
modes insert into larger indexes (the order is recorded; use --reverse to check it).

  --with-keys   every record carries an idempotency key and deduplication is on
                (exactly-once + dedup locks); default: no key, deduplicate=false
                (what the scale benchmark loads with)

With PERSISTORA_MAINT_DATABASE_URL and `psql` on PATH, it also verifies per mode that
memories, memory_versions and audit_events each grew by exactly --records rows for the
mode's tenant (the guarantees above), and reports bytes per record.

Environment: PERSISTORA_URL (default http://127.0.0.1:8080), PERSISTORA_ADMIN_TOKEN.
Stdlib only. Results are smoke numbers on whatever host runs it: label them.
"""

import argparse
import http.client
import json
import os
import shutil
import statistics
import subprocess
import sys
import threading
import time
import urllib.parse
import uuid
from datetime import datetime, timezone

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from run_bench import add_dataset_args, dataset, pct  # noqa: E402


class Http:
    def __init__(self, base, key=None, admin=None):
        u = urllib.parse.urlparse(base)
        self.host, self.port = u.hostname, u.port or 80
        self.headers = {"Content-Type": "application/json"}
        if key:
            self.headers["Authorization"] = f"Bearer {key}"
        if admin:
            self.headers["Authorization"] = f"Bearer {admin}"
        self.conn = None

    def post(self, path, body):
        data = json.dumps(body).encode()
        for attempt in range(2):
            if self.conn is None:
                self.conn = http.client.HTTPConnection(self.host, self.port, timeout=300)
            try:
                self.conn.request("POST", path, data, self.headers)
                r = self.conn.getresponse()
                raw = r.read()
                if r.status >= 300:
                    raise RuntimeError(f"{path}: HTTP {r.status} {raw[:300]!r}")
                return json.loads(raw)
            except (http.client.HTTPException, ConnectionError):
                self.conn = None
                if attempt:
                    raise
        raise AssertionError("unreachable")


def psql(url, sql):
    out = subprocess.run(["psql", url, "-XAtqc", sql], check=True, capture_output=True, text=True)
    return out.stdout.strip()


def table_counts(url, tenant):
    q = ("SELECT (SELECT count(*) FROM memories WHERE tenant_id = '{t}'), "
         "(SELECT count(*) FROM memory_versions WHERE tenant_id = '{t}'), "
         "(SELECT count(*) FROM audit_events WHERE tenant_id = '{t}' AND action = 'memory.create'), "
         "pg_total_relation_size('memories') + pg_total_relation_size('memory_versions') "
         "+ pg_total_relation_size('audit_events')").format(t=tenant)
    return [int(x) for x in psql(url, q).split("|")]


def run_mode(args, corpus, size, model):
    base = args.url
    admin = Http(base, admin=os.environ["PERSISTORA_ADMIN_TOKEN"])
    tenant = admin.post("/v1/admin/tenants", {"name": f"ingest-{size}-{uuid.uuid4().hex[:8]}"})
    tadmin = Http(base, key=tenant["api_key"])
    w = tadmin.post("/v1/agents", {"name": "ingest-writer", "role": "writer",
                                   "rate_limit_per_minute": 1_000_000, "query_timeout_ms": 60000})
    key = w["api_key"]
    tenant_id = tenant["tenant_id"]
    run = uuid.uuid4().hex[:8]

    def body(i):
        text, vec = corpus[i]
        b = {"memory_type": "semantic", "content": text, "embedding": vec, "embedding_model": model}
        if args.with_keys:
            b["idempotency_key"] = f"{run}-{i}"
        else:
            b["deduplicate"] = False
        return b

    n = len(corpus)
    chunks = [list(range(s, min(n, s + size))) for s in range(0, n, size)]
    lock = threading.Lock()
    nxt = [0]
    lat, errors = [], []

    def worker():
        h = Http(base, key=key)
        mine = []
        while True:
            with lock:
                if nxt[0] >= len(chunks):
                    break
                c = chunks[nxt[0]]
                nxt[0] += 1
            try:
                t = time.perf_counter()
                if size == 1:
                    h.post("/v1/memories", body(c[0]))
                else:
                    r = h.post("/v1/memories/batch", {"memories": [body(i) for i in c]})
                    if not r["committed"] or r["created"] != len(c):
                        raise RuntimeError(f"batch not fully created: {r.get('error')}")
                mine.append(time.perf_counter() - t)
            except Exception as e:  # noqa: BLE001
                errors.append(str(e))
                break
        with lock:
            lat.extend(mine)

    before = table_counts(args.maint, tenant_id) if args.maint else None
    t0 = time.perf_counter()
    threads = [threading.Thread(target=worker) for _ in range(args.workers)]
    for t in threads:
        t.start()
    for t in threads:
        t.join()
    secs = time.perf_counter() - t0
    if errors:
        raise SystemExit(f"mode {size}: {errors[0]}")
    out = {
        "mode": "single" if size == 1 else f"batch_{size}",
        "batch_size": size,
        "records": n,
        "requests": len(lat),
        "seconds": round(secs, 3),
        "records_per_s": round(n / secs, 1),
        "request_latency_ms": {f"p{p}": round(pct(lat, p) * 1000, 2) for p in (50, 95, 99)},
        "request_latency_mean_ms": round(statistics.mean(lat) * 1000, 2),
    }
    if args.maint:
        after = table_counts(args.maint, tenant_id)
        grown = [a - b for a, b in zip(after[:3], before[:3])]
        out["verified_rows"] = {"memories": grown[0], "memory_versions": grown[1], "audit_events": grown[2]}
        out["verified"] = grown == [n, n, n]
        out["bytes_per_record"] = round((after[3] - before[3]) / n, 1)
        if not out["verified"]:
            raise SystemExit(f"mode {size}: expected {n} rows per table, got {grown}")
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    add_dataset_args(ap)
    ap.set_defaults(records=20000, queries=0, warmup=0)
    ap.add_argument("--workers", type=int, default=8)
    ap.add_argument("--batch-sizes", default="1,10,50,100,500", help="1 = the single-record API")
    ap.add_argument("--with-keys", action="store_true")
    ap.add_argument("--reverse", action="store_true", help="run the modes in reverse order")
    ap.add_argument("--out")
    args = ap.parse_args()
    args.url = os.environ.get("PERSISTORA_URL", "http://127.0.0.1:8080")
    args.maint = os.environ.get("PERSISTORA_MAINT_DATABASE_URL") if shutil.which("psql") else None
    sizes = [int(s) for s in args.batch_sizes.split(",")]
    if args.reverse:
        sizes.reverse()
    _, corpus, _, _ = dataset(args)
    model = f"ingest-{args.distribution}-{args.dim}"
    results = []
    for s in sizes:
        r = run_mode(args, corpus, s, model)
        print(json.dumps(r), file=sys.stderr, flush=True)
        results.append(r)
    single = next((r for r in results if r["batch_size"] == 1), None)
    if single:
        for r in results:
            r["speedup_vs_single"] = round(r["records_per_s"] / single["records_per_s"], 2)
    doc = {
        "label": "smoke (shared runner or local host; not authoritative)",
        "timestamp": datetime.now(timezone.utc).isoformat(),
        "params": {"records": args.records, "dim": args.dim, "workers": args.workers,
                   "distribution": args.distribution, "seed": args.seed, "with_keys": args.with_keys,
                   "order": [r["mode"] for r in results]},
        "guarantees": "per record: validation, RLS scope, one memories row, one memory_versions row, "
                      "one audit_events row, in the creating transaction"
                      + ("; idempotency key + deduplication" if args.with_keys else "; deduplicate=false"),
        "results": results,
    }
    text = json.dumps(doc, indent=2)
    if args.out:
        with open(args.out, "w", encoding="utf-8") as f:
            f.write(text)
    print(text)
    print("\n| mode | records/s | speedup | request p50 / p95 / p99 ms | bytes/record | verified |")
    print("|---|---|---|---|---|---|")
    for r in results:
        lm = r["request_latency_ms"]
        print(f"| {r['mode']} | {r['records_per_s']} | {r.get('speedup_vs_single', '–')} | "
              f"{lm['p50']} / {lm['p95']} / {lm['p99']} | {r.get('bytes_per_record', '–')} | "
              f"{r.get('verified', '–')} |")


if __name__ == "__main__":
    main()
