#!/usr/bin/env python3
"""Persistora intelligent agent memory demo: two agents, one changing fact.

Fully offline and deterministic: no model, no paid API. Uses only the Python SDK
(stdlib). Every step is checked; the script exits non-zero on the first failure.

  python examples/intelligent-agent-memory/demo.py setup    # steps 1-9
  (restart the Persistora server)
  python examples/intelligent-agent-memory/demo.py verify   # step 10: persistence
  python examples/intelligent-agent-memory/demo.py all      # setup + verify, no restart

Environment:
  PERSISTORA_URL                 server URL (default http://127.0.0.1:8080)
  PERSISTORA_ADMIN_TOKEN         operator token, used once to create the demo tenant
  PERSISTORA_INTEL_DEMO_STATE    where agent keys and ids are kept between phases
                               (default ./.persistora-intel-demo.json; contains API keys,
                               delete it afterwards)

Scenario (synthetic data; "Acme Corp" is fictional):
  1. intake-agent records that Acme Corp prefers monthly billing (shared).
  2. billing-agent retrieves the preference.
  3. intake-agent hears that Acme now wants annual billing and checks for conflicts.
  4. Persistora reports a contradiction and recommends superseding the old memory.
  5. billing-agent may not approve it (not the owner); intake-agent does.
  6. billing-agent now retrieves only the current preference.
  7. A historical query still returns the old preference, with its version history.
  8. An unauthorized agent cannot read intake-agent's private note.
  9. Context compilation returns relevant, current memory within a token budget.
 10. After a server restart, all of the above still holds.
"""

import json
import os
import sys
import time
import uuid
from datetime import datetime

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "..", "sdk", "python"))
from persistora import Persistora, PersistoraError  # noqa: E402

URL = os.environ.get("PERSISTORA_URL", "http://127.0.0.1:8080")
STATE = os.environ.get("PERSISTORA_INTEL_DEMO_STATE", ".persistora-intel-demo.json")
ENTITY = "customer:acme-corp"
ATTRIBUTE = "billing_preference"


def step(n, title):
    print(f"\n[{n}] {title}")


def say(msg):
    print(f"    {msg}")


def check(cond, msg):
    if not cond:
        print(f"FAIL: {msg}")
        sys.exit(1)
    print(f"    ok: {msg}")


def wait_ready(db, seconds=60):
    deadline = time.time() + seconds
    while time.time() < deadline:
        if db.ready():
            return
        time.sleep(0.5)
    print("FAIL: server not ready")
    sys.exit(1)


def parse_ts(s):
    return datetime.fromisoformat(s.replace("Z", "+00:00"))


def fact(value):
    return {"entity": ENTITY, "attribute": ATTRIBUTE, "value": value}


def current_values(db):
    """Billing preferences valid now, as seen by `db`'s agent."""
    r = db.compile_context(500, entity=ENTITY)
    return [i["fact"]["value"] for i in r["items"] if i.get("fact")], r


def setup():
    token = os.environ.get("PERSISTORA_ADMIN_TOKEN")
    if not token:
        sys.exit("PERSISTORA_ADMIN_TOKEN is required for the setup phase")
    op = Persistora(URL, admin_token=token)
    wait_ready(op)

    print("== Persistora intelligent agent memory demo (offline, deterministic)")
    tenant = op.create_tenant(f"acme-support-{uuid.uuid4().hex[:8]}")
    admin = Persistora(URL, api_key=tenant["api_key"])
    keys = {}
    for name, role in (("intake-agent", "writer"), ("billing-agent", "writer"),
                       ("analytics-bot", "reader")):
        keys[name] = admin.agents.create(f"{name}-{uuid.uuid4().hex[:6]}", role)["api_key"]
    intake = Persistora(URL, api_key=keys["intake-agent"])
    billing = Persistora(URL, api_key=keys["billing-agent"])
    outsider = Persistora(URL, api_key=keys["analytics-bot"])
    say("tenant created with intake-agent (writer), billing-agent (writer), analytics-bot (reader)")

    step(1, "intake-agent records Acme's billing preference")
    old = intake.memories.create(
        "semantic", "Acme Corp prefers monthly billing, invoiced on the 1st.",
        fact=fact("monthly"), shared=True, source="call:2026-11-03", confidence=0.95,
        provenance={"channel": "phone", "ticket": "SUP-1042"},
    )["memory"]
    note = intake.memories.create(
        "episodic", "Private: Acme's finance lead mentioned budget cuts; churn risk is elevated.",
        source="call:2026-11-03",
    )["memory"]
    for text in (
        "Acme Corp renewal is due in January; the account has 40 seats.",
        "Acme Corp asked for invoices to be sent to the shared finance mailbox.",
        "Acme Corp disputed one late fee in October; it was waived.",
    ):
        intake.memories.create("episodic", text, shared=True, source="crm-sync")
    say(f"stored {old['id']} (monthly, shared) and a private note {note['id']}")

    step(2, "billing-agent retrieves the preference")
    values, _ = current_values(billing)
    check(values == ["monthly"], f"billing-agent sees {values}")

    step(3, "intake-agent learns Acme now wants annual billing; checks for conflicts first")
    proposal = fact("annual")
    conflicts = intake.memories.detect_conflicts(fact=proposal, confidence=0.95)
    for c in conflicts["conflicts"]:
        say(f"{c['conflict_type']}: {c['explanation']} (score {c['score']}, basis {c['basis']})")

    step(4, "Persistora flags the contradiction and recommends supersession")
    first = conflicts["conflicts"][0] if conflicts["conflicts"] else {}
    check(first.get("conflict_type") == "contradiction", "contradiction detected")
    check(first.get("existing_memory_id") == old["id"], "points at the stored monthly preference")
    check(first.get("recommended_resolution") == "supersede_existing",
          "recommended resolution: supersede_existing")
    new = intake.memories.create(
        "semantic", "Acme Corp switched to annual billing starting with the January renewal.",
        fact=proposal, shared=True, source="email:2026-11-20", confidence=0.95,
        provenance={"channel": "email", "ticket": "SUP-1107"},
    )["memory"]
    say(f"stored the new preference {new['id']}")

    step(5, "only an authorized agent may approve the supersession")
    try:
        billing.memories.supersede(old["id"], new["id"])
        check(False, "billing-agent must not supersede intake-agent's memory")
    except PersistoraError as e:
        check(e.status == 403, f"billing-agent refused ({e.status} {e.code})")
    r = intake.memories.supersede(old["id"], new["id"], reason="customer confirmed by email")
    check(r["status"] == "superseded", "intake-agent (owner) approved the supersession")
    check(r["superseded"]["valid_to"] is not None, "old preference's validity ended")

    step(6, "billing-agent retrieves the current preference")
    values, _ = current_values(billing)
    check(values == ["annual"], f"billing-agent now sees {values}")

    step(7, "authorized historical query returns the old preference")
    t_old, t_new = parse_ts(old["valid_from"]), parse_ts(new["valid_from"])
    between = t_old + (t_new - t_old) / 2
    hist = billing.memories.search(entity=ENTITY, attribute=ATTRIBUTE, valid_at=between)
    vals = [h["memory"]["fact"]["value"] for h in hist["results"]]
    check(vals == ["monthly"], f"valid at {between.isoformat()}: {vals}")
    versions = [v["change_reason"] for v in billing.memories.iter_versions(old["id"])]
    check(len(versions) == 2 and versions[1].startswith("superseded by"),
          f"version history kept: {versions}")

    step(8, "an unauthorized agent cannot access private information")
    try:
        outsider.memories.get(note["id"])
        check(False, "analytics-bot must not read the private note")
    except PersistoraError as e:
        check(e.status == 404, f"analytics-bot gets {e.status} (existence not revealed)")
    ctx = outsider.compile_context(1000, "Acme churn risk budget")
    check(all(i["memory_id"] != note["id"] for i in ctx["items"]),
          "private note absent from analytics-bot's compiled context")

    step(9, "context compilation within a token budget")
    ctx = billing.compile_context(120, "Acme billing renewal invoices")
    print("    --- compiled context ---")
    for line in ctx["context"].splitlines():
        print(f"    | {line}")
    say(f"~{ctx['estimated_tokens']} of {ctx['max_tokens']} tokens ({ctx['token_estimator']}), "
        f"{len(ctx['items'])} included, {len(ctx['omitted'])} omitted")
    for o in ctx["omitted"]:
        say(f"omitted {o['memory_id']} (rank {o['rank']}): {o['reason']}")
    check(ctx["estimated_tokens"] <= 120, "within budget")
    check(all(i["memory_id"] != old["id"] for i in ctx["items"]), "superseded memory excluded")
    check(all(i["content"] in ctx["context"] for i in ctx["items"]), "no memory truncated")

    with open(STATE, "w") as f:
        json.dump({"keys": keys, "old": old["id"], "new": new["id"], "note": note["id"],
                   "between": between.isoformat()}, f)
    print(f"\nsetup complete; state in {STATE}. Restart the server, then run `verify`.")


def verify():
    with open(STATE) as f:
        st = json.load(f)
    billing = Persistora(URL, api_key=st["keys"]["billing-agent"])
    outsider = Persistora(URL, api_key=st["keys"]["analytics-bot"])
    wait_ready(billing)
    step(10, "after restart: everything persisted")
    values, _ = current_values(billing)
    check(values == ["annual"], f"current preference still {values}")
    hist = billing.memories.search(entity=ENTITY, attribute=ATTRIBUTE,
                                   valid_at=parse_ts(st["between"]))
    check([h["memory"]["id"] for h in hist["results"]] == [st["old"]],
          "historical preference still retrievable")
    g = billing.memories.relationships(st["new"])
    check(any(e["relation_type"] == "supersedes" and e["target_id"] == st["old"]
              for e in g["edges"]), "supersedes relationship persisted")
    try:
        outsider.memories.get(st["note"])
        check(False, "private note leaked after restart")
    except PersistoraError as e:
        check(e.status == 404, "private note still hidden from analytics-bot")
    print("\ndemo verified.")


if __name__ == "__main__":
    phase = sys.argv[1] if len(sys.argv) > 1 else "all"
    if phase == "setup":
        setup()
    elif phase == "verify":
        verify()
    elif phase == "all":
        setup()
        verify()
    else:
        sys.exit(__doc__)
