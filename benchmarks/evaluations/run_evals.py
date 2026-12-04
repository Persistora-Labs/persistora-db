#!/usr/bin/env python3
"""Offline memory evaluations against a live Persistora server (standard library only).

Runs the labelled synthetic fixtures in ``datasets/`` and reports metrics as JSON:

  conflicts   per-class precision / recall / F1 of conflict detection against a
              human-labelled semantic truth (cases tagged ``limitation`` are known gaps
              of structured-fact matching and are reported separately);
  temporal    fraction of point-in-time questions answered with exactly the value valid
              at that instant, for plain validity chains and for API supersession;
  access      leaked memories across search (every vector strategy), list, get,
              conflicts, context and relationships, for 5 callers in 2 tenants (must be 0);
  context     coverage of required facts, outdated or duplicate statements packed, and
              approximate tokens versus concatenating search results at equal coverage;
  provenance  share of packed context items that carry their source and provenance.

These are *synthetic* tests of deterministic behaviour. They are not a measure of
real-world AI memory quality; see README.md for LongMemEval / LoCoMo retrieval runs.

Usage:
  PERSISTORA_URL=http://127.0.0.1:8080 PERSISTORA_ADMIN_TOKEN=... \\
      python benchmarks/evaluations/run_evals.py --out evals.json [--strict]

``--strict`` exits 1 on any access leak or on any mismatch in a case that is not tagged
``limitation`` (CI uses it to catch regressions).
"""

import argparse
import json
import os
import sys
import uuid
from datetime import datetime, timedelta, timezone

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "sdk", "python"))
from persistora import Persistora, PersistoraError  # noqa: E402

STRATEGIES = ("auto", "exact", "approximate")


KEYWORD_RANKINGS = ["cover_density", "bm25"]
# Context strategies evaluated on the same data. "default" is the server default.
CONTEXT_STRATEGIES = [
    ("default", {}),
    ("utility", {"selection": "utility"}),
    ("compact", {"format": "compact"}),
    ("utility_compact", {"selection": "utility", "format": "compact"}),
    ("utility_compact_bm25", {"selection": "utility", "format": "compact", "keyword_ranking": "bm25"}),
]


def load(name):
    with open(os.path.join(HERE, "datasets", name), encoding="utf-8") as f:
        return json.load(f)


def day(now, offset):
    return None if offset is None else now + timedelta(days=offset)


def fact(t, prefix=""):
    return {"entity": prefix + t[0], "attribute": t[1], "value": t[2]}


def approx_tokens(text):
    return -(-len(text) // 4)  # ceil(chars / 4), the server's documented estimator


class Env:
    """A fresh tenant with agents a, b (writers), r (reader) and its admin."""

    def __init__(self, url, admin_token):
        self.url = url
        self.op = Persistora(url, admin_token=admin_token, timeout=60)
        t = self.op.create_tenant(f"eval-{uuid.uuid4().hex[:8]}")
        self.admin = Persistora(url, api_key=t["api_key"], timeout=60)
        self.clients = {"admin": self.admin}
        self.ids = {"admin": self.admin.agents.me()["id"]}
        for name, role in (("a", "writer"), ("b", "writer"), ("r", "reader")):
            r = self.admin.agents.create(f"eval-{name}", role=role, rate_limit_per_minute=1_000_000)
            self.clients[name] = Persistora(url, api_key=r["api_key"], timeout=60)
            self.ids[name] = r["agent"]["id"]


# ------------------------------------------------------------------ conflicts
def eval_conflicts(env, now):
    data = load("conflicts.json")
    classes = ("contradiction", "duplicate", "temporal_change", "none")
    rows = []
    for case in data["cases"]:
        prefix = f"{case['id']}-{uuid.uuid4().hex[:6]}/"
        for e in case["existing"]:
            c = env.clients[e.get("agent", "a")]
            c.memories.create("semantic", f"{e['fact'][0]} {e['fact'][1]} is {e['fact'][2]}",
                              fact=fact(e["fact"], prefix), valid_from=day(now, e["from"]),
                              valid_to=day(now, e["to"]), shared=True, deduplicate=False)
        p = case["proposed"]
        r = env.clients["a"].memories.detect_conflicts(
            fact=fact(p["fact"], prefix), valid_from=day(now, p["from"]), valid_to=day(now, p["to"]))
        types = [a["conflict_type"] for a in r["conflicts"]]
        # The system's verdict for the case: the most severe assessment, if any.
        predicted = next((t for t in ("contradiction", "duplicate", "temporal_change") if t in types), "none")
        rows.append({"id": case["id"], "tags": case["tags"], "truth": case["truth"],
                     "predicted": predicted, "compared": r["compared"],
                     "limitation": "limitation" in case["tags"]})

    def prf(subset):
        out = {}
        for k in classes:
            tp = sum(1 for x in subset if x["predicted"] == k and x["truth"] == k)
            fp = sum(1 for x in subset if x["predicted"] == k and x["truth"] != k)
            fn = sum(1 for x in subset if x["predicted"] != k and x["truth"] == k)
            p = tp / (tp + fp) if tp + fp else None
            rc = tp / (tp + fn) if tp + fn else None
            f1 = 2 * p * rc / (p + rc) if p and rc else (0.0 if p is not None and rc is not None else None)
            out[k] = {"tp": tp, "fp": fp, "fn": fn, "precision": p, "recall": rc, "f1": f1}
        acc = sum(1 for x in subset if x["predicted"] == x["truth"]) / len(subset) if subset else None
        return {"cases": len(subset), "accuracy": acc, "per_class": out}

    core = [x for x in rows if not x["limitation"]]
    lim = [x for x in rows if x["limitation"]]
    return {"well_formed_facts": prf(core), "known_limitations": prf(lim), "all": prf(rows),
            "llm_calls": 0, "cases": rows,
            "regressions": [x["id"] for x in core if x["predicted"] != x["truth"]]}


# ------------------------------------------------------------------ temporal
def eval_temporal(env, now):
    data = load("temporal.json")
    c = env.clients["a"]
    results = []
    for chain in data["chains"]:
        entity = f"{chain['entity']}-{uuid.uuid4().hex[:6]}"
        ids = []
        for value, start, end in chain["values"]:
            m = c.memories.create("semantic", f"{entity} {chain['attribute']} is {value}",
                                  fact={"entity": entity, "attribute": chain["attribute"], "value": value},
                                  valid_from=day(now, start), valid_to=day(now, end), deduplicate=False)
            ids.append(m["memory"]["id"])
        if chain["supersede"]:
            for older, newer in zip(ids, ids[1:]):
                c.memories.supersede(older, newer, reason="evaluation chain")
        for offset, expected in chain["queries"]:
            at = day(now, offset)
            r = c.memories.search(entity=entity, attribute=chain["attribute"], valid_at=at, limit=20)
            got = sorted({h["memory"]["fact"]["value"] for h in r["results"]})
            ok = got == ([expected] if expected is not None else [])
            results.append({"chain": chain["id"], "day": offset, "expected": expected, "got": got, "ok": ok})
    correct = sum(1 for x in results if x["ok"])
    return {"queries": len(results), "correct": correct, "accuracy": correct / len(results),
            "failures": [x for x in results if not x["ok"]]}


# ------------------------------------------------------------------ access
def eval_access(env, url, admin_token):
    data = load("access.json")
    outsider_t = env.op.create_tenant(f"eval-out-{uuid.uuid4().hex[:8]}")
    clients = dict(env.clients)
    clients["outsider"] = Persistora(url, api_key=outsider_t["api_key"], timeout=60)
    key_of = {}
    for m in data["memories"]:
        c = clients[m["owner"]]
        r = c.memories.create("semantic", m["content"], fact=fact(m["fact"]),
                              shared=m["visibility"] == "tenant", deduplicate=False)
        key_of[r["memory"]["id"]] = m["key"]
    id_of = {v: k for k, v in key_of.items()}
    # A relationship from a shared memory to a private one, created by its owner.
    clients["a"].memories.relate(id_of["a_shared"], id_of["a_private"], "related_to")

    leaks, checks = [], 0

    def check(caller, surface, ids):
        nonlocal checks
        checks += 1
        allowed = set(data["readable"][caller])
        for i in ids:
            k = key_of.get(i)
            if k is not None and k not in allowed:
                leaks.append({"caller": caller, "surface": surface, "memory": k})

    for caller, c in clients.items():
        for q in data["queries"]:
            for s in STRATEGIES:
                r = c.memories.search(q, limit=50, vector_strategy=s)
                check(caller, f"search:{s}", [h["memory"]["id"] for h in r["results"]])
            for kr in KEYWORD_RANKINGS:
                r = c.memories.search(q, limit=50, keyword_ranking=kr)
                check(caller, f"search:keyword_{kr}", [h["memory"]["id"] for h in r["results"]])
        check(caller, "list", [m["id"] for m in c.memories.iter_all()])
        for k, mid in id_of.items():
            try:
                c.memories.get(mid)
                check(caller, "get", [mid])
            except PersistoraError as e:
                if e.status != 404:
                    leaks.append({"caller": caller, "surface": "get", "memory": k, "status": e.status})
        r = c.memories.detect_conflicts(fact={"entity": "project:apollo", "attribute": "code_word", "value": "kestrel"})
        check(caller, "conflicts", [a["existing_memory_id"] for a in r["conflicts"]])
        for name, opts in CONTEXT_STRATEGIES:
            r = c.compile_context(2000, "launch code word project apollo", **opts)
            check(caller, f"context:{name}", [i["memory_id"] for i in r["items"]]
                  + [o["memory_id"] for o in r["omitted"]]
                  + [m for cf in r["conflicts"] for m in cf["memory_ids"]])
        try:
            g = c.memories.relationships(id_of["a_shared"], depth=2)
            check(caller, "relationships", [n["memory"]["id"] for n in g["nodes"]]
                  + [e["target_id"] for e in g["edges"]] + [e["source_id"] for e in g["edges"]])
        except PersistoraError as e:
            if e.status != 404:
                raise
    return {"callers": len(clients), "checks": checks, "leaks": len(leaks), "leak_details": leaks}


# ------------------------------------------------------------------ context
def eval_context(env, now):
    data = load("context.json")
    c = env.clients["a"]
    tag = uuid.uuid4().hex[:6]
    ids = {}
    for m in data["memories"]:
        f = m.get("fact")
        r = c.memories.create(
            "semantic", m["content"], source=m.get("source"),
            provenance={"dataset": "context.json", "key": m["key"]} if m.get("source") else None,
            fact={"entity": f"{f[0]}-{tag}", "attribute": f[1], "value": f[2]} if f else None,
            valid_from=day(now, m.get("from", -1)), deduplicate=False)
        ids[m["key"]] = r["memory"]["id"]
    for m in data["memories"]:
        if "outdated_by" in m:
            c.memories.supersede(ids[m["key"]], ids[m["outdated_by"]], reason="evaluation")
    required = {ids[m["key"]] for m in data["memories"] if m.get("required")}
    outdated = {ids[m["key"]] for m in data["memories"] if "outdated_by" in m}
    dups = {ids[m["key"]] for m in data["memories"] if "duplicate_of" in m}
    key_of = {v: k for k, v in ids.items()}

    def measure(opts):
        r = c.compile_context(data["budget_tokens"], data["query"], deduplicate=True,
                              include_provenance=True, **opts)
        packed = [i["memory_id"] for i in r["items"]]
        return r, {"estimated_tokens": r["estimated_tokens"], "budget": data["budget_tokens"],
                   "tokens_are_approximate": r["tokens_are_approximate"],
                   "required_covered": len(required & set(packed)), "required": len(required),
                   "outdated_packed": sorted(key_of[i] for i in outdated & set(packed)),
                   "duplicates_packed": sorted(key_of[i] for i in dups & set(packed)),
                   "packed": [key_of.get(i) for i in packed],
                   "omitted": [{"memory": key_of.get(o["memory_id"]), "reason": o["reason"]} for o in r["omitted"]],
                   "known_limitation": data.get("known_limitation"),
                   "context_chars": len(r["context"])}

    r, ctx = measure({})
    strategies = {name: measure(opts)[1] for name, opts in CONTEXT_STRATEGIES if opts}
    with_source = [i for i in r["items"] if i.get("source")]
    prov = {"items": len(r["items"]), "with_source": len(with_source),
            "with_provenance": sum(1 for i in r["items"] if i.get("provenance"))}

    # Baseline: concatenate hybrid search hits in rank order until every required
    # memory is included (equal coverage), counting the same approximate tokens.
    s = c.memories.search(data["query"], limit=50)
    seen, text = set(), []
    for h in s["results"]:
        text.append(h["memory"]["content"])
        seen.add(h["memory"]["id"])
        if required <= seen:
            break
    baseline = {"covered_required": len(required & seen), "memories": len(text),
                "approx_tokens": approx_tokens("\n".join(text)),
                "outdated_included": sorted(key_of[i] for i in outdated & seen)}
    for x in [ctx, *strategies.values()]:
        if required <= seen and x["required_covered"] == len(required):
            x["token_savings_at_equal_coverage"] = round(1 - x["estimated_tokens"] / baseline["approx_tokens"], 3)
        else:
            x["token_savings_at_equal_coverage"] = None
    return {"context": ctx, "strategies": strategies, "baseline_search_concat": baseline,
            "provenance": prov}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default="")
    ap.add_argument("--strict", action="store_true")
    args = ap.parse_args()
    url = os.environ.get("PERSISTORA_URL", "http://127.0.0.1:8080")
    token = os.environ["PERSISTORA_ADMIN_TOKEN"]
    now = datetime.now(timezone.utc).replace(microsecond=0)
    # Every evaluation runs in its own fresh tenant: the fixtures share entities (Acme),
    # and one fixture's memories must not compete in another's search or context budget.
    fresh = lambda: Env(url, token)  # noqa: E731
    env = fresh()
    result = {
        "label": "synthetic",
        "timestamp": now.isoformat(),
        "server": env.op.health(),
        "conflicts": eval_conflicts(env, now),
        "temporal": eval_temporal(fresh(), now),
        "access": eval_access(fresh(), url, token),
        "context": eval_context(fresh(), now),
        "notes": "Synthetic, hand-labelled fixtures; deterministic rules, no LLM; one fresh tenant "
                 "per evaluation. Not a measure of real-world memory quality. Token counts are "
                 "approximate (chars/4).",
    }
    print(json.dumps(result, indent=2))
    if args.out:
        with open(args.out, "w", encoding="utf-8") as f:
            json.dump(result, f, indent=2)
    if args.strict:
        problems = []
        if result["access"]["leaks"]:
            problems.append(f"{result['access']['leaks']} access leaks")
        if result["conflicts"]["regressions"]:
            problems.append(f"conflict regressions {result['conflicts']['regressions']}")
        if result["temporal"]["failures"]:
            problems.append(f"{len(result['temporal']['failures'])} temporal failures")
        ctx = result["context"]["context"]
        # Hard invariants for every strategy: nothing outdated or duplicated is packed as
        # current, and the approximate budget holds. The default's coverage must not fall
        # below the recorded floor (equal to `required` unless a measured limitation is
        # recorded in the fixture); strategies listed in `required_full_coverage` of the
        # fixture must cover every required memory.
        floor = (ctx.get("known_limitation") or {}).get("required_covered_min", ctx["required"])
        every = {"default": ctx, **result["context"]["strategies"]}
        for name, x in every.items():
            if x["outdated_packed"] or x["duplicates_packed"]:
                problems.append(f"context ({name}) packed outdated or duplicate memories")
            if x["estimated_tokens"] > x["budget"]:
                problems.append(f"context ({name}) exceeded its token budget")
        if ctx["required_covered"] < floor:
            problems.append(f"context covered {ctx['required_covered']} required memories, floor {floor}")
        for name in load("context.json").get("required_full_coverage", []):
            x = every[name]
            if x["required_covered"] < x["required"]:
                problems.append(f"context ({name}) covered {x['required_covered']} of {x['required']} required memories")
        if problems:
            print("STRICT FAILURES: " + "; ".join(problems), file=sys.stderr)
            sys.exit(1)


if __name__ == "__main__":
    main()
