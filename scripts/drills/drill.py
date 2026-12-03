#!/usr/bin/env python3
"""Release-readiness drills driven through the public HTTP API.

Subcommands (all exit non-zero on the first failed check):
  populate  BASE MANIFEST        create a tenant with agents and ~150 memories (with
                                 updates, soft deletes, private/tenant visibility) and
                                 record what must survive in MANIFEST
  verify    BASE MANIFEST        everything in MANIFEST is still there, unchanged, with
                                 its full history and visibility rules intact
  features  BASE MANIFEST        v0.3 features work on data written by an older version
  mixed     OLD NEW MANIFEST     an old binary (OLD) and the new one (NEW) serve the same
                                 database: fact history must survive writes by OLD
  replicas  A B MANIFEST         two replicas of the new binary: concurrency control,
                                 idempotency and governance hold across replicas
Only realistic synthetic data is used.
"""

import json
import sys
import threading
import uuid

from cvx import HttpError, admin_token, call, check, ok

TOPICS = [
    ("semantic", "Customer {n} prefers {v} billing"),
    ("episodic", "Support call {n}: customer asked about invoice {v}"),
    ("procedural", "Runbook {n}: rotate the {v} certificate before expiry"),
    ("semantic", "Project {n} uses PostgreSQL {v} in production"),
]
VALUES = ["monthly", "annual", "quarterly", "17", "16", "ingress", "database"]


def new_tenant(base):
    t = ok(base, "POST", "/v1/admin/tenants", admin=admin_token(),
           body={"name": f"drill-{uuid.uuid4().hex[:10]}"})
    return t["api_key"], t["tenant_id"]


def new_agent(base, admin_key, name, role):
    r = ok(base, "POST", "/v1/agents", admin_key, {"name": name, "role": role})
    return r["api_key"], r["agent"]["id"]


def populate(base, manifest_path):
    admin, tenant = new_tenant(base)
    a_key, a_id = new_agent(base, admin, "drill-writer-a", "writer")
    b_key, b_id = new_agent(base, admin, "drill-writer-b", "writer")
    r_key, r_id = new_agent(base, admin, "drill-reader", "reader")
    memories = []
    for i in range(150):
        mtype, tpl = TOPICS[i % len(TOPICS)]
        content = tpl.format(n=i, v=VALUES[i % len(VALUES)])
        owner_key, owner = (a_key, a_id) if i % 3 else (b_key, b_id)
        vis = "tenant" if i % 2 else "private"
        m = ok(base, "POST", "/v1/memories", owner_key, {
            "memory_type": mtype, "content": content, "visibility": vis,
            "importance": round((i % 10) / 10, 1), "confidence": 0.9,
            "metadata": {"drill": True, "batch": i // 50},
            "source": "release-drill", "idempotency_key": f"drill-{i}",
        })["memory"]
        rec = {"id": m["id"], "owner": owner, "visibility": vis, "content": content,
               "version": 1, "deleted": False, "type": mtype}
        if i % 5 == 0:  # updates create versions
            content2 = content + " (confirmed)"
            m = ok(base, "PATCH", f"/v1/memories/{m['id']}", owner_key,
                   {"content": content2, "change_reason": "drill update", "expected_version": 1})
            rec.update(content=content2, version=m["version"])
        if i % 17 == 0:  # soft deletes keep history
            d = ok(base, "DELETE", f"/v1/memories/{m['id']}", owner_key)
            rec.update(deleted=True, version=d["version"])
        memories.append(rec)
    manifest = {"tenant": tenant, "admin_key": admin, "a_key": a_key, "a_id": a_id,
                "b_key": b_key, "b_id": b_id, "r_key": r_key, "r_id": r_id,
                "memories": memories}
    with open(manifest_path, "w") as f:
        json.dump(manifest, f)
    print(f"populated {len(memories)} memories in tenant {tenant}")


def key_for(m, owner):
    return m["a_key"] if owner == m["a_id"] else m["b_key"]


def verify(base, manifest_path):
    m = json.load(open(manifest_path))
    live = deleted = 0
    for rec in m["memories"]:
        k = key_for(m, rec["owner"])
        if rec["deleted"]:
            try:
                call(base, "GET", f"/v1/memories/{rec['id']}", k)
                check(False, f"deleted memory {rec['id']} is readable")
            except HttpError as e:
                check(e.status == 404, f"deleted memory: expected 404, got {e.status}")
            deleted += 1
        else:
            got = ok(base, "GET", f"/v1/memories/{rec['id']}", k)
            check(got["content"] == rec["content"], f"content changed for {rec['id']}")
            check(got["version"] == rec["version"], f"version changed for {rec['id']}")
            check(got["visibility"] == rec["visibility"], f"visibility changed for {rec['id']}")
            live += 1
        vs = ok(base, "GET", f"/v1/memories/{rec['id']}/versions?limit=100", k)["versions"]
        check([v["version"] for v in vs] == list(range(1, rec["version"] + 1)),
              f"history of {rec['id']} is not 1..{rec['version']}: {[v['version'] for v in vs]}")
        check(sum(1 for v in vs if v["superseded_at"] is None) == 1,
              f"history of {rec['id']} must have exactly one current version")
        # Visibility: the other writer and the reader never see private memories.
        other = m["b_key"] if rec["owner"] == m["a_id"] else m["a_key"]
        if rec["visibility"] == "private" and not rec["deleted"]:
            for kk in (other, m["r_key"]):
                try:
                    call(base, "GET", f"/v1/memories/{rec['id']}", kk)
                    check(False, f"private memory {rec['id']} readable by another agent")
                except HttpError as e:
                    check(e.status == 404, f"private memory: expected 404, got {e.status}")
    hits = ok(base, "POST", "/v1/memories/search", m["a_key"],
              {"query": "PostgreSQL production", "limit": 10})["results"]
    check(any("PostgreSQL" in h["memory"]["content"] for h in hits), "keyword search lost data")
    who = ok(base, "GET", "/v1/agents/me", m["r_key"])
    check(who["role"] == "reader", "agent roles changed")
    print(f"verified {live} live + {deleted} deleted memories, histories and visibility")


def features(base, manifest_path):
    m = json.load(open(manifest_path))
    a = m["a_key"]
    old = next(r for r in m["memories"]
               if r["owner"] == m["a_id"] and not r["deleted"] and r["visibility"] == "tenant")
    # Add a structured fact to a memory written by the old version.
    p = ok(base, "PATCH", f"/v1/memories/{old['id']}", a, {
        "fact": {"entity": "customer:drill", "attribute": "billing_preference", "value": "monthly"},
        "change_reason": "fact added after upgrade"})
    check(p["fact"]["value"] == "monthly", "fact not stored on an upgraded memory")
    new = ok(base, "POST", "/v1/memories", a, {
        "memory_type": "semantic", "content": "Customer drill now prefers annual billing",
        "visibility": "tenant",
        "fact": {"entity": "customer:drill", "attribute": "billing_preference", "value": "annual"}})["memory"]
    c = ok(base, "POST", "/v1/memories/conflicts", a, {"memory_id": new["id"]})
    check(any(x["existing_memory_id"] == old["id"] and x["conflict_type"] == "contradiction"
              for x in c["conflicts"]), f"conflict not detected: {c}")
    s = ok(base, "POST", f"/v1/memories/{old['id']}/supersede", a,
           {"superseded_by": new["id"], "reason": "drill"})
    check(s["status"] == "superseded", "supersession failed on upgraded data")
    ctx = ok(base, "POST", "/v1/context/compile", a,
             {"entity": "customer:drill", "max_tokens": 500})
    ids = [i["memory_id"] for i in ctx["items"]]
    check(new["id"] in ids and old["id"] not in ids, f"context is not current-only: {ids}")
    check(ctx["estimated_tokens"] <= 500, "context exceeded its budget")
    old["version"] = s["superseded"]["version"]
    old["content"] = p["content"]
    with open(manifest_path, "w") as f:
        json.dump(m, f)
    print("v0.3 features work on upgraded data")


def mixed(old_base, new_base, manifest_path):
    m = json.load(open(manifest_path))
    a = m["a_key"]
    fact = {"entity": "service:checkout", "attribute": "owner_team", "value": "payments"}
    mem = ok(new_base, "POST", "/v1/memories", a, {
        "memory_type": "semantic", "content": "Checkout service is owned by payments",
        "fact": fact, "deduplicate": False})["memory"]
    # The old binary edits it twice (its SQL knows nothing about facts).
    for i in range(2):
        ok(old_base, "PATCH", f"/v1/memories/{mem['id']}", a,
           {"content": f"Checkout service is owned by payments (rev {i})"})
    # ...and creates and edits a memory without a fact.
    plain = ok(old_base, "POST", "/v1/memories", a,
               {"memory_type": "semantic", "content": "Checkout runs in eu-west-1"})["memory"]
    ok(old_base, "PATCH", f"/v1/memories/{plain['id']}", a, {"content": "Checkout runs in eu-west-2"})
    vs = ok(new_base, "GET", f"/v1/memories/{mem['id']}/versions", a)["versions"]
    check(len(vs) == 3, f"expected 3 versions, got {len(vs)}")
    for v in vs:
        check(v["memory"].get("fact") == fact,
              f"version {v['version']} written by the old binary lost the fact: {v['memory'].get('fact')}")
    cur = ok(new_base, "GET", f"/v1/memories/{mem['id']}", a)
    check(cur.get("fact") == fact, "current fact lost")
    pv = ok(new_base, "GET", f"/v1/memories/{plain['id']}/versions", a)["versions"]
    check(all(v["memory"].get("fact") is None for v in pv), "a fact appeared on a fact-less memory")
    # The old binary stays ready against the newer, additive schema.
    st, _ = call(old_base, "GET", "/ready")
    check(st == 200, "old binary is not ready against the new schema")
    print("mixed-version writes keep the structured-fact history")


def race(fns):
    out = [None] * len(fns)

    def run(i, f):
        try:
            out[i] = ("ok", f())
        except HttpError as e:
            out[i] = ("err", e)

    ts = [threading.Thread(target=run, args=(i, f)) for i, f in enumerate(fns)]
    for t in ts:
        t.start()
    for t in ts:
        t.join()
    return out


def replicas(a_base, b_base, manifest_path):
    m = json.load(open(manifest_path))
    a = m["a_key"]
    bases = [a_base, b_base]

    # 1. Optimistic concurrency across replicas: exactly one PATCH with version 1 wins.
    mem = ok(a_base, "POST", "/v1/memories", a,
             {"memory_type": "semantic", "content": f"replica race {uuid.uuid4()}"})["memory"]
    res = race([lambda i=i: ok(bases[i % 2], "PATCH", f"/v1/memories/{mem['id']}", a,
                               {"content": f"writer {i}", "expected_version": 1})
                for i in range(10)])
    wins = [r for r in res if r[0] == "ok"]
    losses = [r for r in res if r[0] == "err"]
    check(len(wins) == 1, f"expected exactly one winning PATCH, got {len(wins)}")
    check(all(e.status == 409 and e.code == "version_conflict" for _, e in losses),
          f"losers must get 409 version_conflict: {[str(e) for _, e in losses]}")
    vs = ok(b_base, "GET", f"/v1/memories/{mem['id']}/versions", a)["versions"]
    check([v["version"] for v in vs] == [1, 2], "history is not linear after the race")

    # 2. Idempotency across replicas: one memory, every response returns it.
    key = f"replica-idem-{uuid.uuid4()}"
    body = {"memory_type": "episodic", "content": "Customer called about the outage",
            "idempotency_key": key}
    res = race([lambda i=i: ok(bases[i % 2], "POST", "/v1/memories", a, body) for i in range(10)])
    check(all(r[0] == "ok" for r in res), f"idempotent create failed: {res}")
    ids = {r[1]["memory"]["id"] for r in res}
    statuses = sorted(r[1]["status"] for r in res)
    check(len(ids) == 1, f"idempotency key created {len(ids)} memories")
    check(statuses.count("created") == 1, f"statuses: {statuses}")

    # 3. Supersession across replicas: exactly one winner among competing successors.
    fact = {"entity": "customer:replica", "attribute": "plan", "value": "basic"}
    old = ok(a_base, "POST", "/v1/memories", a, {"memory_type": "semantic",
             "content": "Replica customer is on basic", "fact": fact})["memory"]
    news = []
    for i in range(6):
        f2 = dict(fact, value=f"plan-{i}")
        news.append(ok(b_base, "POST", "/v1/memories", a, {
            "memory_type": "semantic", "content": f"Replica customer moved to plan-{i}",
            "fact": f2})["memory"]["id"])
    res = race([lambda i=i: ok(bases[i % 2], "POST", f"/v1/memories/{old['id']}/supersede", a,
                               {"superseded_by": news[i]}) for i in range(6)])
    wins = [r for r in res if r[0] == "ok" and r[1]["status"] == "superseded"]
    check(len(wins) == 1, f"expected exactly one supersession, got {len(wins)}")
    check(all(e.code in ("already_superseded",) for k, e in res if k == "err"),
          f"unexpected supersession errors: {[str(e) for k, e in res if k == 'err']}")

    # 4. Governance is global: disabling an agent on A locks it out on B immediately,
    #    and a key revoked on B stops working on A.
    tmp_key, tmp_id = new_agent(a_base, m["admin_key"], f"replica-tmp-{uuid.uuid4().hex[:6]}", "writer")
    ok(b_base, "GET", "/v1/agents/me", tmp_key)
    ok(a_base, "PATCH", f"/v1/agents/{tmp_id}", m["admin_key"], {"disabled": True})
    try:
        call(b_base, "GET", "/v1/agents/me", tmp_key)
        check(False, "disabled agent still authenticated on the other replica")
    except HttpError as e:
        check(e.status == 401, f"disabled agent: expected 401, got {e.status}")
    ok(a_base, "PATCH", f"/v1/agents/{tmp_id}", m["admin_key"], {"disabled": False})
    rot = ok(b_base, "POST", f"/v1/agents/{tmp_id}/keys", m["admin_key"], {"revoke_existing": True})
    try:
        call(a_base, "GET", "/v1/agents/me", tmp_key)
        check(False, "revoked key still works on the other replica")
    except HttpError as e:
        check(e.status == 401, f"revoked key: expected 401, got {e.status}")
    ok(a_base, "GET", "/v1/agents/me", rot["api_key"])
    print("multi-replica: OCC, idempotency, supersession and governance hold across replicas")


def main():
    cmd, *args = sys.argv[1:]
    {"populate": populate, "verify": verify, "features": features, "mixed": mixed,
     "replicas": replicas}[cmd](*args)


if __name__ == "__main__":
    main()
