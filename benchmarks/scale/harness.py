#!/usr/bin/env python3
"""Shared driver for the scale benchmarks (Persistora vs plain pgvector vs Qdrant).

Every system is measured by the same code path, so the numbers differ only by the
system under test:

  1. the dataset of benchmarks/run_bench.py (same arguments => same seeded vectors,
     texts and queries as run_bench.py and compare_qdrant.py), generated once in pure
     Python and cached as float32 (what all three systems store);
  2. exact ground truth with numpy (cosine, ties by record index), per workload:
     `all` (every record) and, with --agents > 1, `filtered` (agent 0's records);
  3. per repeat: reset to an empty store, load all records (--load-workers processes,
     one record per request/statement), after-load step (ANALYZE / wait for the index),
     untimed warm-up queries, timed sequential queries (latency p50/p95/p99, recall@k)
     per workload and strategy, then a concurrent phase (--concurrency processes,
     --concurrent-queries approximate queries on `all`) for throughput;
  4. resource samples during the load and query phases: `docker stats --no-stream` for
     the given containers, /proc for the given host processes and the whole host;
  5. disk sizes after each repeat; mean / min / max / coefficient of variation across
     repeats.

Requires numpy (pip). The plain-pgvector side also needs psycopg 3. Results are JSON;
the top-level `write` and `search_vector` hold the mean over repeats so that
benchmarks/summarize.py can read them; `aggregate` and `repeats` hold the spread.
"""

import argparse
import hashlib
import http.client
import json
import multiprocessing as mp
import os
import platform
import statistics
import subprocess
import sys
import threading
import time
import urllib.parse
from datetime import datetime, timezone

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE))  # benchmarks/ (run_bench.py)
from run_bench import add_dataset_args, dataset, pct  # noqa: E402

try:
    import numpy as np
except ImportError:  # pragma: no cover - reported by main()
    np = None

RUNNER_LABEL = "shared GitHub runner (ubuntu-latest), not authoritative"
DATASET_KEYS = ("records", "dim", "queries", "warmup", "seed", "distribution",
                "latent_dim", "clusters", "spread", "noise")


# ----------------------------------------------------------------------------- arguments

def add_scale_args(ap):
    add_dataset_args(ap)
    ap.add_argument("--repeats", type=int, default=1, help="full reset + load + query cycles")
    ap.add_argument("--load-workers", type=int, default=8,
                    help="client processes for the load, one record per request/statement")
    ap.add_argument("--concurrency", type=int, default=8, help="client processes for the concurrent phase")
    ap.add_argument("--concurrent-queries", type=int, default=2000,
                    help="approximate queries on `all` in the concurrent phase (cycling the query set)")
    ap.add_argument("--ef", type=int, default=100, help="HNSW ef_search / hnsw_ef (Persistora's default)")
    ap.add_argument("--history-records", type=int, default=1000,
                    help="records updated in the update/history phase (0 = skip)")
    ap.add_argument("--history-rounds", type=int, default=5, help="updates per record in that phase")
    ap.add_argument("--cache-dir", default=".bench-cache", help="dataset cache (npz)")
    ap.add_argument("--container", action="append", default=[], metavar="NAME=ID",
                    help="docker container to sample with `docker stats` (repeatable)")
    ap.add_argument("--pid", action="append", default=[], metavar="NAME=PID",
                    help="host process to sample from /proc (repeatable)")
    ap.add_argument("--sample-interval", type=float, default=1.0)
    ap.add_argument("--out", default="")


def kv_list(items):
    out = {}
    for it in items:
        name, _, val = it.partition("=")
        if name and val:
            out[name] = val
    return out


# ----------------------------------------------------------------------------- dataset

class Dataset:
    def __init__(self, texts, vectors, queries, warm, path, gen_seconds):
        self.texts, self.vectors, self.queries, self.warm = texts, vectors, queries, warm
        self.path, self.gen_seconds = path, gen_seconds

    def vec(self, i):
        return self.vectors[i].tolist()


def load_dataset(args):
    """run_bench.dataset(args), cached as float32 arrays. All systems store float32, so
    sending the float32 values makes every system store bit-identical vectors."""
    key = {k: getattr(args, k) for k in DATASET_KEYS}
    digest = hashlib.sha256(json.dumps(key, sort_keys=True).encode()).hexdigest()[:16]
    os.makedirs(args.cache_dir, exist_ok=True)
    path = os.path.join(args.cache_dir, f"dataset-{args.distribution}-{args.records}-{digest}.npz")
    gen = None
    if not os.path.exists(path):
        t = time.perf_counter()
        _, corpus, queries, warm = dataset(args)
        texts = np.array([c[0] for c in corpus])
        vectors = np.array([c[1] for c in corpus], dtype=np.float32)
        del corpus
        tmp = path + ".tmp.npz"
        np.savez(tmp, texts=texts, vectors=vectors, queries=np.array(queries, dtype=np.float32),
                 warm=np.array(warm, dtype=np.float32).reshape(len(warm), args.dim),
                 key=np.array(json.dumps(key, sort_keys=True)))
        os.replace(tmp, path)
        gen = round(time.perf_counter() - t, 1)
    z = np.load(path)
    return Dataset([str(s) for s in z["texts"]], z["vectors"], z["queries"], z["warm"], path, gen)


def workloads_for(args):
    n, agents = args.records, max(1, args.agents)
    wl = [("all", np.arange(n))]
    if agents > 1:
        wl.append(("filtered", np.arange(0, n, agents)))  # record i belongs to agent i % agents
    return wl


def ground_truth(ds, subset, k):
    """Exact top-k record indices per query (cosine on the stored float32 values, ties by index)."""
    v = ds.vectors[subset].astype(np.float64)
    v /= np.linalg.norm(v, axis=1)[:, None]
    q = ds.queries.astype(np.float64)
    q /= np.linalg.norm(q, axis=1)[:, None]
    out = []
    width = min(len(subset), k + 16)
    for start in range(0, len(q), 50):
        sims = q[start:start + 50] @ v.T
        for row in sims:
            cand = np.argpartition(-row, width - 1)[:width] if width < len(row) else np.arange(len(row))
            best = sorted(cand.tolist(), key=lambda j: (-row[j], int(subset[j])))[:k]
            out.append({int(subset[j]) for j in best})
    return out


# ----------------------------------------------------------------------------- statistics

def lat_ms(xs):
    return {f"p{p}": round(pct(xs, p) * 1000, 3) for p in (50, 95, 99)}


def agg(values):
    """mean / min / max / coefficient of variation (sample stdev / mean) of a repeat series."""
    xs = [x for x in values if isinstance(x, (int, float)) and not isinstance(x, bool)]
    if not xs:
        return None
    mean = statistics.fmean(xs)
    cv = statistics.stdev(xs) / mean if len(xs) > 1 and mean else 0.0
    return {"n": len(xs), "mean": round(mean, 4), "min": round(min(xs), 4), "max": round(max(xs), 4),
            "cv": round(cv, 4), "values": [round(x, 4) for x in xs]}


def aggregate_tree(trees):
    """Aggregate a list of identically shaped nested dicts of numbers into {leaf: agg(...)}."""
    first = trees[0]
    if isinstance(first, dict):
        return {k: aggregate_tree([t[k] for t in trees if isinstance(t, dict) and k in t])
                for k in first if all(isinstance(t, dict) and k in t for t in trees)}
    if isinstance(first, (int, float)) and not isinstance(first, bool):
        return agg(trees)
    return None


def mean_tree(tree):
    """{leaf: agg} -> {leaf: mean}, dropping non-numeric leaves."""
    if isinstance(tree, dict) and "mean" in tree and "cv" in tree:
        return tree["mean"]
    if isinstance(tree, dict):
        out = {k: mean_tree(v) for k, v in tree.items()}
        return {k: v for k, v in out.items() if v is not None}
    return None


# ----------------------------------------------------------------------------- runner info

def sh(cmd, timeout=30):
    try:
        r = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout)
        return r.stdout if r.returncode == 0 else None
    except (OSError, subprocess.SubprocessError):
        return None


def runner_info():
    info = {"label": RUNNER_LABEL, "nproc": os.cpu_count(), "system": platform.system(),
            "kernel": platform.release(), "machine": platform.machine(),
            "python": platform.python_version(),
            "runner": {k: os.environ.get(k) for k in ("RUNNER_NAME", "RUNNER_OS", "RUNNER_ARCH",
                                                      "ImageOS", "ImageVersion")}}
    lscpu = sh(["lscpu"])
    if lscpu:
        keep = ("Model name", "CPU(s)", "Thread(s) per core", "Core(s) per socket", "Socket(s)",
                "CPU max MHz", "L3 cache", "Hypervisor vendor", "Virtualization type")
        info["lscpu"] = {k.strip(): v.strip() for k, _, v in (ln.partition(":") for ln in lscpu.splitlines())
                         if k.strip() in keep}
    free = sh(["free", "-m"])
    if free:
        for ln in free.splitlines():
            if ln.startswith("Mem:"):
                f = ln.split()
                info["memory_mib"] = {"total": int(f[1]), "used": int(f[2]), "free": int(f[3]),
                                      "available": int(f[-1])}
    df = sh(["df", "-BM", "--output=size,avail", "/"])
    if df:
        lines = df.split("\n")
        if len(lines) > 1 and lines[1].split():
            size, avail = lines[1].split()[:2]
            info["disk_root_mib"] = {"size": int(size.rstrip("M")), "avail": int(avail.rstrip("M"))}
    return info


# ----------------------------------------------------------------------------- resources

def _mib(s):
    s = s.strip()
    units = {"B": 1 / 1048576, "KiB": 1 / 1024, "kB": 1 / 1024, "MiB": 1, "MB": 1,
             "GiB": 1024, "GB": 1024, "TiB": 1048576}
    for u in sorted(units, key=len, reverse=True):
        if s.endswith(u):
            try:
                return float(s[:-len(u)]) * units[u]
            except ValueError:
                return None
    return None


def _proc_ticks(pid):
    with open(f"/proc/{pid}/stat", encoding="ascii") as f:
        fields = f.read().rsplit(")", 1)[1].split()
    return int(fields[11]) + int(fields[12])  # utime + stime (fields 14, 15)


def _proc_rss_mib(pid):
    with open(f"/proc/{pid}/status", encoding="ascii") as f:
        for ln in f:
            if ln.startswith("VmRSS:"):
                return int(ln.split()[1]) / 1024
    return None


def _host_cpu():
    with open("/proc/stat", encoding="ascii") as f:
        v = [int(x) for x in f.readline().split()[1:]]
    idle = v[3] + (v[4] if len(v) > 4 else 0)
    return sum(v), idle


class Sampler:
    """Samples CPU% and memory of docker containers and host processes in background
    threads. CPU% is per core (100 = one full core), as `docker stats` reports it."""

    def __init__(self, containers, pids, interval=1.0):
        self.containers, self.pids, self.interval = containers, pids, interval
        self.samples = {}
        self._stop = threading.Event()
        self._threads = []

    def _add(self, name, cpu, mem):
        self.samples.setdefault(name, []).append((cpu, mem))

    def _proc_loop(self):
        if not os.path.exists("/proc/stat"):
            return
        clk = os.sysconf("SC_CLK_TCK")
        ncpu = os.cpu_count() or 1
        prev = {}
        for name, pid in self.pids.items():
            try:
                prev[name] = _proc_ticks(pid)
            except OSError:
                pass
        host_prev, t_prev = _host_cpu(), time.monotonic()
        while not self._stop.wait(self.interval):
            now = time.monotonic()
            dt = now - t_prev
            for name, pid in self.pids.items():
                try:
                    ticks, rss = _proc_ticks(pid), _proc_rss_mib(pid)
                except OSError:
                    continue
                if name in prev:
                    self._add(name, (ticks - prev[name]) / clk / dt * 100, rss)
                prev[name] = ticks
            total, idle = _host_cpu()
            dtot, didle = total - host_prev[0], idle - host_prev[1]
            if dtot > 0:
                # host CPU in the same unit (per core): busy fraction x cores x 100
                self._add("host", (1 - didle / dtot) * ncpu * 100, None)
            host_prev, t_prev = (total, idle), now

    def _docker_loop(self):
        ids = list(self.containers.values())
        while not self._stop.is_set():
            out = sh(["docker", "stats", "--no-stream", "--format",
                      "{{.ID}}\t{{.CPUPerc}}\t{{.MemUsage}}", *ids], timeout=60)
            for ln in (out or "").splitlines():
                parts = ln.split("\t")
                if len(parts) != 3:
                    continue
                cid, cpu, mem = parts
                for name, full in self.containers.items():
                    if full.startswith(cid) or cid.startswith(full):
                        try:
                            cpu_v = float(cpu.strip().rstrip("%"))
                        except ValueError:
                            cpu_v = None
                        self._add(name, cpu_v, _mib(mem.split("/")[0]))
            self._stop.wait(self.interval)

    def start(self):
        if self.pids or os.path.exists("/proc/stat"):
            self._threads.append(threading.Thread(target=self._proc_loop, daemon=True))
        if self.containers:
            self._threads.append(threading.Thread(target=self._docker_loop, daemon=True))
        for t in self._threads:
            t.start()
        return self

    def stop(self):
        self._stop.set()
        for t in self._threads:
            t.join(timeout=90)
        out = {}
        for name, xs in self.samples.items():
            cpu = [c for c, _ in xs if c is not None]
            mem = [m for _, m in xs if m is not None]
            out[name] = {"samples": len(xs),
                         "cpu_pct_mean": round(statistics.fmean(cpu), 1) if cpu else None,
                         "cpu_pct_max": round(max(cpu), 1) if cpu else None,
                         "mem_mib_mean": round(statistics.fmean(mem), 1) if mem else None,
                         "mem_mib_max": round(max(mem), 1) if mem else None}
        return out


def docker_du(container, path):
    out = sh(["docker", "exec", container, "du", "-sb", path], timeout=120)
    try:
        return int(out.split()[0]) if out else None
    except (ValueError, IndexError):
        return None


# ----------------------------------------------------------------------------- HTTP

class JsonHttp:
    """Keep-alive JSON over HTTP/1.1 (one connection per process), so HTTP systems are not
    charged a TCP connect per request while the SQL client reuses its connection."""

    def __init__(self, base, headers=None, timeout=300):
        u = urllib.parse.urlsplit(base)
        self.host, self.port, self.prefix = u.hostname, u.port or 80, u.path.rstrip("/")
        self.headers = {"Content-Type": "application/json", "Accept": "application/json", **(headers or {})}
        self.timeout = timeout
        self.conn = None

    def reset(self):
        self.conn = None  # do not close: after fork the socket is shared with the parent

    def request(self, method, path, body=None, headers=None):
        data = None if body is None else json.dumps(body).encode()
        hdrs = {**self.headers, **(headers or {})}
        for attempt in (0, 1):
            if self.conn is None:
                self.conn = http.client.HTTPConnection(self.host, self.port, timeout=self.timeout)
            try:
                self.conn.request(method, self.prefix + path, body=data, headers=hdrs)
                resp = self.conn.getresponse()
                raw = resp.read()
            except (http.client.RemoteDisconnected, http.client.CannotSendRequest,
                    ConnectionResetError, BrokenPipeError):
                self.conn.close()
                self.conn = None
                if attempt:
                    raise
                continue
            if resp.status >= 400:
                raise RuntimeError(f"{method} {path}: HTTP {resp.status}: {raw[:300]!r}")
            return json.loads(raw) if raw else None
        raise RuntimeError("unreachable")


# ----------------------------------------------------------------------------- adapter

class Adapter:
    """One system under test. Subclasses implement the operations; the driver times them."""
    system = "?"

    def __init__(self, args, ds):
        self.args, self.ds = args, ds

    # connections ----------------------------------------------------------------
    def in_child(self):
        """Called in each forked worker: open fresh connections (never close inherited ones)."""

    def before_fork(self):
        """Called in the parent before forking workers."""

    # operations -----------------------------------------------------------------
    def describe(self):
        return {}

    def strategies(self):
        return ["approximate", "exact"]

    def reset(self):
        raise NotImplementedError

    def insert(self, i):
        """Store record i; return the system's id for it."""
        raise NotImplementedError

    def register_ids(self, pairs):
        """Parent: [(record index, system id)] after the load."""

    def after_load(self):
        return None

    def count(self):
        return None

    def search(self, workload, strategy, q):
        """Return (list of record indices of the top-k, retrieval-path label or None)."""
        raise NotImplementedError

    def sizes(self):
        return {}

    def plans(self, workloads):
        return None

    def update_phase(self, pool_map):
        return None


_ADAPTER = None
_INHERITED = []


def _child_init():
    _ADAPTER.in_child()


def _load_chunk(indices):
    out = []
    for i in indices:
        t = time.perf_counter()
        sid = _ADAPTER.insert(i)
        out.append((i, sid, time.perf_counter() - t))
    return out


def _query_chunk(qidx):
    lat = []
    for j in qidx:
        q = _ADAPTER.ds.queries[j % len(_ADAPTER.ds.queries)].tolist()
        t = time.perf_counter()
        _ADAPTER.search("all", "approximate", q)
        lat.append(time.perf_counter() - t)
    return lat


def adapter_call(item):
    """Pool helper: (method name, argument) -> _ADAPTER.method(argument) in a worker."""
    name, arg = item
    return getattr(_ADAPTER, name)(arg)


def _warm_chunk(n):
    for j in range(n):
        _ADAPTER.search("all", "approximate", _ADAPTER.ds.warm[j % len(_ADAPTER.ds.warm)].tolist())
    return n


def chunks(seq, size):
    return [seq[i:i + size] for i in range(0, len(seq), size)]


class Pool:
    """Forked worker processes sharing the parent's dataset and adapter state."""

    def __init__(self, adapter, workers):
        adapter.before_fork()
        self.pool = mp.get_context("fork").Pool(workers, initializer=_child_init)

    def map(self, fn, items):
        return self.pool.map(fn, items, chunksize=1)

    def imap(self, fn, items):
        return self.pool.imap_unordered(fn, items, chunksize=1)

    def close(self):
        self.pool.close()
        self.pool.join()


def run_repeat(adapter, args, workloads, truth, sampler_cfg, r):
    ds = adapter.ds
    rep = {"repeat": r + 1}
    t = time.perf_counter()
    adapter.reset()
    rep["reset_s"] = round(time.perf_counter() - t, 3)

    # ---- load
    pool = Pool(adapter, args.load_workers)
    sampler = Sampler(*sampler_cfg).start()
    order = list(range(args.records))
    t0 = time.perf_counter()
    pairs, lat = [], []
    for part in pool.imap(_load_chunk, chunks(order, 200)):
        for i, sid, dt in part:
            pairs.append((i, sid))
            lat.append(dt)
    secs = time.perf_counter() - t0
    rep["resources_load"] = sampler.stop()
    pool.close()
    adapter.register_ids(pairs)
    rep["write"] = {"records": len(pairs), "seconds": round(secs, 3),
                    "throughput_per_s": round(len(pairs) / secs, 1), "latency_ms": lat_ms(lat)}
    t = time.perf_counter()
    note = adapter.after_load()
    rep["after_load"] = {"seconds": round(time.perf_counter() - t, 3), "what": note}
    rep["rows_after_load"] = adapter.count()

    # ---- sequential queries (one connection, main process). The concurrent-phase workers
    # are forked first, before the sampler threads start.
    pool = Pool(adapter, args.concurrency)
    sampler = Sampler(*sampler_cfg).start()
    vector = {}
    for name, _subset in workloads:
        for strategy in adapter.strategies():
            for q in ds.warm:
                adapter.search(name, strategy, q.tolist())
            lat, recalls, paths = [], [], {}
            for q, exact in zip(ds.queries, truth[name]):
                ql = q.tolist()
                t = time.perf_counter()
                got, path = adapter.search(name, strategy, ql)
                lat.append(time.perf_counter() - t)
                recalls.append(len(set(got) & exact) / min(args.k, len(exact)))
                if path:
                    paths[path] = paths.get(path, 0) + 1
            entry = {"queries": len(lat), "latency_ms": lat_ms(lat),
                     "recall_at_k_mean": round(statistics.fmean(recalls), 4),
                     "recall_at_k_min": min(recalls), "recall_at_k_p05": pct(recalls, 5)}
            if paths:
                entry["paths"] = dict(sorted(paths.items()))
            vector.setdefault(name, {})[strategy] = entry
    rep["search_vector"] = vector

    # ---- concurrent queries (approximate, `all`)
    pool.map(_warm_chunk, [max(1, len(ds.warm) // 2)] * args.concurrency * 2)
    qidx = list(range(args.concurrent_queries))
    t0 = time.perf_counter()
    lat = [x for part in pool.imap(_query_chunk, chunks(qidx, 25)) for x in part]
    secs = time.perf_counter() - t0
    pool.close()
    rep["resources_query"] = sampler.stop()
    rep["concurrent"] = {"processes": args.concurrency, "queries": len(lat), "seconds": round(secs, 3),
                         "qps": round(len(lat) / secs, 1), "latency_ms": lat_ms(lat)}
    rep["sizes"] = adapter.sizes()
    return rep


def run(adapter_cls, args, extra_notes=""):
    global _ADAPTER
    if np is None:
        sys.exit("numpy is required: pip install numpy")
    started = datetime.now(timezone.utc).isoformat()
    t = time.perf_counter()
    ds = load_dataset(args)
    load_s = round(time.perf_counter() - t, 1)
    workloads = workloads_for(args)
    t = time.perf_counter()
    truth = {name: ground_truth(ds, subset, args.k) for name, subset in workloads}
    gt_s = round(time.perf_counter() - t, 1)
    adapter = adapter_cls(args, ds)
    _ADAPTER = adapter
    describe = adapter.describe()
    sampler_cfg = (kv_list(args.container), {k: int(v) for k, v in kv_list(args.pid).items()},
                   args.sample_interval)

    repeats = []
    for r in range(args.repeats):
        t = time.perf_counter()
        rep = run_repeat(adapter, args, workloads, truth, sampler_cfg, r)
        rep["seconds"] = round(time.perf_counter() - t, 1)
        print(f"[{adapter.system}] repeat {r + 1}/{args.repeats}: "
              f"{rep['write']['throughput_per_s']} writes/s, "
              f"all/approximate p50 {rep['search_vector']['all']['approximate']['latency_ms']['p50']} ms, "
              f"{rep['concurrent']['qps']} qps", file=sys.stderr, flush=True)
        repeats.append(rep)

    plans = adapter.plans(workloads)
    updates = None
    if args.history_records > 0:
        pool = Pool(adapter, args.load_workers)
        sampler = Sampler(*sampler_cfg).start()
        try:
            updates = adapter.update_phase(pool.map)
        finally:
            res = sampler.stop()
            pool.close()
        if updates is not None:
            updates["resources"] = res

    numeric = ("write", "search_vector", "concurrent", "sizes", "resources_load", "resources_query")
    aggregate = {k: aggregate_tree([rep[k] for rep in repeats]) for k in numeric}
    result = {
        "label": "smoke" if os.environ.get("GITHUB_ACTIONS") == "true" else "local",
        "conditions": RUNNER_LABEL if os.environ.get("GITHUB_ACTIONS") == "true" else "local run",
        "system": adapter.system,
        "timestamp": started,
        "commit": os.environ.get("GITHUB_SHA"),
        "params": {**vars(args), "container": sorted(kv_list(args.container)),
                   "pid": sorted(kv_list(args.pid))},
        "runner": runner_info(),
        "dataset": {"cache": os.path.basename(ds.path), "generated_s": ds.gen_seconds, "load_s": load_s,
                    "ground_truth_s": gt_s, "dtype": "float32"},
        "system_info": describe,
        "workload_rows": {name: int(len(subset)) for name, subset in workloads},
        # Means over repeats (benchmarks/summarize.py reads these keys); spread in `aggregate`.
        "write": mean_tree(aggregate["write"]),
        "search_vector": mean_tree(aggregate["search_vector"]),
        "concurrent": mean_tree(aggregate["concurrent"]),
        "aggregate": aggregate,
        "repeats": repeats,
        "plans": plans,
        "updates": updates,
        "notes": ("Top-level write/search_vector/concurrent are means over repeats; aggregate has "
                  "mean/min/max/cv (sample stdev / mean). Each repeat starts from an empty store. "
                  "Client and servers share one runner; latencies are client-side wall clock. "
                  + extra_notes),
    }
    print(json.dumps({k: v for k, v in result.items() if k not in ("repeats", "aggregate")}, indent=2))
    if args.out:
        os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
        with open(args.out, "w", encoding="utf-8") as f:
            json.dump(result, f, indent=2)
    return result


def parse(description, extra=None):
    ap = argparse.ArgumentParser(description=description,
                                 formatter_class=argparse.RawDescriptionHelpFormatter)
    add_scale_args(ap)
    if extra:
        extra(ap)
    return ap.parse_args()

