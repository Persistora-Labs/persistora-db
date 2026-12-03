#!/usr/bin/env python3
"""Evidence-retrieval evaluation on public long-term-memory datasets (no LLM).

Measures whether Cognivex retrieves the evidence a question needs; it does NOT answer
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
is a lexical baseline, not a semantic model). Metrics: recall@k of evidence ids (mean), hit@k (any
evidence retrieved), and evidence coverage of a compiled context at --context-tokens.

Usage:
  COGNIVEX_URL=... COGNIVEX_ADMIN_TOKEN=... python benchmarks/evaluations/public_retrieval.py \\
      locomo --data-dir ~/.cache/cognivex-evals --out locomo.json
"""

import argparse
import hashlib
import json
import os
import sys
import urllib.request
import uuid
from collections import defaultdict

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "sdk", "python"))
from cognivex import Cognivex  # noqa: E402

SOURCES = {
    "locomo": {
        "url": "https://raw.githubusercontent.com/snap-research/locomo/"
               "cbfbc1dba6bc53d00625212a0f22d55ffee7c1fc/data/locomo10.json",
        "file": "locomo10.json",
        "sha256": "79fa87e90f04081343b8c8debecb80a9a6842b76a7aa537dc9fdf651ea698ff4",
        "license": "CC BY-NC 4.0 (non-commercial use only; not redistributed by Cognivex)",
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
    admin = Cognivex(url, api_key=t["api_key"], timeout=120)
    a = admin.agents.create("pubeval", role="writer", rate_limit_per_minute=1_000_000, query_timeout_ms=60000)
    return Cognivex(url, api_key=a["api_key"], timeout=120)


def score(db, question, evidence, key_of, k, context_tokens):
    """`key_of` maps memory id -> evidence id (dia_id / session_id), recorded at ingest."""
    r = db.memories.search(question, limit=k)
    got = {key_of.get(h["memory"]["id"]) for h in r["results"]}
    ctx = db.compile_context(context_tokens, question)
    packed = {key_of.get(i["memory_id"]) for i in ctx["items"]}
    ev = set(evidence)
    return {"recall": len(ev & got) / len(ev), "hit": bool(ev & got),
            "context_coverage": len(ev & packed) / len(ev), "context_tokens": ctx["estimated_tokens"]}


def run_locomo(data, url, op, args):
    rows = []
    for conv in data[: args.limit or None]:
        db = tenant(url, op)
        key_of = {}
        c = conv["conversation"]
        n = 1
        while f"session_{n}" in c:
            when = c.get(f"session_{n}_date_time", "")
            for turn in c[f"session_{n}"]:
                m = db.memories.create("episodic", clip(f"[{when}] {turn['speaker']}: {turn['text']}"),
                                       metadata={"dia_id": turn["dia_id"]}, source="locomo", deduplicate=False)
                key_of[m["memory"]["id"]] = turn["dia_id"]
            n += 1
        for qa in conv["qa"]:
            ev = [e for e in qa.get("evidence") or [] if isinstance(e, str)]
            if not ev or "question" not in qa:
                continue
            s = score(db, qa["question"], ev, key_of, args.k, args.context_tokens)
            rows.append({"sample": conv.get("sample_id"), "category": str(qa.get("category")), **s})
    return rows


def run_longmemeval(data, url, op, args):
    rows = []
    items = [q for q in data if not str(q.get("question_id", "")).endswith("_abs")]
    for q in items[: args.limit or None]:
        db = tenant(url, op)
        key_of = {}
        for sid, session in zip(q["haystack_session_ids"], q["haystack_sessions"]):
            text = "\n".join(f"{t.get('role')}: {t.get('content')}" for t in session)
            m = db.memories.create("episodic", clip(text), metadata={"session_id": sid},
                                   source="longmemeval", deduplicate=False)
            key_of[m["memory"]["id"]] = sid
        s = score(db, q["question"], q["answer_session_ids"], key_of, args.k, args.context_tokens)
        rows.append({"question_id": q["question_id"], "category": q.get("question_type"), **s})
    return rows


def summarize(rows):
    def agg(rs):
        n = len(rs)
        return {"questions": n,
                "recall_at_k": round(sum(r["recall"] for r in rs) / n, 4) if n else None,
                "hit_at_k": round(sum(r["hit"] for r in rs) / n, 4) if n else None,
                "context_evidence_coverage": round(sum(r["context_coverage"] for r in rs) / n, 4) if n else None,
                "context_tokens_mean": round(sum(r["context_tokens"] for r in rs) / n, 1) if n else None}
    by = defaultdict(list)
    for r in rows:
        by[r["category"]].append(r)
    return {"overall": agg(rows), "by_category": {k: agg(v) for k, v in sorted(by.items())}}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("dataset", choices=sorted(SOURCES))
    ap.add_argument("--data-dir", default=os.path.join(os.path.expanduser("~"), ".cache", "cognivex-evals"))
    ap.add_argument("--limit", type=int, default=0, help="conversations (locomo) / questions (longmemeval); 0 = all")
    ap.add_argument("--k", type=int, default=10)
    ap.add_argument("--context-tokens", type=int, default=1000)
    ap.add_argument("--embedding-provider", default="hash",
                    help="the server's COGNIVEX_EMBEDDING_PROVIDER/model, recorded in the output "
                         "(the server does not report it)")
    ap.add_argument("--out", default="")
    args = ap.parse_args()
    url = os.environ.get("COGNIVEX_URL", "http://127.0.0.1:8080")
    op = Cognivex(url, admin_token=os.environ["COGNIVEX_ADMIN_TOKEN"], timeout=120)
    data, digest = fetch(args.dataset, args.data_dir)
    rows = (run_locomo if args.dataset == "locomo" else run_longmemeval)(data, url, op, args)
    result = {"label": "retrieval-only (no LLM)", "dataset": args.dataset, "source": SOURCES[args.dataset]["url"],
              "license": SOURCES[args.dataset]["license"], "sha256": digest, "params": vars(args),
              "server": op.health(), "summary": summarize(rows), "rows": rows}
    print(json.dumps({k: v for k, v in result.items() if k != "rows"}, indent=2))
    if args.out:
        with open(args.out, "w", encoding="utf-8") as f:
            json.dump(result, f, indent=2)


if __name__ == "__main__":
    main()
