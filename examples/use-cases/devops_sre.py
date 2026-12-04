#!/usr/bin/env python3
"""Use case: a DevOps / SRE agent with operational memory.

An on-call agent and a platform agent share one Persistora tenant. The script shows, and
checks:

  1. incidents remembered as episodic memories with service metadata;
  2. a remediation runbook stored as a procedural memory with a structured fact;
  3. an outdated runbook replaced by a newer one (supersession; history preserved, and
     "which runbook was in force during incident X?" still answerable);
  4. related incidents linked with the relationships API (`related_to`,
     `derived_from`), cycle prevention, and per-hop authorization during traversal;
  5. authorized operational knowledge: a restricted (private) procedure is invisible to
     the other agent (404, absent from search and graph);
  6. context optimization: the same question compiled into a large and a small token
     budget, with duplicates and over-budget items reported in `omitted`.

    PERSISTORA_URL=http://127.0.0.1:8080 PERSISTORA_ADMIN_TOKEN=... \
        python3 examples/use-cases/devops_sre.py

Fully offline: run the server with PERSISTORA_EMBEDDING_PROVIDER=hash (or none). Every
claim printed below is checked; the script exits non-zero at the first mismatch.

All data is SYNTHETIC: services, hosts, incident and postmortem numbers are invented.
"""

from __future__ import annotations

import argparse
import os
import sys
import time
import uuid
from datetime import datetime, timedelta, timezone

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "sdk", "python"))
from persistora import Persistora, PersistoraError  # noqa: E402

URL = os.environ.get("PERSISTORA_URL", "http://127.0.0.1:8080")
RUNBOOK = "runbook:checkout-api/db-pool-exhaustion"
# The more conservative of the two approximate estimators (UTF-8 bytes / 3).
CONSERVATIVE_ESTIMATOR = "approx_utf8_bytes_div_3"
ALERT = "ALERT checkout-api p99 latency above 2s for 5 minutes (pager rule checkout-latency-p99)."


def step(n, title):
    print(f"\n[{n}] {title}")


def say(msg):
    print(f"    {msg}")


def check(cond, msg):
    if not cond:
        print(f"FAIL: {msg}")
        sys.exit(1)
    print(f"    ok: {msg}")


def expect_error(status, fn, what):
    try:
        fn()
    except PersistoraError as e:
        check(e.status == status, f"{what}: HTTP {e.status} {e.code} (expected {status})")
        return e
    check(False, f"{what}: expected HTTP {status}, but the call succeeded")
    return None


def wait_ready(db, seconds=60):
    deadline = time.time() + seconds
    while time.time() < deadline:
        if db.ready():
            return
        time.sleep(0.5)
    print(f"FAIL: server at {URL} not ready")
    sys.exit(1)


def parse_ts(s):
    return datetime.fromisoformat(s.replace("Z", "+00:00"))


def current_runbooks(db):
    """Runbook memories valid now (server time) that `db` may read."""
    ctx = db.compile_context(1000, entity=RUNBOOK)
    return [i["memory_id"] for i in ctx["items"]]


def show_context(ctx):
    print("    --- compiled context ---")
    for line in ctx["context"].splitlines():
        print(f"    | {line}")
    say(f"~{ctx['estimated_tokens']} of {ctx['max_tokens']} tokens ({ctx['token_estimator']}, "
        f"approximate); {len(ctx['items'])} included, {len(ctx['omitted'])} omitted")
    for o in ctx["omitted"]:
        dup = f", duplicate of {o['duplicate_of']}" if o.get("duplicate_of") else ""
        say(f"omitted {o['memory_id']} (rank {o['rank']}, ~{o['estimated_tokens']} tokens): {o['reason']}{dup}")


def parse_args(argv=None):
    p = argparse.ArgumentParser(description=__doc__.split("\n\n")[0],
                                formatter_class=argparse.RawDescriptionHelpFormatter)
    return p.parse_args(argv)


def main(argv=None):
    parse_args(argv)
    token = os.environ.get("PERSISTORA_ADMIN_TOKEN")
    if not token:
        sys.exit("PERSISTORA_ADMIN_TOKEN is required (the operator token configured on the server)")
    op = Persistora(URL, admin_token=token)
    wait_ready(op)

    print("== Use case: DevOps / SRE agent (synthetic data, offline)")
    tenant = op.create_tenant(f"synthetic-sre-{uuid.uuid4().hex[:8]}")
    admin = Persistora(URL, api_key=tenant["api_key"])
    sre_agent = admin.agents.create("sre-oncall", "writer")
    plat_agent = admin.agents.create("platform-agent", "writer")
    sre = Persistora(URL, api_key=sre_agent["api_key"])
    plat = Persistora(URL, api_key=plat_agent["api_key"])
    say(f"fresh tenant {tenant['tenant_id']} with sre-oncall and platform-agent (writers)")
    now = datetime.now(timezone.utc)

    # ------------------------------------------------------------------ 1
    step(1, "sre-oncall remembers incidents")
    incidents = {}
    for key, days_ago, service, sev, text in (
        ("INC-2041", 21, "checkout-api", "sev2",
         "INC-2041 checkout-api: p99 latency rose to 4.2s; root cause was database connection pool "
         "exhaustion on replica db-r2 after a deploy doubled the worker count."),
        ("INC-2077", 6, "checkout-api", "sev3",
         "INC-2077 checkout-api: latency alert fired again; the connection pool saturated during a "
         "flash-sale traffic spike."),
        ("INC-2080", 3, "search-api", "sev3",
         "INC-2080 search-api: elevated 5xx errors from an expired TLS certificate on the internal "
         "load balancer."),
    ):
        m = sre.memories.create("episodic", text, shared=True, source=f"pager:{key}",
                                occurred_at=now - timedelta(days=days_ago),
                                metadata={"incident": key, "service": service, "severity": sev})["memory"]
        incidents[key] = m
        say(f"{key} ({service}, {sev}, {days_ago} days ago) -> {m['id']}")
    sre_alert = sre.memories.create("episodic", ALERT, shared=True, source="pager",
                                    metadata={"service": "checkout-api"})["memory"]
    plat_alert = plat.memories.create("episodic", ALERT, shared=True, source="metrics-relay",
                                      metadata={"service": "checkout-api"})["memory"]
    say(f"the same alert was recorded by both agents: {sre_alert['id']} and {plat_alert['id']}")

    hits = plat.memories.search("checkout-api connection pool", memory_types=["episodic"],
                                metadata={"service": "checkout-api"}, limit=20)["results"]
    hit_ids = [h["memory"]["id"] for h in hits]
    for h in hits:
        say(f"platform-agent search hit (score {h['score']:.3f}): {h['memory']['content'][:70]}...")
    check(incidents["INC-2041"]["id"] in hit_ids and incidents["INC-2077"]["id"] in hit_ids,
          "platform-agent finds both checkout-api pool incidents")
    check(incidents["INC-2080"]["id"] not in hit_ids, "the metadata filter keeps the search-api incident out")

    # ------------------------------------------------------------------ 2
    step(2, "sre-oncall stores the remediation runbook (v1)")
    rb1 = sre.memories.create(
        "procedural",
        "Runbook checkout-api db pool exhaustion (v1): restart the checkout-api pods one at a time "
        "to release database connections.",
        fact={"entity": RUNBOOK, "attribute": "remediation", "value": "restart-pods"},
        shared=True, valid_from=now - timedelta(days=180), confidence=0.8, source="wiki:runbooks",
        importance=0.8)["memory"]
    say(f"runbook v1 {rb1['id']} valid from {rb1['valid_from']}")
    check(current_runbooks(plat) == [rb1["id"]], "platform-agent sees runbook v1 as the current runbook")

    # ------------------------------------------------------------------ 3
    step(3, "the postmortem shows v1 is outdated: replace it with v2")
    pm = sre.memories.create(
        "semantic",
        "Postmortem PM-2041 checkout-api: the pool size was fixed at 20 per pod while workers scale "
        "with CPU. Action: size the pool from the worker count and alert at 80% pool use.",
        shared=True, source="postmortem:PM-2041", importance=0.9)["memory"]
    proposal = {"entity": RUNBOOK, "attribute": "remediation", "value": "scale-pool-and-shed-load"}
    conflicts = sre.memories.detect_conflicts(fact=proposal, confidence=0.95, source="postmortem:PM-2041")
    first = conflicts["conflicts"][0] if conflicts["conflicts"] else {}
    say(f"{first.get('conflict_type')}: {first.get('explanation')}")
    check(first.get("existing_memory_id") == rb1["id"] and first.get("conflict_type") == "contradiction",
          "Persistora reports the new remediation contradicts runbook v1")
    check(first.get("recommended_resolution") == "supersede_existing", "recommendation: supersede_existing")
    rb2 = sre.memories.create(
        "procedural",
        "Runbook checkout-api db pool exhaustion (v2): raise DB_POOL_SIZE to match the worker count "
        "via the config flag, enable load shedding at 80% pool use, then drain replica db-r2 if "
        "errors persist. Do not restart all pods.",
        fact=proposal, shared=True, confidence=0.95, source="postmortem:PM-2041",
        importance=0.9)["memory"]
    expect_error(403, lambda: plat.memories.supersede(rb1["id"], rb2["id"]),
                 "platform-agent (not the owner) cannot retire sre-oncall's runbook")
    r = sre.memories.supersede(rb1["id"], rb2["id"], expected_version=1, reason="PM-2041 action item")
    check(r["status"] == "superseded", f"sre-oncall superseded v1 with v2 {rb2['id']}")
    check(parse_ts(r["superseded"]["valid_to"]) == parse_ts(rb2["valid_from"]),
          "v1's validity ends where v2's begins")
    check(current_runbooks(plat) == [rb2["id"]], "platform-agent now gets only runbook v2")

    versions = list(plat.memories.iter_versions(rb1["id"]))
    for v in versions:
        say(f"v1 history: version {v['version']} {v['change_kind']:<6} reason={v['change_reason']!r}")
    check([v["change_kind"] for v in versions] == ["create", "update"]
          and versions[1]["change_reason"].endswith("PM-2041 action item"),
          "runbook v1 is kept with its full history; nothing was deleted")
    during = incidents["INC-2041"]["occurred_at"]
    then = plat.memories.search(entity=RUNBOOK, attribute="remediation", valid_at=parse_ts(during))
    vals = [h["memory"]["fact"]["value"] for h in then["results"]]
    check(vals == ["restart-pods"], f"runbook in force during INC-2041 ({during}): {vals}")

    # ------------------------------------------------------------------ 4
    step(4, "link related incidents and their follow-ups")
    links = (
        (incidents["INC-2077"], incidents["INC-2041"], "related_to", "same failure mode: pool exhaustion"),
        (pm, incidents["INC-2041"], "derived_from", "postmortem of INC-2041"),
        (rb2, pm, "derived_from", "runbook v2 implements the PM-2041 action item"),
    )
    for src, dst, rel, why in links:
        out = sre.memories.relate(src["id"], dst["id"], rel, reason=why, confidence=0.9)
        check(out["created"], f"{src['id'][:8]} --{rel}--> {dst['id'][:8]} ({why})")
    again = sre.memories.relate(incidents["INC-2077"]["id"], incidents["INC-2041"]["id"], "related_to")
    check(again["created"] is False, "repeating a relationship is idempotent (created: false)")
    e = expect_error(409, lambda: sre.memories.relate(incidents["INC-2041"]["id"], rb2["id"], "derived_from"),
                     "a derived_from cycle (INC-2041 -> runbook v2 -> PM-2041 -> INC-2041) is rejected")
    check(e.code == "relation_cycle", f"error code {e.code}")

    # ------------------------------------------------------------------ 5
    step(5, "restricted operational knowledge stays with its owner")
    secret_proc = sre.memories.create(
        "procedural",
        "Restricted to sre-oncall: break-glass failover of the checkout database needs incident "
        "commander approval; the escalation tree is in the on-call handbook.",
        source="handbook:on-call")["memory"]  # private by default
    sre.memories.relate(secret_proc["id"], incidents["INC-2041"]["id"], "related_to",
                        reason="used during INC-2041")
    say(f"private procedure {secret_proc['id']}, linked to INC-2041")
    check(sre.memories.get(secret_proc["id"])["visibility"] == "private", "sre-oncall reads its own procedure")
    expect_error(404, lambda: plat.memories.get(secret_proc["id"]),
                 "platform-agent gets 404 for the restricted procedure (existence not revealed)")
    found = plat.memories.search("break-glass failover checkout database", limit=20)["results"]
    check(all(h["memory"]["id"] != secret_proc["id"] for h in found),
          "the restricted procedure is absent from platform-agent's search")

    graph = plat.memories.relationships(incidents["INC-2041"]["id"], depth=2)
    nodes = {n["memory"]["id"]: n["depth"] for n in graph["nodes"]}
    for n in graph["nodes"]:
        say(f"platform-agent graph: depth {n['depth']}  {n['memory']['content'][:60]}...")
    for ed in graph["edges"]:
        say(f"edge {ed['source_id'][:8]} --{ed['relation_type']}--> {ed['target_id'][:8]}")
    check(nodes.get(incidents["INC-2077"]["id"]) == 1 and nodes.get(pm["id"]) == 1
          and nodes.get(rb2["id"]) == 2, "traversal reaches INC-2077, PM-2041 (1 hop) and runbook v2 (2 hops)")
    check(secret_proc["id"] not in nodes
          and all(secret_proc["id"] not in (ed["source_id"], ed["target_id"]) for ed in graph["edges"]),
          "the restricted procedure and its edge are invisible in platform-agent's graph")
    own_graph = sre.memories.relationships(incidents["INC-2041"]["id"], depth=1)
    check(any(n["memory"]["id"] == secret_proc["id"] for n in own_graph["nodes"]),
          "sre-oncall (the owner) does see it: authorization is checked per hop, per caller")

    # ------------------------------------------------------------------ 6
    step(6, "context optimization: same question, two token budgets")
    question = "checkout-api latency connection pool remediation runbook"
    big = plat.compile_context(2000, question)
    show_context(big)
    big_ids = {i["memory_id"] for i in big["items"]}
    check(rb2["id"] in big_ids and incidents["INC-2041"]["id"] in big_ids and pm["id"] in big_ids,
          "large budget: current runbook, the incident and its postmortem are included")
    check(rb1["id"] not in big_ids, "the superseded runbook v1 is not in context")
    check(secret_proc["id"] not in big_ids and "break-glass" not in big["context"],
          "the restricted procedure is not in platform-agent's context")
    alert_ids = {sre_alert["id"], plat_alert["id"]}
    kept = alert_ids & big_ids
    dups = [o for o in big["omitted"] if o["memory_id"] in alert_ids and o["reason"] == "duplicate"]
    check(len(kept) == 1 and len(dups) == 1 and dups[0]["duplicate_of"] in kept,
          "the alert recorded twice is included once; the copy is omitted as a duplicate")
    check(not any(o["reason"] == "token_budget" for o in big["omitted"]), "nothing omitted for budget at 2000")

    small_budget = 160
    small = plat.compile_context(small_budget, question)
    show_context(small)
    check(small["estimated_tokens"] <= small_budget, f"small budget respected (~{small['estimated_tokens']} "
          f"<= {small_budget}, {small['token_estimator']})")
    check(len(small["items"]) >= 1 and any(o["reason"] == "token_budget" for o in small["omitted"]),
          "lower-ranked memories that do not fit are listed in `omitted` with reason token_budget")
    check(all(i["content"] in small["context"] for i in small["items"]), "included memories are never truncated")
    check(small["estimated_tokens"] < big["estimated_tokens"],
          f"the small context is smaller (~{small['estimated_tokens']} vs ~{big['estimated_tokens']} tokens)")
    cons = plat.compile_context(small_budget, question, token_estimator=CONSERVATIVE_ESTIMATOR)
    check(cons["token_estimator"] == CONSERVATIVE_ESTIMATOR and cons["estimated_tokens"] <= small_budget,
          f"the conservative estimator also fits the budget ({len(cons['items'])} items, "
          f"~{cons['estimated_tokens']} tokens by bytes/3)")

    print("\nDevOps / SRE demo: all checks passed.")


if __name__ == "__main__":
    main()
