#!/usr/bin/env python3
"""Evidence-retrieval evaluation on public long-term-memory datasets (no LLM).

Measures whether Persistora retrieves the evidence a question needs; it does NOT answer
questions or judge answers, so the numbers are not comparable with published
end-to-end QA scores (which use an LLM reader and an LLM or F1 judge).

  locomo       snap-research/locomo, data/locomo10.json (10 conversations).
               License: CC BY-NC 4.0 (non-commercial). Downloaded at run time into
               --data-dir and never committed to this repository.
  longmemeval  xiaowu0162/longmemeval-cleaned, longmemeval_s_cleaned.json (277 MB).
               License: MIT. Downloaded at run time; use --limit.

Each conversation / question gets a fresh tenant. Turns (LoCoMo) or sessions
(LongMemEval) become memories; each question is a hybrid search with the server's own
embedding provider (declare it with --embedding-provider; the default `hash` embedder
is a lexical baseline, not a semantic model). Metrics per retrieval configuration
(SEARCH_CONFIGS / CONTEXT_CONFIGS, all on the same ingested data): recall@5/@k/@deep-k of
evidence ids (mean), hit@k (any evidence retrieved), MRR@k, nDCG@k (binary relevance),
client-side latency percentiles, and evidence coverage and approximate tokens of a
compiled context at --context-tokens. Results are reported overall and for a fixed
development / held-out split (LoCoMo: first / second half of the conversations;
LongMemEval: question-id hash parity), so that a strategy chosen on dev is confirmed on
data it was not tuned on.

Usage:
  PERSISTORA_URL=... PERSISTORA_ADMIN_TOKEN=... python benchmarks/evaluations/public_retrieval.py \\
      locomo --data-dir ~/.cache/persistora-evals --out locomo.json
"""

import argparse
import hashlib
import json
import math
import os
import sys
import time
import urllib.request
import uuid
from collections import defaultdict

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "sdk", "python"))
from persistora import Persistora  # noqa: E402

SOURCES = {
    "locomo": {
        "url": "https://raw.githubusercontent.com/snap-research/locomo/"
               "cbfbc1dba6bc53d00625212a0f22d55ffee7c1fc/data/locomo10.json",
        "file": "locomo10.json",
        "sha256": "79fa87e90f04081343b8c8debecb80a9a6842b76a7aa537dc9fdf651ea698ff4",
        "license": "CC BY-NC 4.0 (non-commercial use only; not redistributed by Persistora)",
    },
    "longmemeval": {
        "url": "https://huggingface.co/datasets/xiaowu0162/longmemeval-cleaned/resolve/"
               "98d7416c24c778c2fee6e6f3006e7a073259d48f/longmemeval_s_cleaned.json",
        "file": "longmemeval_s_cleaned.json",
        "sha256": None,  # recorded in the output on first download
        "license": "MIT",
    },
}
MAX_CONTENT_BYTES = 60_000  # below the server's 64 KiB default


def fetch(name, data_dir):
    src = SOURCES[name]
    os.makedirs(data_dir, exist_ok=True)
    path = os.path.join(data_dir, src["file"])
    if not os.path.exists(path):
        print(f"downloading {src['url']} ({src['license']})", file=sys.stderr)
        tmp = path + ".part"
        with urllib.request.urlopen(src["url"], timeout=600) as r, open(tmp, "wb") as f:
            while chunk := r.read(1 << 20):
                f.write(chunk)
        os.replace(tmp, path)
    h = hashlib.sha256()
    with open(path, "rb") as f:
        while chunk := f.read(1 << 20):
            h.update(chunk)
    digest = h.hexdigest()
    if src["sha256"] and digest != src["sha256"]:
        sys.exit(f"{path}: sha256 {digest} does not match the pinned {src['sha256']}")
    with open(path, encoding="utf-8") as f:
        return json.load(f), digest


def clip(text):
    b = text.encode("utf-8")[:MAX_CONTENT_BYTES]
    return b.decode("utf-8", "ignore")


def tenant(url, op):
    t = op.create_tenant(f"pubeval-{uuid.uuid4().hex[:8]}")
    admin = Persistora(url, api_key=t["api_key"], timeout=120)
    a = admin.agents.create("pubeval", role="writer", rate_limit_per_minute=1_000_000, query_timeout_ms=60000)
    return Persistora(url, api_key=a["api_key"], timeout=120)


# Retrieval strategies compared on the same ingested data. "default" is the server
# default; the others are opt-in request parameters (docs/QUERY_ENGINE.md).
SEARCH_CONFIGS = {
    "default": {},
    "bm25": {"keyword_ranking": "bm25"},
    "rrf": {"fusion": "rrf"},
    "bm25_rrf": {"keyword_ranking": "bm25", "fusion": "rrf"},
    # Rank segments (ADR 0010), scored per memory at its best segment. Needs --segmentation.
    "segments": {"granularity": "segment"},
}
CONTEXT_CONFIGS = {
    "default": {},
    "utility": {"selection": "utility"},
    "compact": {"format": "compact"},
    "utility_compact": {"selection": "utility", "format": "compact"},
    "utility_compact_bm25": {"selection": "utility", "format": "compact", "keyword_ranking": "bm25"},
    # Excerpts of the retrieved segments instead of whole memories. Needs --segmentation.
    "segments": {"granularity": "segment"},
}
SEGMENT_CONFIGS = {"segments"}


def ranked_metrics(ranked, ev, k):
    """`ranked`: evidence ids (or None) in result order. Binary relevance."""
    top = ranked[:k]
    hits = [i for i, e in enumerate(top) if e in ev]
    first = min(hits) if hits else None
    dcg = sum(1 / math.log2(i + 2) for i in hits)
    idcg = sum(1 / math.log2(i + 2) for i in range(min(len(ev), k)))
    return {"recall@5": len(ev & set(ranked[:5])) / len(ev),
            f"recall@{k}": len(ev & set(top)) / len(ev),
            f"hit@{k}": bool(ev & set(top)),
            f"mrr@{k}": 0.0 if first is None else 1 / (first + 1),
            f"ndcg@{k}": dcg / idcg if idcg else 0.0}


def memory_ranking(results):
    """Memory ids in result order, each once (segment results can repeat a memory)."""
    seen, ranked = set(), []
    for h in results:
        mid = h["memory"]["id"]
        if mid not in seen:
            seen.add(mid)
            ranked.append(mid)
    return ranked


def answer_turns_covered(items, answers_of):
    """(covered, total) answer turns. A turn counts as covered when the context holds the
    whole turn: a whole-memory item, or an excerpt whose span contains the turn."""
    covered = 0
    for i in items:
        ex = i.get("excerpt")
        for start, end in answers_of.get(i["memory_id"], []):
            if ex is None or (ex["start_char"] <= start and end <= ex["end_char"]):
                covered += 1
    return covered


def score(db, question, evidence, key_of, args, answers_of=None, answer_total=0):
    """`key_of` maps memory id -> evidence id (dia_id / session_id), recorded at ingest.
    `answers_of` (LongMemEval) maps memory id -> character spans of the turns marked
    `has_answer`, and `answer_total` counts those turns over all evidence sessions
    (including any cut off by the content limit, which no context can cover)."""
    ev = set(evidence)
    out = {}
    for name in args.search_configs:
        opts = SEARCH_CONFIGS[name]
        t0 = time.perf_counter()
        r = db.memories.search(question, limit=args.k, **opts)
        ms = (time.perf_counter() - t0) * 1000
        ranked = [key_of.get(mid) for mid in memory_ranking(r["results"])]
        m = ranked_metrics(ranked, ev, args.k)
        if args.deep_k:
            deep = db.memories.search(question, limit=args.deep_k, **opts)
            m[f"recall@{args.deep_k}"] = len(ev & {key_of.get(mid) for mid in memory_ranking(deep["results"])}) / len(ev)
        out[f"search:{name}"] = {**m, "latency_ms": round(ms, 2)}
    for name in args.context_configs:
        t0 = time.perf_counter()
        ctx = db.compile_context(args.context_tokens, question, **CONTEXT_CONFIGS[name])
        ms = (time.perf_counter() - t0) * 1000
        packed = {key_of.get(i["memory_id"]) for i in ctx["items"]}
        c = {"coverage": len(ev & packed) / len(ev), "tokens": ctx["estimated_tokens"],
             "items": len(ctx["items"]), "latency_ms": round(ms, 2)}
        if answers_of is not None and answer_total:
            c["answer_turn_coverage"] = answer_turns_covered(ctx["items"], answers_of) / answer_total
        out[f"context:{name}"] = c
    d = out.get("search:default") or next(v for k, v in out.items() if k.startswith("search:"))
    c = out.get("context:default") or next((v for k, v in out.items() if k.startswith("context:")), None)
    # Backward-compatible fields (the default configuration), as reported before.
    legacy = {"recall": d[f"recall@{args.k}"], "hit": d[f"hit@{args.k}"]}
    if c:
        legacy.update(context_coverage=c["coverage"], context_tokens=c["tokens"])
    return {**legacy, "configs": out}


def run_locomo(data, url, op, args):
    rows = []
    convs = data[: args.limit or None]
    for idx, conv in enumerate(convs):
        # Fixed split, decided before any tuning: the first half of the conversations is
        # the development set, the second half is held out.
        split = "dev" if idx < (len(data) + 1) // 2 else "heldout"
        db = tenant(url, op)
        key_of = {}
        c = conv["conversation"]
        n = 1
        while f"session_{n}" in c:
            when = c.get(f"session_{n}_date_time", "")
            for turn in c[f"session_{n}"]:
                m = db.memories.create("episodic", clip(f"[{when}] {turn['speaker']}: {turn['text']}"),
                                       metadata={"dia_id": turn["dia_id"]}, source="locomo", deduplicate=False,
                                       segmentation=args.segmentation)
                key_of[m["memory"]["id"]] = turn["dia_id"]
            n += 1
        for qa in conv["qa"]:
            ev = [e for e in qa.get("evidence") or [] if isinstance(e, str)]
            if not ev or "question" not in qa:
                continue
            s = score(db, qa["question"], ev, key_of, args)
            rows.append({"sample": conv.get("sample_id"), "split": split,
                         "category": str(qa.get("category")), **s})
    return rows


def run_longmemeval(data, url, op, args):
    rows = []
    items = [q for q in data if not str(q.get("question_id", "")).endswith("_abs")]
    for q in items[: args.limit or None]:
        db = tenant(url, op)
        key_of, answers_of, answer_total = {}, {}, 0
        evidence = set(q["answer_session_ids"])
        for sid, session in zip(q["haystack_session_ids"], q["haystack_sessions"]):
            lines = [f"{t.get('role')}: {t.get('content')}" for t in session]
            text = clip("\n".join(lines))
            # Character spans of the turns marked has_answer (Python str indices are code
            # points, like the server's start_char / end_char).
            spans, pos = [], 0
            for t, line in zip(session, lines):
                if t.get("has_answer") and sid in evidence:
                    answer_total += 1
                    if pos + len(line) <= len(text):
                        spans.append((pos, pos + len(line)))
                pos += len(line) + 1
            m = db.memories.create("episodic", text, metadata={"session_id": sid},
                                   source="longmemeval", deduplicate=False, segmentation=args.segmentation)
            key_of[m["memory"]["id"]] = sid
            if spans:
                answers_of[m["memory"]["id"]] = spans
        s = score(db, q["question"], q["answer_session_ids"], key_of, args, answers_of, answer_total)
        # Fixed split by question id (hash parity), independent of --limit order.
        split = "dev" if int(hashlib.sha256(q["question_id"].encode()).hexdigest(), 16) % 2 == 0 else "heldout"
        rows.append({"question_id": q["question_id"], "split": split,
                     "category": q.get("question_type"), **s})
    return rows


def pct(values, q):
    v = sorted(values)
    return round(v[min(len(v) - 1, int(q * len(v)))], 2) if v else None


def summarize(rows):
    def agg(rs):
        n = len(rs)
        return {"questions": n,
                "recall_at_k": round(sum(r["recall"] for r in rs) / n, 4) if n else None,
                "hit_at_k": round(sum(r["hit"] for r in rs) / n, 4) if n else None,
                "context_evidence_coverage": round(sum(r.get("context_coverage", 0) for r in rs) / n, 4) if n else None,
                "context_tokens_mean": round(sum(r.get("context_tokens", 0) for r in rs) / n, 1) if n else None}
    by = defaultdict(list)
    for r in rows:
        by[r["category"]].append(r)
    return {"overall": agg(rows), "by_category": {k: agg(v) for k, v in sorted(by.items())}}


def summarize_configs(rows):
    """Per configuration: mean of every metric, overall and per split, plus latency
    percentiles (client-side, includes HTTP)."""
    names = sorted({k for r in rows for k in r["configs"]})
    out = {}
    for name in names:
        per = {}
        for split in ("all", "dev", "heldout"):
            rs = [r["configs"][name] for r in rows if name in r["configs"] and split in ("all", r.get("split"))]
            if not rs:
                continue
            # Metrics some rows lack (answer_turn_coverage when a question marks no
            # answer turns) are averaged over the rows that have them.
            keys = sorted({k for x in rs for k in x if k != "latency_ms"})
            m = {}
            for k in keys:
                vals = [float(x[k]) for x in rs if x.get(k) is not None]
                m[k] = round(sum(vals) / len(vals), 4) if vals else None
            lat = [x["latency_ms"] for x in rs]
            m.update(questions=len(rs), latency_ms_p50=pct(lat, 0.5), latency_ms_p95=pct(lat, 0.95),
                     latency_ms_p99=pct(lat, 0.99))
            per[split] = m
        out[name] = per
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("dataset", choices=sorted(SOURCES))
    ap.add_argument("--data-dir", default=os.path.join(os.path.expanduser("~"), ".cache", "persistora-evals"))
    ap.add_argument("--limit", type=int, default=0, help="conversations (locomo) / questions (longmemeval); 0 = all")
    ap.add_argument("--k", type=int, default=10)
    ap.add_argument("--deep-k", type=int, default=20, help="also report recall at this depth (0 = off)")
    ap.add_argument("--context-tokens", type=int, default=1000)
    ap.add_argument("--search-configs", default=None,
                    help="comma-separated: " + ", ".join(SEARCH_CONFIGS)
                         + " (default: all; segment configurations only with --segmentation)")
    ap.add_argument("--context-configs", default=None,
                    help="comma-separated: " + ", ".join(CONTEXT_CONFIGS)
                         + " (default: all; segment configurations only with --segmentation)")
    ap.add_argument("--segmentation", default="",
                    help="store every memory with segmentation STRATEGY[:MAX_TOKENS[:OVERLAP_TOKENS]], "
                         "e.g. turn:256:0 (ADR 0010); enables the `segments` configurations")
    ap.add_argument("--min-recall", type=float, default=None,
                    help="fail if the default configuration's recall@k is below this (regression gate)")
    ap.add_argument("--embedding-provider", default="hash",
                    help="the server's PERSISTORA_EMBEDDING_PROVIDER/model, recorded in the output "
                         "(the server does not report it)")
    ap.add_argument("--out", default="")
    args = ap.parse_args()
    if args.segmentation:
        parts = args.segmentation.split(":")
        seg = {"strategy": parts[0]}
        if len(parts) > 1:
            seg["max_tokens"] = int(parts[1])
        if len(parts) > 2:
            seg["overlap_tokens"] = int(parts[2])
        args.segmentation = seg
    else:
        args.segmentation = None
    usable = lambda names: [c for c in names if args.segmentation or c not in SEGMENT_CONFIGS]  # noqa: E731
    args.search_configs = ([c for c in args.search_configs.split(",") if c] if args.search_configs
                           else usable(SEARCH_CONFIGS))
    args.context_configs = ([c for c in args.context_configs.split(",") if c] if args.context_configs is not None
                            else usable(CONTEXT_CONFIGS))
    unknown = [c for c in args.search_configs if c not in SEARCH_CONFIGS] + \
        [c for c in args.context_configs if c not in CONTEXT_CONFIGS]
    if unknown or not args.search_configs:
        sys.exit(f"unknown or empty configurations: {unknown}")
    url = os.environ.get("PERSISTORA_URL", "http://127.0.0.1:8080")
    op = Persistora(url, admin_token=os.environ["PERSISTORA_ADMIN_TOKEN"], timeout=120)
    data, digest = fetch(args.dataset, args.data_dir)
    rows = (run_locomo if args.dataset == "locomo" else run_longmemeval)(data, url, op, args)
    result = {"label": "retrieval-only (no LLM)", "dataset": args.dataset, "source": SOURCES[args.dataset]["url"],
              "license": SOURCES[args.dataset]["license"], "sha256": digest, "params": vars(args),
              "server": op.health(), "summary": summarize(rows), "configs": summarize_configs(rows),
              "configurations": {"search": {c: SEARCH_CONFIGS[c] for c in args.search_configs},
                                 "context": {c: CONTEXT_CONFIGS[c] for c in args.context_configs}},
              "rows": rows}
    print(json.dumps({k: v for k, v in result.items() if k != "rows"}, indent=2))
    if args.out:
        with open(args.out, "w", encoding="utf-8") as f:
            json.dump(result, f)
    if args.min_recall is not None:
        got = result["summary"]["overall"]["recall_at_k"]
        if got is None or got < args.min_recall:
            sys.exit(f"REGRESSION: default recall@{args.k} {got} < {args.min_recall}")


if __name__ == "__main__":
    main()
