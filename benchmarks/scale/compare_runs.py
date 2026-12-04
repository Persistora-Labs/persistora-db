#!/usr/bin/env python3
"""Compare two Persistora scale results (baseline vs candidate) from the same runner.

    compare_runs.py BASELINE.json CANDIDATE.json [--label-a main --label-b branch]

Prints a Markdown table of means over repeats (the top-level fields written by
harness.py): write throughput, concurrent QPS, and per workload/strategy p50/p95/p99,
recall@k and the vector paths taken, with the relative change. With --check-auto it
exits non-zero if, in the candidate, filtered `auto` p50 exceeds filtered `exact` p50 by
more than --auto-slack-ms plus --auto-slack-ratio (the filtered-auto regression gate).
"""

import argparse
import json
import sys


def load(path):
    with open(path, encoding="utf-8") as f:
        return json.load(f)


def change(a, b):
    if not a:
        return "–"
    return f"{(b - a) / a * 100:+.1f}%"


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("baseline")
    ap.add_argument("candidate")
    ap.add_argument("--label-a", default="baseline")
    ap.add_argument("--label-b", default="candidate")
    ap.add_argument("--check-auto", action="store_true")
    ap.add_argument("--auto-slack-ms", type=float, default=2.0)
    ap.add_argument("--auto-slack-ratio", type=float, default=0.5)
    args = ap.parse_args()
    a, b = load(args.baseline), load(args.candidate)
    la, lb = args.label_a, args.label_b
    print(f"Baseline `{la}` commit {a.get('commit')}; candidate `{lb}` commit {b.get('commit')}. "
          f"Means over {len(a.get('repeats') or [])} / {len(b.get('repeats') or [])} repeats, "
          f"same runner, {a.get('params', {}).get('distribution')} data, "
          f"{a.get('params', {}).get('records')} records.\n")
    print(f"| metric | {la} | {lb} | change |\n|---|---|---|---|")
    wa, wb = a["write"]["throughput_per_s"], b["write"]["throughput_per_s"]
    print(f"| writes/s | {wa:.1f} | {wb:.1f} | {change(wa, wb)} |")
    qa, qb = a["concurrent"]["qps"], b["concurrent"]["qps"]
    print(f"| concurrent QPS ({int(b['concurrent']['processes'])} clients) | {qa:.1f} | {qb:.1f} | {change(qa, qb)} |")
    print()
    print(f"| workload | strategy | {la} p50 / p95 / p99 ms | {lb} p50 / p95 / p99 ms | p50 change | "
          f"recall@k {la} / {lb} | {lb} paths |")
    print("|---|---|---|---|---|---|---|")
    for wl, strategies in b["search_vector"].items():
        for st, r in strategies.items():
            o = a["search_vector"].get(wl, {}).get(st)
            if o is None:
                continue
            lo, ln = o["latency_ms"], r["latency_ms"]
            paths = ", ".join(f"{k} {int(v)}" for k, v in sorted(r.get("paths", {}).items()))
            print(f"| {wl} | {st} | {lo['p50']:.2f} / {lo['p95']:.2f} / {lo['p99']:.2f} | "
                  f"{ln['p50']:.2f} / {ln['p95']:.2f} / {ln['p99']:.2f} | {change(lo['p50'], ln['p50'])} | "
                  f"{o['recall_at_k_mean']:.4f} / {r['recall_at_k_mean']:.4f} | {paths} |")
    if args.check_auto:
        f = b["search_vector"].get("filtered")
        if not f:
            sys.exit("no filtered workload in the candidate result")
        auto, exact = f["auto"]["latency_ms"]["p50"], f["exact"]["latency_ms"]["p50"]
        limit = exact * (1 + args.auto_slack_ratio) + args.auto_slack_ms
        ok = auto <= limit
        print(f"\nFiltered-auto gate: auto p50 {auto:.2f} ms vs exact p50 {exact:.2f} ms "
              f"(limit {limit:.2f} ms): {'pass' if ok else 'FAIL'}")
        for st in ("auto", "exact"):
            if f[st]["recall_at_k_mean"] < 1.0:
                print(f"Filtered {st} recall {f[st]['recall_at_k_mean']} < 1.0: FAIL")
                ok = False
        if not ok:
            sys.exit(1)


if __name__ == "__main__":
    main()
