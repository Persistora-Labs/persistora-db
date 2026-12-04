#!/usr/bin/env python3
"""Markdown summary of scale-benchmark JSON files (scale_persistora.py, compare_pgvector.py,
scale_qdrant.py): means over repeats with [min-max] and coefficient of variation.

  python benchmarks/scale/report.py scale-*.json > summary.md
"""

import json
import sys

ORDER = {"persistora": 0, "pgvector": 1, "qdrant": 2}
MIB = 1024 * 1024


def fmt(a, digits=2, spread=True):
    """agg dict -> 'mean [min-max] cv%'."""
    if not isinstance(a, dict) or a.get("mean") is None:
        return "n/a"
    s = f"{a['mean']:.{digits}f}"
    if spread and a.get("n", 1) > 1:
        s += f" [{a['min']:.{digits}f}–{a['max']:.{digits}f}] CV {a['cv'] * 100:.1f}%"
    return s


def cv(a):
    return f"{a['cv'] * 100:.1f}%" if isinstance(a, dict) and a.get("n", 1) > 1 else "–"


def get(d, *path):
    for p in path:
        if not isinstance(d, dict) or p not in d:
            return None
        d = d[p]
    return d


def mean_of(reps, *path):
    xs = [get(r, *path) for r in reps]
    xs = [x for x in xs if isinstance(x, (int, float))]
    return sum(xs) / len(xs) if xs else None


def max_of(reps, *path):
    xs = [get(r, *path) for r in reps]
    xs = [x for x in xs if isinstance(x, (int, float))]
    return max(xs) if xs else None


def n(x, digits=1):
    return "n/a" if x is None else f"{x:.{digits}f}"


def main(paths):
    runs = []
    for p in paths:
        with open(p, encoding="utf-8") as f:
            r = json.load(f)
        r["_file"] = p
        runs.append(r)
    if not runs:
        sys.exit("no input files")
    runs.sort(key=lambda r: (r["params"]["distribution"] != "clustered", r["params"]["distribution"],
                             ORDER.get(r["system"], 9)))
    first = runs[0]
    rn = first.get("runner", {})
    cpu = rn.get("lscpu", {})
    out = print
    out(f"# Scale benchmark: Persistora vs plain pgvector vs Qdrant ({first['params']['records']:,} records, "
        f"dim {first['params']['dim']}, k {first['params']['k']})")
    out()
    out(f"**Conditions: {first.get('conditions')}.** Label `{first.get('label')}`. One runner; the "
        "client, Persistora, both PostgreSQL containers and Qdrant share its CPUs and disk, and run one "
        "system at a time. Means over repeats, `[min–max]` and coefficient of variation (CV = sample "
        "stdev / mean). Not a ranking of the engines on dedicated hardware.")
    out()
    out(f"- Commit: `{first.get('commit')}`; started {first.get('timestamp')}")
    out(f"- Runner: {cpu.get('Model name', '?')}; {cpu.get('CPU(s)', rn.get('nproc'))} vCPU "
        f"({cpu.get('Thread(s) per core', '?')} threads/core); RAM {get(rn, 'memory_mib', 'total')} MiB; "
        f"root disk {get(rn, 'disk_root_mib', 'size')} MiB ({get(rn, 'disk_root_mib', 'avail')} MiB free at start); "
        f"image {get(rn, 'runner', 'ImageOS')} {get(rn, 'runner', 'ImageVersion')}; kernel {rn.get('kernel')}")
    for r in runs:
        si = r.get("system_info", {})
        if r["system"] in ("persistora", "pgvector") and si.get("postgres"):
            out(f"- {r['system']} ({r['params']['distribution']}): {si['postgres'].split(' on ')[0]}, "
                f"pgvector {si.get('pgvector')}, settings {json.dumps(si.get('settings'))}")
        if r["system"] == "qdrant":
            out(f"- qdrant ({r['params']['distribution']}): {json.dumps(si.get('qdrant'))}, {json.dumps(si.get('hnsw'))}")
        if r["system"] == "persistora":
            out(f"- persistora server: {json.dumps(si.get('server'))}, env {json.dumps(si.get('server_env'))}")
    p = first["params"]
    out(f"- Data: run_bench.py dataset, seed {p['seed']}, {p['queries']} queries + {p['warmup']} warm-up per "
        f"workload/strategy, {p['agents']} agents (filtered = agent 0's records), load "
        f"{p['load_workers']} client processes (one record per request), concurrent phase "
        f"{p['concurrency']} processes x {p['concurrent_queries']} queries; HNSW m 16, ef_construction 64, "
        f"ef_search {p['ef']}.")
    out()

    dists = []
    for r in runs:
        if r["params"]["distribution"] not in dists:
            dists.append(r["params"]["distribution"])
    for dist in dists:
        rs = [r for r in runs if r["params"]["distribution"] == dist]
        reps = rs[0]["params"]["repeats"]
        out(f"## {dist} ({rs[0]['params']['records']:,} records, {reps} repeat(s))")
        out()
        out("### Insert (empty store, index present, one record per request)")
        out()
        out("| System | Writes/s | Write p50 ms | p95 ms | p99 ms | After-load step |")
        out("|---|---|---|---|---|---|")
        for r in rs:
            a = r["aggregate"]["write"]
            al = r["repeats"][-1].get("after_load", {})
            out(f"| {r['system']} | {fmt(a['throughput_per_s'], 1)} | {fmt(get(a, 'latency_ms', 'p50'))} "
                f"| {fmt(get(a, 'latency_ms', 'p95'), spread=False)} (CV {cv(get(a, 'latency_ms', 'p95'))}) "
                f"| {fmt(get(a, 'latency_ms', 'p99'), spread=False)} (CV {cv(get(a, 'latency_ms', 'p99'))}) "
                f"| {al.get('what')} |")
        out()
        out("### Sequential vector top-k (one client connection)")
        out()
        out("| Workload (rows) | System | Strategy | p50 ms | p95 ms | p99 ms | Recall@k mean / min | Path (Persistora) |")
        out("|---|---|---|---|---|---|---|---|")
        for w in rs[0]["workload_rows"]:
            for r in rs:
                for s, a in r["aggregate"]["search_vector"].get(w, {}).items():
                    lat = a["latency_ms"]
                    paths = r["repeats"][-1]["search_vector"][w][s].get("paths")
                    out(f"| {w} ({r['workload_rows'][w]:,}) | {r['system']} | {s} | {fmt(lat['p50'])} "
                        f"| {fmt(lat['p95'], spread=False)} (CV {cv(lat['p95'])}) "
                        f"| {fmt(lat['p99'], spread=False)} (CV {cv(lat['p99'])}) "
                        f"| {fmt(a['recall_at_k_mean'], 4, False)} / {fmt(a['recall_at_k_min'], 2, False)} "
                        f"| {', '.join(f'{k}: {v}' for k, v in (paths or {}).items()) or '–'} |")
        out()
        out("### Concurrent queries (approximate, `all`)")
        out()
        out("| System | Processes | Queries/s | p50 ms under load | p99 ms under load |")
        out("|---|---|---|---|---|")
        for r in rs:
            a = r["aggregate"]["concurrent"]
            out(f"| {r['system']} | {r['params']['concurrency']} | {fmt(a['qps'], 1)} "
                f"| {fmt(get(a, 'latency_ms', 'p50'))} | {fmt(get(a, 'latency_ms', 'p99'), spread=False)} "
                f"(CV {cv(get(a, 'latency_ms', 'p99'))}) |")
        out()
        out("### Resources (CPU % of one core; mean of per-repeat means / max of maxima)")
        out()
        out("| System | Phase | Component | CPU % mean | CPU % max | RAM MiB mean | RAM MiB max |")
        out("|---|---|---|---|---|---|---|")
        for r in rs:
            for phase in ("resources_load", "resources_query"):
                names = sorted({k for rep in r["repeats"] for k in (rep.get(phase) or {})})
                for comp in names:
                    out(f"| {r['system']} | {phase.split('_')[1]} | {comp} "
                        f"| {n(mean_of(r['repeats'], phase, comp, 'cpu_pct_mean'))} "
                        f"| {n(max_of(r['repeats'], phase, comp, 'cpu_pct_max'))} "
                        f"| {n(mean_of(r['repeats'], phase, comp, 'mem_mib_mean'), 0)} "
                        f"| {n(max_of(r['repeats'], phase, comp, 'mem_mib_max'), 0)} |")
        out()
        out("### Disk after load and queries (last repeat)")
        out()
        out("| System | Total MiB | Details |")
        out("|---|---|---|")
        for r in rs:
            s = r["repeats"][-1].get("sizes", {})
            tot = s.get("total_bytes")
            det = ", ".join(f"{k} {v / MIB:.1f} MiB" if k.endswith("bytes") and isinstance(v, (int, float))
                            else f"{k} {v}" for k, v in s.items() if k != "total_bytes")
            out(f"| {r['system']} | {n(tot / MIB if tot else None)} (CV {cv(get(r, 'aggregate', 'sizes', 'total_bytes'))}) | {det} |")
        out()
        ups = [r for r in rs if r.get("updates")]
        if ups:
            out("### Updates and history growth")
            out()
            out("| System | Updates | Updates/s | p50 / p99 ms | Growth per update | Notes |")
            out("|---|---|---|---|---|---|")
            for r in ups:
                u = r["updates"]
                if r["system"] == "persistora":
                    g = (f"memory_versions {u['memory_versions_bytes_per_update']:.0f} B "
                         f"({u['memory_versions_rows_per_update']} rows), memories {u['memories_bytes_per_update']:.0f} B, "
                         f"audit {u['audit_bytes_per_update']:.0f} B, total {u['total_bytes_per_update']:.0f} B")
                else:
                    g = f"table+indexes {u['growth_bytes_per_update']:.0f} B"
                out(f"| {r['system']} | {u['records']} x {u['rounds']} | {u['updates_per_s']} "
                    f"| {u['latency_ms']['p50']} / {u['latency_ms']['p99']} | {g} | {u['kind']} |")
            out()
        by = {r["system"]: r for r in rs}
        if "persistora" in by and len(by) > 1:
            out("### Ratios (Persistora / other, means; > 1 means Persistora is slower or larger)")
            out()
            out("| Metric | vs pgvector | vs Qdrant |")
            out("|---|---|---|")
            c = by["persistora"]

            def ratio(other, fn, invert=False):
                if other not in by:
                    return "–"
                a, b = fn(c), fn(by[other])
                if not a or not b:
                    return "n/a"
                return f"{(b / a if invert else a / b):.2f}x"
            metrics = [("Write time per record (1 / writes/s)", lambda r: r["write"]["throughput_per_s"], True),
                       ("Concurrent query time (1 / qps)", lambda r: r["concurrent"]["qps"], True),
                       ("Disk total", lambda r: r["repeats"][-1]["sizes"].get("total_bytes"), False)]
            for w in rs[0]["workload_rows"]:
                for s in ("approximate", "exact"):
                    metrics.append((f"{w} {s} p50", lambda r, w=w, s=s: get(r, "search_vector", w, s, "latency_ms", "p50"), False))
                    metrics.append((f"{w} {s} p99", lambda r, w=w, s=s: get(r, "search_vector", w, s, "latency_ms", "p99"), False))
            for name, fn, inv in metrics:
                out(f"| {name} | {ratio('pgvector', fn, inv)} | {ratio('qdrant', fn, inv)} |")
            out()
    out("Files: " + ", ".join(f"`{r['_file']}`" for r in runs))


if __name__ == "__main__":
    main(sys.argv[1:])
