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
  seed-current BASE MANIFEST     every current durable surface (key lifecycle, OIDC
                                 bindings, facts, supersession, relations, segments,
                                 embeddings, lifecycle policies, snapshots, branches,
                                 a merged branch change, a second tenant); records the
                                 API view of each and a change-feed cursor taken first
  verify-current BASE MANIFEST   the recorded API views are unchanged and the access
                                 rules (keys, private, snapshots, branches, tenants) hold
  feed      BASE MANIFEST gone|accepted
                                 how the server answers the cursor kept from before
  resync    BASE MANIFEST        documented resynchronisation: `after=now`, then a new
                                 change is delivered by listing and by the SSE stream
  drain     BASE PID MANIFEST    SIGTERM during an in-flight batch: it completes
  record    BASE MANIFEST        every drained memory is readable; record their views
  ack / acked / outage-write / retry BASE STATE [N]
                                 Compose operations drill: acknowledged writes survive
                                 crashes; a write during an outage is refused, absent
                                 afterwards, and an idempotent retry creates it once
  pilot-exit BASE                pilot end through the API: a revoked key and a disabled
                                 agent get 401 at once; the tenant's last admin cannot
                                 revoke its own last key or disable itself (409), so
                                 ending all access means stopping or removing the stack
Only realistic synthetic data is used. Keys stay in the manifest file; nothing here
prints a key, token or database URL.
"""

import json
import os
import signal
import sys
import threading
import time
import urllib.parse
import urllib.request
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


# ---- current durable state (recovery drills) -----------------------------------------

# The server is started with this issuer in PERSISTORA_OIDC_CONFIG. No token is ever
# verified, so its JWKS URI (under the reserved .invalid domain) is never fetched.
OIDC_ISSUER = "https://issuer.drill.invalid/realms/agents"
VOLATILE = {"took_ms", "reference_time"}
LONG = ("Acme Ops renewed the support contract in March. The renewal moved the account "
        "to the pro plan. Billing runs monthly from the EU entity. The customer asked for "
        "invoices in euros. Escalations go to the on-call channel first.")


def normalize(x):
    if isinstance(x, dict):
        return {k: normalize(v) for k, v in x.items() if k not in VOLATILE}
    if isinstance(x, list):
        return [normalize(v) for v in x]
    return x


def first_diff(a, b, at=""):
    if type(a) is not type(b):
        return f"{at}: type {type(a).__name__} != {type(b).__name__}"
    if isinstance(a, dict):
        for k in sorted(set(a) | set(b)):
            if k not in a or k not in b:
                return f"{at}.{k}: present only on one side"
            d = first_diff(a[k], b[k], f"{at}.{k}")
            if d:
                return d
        return None
    if isinstance(a, list):
        if len(a) != len(b):
            return f"{at}: length {len(a)} != {len(b)}"
        for i, (x, y) in enumerate(zip(a, b)):
            d = first_diff(x, y, f"{at}[{i}]")
            if d:
                return d
        return None
    return None if a == b else f"{at}: value differs"


def expect_error(base, method, path, key, status, code=None, body=None):
    try:
        call(base, method, path, key=key, body=body)
    except HttpError as e:
        check(e.status == status and (code is None or e.code == code),
              f"{method} {path}: expected {status} {code or ''}, got {e.status} {e.code}")
        return
    check(False, f"{method} {path}: expected HTTP {status}, got success")


def mem(base, key, **body):
    body.setdefault("memory_type", "semantic")
    body.setdefault("visibility", "tenant")
    return ok(base, "POST", "/v1/memories", key, body)["memory"]


def seed_current(base, manifest_path):
    admin, tenant = new_tenant(base)
    # Taken before anything else: the source feed has events after this cursor.
    cursor = ok(base, "GET", "/v1/events?after=now", admin)["next_cursor"]
    w_key, w_id = new_agent(base, admin, "ops-writer", "writer")
    p_key, p_id = new_agent(base, admin, "ops-peer", "writer")
    r_key, r_id = new_agent(base, admin, "ops-reader", "reader")
    d_key, d_id = new_agent(base, admin, "ops-disabled", "writer")
    # Key lifecycle: an overlapping rotation (both keys stay valid), a rotation that
    # revokes the old key, and a disabled agent.
    w_key2 = ok(base, "POST", f"/v1/agents/{w_id}/keys", admin, {"revoke_existing": False})["api_key"]
    p_old = p_key
    p_key = ok(base, "POST", f"/v1/agents/{p_id}/keys", admin, {"revoke_existing": True})["api_key"]
    ok(base, "PATCH", f"/v1/agents/{d_id}", admin, {"disabled": True})
    # OIDC bindings: one active, one revoked.
    ok(base, "POST", f"/v1/agents/{w_id}/identities", admin,
       {"issuer": OIDC_ISSUER, "subject": "ops-writer-subject"})
    rid = ok(base, "POST", f"/v1/agents/{r_id}/identities", admin,
             {"issuer": OIDC_ISSUER, "subject": "ops-reader-subject"})["id"]
    ok(base, "DELETE", f"/v1/agents/{r_id}/identities/{rid}", admin)
    # Facts, supersession, segments (with hash embeddings), relations, history, delete.
    fact = {"entity": "customer:ops-drill", "attribute": "plan", "value": "basic"}
    seg = {"strategy": "sentence", "max_tokens": 16}
    m1 = mem(base, w_key, content="Ops drill customer is on the basic plan", fact=fact,
             deduplicate=False)
    m2 = mem(base, p_key, content=LONG, fact=dict(fact, value="pro"), segmentation=seg,
             deduplicate=False)
    s = ok(base, "POST", f"/v1/memories/{m1['id']}/supersede", w_key,
           {"superseded_by": m2["id"], "reason": "renewal"})
    check(s["status"] == "superseded", "supersession failed")
    m3 = mem(base, w_key, memory_type="episodic", visibility="private",
             content=LONG.replace("Acme Ops", "Private note: Acme Ops"), segmentation=seg)
    ok(base, "PATCH", f"/v1/memories/{m3['id']}", w_key,
       {"content": m3["content"] + " Follow up on Friday.", "change_reason": "ops drill",
        "expected_version": 1})
    m4 = mem(base, p_key, content="Ops drill customer pays by card")
    ok(base, "POST", f"/v1/memories/{m4['id']}/relationships", p_key,
       {"target_id": m2["id"], "relation_type": "supports", "reason": "same renewal"})
    m5 = mem(base, w_key, content="Ops drill memory deleted later")
    ok(base, "DELETE", f"/v1/memories/{m5['id']}", w_key)
    m6 = mem(base, w_key, content="Ops drill note hidden in the branch")
    # Lifecycle policies (tenant configuration; nothing is applied).
    ok(base, "POST", "/v1/lifecycle/policies", admin,
       {"name": "ops-lower-stale", "action": "lower_importance", "importance_factor": 0.5,
        "match": {"unchanged_for_hours": 720, "max_importance": 0.3}})
    ok(base, "POST", "/v1/lifecycle/policies", admin,
       {"name": "ops-expire-superseded", "action": "expire", "expire_after_hours": 24,
        "enabled": False, "match": {"unchanged_for_hours": 0, "superseded": True}})
    # Snapshots (tenant-visible and private) and a branch with add, override and hide;
    # the add is merged, the others stay pending.
    snap_t = ok(base, "POST", "/v1/snapshots", w_key, {"name": "ops-tenant", "visibility": "tenant"})
    snap_p = ok(base, "POST", "/v1/snapshots", w_key, {"name": "ops-private", "visibility": "private"})
    br = ok(base, "POST", "/v1/branches", w_key, {"snapshot_id": snap_t["id"], "name": "ops-what-if"})
    bp = f"/v1/branches/{br['id']}"
    add = ok(base, "POST", f"{bp}/changes", w_key, {"kind": "add", "memory": {
        "memory_type": "semantic", "visibility": "tenant",
        "content": "Ops drill customer may move to annual billing"}})
    ok(base, "POST", f"{bp}/changes", w_key, {"kind": "override", "memory_id": m3["id"],
                                             "changes": {"content": "Private note: renewal confirmed."}})
    ok(base, "POST", f"{bp}/changes", w_key, {"kind": "hide", "memory_id": m6["id"]})
    entry = next(e for e in ok(base, "GET", f"{bp}/compare", w_key)["entries"]
                 if e["change_id"] == add["id"])
    check(entry["state"] == "ready", f"branch add is not approvable: {entry['state']}")
    merged = ok(base, "POST", f"{bp}/merge", w_key,
                {"items": [{"change_id": add["id"], "token": entry["token"]}],
                 "change_reason": "ops drill merge"})
    check(len(merged["applied"]) == 1, "branch merge applied nothing")
    # A second tenant, for cross-tenant checks.
    admin2, _ = new_tenant(base)
    x_key, _ = new_agent(base, admin2, "ops-other-tenant", "writer")
    x_mem = mem(base, x_key, content="Other tenant fact")
    ids = {"m1": m1["id"], "m2": m2["id"], "m3": m3["id"], "m4": m4["id"], "m5": m5["id"],
           "m6": m6["id"], "snap_t": snap_t["id"], "snap_p": snap_p["id"], "branch": br["id"],
           "w_id": w_id, "p_id": p_id, "r_id": r_id, "x_mem": x_mem["id"]}
    keys = {"admin": admin, "w": w_key, "w2": w_key2, "p": p_key, "p_old": p_old,
            "r": r_key, "d": d_key, "admin2": admin2, "x": x_key}
    mp = "/v1/memories/"
    paths = [
        ("w", f"{mp}{m1['id']}?include_embedding=true"), ("w", f"{mp}{m1['id']}/versions?limit=100"),
        ("w", f"{mp}{m1['id']}/relationships"),
        ("w", f"{mp}{m2['id']}?include_embedding=true"), ("w", f"{mp}{m2['id']}/versions?limit=100"),
        ("w", f"{mp}{m2['id']}/segments"), ("w", f"{mp}{m2['id']}/relationships"),
        ("w", f"{mp}{m3['id']}?include_embedding=true"), ("w", f"{mp}{m3['id']}/versions?limit=100"),
        ("w", f"{mp}{m3['id']}/segments"), ("p", f"{mp}{m4['id']}"),
        ("w", f"{mp}{m5['id']}/versions?limit=100"), ("w", f"{mp}{m6['id']}"),
        ("admin", f"/v1/agents/{w_id}/keys"), ("admin", f"/v1/agents/{p_id}/keys"),
        ("admin", f"/v1/agents/{d_id}"),
        ("admin", f"/v1/agents/{w_id}/identities"), ("admin", f"/v1/agents/{r_id}/identities"),
        ("admin", "/v1/lifecycle/policies"),
        ("w", f"/v1/snapshots/{snap_t['id']}"), ("w", f"/v1/snapshots/{snap_t['id']}/memories?limit=100"),
        ("w", f"/v1/snapshots/{snap_p['id']}"),
        ("p", f"/v1/snapshots/{snap_t['id']}"), ("p", f"/v1/snapshots/{snap_t['id']}/memories?limit=100"),
        ("w", bp), ("w", f"{bp}/changes"), ("w", f"{bp}/memories?limit=100"), ("w", f"{bp}/compare"),
        ("x", f"{mp}{x_mem['id']}"),
    ]
    views = [[who, path, normalize(ok(base, "GET", path, keys[who]))] for who, path in paths]
    check(views[5][2]["segments"] and views[9][2]["segments"], "no segments were stored")
    check(len(views[0][2].get("embedding") or []) > 0, "no embedding was stored")
    manifest = {"tenant": tenant, "keys": keys, "ids": ids, "views": views, "cursor": cursor,
                "cursor_txid": int(cursor.split(".")[1])}
    with open(manifest_path, "w") as f:
        json.dump(manifest, f)
    print(f"seeded current state: {len(views)} recorded API views, feed cursor txid "
          f"{manifest['cursor_txid']}")


def verify_current(base, manifest_path):
    m = json.load(open(manifest_path))
    k, ids = m["keys"], m["ids"]
    for who, path, want in m["views"]:
        got = normalize(ok(base, "GET", path, k[who]))
        d = first_diff(want, got)
        check(d is None, f"{who} GET {path} changed: {d}")
    # Credentials: active, overlapping and rotated keys work; revoked and disabled do not.
    for who in ("admin", "w", "w2", "p", "r", "admin2", "x"):
        ok(base, "GET", "/v1/agents/me", k[who])
    for who in ("p_old", "d"):
        expect_error(base, "GET", "/v1/agents/me", k[who], 401)
    # Private memories, private snapshots and other agents' branches stay hidden (404).
    mp = "/v1/memories/"
    for who in ("p", "r"):
        expect_error(base, "GET", f"{mp}{ids['m3']}", k[who], 404)
        expect_error(base, "GET", f"{mp}{ids['m3']}/versions", k[who], 404)
        expect_error(base, "GET", f"/v1/snapshots/{ids['snap_p']}", k[who], 404)
        expect_error(base, "GET", f"/v1/snapshots/{ids['snap_t']}/memories/{ids['m3']}", k[who], 404)
        expect_error(base, "GET", f"/v1/branches/{ids['branch']}", k[who], 404)
    ok(base, "GET", f"/v1/branches/{ids['branch']}", k["admin"])
    expect_error(base, "POST", "/v1/memories", k["r"], 403,
                 body={"memory_type": "semantic", "content": "a reader cannot write"})
    # Tenants stay closed in both directions.
    for path in (f"{mp}{ids['m1']}", f"{mp}{ids['m2']}/versions", f"/v1/snapshots/{ids['snap_t']}",
                 f"/v1/branches/{ids['branch']}"):
        for who in ("x", "admin2"):
            expect_error(base, "GET", path, k[who], 404)
    expect_error(base, "GET", f"/v1/agents/{ids['w_id']}", k["admin2"], 404)
    expect_error(base, "GET", f"{mp}{ids['x_mem']}", k["admin"], 404)
    # Restored embeddings still serve vector retrieval.
    s = ok(base, "POST", "/v1/memories/search", k["w"],
           {"query": "renewal moved the account to the pro plan", "limit": 5})
    check(s["vector_candidates"] > 0, f"no vector candidates: {s.get('retrieval')}")
    check(any(h["memory"]["id"] == ids["m2"] for h in s["results"]), "search lost the segmented memory")
    print(f"verified {len(m['views'])} API views, 9 credentials and the access rules")


def feed(base, manifest_path, expect):
    m = json.load(open(manifest_path))
    try:
        st, body = call(base, "GET", f"/v1/events?after={m['cursor']}&limit=10", key=m["keys"]["admin"])
        result = ("accepted", st, f"{len(body['events'])} events")
    except HttpError as e:
        result = ("gone" if e.status == 410 and e.code == "cursor_expired" else "error", e.status, e.code)
    print(f"cursor kept from before the restore (txid {m['cursor_txid']}): {result}")
    check(result[0] == expect, f"pre-restore cursor: expected {expect}, got {result}")


def sse_first_event(base, path, key, timeout):
    req = urllib.request.Request(base + path, headers={"Authorization": f"Bearer {key}",
                                                       "Accept": "text/event-stream"})
    deadline = time.time() + timeout
    with urllib.request.urlopen(req, timeout=timeout) as r:
        event = data = None
        while time.time() < deadline:
            line = r.readline().decode().rstrip("\r\n")
            if line.startswith("event:"):
                event = line[6:].strip()
            elif line.startswith("data:"):
                data = line[5:].strip()
            elif line == "":
                if event and data:
                    return {"event": event, "data": json.loads(data)}
                event = data = None
    return None


def resync(base, manifest_path):
    m = json.load(open(manifest_path))
    k = m["keys"]
    head = ok(base, "GET", "/v1/events?after=now", k["admin"])["next_cursor"]
    new = mem(base, k["w"], content=f"Written after the restore {uuid.uuid4()}")
    evs, deadline = [], time.time() + 15
    while time.time() < deadline:
        evs = ok(base, "GET", f"/v1/events?after={head}", k["admin"])["events"]
        if evs:
            break
        time.sleep(0.25)
    got = [(e["event_type"], e["memory_id"]) for e in evs]
    check(got == [("memory.created", new["id"])], f"post-restore delivery by listing: {got}")
    sse = sse_first_event(base, f"/v1/events/stream?after={head}", k["admin"], 20)
    check(sse is not None and sse["event"] == "memory.created" and sse["data"]["memory_id"] == new["id"],
          f"post-restore delivery by SSE: {sse}")
    old = set(m["ids"].values())
    begin = ok(base, "GET", "/v1/events?limit=500", k["admin"])["events"]
    check(not any(e["memory_id"] in old for e in begin), "pre-restore events are still in the feed")
    check(any(e["memory_id"] == new["id"] for e in begin), "a consumer without a cursor misses new events")
    print("resynchronised: after=now, then the new change arrived by listing and by SSE")


def drain(base, pid, manifest_path):
    m = json.load(open(manifest_path))
    items = [{"memory_type": "episodic", "visibility": "tenant",
              "content": f"Drain drill item {i}: support call about invoice {uuid.uuid4().hex[:8]}"}
             for i in range(500)]
    out = {}

    def run():
        try:
            out["resp"] = call(base, "POST", "/v1/memories/batch", key=m["keys"]["w"],
                               body={"memories": items, "atomic": True}, timeout=120)
        except Exception as e:  # noqa: BLE001 - reported below
            out["err"] = repr(e)
        out["t"] = time.time()

    th = threading.Thread(target=run)
    th.start()
    time.sleep(0.15)
    t_sig = time.time()
    os.kill(int(pid), signal.SIGTERM)
    th.join(150)
    check("resp" in out, f"the in-flight batch failed during shutdown: {out.get('err')}")
    st, body = out["resp"]
    check(st == 201 and body["committed"] and body["created"] == 500,
          f"batch during shutdown: HTTP {st}, created {body.get('created')}")
    ids = [r["id"] for r in body["results"]]
    m["views"] += [["w", f"/v1/memories/{i}", None] for i in (ids[0], ids[-1])]
    m["drained"] = ids
    with open(manifest_path, "w") as f:
        json.dump(m, f)
    print(f"batch of 500 committed; it was {'in flight' if out['t'] > t_sig else 'already answered'} "
          f"when SIGTERM was sent ({out['t'] - t_sig:+.2f}s)")


def record(base, manifest_path):
    """Every memory of the drained batch is readable; fill the views `drain` added."""
    m = json.load(open(manifest_path))
    for i in m.get("drained", []):
        ok(base, "GET", f"/v1/memories/{i}", m["keys"]["w"])
    for v in m["views"]:
        if v[2] is None:
            v[2] = normalize(ok(base, "GET", v[1], m["keys"][v[0]]))
    with open(manifest_path, "w") as f:
        json.dump(m, f)
    print(f"recorded {len(m['views'])} API views")


# ---- Compose operations drill (scripts/drills/compose-ops.sh) -------------------------

def ack(base, state_path, n):
    """N writes, each acknowledged with HTTP 201, recorded for the crash checks."""
    admin, tenant = new_tenant(base)
    key, _ = new_agent(base, admin, "ops-compose-writer", "writer")
    acked = []
    for i in range(int(n)):
        content = f"Acknowledged write {i}: customer {uuid.uuid4().hex[:8]} renewed"
        st, body = call(base, "POST", "/v1/memories", key=key, body={
            "memory_type": "semantic", "content": content, "visibility": "tenant",
            "idempotency_key": f"ack-{uuid.uuid4().hex}"})
        check(st == 201, f"write {i}: HTTP {st}")
        acked.append({"id": body["memory"]["id"], "content": content, "version": body["memory"]["version"]})
    state = json.load(open(state_path)) if os.path.exists(state_path) else {}
    state.setdefault("acked", []).extend(acked)
    state["key"] = state.get("key") or key
    state.setdefault("keys", []).append(key)
    with open(state_path, "w") as f:
        json.dump(state, f)
    print(f"{len(acked)} writes acknowledged with HTTP 201 ({len(state['acked'])} in total)")


def acked(base, state_path):
    s = json.load(open(state_path))
    keys = s["keys"]
    for a in s["acked"]:
        got = None
        for k in keys:  # each batch was written by its own tenant's agent
            try:
                got = ok(base, "GET", f"/v1/memories/{a['id']}", k)
                break
            except HttpError as e:
                check(e.status == 404, f"read of {a['id']}: HTTP {e.status}")
        check(got is not None, f"acknowledged write {a['id']} is missing")
        check(got["content"] == a["content"] and got["version"] == a["version"],
              f"acknowledged write {a['id']} changed")
    print(f"all {len(s['acked'])} acknowledged writes are present and unchanged")


def outage_write(base, state_path):
    s = json.load(open(state_path))
    idem = f"outage-{uuid.uuid4().hex}"
    content = f"Written while PostgreSQL was down ({idem})"
    try:
        st, _ = call(base, "POST", "/v1/memories", key=s["key"], timeout=60, body={
            "memory_type": "semantic", "content": content, "visibility": "tenant",
            "idempotency_key": idem})
        check(False, f"a write was acknowledged while PostgreSQL was down (HTTP {st})")
    except HttpError as e:
        check(e.status >= 500, f"write during the outage: expected a 5xx, got {e.status} {e.code}")
        print(f"write during the outage refused: HTTP {e.status} {e.code}")
    s["outage"] = {"idem": idem, "content": content}
    with open(state_path, "w") as f:
        json.dump(s, f)


def retry(base, state_path):
    s = json.load(open(state_path))
    o = s["outage"]
    body = {"memory_type": "semantic", "content": o["content"], "visibility": "tenant",
            "idempotency_key": o["idem"]}
    first = ok(base, "POST", "/v1/memories", s["key"], body)
    check(first["status"] == "created", f"the refused write had been stored: {first['status']}")
    again = ok(base, "POST", "/v1/memories", s["key"], body)
    check(again["status"] == "idempotent_replay" and again["memory"]["id"] == first["memory"]["id"],
          f"retry with the same idempotency key: {again['status']}")
    same, cursor = [], None
    while True:  # every live memory of the tenant, not a search (no tokenizer dependence)
        page = ok(base, "GET", "/v1/memories?limit=100" + (f"&cursor={urllib.parse.quote(cursor)}" if cursor else ""), s["key"])
        same += [x for x in page["memories"] if x["content"] == o["content"]]
        cursor = page.get("next_cursor")
        if not cursor:
            break
    check(len(same) == 1, f"{len(same)} memories hold the retried content")
    vs = ok(base, "GET", f"/v1/memories/{first['memory']['id']}/versions", s["key"])["versions"]
    check([v["version"] for v in vs] == [1], f"retries changed the history: {[v['version'] for v in vs]}")
    print("after recovery: the refused write was absent, one retry created it, the next replayed it")


def pilot_exit(base):
    """Pilot end through the API, on a synthetic tenant (docs/PILOT_READINESS.md, Exit)."""
    admin, _ = new_tenant(base)
    me = ok(base, "GET", "/v1/agents/me", admin)["id"]
    w_key, w_id = new_agent(base, admin, "pilot-exit-writer", "writer")
    r_key, r_id = new_agent(base, admin, "pilot-exit-reader", "reader")
    mem(base, w_key, content="Pilot exit check: synthetic customer note")
    for k in (w_key, r_key):
        ok(base, "GET", "/v1/agents/me", k)
    # Revoke every active key of the writer: 401 on its next request.
    keys = [k for k in ok(base, "GET", f"/v1/agents/{w_id}/keys", admin)["keys"] if k["revoked_at"] is None]
    check(len(keys) == 1, f"writer has {len(keys)} active keys")
    call(base, "DELETE", f"/v1/agents/{w_id}/keys/{keys[0]['id']}", key=admin)
    expect_error(base, "GET", "/v1/agents/me", w_key, 401)
    # Disable the reader: 401 with a key that was never revoked.
    ok(base, "PATCH", f"/v1/agents/{r_id}", admin, {"disabled": True})
    expect_error(base, "GET", "/v1/agents/me", r_key, 401)
    # The tenant's last admin cannot lock itself out through the API.
    mine = [k for k in ok(base, "GET", f"/v1/agents/{me}/keys", admin)["keys"] if k["revoked_at"] is None]
    check(len(mine) == 1, f"admin has {len(mine)} active keys")
    refusals = []
    for method, path, body in (("DELETE", f"/v1/agents/{me}/keys/{mine[0]['id']}", None),
                               ("PATCH", f"/v1/agents/{me}", {"disabled": True})):
        try:
            call(base, method, path, key=admin, body=body)
            check(False, f"{method} {path}: the last admin locked itself out")
        except HttpError as e:
            check(e.status == 409 and e.code in ("self_lockout", "last_admin"),
                  f"{method} {path}: expected 409, got {e.status} {e.code}")
            refusals.append(f"{method} 409 {e.code}")
    ok(base, "GET", "/v1/agents/me", admin)
    print("pilot exit: revoked writer key -> 401; disabled reader -> 401; last admin: "
          + ", ".join(refusals) + "; its key still works until the API is stopped or the stack removed")


def main():
    cmd, *args = sys.argv[1:]
    {"populate": populate, "verify": verify, "features": features, "mixed": mixed,
     "replicas": replicas, "seed-current": seed_current, "verify-current": verify_current,
     "feed": feed, "resync": resync, "drain": drain, "record": record, "ack": ack,
     "acked": acked, "outage-write": outage_write, "retry": retry,
     "pilot-exit": pilot_exit}[cmd](*args)


if __name__ == "__main__":
    main()
