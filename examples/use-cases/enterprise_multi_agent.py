#!/usr/bin/env python3
"""Use case: a multi-agent enterprise assistant with governance and audit.

A tenant admin runs several assistants, each with its own identity, API key and role.
The script shows, and checks:

  1. independent agent identities (writer and reader roles) created by the admin;
  2. shared (tenant-visible) versus private memory, and what a reader may not do;
  3. governance: disabling an agent and revoking an API key take effect on the next
     request (401), while a rotated key keeps working; the admin cannot lock itself out;
  4. temporal correctness: a policy value that changed is answered per date (valid_at);
  5. auditability: the admin reads /v1/audit (content-free events, including the
     denied write); a non-admin sees only its own events;
  6. persistence: everything above still holds after a server restart.

    # one go, no restart:
    PERSISTORA_URL=http://127.0.0.1:8080 PERSISTORA_ADMIN_TOKEN=... \
        python3 examples/use-cases/enterprise_multi_agent.py
    # with a restart in between (what CI does):
    python3 examples/use-cases/enterprise_multi_agent.py --phase write
    #   ... restart the Persistora server ...
    python3 examples/use-cases/enterprise_multi_agent.py --phase verify

The write phase keeps agent keys and ids in a state file (``--state``, default
$PERSISTORA_ENTERPRISE_DEMO_STATE or ./.persistora-enterprise-demo.json, mode 600). It
holds API keys of the demo tenant: delete it afterwards.

Fully offline: run the server with PERSISTORA_EMBEDDING_PROVIDER=hash (or none). Every
claim printed below is checked; the script exits non-zero at the first mismatch.

All data is SYNTHETIC: "Halvorsen Maritime Logistics" and its policies are invented.
"""

from __future__ import annotations

import argparse
import json
import os
import sys
import time
import uuid
from datetime import datetime, timedelta, timezone

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "sdk", "python"))
from persistora import Persistora, PersistoraError  # noqa: E402

URL = os.environ.get("PERSISTORA_URL", "http://127.0.0.1:8080")
DEFAULT_STATE = os.environ.get("PERSISTORA_ENTERPRISE_DEMO_STATE", ".persistora-enterprise-demo.json")
POLICY = "policy:halvorsen/travel"  # synthetic organisation

TRAVEL_POLICY = ("Travel policy TP-7 (Halvorsen Maritime Logistics, synthetic): book economy for "
                 "flights under 6 hours; hotels need manager approval above the city cap.")
HR_PRIVATE = ("Private HR note: employee E-311 asked for a confidential relocation review; "
              "do not share outside the HR assistant.")
PER_DIEM_OLD = "Per-diem allowance for domestic travel is 150 EUR per day."
PER_DIEM_NEW = "Per-diem allowance for domestic travel is 175 EUR per day (raised by the finance committee)."
CONTRACTOR_NOTE = "Vendor onboarding checklist drafted by the contractor assistant: tax form, bank letter, NDA."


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


def per_diem_at(db, when):
    """Per-diem values valid at `when` (valid time), as seen by `db`."""
    r = db.memories.search(entity=POLICY, attribute="per_diem_domestic", valid_at=when)
    return [h["memory"]["fact"]["value"] for h in r["results"]]


def per_diem_now(db):
    ctx = db.compile_context(500, entity=POLICY)
    return [i["fact"]["value"] for i in ctx["items"]
            if i.get("fact") and i["fact"]["attribute"] == "per_diem_domestic"]


def save_state(path, state):
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, "w", encoding="utf-8") as f:
        json.dump(state, f, indent=2)


def write_phase(state_path):
    token = os.environ.get("PERSISTORA_ADMIN_TOKEN")
    if not token:
        sys.exit("PERSISTORA_ADMIN_TOKEN is required for the write phase")
    op = Persistora(URL, admin_token=token)
    wait_ready(op)
    print("== Use case: multi-agent enterprise assistant (synthetic data, offline)")

    # ------------------------------------------------------------------ 1
    step(1, "the tenant admin creates assistants with independent identities and roles")
    tenant = op.create_tenant(f"synthetic-enterprise-{uuid.uuid4().hex[:8]}", admin_agent_name="it-admin")
    admin_key = tenant["api_key"]
    admin = Persistora(URL, api_key=admin_key)
    roles = {"hr-assistant": "writer", "finance-assistant": "writer", "exec-briefing-bot": "reader",
             "contractor-assistant": "writer", "legacy-integration": "writer"}
    agents, keys = {}, {}
    for name, role in roles.items():
        out = admin.agents.create(name, role)
        agents[name], keys[name] = out["agent"]["id"], out["api_key"]
        say(f"{name:<22} role={role:<6} id={out['agent']['id']} key prefix {out['api_key'][:12]}...")
    c = {n: Persistora(URL, api_key=k) for n, k in keys.items()}
    for name in roles:
        me = c[name].agents.me()
        check(me["id"] == agents[name] and me["role"] == roles[name],
              f"{name} authenticates as itself with role {me['role']}")
    check(len(set(keys.values())) == len(keys), "every assistant has its own API key")
    listed = {a["id"] for a in admin.agents.iter_all()}
    check(set(agents.values()) <= listed, "the admin lists all assistants of the tenant")

    # ------------------------------------------------------------------ 2
    step(2, "shared versus private memory")
    policy = c["hr-assistant"].memories.create("semantic", TRAVEL_POLICY, shared=True,
                                               source="policy:TP-7")["memory"]
    hr_note = c["hr-assistant"].memories.create("episodic", HR_PRIVATE, source="hr:case-311")["memory"]
    say(f"hr-assistant: shared policy {policy['id']}, private note {hr_note['id']}")
    for name in ("finance-assistant", "exec-briefing-bot"):
        check(c[name].memories.get(policy["id"])["content"] == TRAVEL_POLICY,
              f"{name} reads the shared travel policy")
        expect_error(404, lambda n=name: c[n].memories.get(hr_note["id"]),
                     f"{name} cannot read the HR assistant's private note (404)")
    check(admin.memories.get(hr_note["id"])["id"] == hr_note["id"], "the tenant admin can read it")
    expect_error(403, lambda: c["exec-briefing-bot"].memories.create("semantic", "Reader tries to write."),
                 "the reader-role briefing bot cannot write memories")
    expect_error(403, lambda: c["finance-assistant"].memories.update(policy["id"], content="Fly business."),
                 "finance-assistant can read but not modify hr-assistant's policy")

    # ------------------------------------------------------------------ 3
    step(3, "governance: disable an agent, rotate and revoke keys")
    contractor_note = c["contractor-assistant"].memories.create(
        "procedural", CONTRACTOR_NOTE, shared=True, source="vendor-onboarding")["memory"]
    check(c["contractor-assistant"].agents.me()["disabled"] is False, "contractor-assistant works before")
    disabled = admin.agents.disable(agents["contractor-assistant"])
    check(disabled["disabled"] is True, "the admin disabled contractor-assistant")
    expect_error(401, lambda: c["contractor-assistant"].agents.me(),
                 "contractor-assistant's next request is rejected")
    expect_error(401, lambda: c["contractor-assistant"].memories.create("episodic", "after disable"),
                 "contractor-assistant can no longer write")
    check(c["finance-assistant"].memories.get(contractor_note["id"])["id"] == contractor_note["id"],
          "its shared work stays readable to others (disabling removes access, not data)")

    old_key = keys["legacy-integration"]
    rotated = admin.agents.rotate_key(agents["legacy-integration"], revoke_existing=False)
    new_key = rotated["api_key"]
    check(rotated["revoked_keys"] == 0 and new_key != old_key,
          "zero-downtime rollover: a second key was issued without revoking the first")
    check(Persistora(URL, api_key=old_key).agents.me()["id"] == agents["legacy-integration"]
          and Persistora(URL, api_key=new_key).agents.me()["id"] == agents["legacy-integration"],
          "both keys authenticate as legacy-integration during the rollover")
    key_meta = admin.agents.keys(agents["legacy-integration"])
    old_meta = [k for k in key_meta if k["key_prefix"] == old_key[:12]]
    check(len(old_meta) == 1 and all("api_key" not in k for k in key_meta),
          f"key metadata lists {len(key_meta)} keys by prefix only, never the key material")
    revoked = admin.agents.revoke_key(agents["legacy-integration"], old_meta[0]["id"])
    check(revoked["revoked_at"] is not None, f"the admin revoked the old key {revoked['key_prefix']}...")
    expect_error(401, lambda: Persistora(URL, api_key=old_key).agents.me(), "the revoked key is rejected")
    check(Persistora(URL, api_key=new_key).agents.me()["id"] == agents["legacy-integration"],
          "the rotated key keeps working")
    keys["legacy-integration-new"] = new_key

    admin_id = tenant["admin_agent"]["id"]
    e = expect_error(409, lambda: admin.agents.disable(admin_id),
                     "the admin cannot disable itself (the tenant always keeps a usable admin)")
    check(e.code == "self_lockout", f"error code {e.code}")

    # ------------------------------------------------------------------ 4
    step(4, "temporal correctness: the per-diem policy changed")
    now = datetime.now(timezone.utc)
    fin = c["finance-assistant"]
    old_pd = fin.memories.create(
        "semantic", PER_DIEM_OLD, shared=True, valid_from=now - timedelta(days=200), source="finance:FC-12",
        fact={"entity": POLICY, "attribute": "per_diem_domestic", "value": "150 EUR"})["memory"]
    proposal = {"entity": POLICY, "attribute": "per_diem_domestic", "value": "175 EUR"}
    effective = now - timedelta(days=30)
    conflicts = fin.memories.detect_conflicts(fact=proposal, valid_from=effective)["conflicts"]
    check(bool(conflicts) and conflicts[0]["existing_memory_id"] == old_pd["id"]
          and conflicts[0]["recommended_resolution"] == "supersede_existing",
          "the new value contradicts the stored one; recommendation: supersede_existing")
    new_pd = fin.memories.create("semantic", PER_DIEM_NEW, shared=True, valid_from=effective,
                                 source="finance:FC-19", fact=proposal)["memory"]
    fin.memories.supersede(old_pd["id"], new_pd["id"], reason="finance committee decision FC-19")
    t_before, t_after = now - timedelta(days=100), now - timedelta(days=10)
    say(f"old value valid from {old_pd['valid_from']}, new value valid from {new_pd['valid_from']}")
    check(per_diem_at(c["exec-briefing-bot"], t_before) == ["150 EUR"],
          f"valid at {t_before.date()}: 150 EUR")
    check(per_diem_at(c["exec-briefing-bot"], t_after) == ["175 EUR"], f"valid at {t_after.date()}: 175 EUR")
    check(per_diem_now(c["exec-briefing-bot"]) == ["175 EUR"], "valid now: 175 EUR, with no conflict reported")

    # ------------------------------------------------------------------ 5
    step(5, "auditability: content-free audit events")
    reader_id = agents["exec-briefing-bot"]
    denied = []
    for _ in range(40):  # denial events are written asynchronously; give them a moment
        denied = admin.audit(action="memory.create", outcome="denied", actor=reader_id)["events"]
        if denied:
            break
        time.sleep(0.25)
    check(len(denied) >= 1, "the reader's refused write is recorded as a denied memory.create event")
    events = list(admin.iter_audit())
    actions = {}
    for ev in events:
        actions[ev["action"]] = actions.get(ev["action"], 0) + 1
    say(f"{len(events)} events in the tenant; by action: {dict(sorted(actions.items()))}")
    for ev in [e for e in events if e["action"].startswith("agent.")][:6]:
        say(f"#{ev['id']} {ev['action']:<18} {ev['outcome']:<7} resource={ev['resource_id']} "
            f"details={json.dumps(ev['details'], sort_keys=True)}")
    for needed in ("agent.create", "agent.disable", "agent.key.rotate", "agent.key.revoke",
                   "memory.create", "memory.supersede"):
        check(actions.get(needed, 0) >= 1, f"audit contains {needed}")
    dump = json.dumps(events)
    secrets = [TRAVEL_POLICY, HR_PRIVATE, PER_DIEM_OLD, PER_DIEM_NEW, CONTRACTOR_NOTE,
               admin_key, *keys.values()]
    check(all(s not in dump for s in secrets),
          "no event contains memory content or API keys (ids, counts and outcome codes only)")
    disable_ev = admin.audit(action="agent.disable", resource_id=agents["contractor-assistant"])["events"]
    check(len(disable_ev) == 1 and disable_ev[0]["agent_id"] == admin_id,
          "the disable event names the admin who did it and the agent it affected")
    own = c["finance-assistant"].audit(limit=100)
    check(own["scope"] == "own_agent" and own["events"]
          and all(ev["agent_id"] == agents["finance-assistant"] for ev in own["events"]),
          f"finance-assistant sees only its own {len(own['events'])} events")
    wider = c["finance-assistant"].audit(actor=admin_id)
    check(not wider["events"], "the actor filter cannot widen a non-admin's view")

    save_state(state_path, {
        "admin_key": admin_key, "admin_id": admin_id, "keys": keys, "agents": agents,
        "policy": policy["id"], "hr_note": hr_note["id"], "contractor_note": contractor_note["id"],
        "old_pd": old_pd["id"], "new_pd": new_pd["id"],
        "t_before": t_before.isoformat(), "t_after": t_after.isoformat(),
        "audit_events": len(events),
    })
    print(f"\nwrite phase complete; state in {state_path} (contains API keys: delete it afterwards).")


def verify_phase(state_path):
    with open(state_path, encoding="utf-8") as f:
        st = json.load(f)
    admin = Persistora(URL, api_key=st["admin_key"])
    wait_ready(admin)
    c = {n: Persistora(URL, api_key=k) for n, k in st["keys"].items()}
    agents = st["agents"]

    step(6, "after a server restart: identities, permissions, history and audit persisted")
    check(c["finance-assistant"].agents.me()["id"] == agents["finance-assistant"],
          "finance-assistant still authenticates with its key")
    check(c["finance-assistant"].memories.get(st["policy"])["content"] == TRAVEL_POLICY,
          "the shared travel policy is still readable by another assistant")
    expect_error(404, lambda: c["finance-assistant"].memories.get(st["hr_note"]),
                 "the HR private note is still hidden from finance-assistant")
    check(c["hr-assistant"].memories.get(st["hr_note"])["content"] == HR_PRIVATE,
          "and still readable by its owner")
    expect_error(403, lambda: c["exec-briefing-bot"].memories.create("semantic", "Reader tries again."),
                 "the reader role is still read-only")
    expect_error(401, lambda: c["contractor-assistant"].agents.me(), "the disabled agent stays disabled")
    expect_error(401, lambda: c["legacy-integration"].agents.me(), "the revoked key stays revoked")
    check(c["legacy-integration-new"].agents.me()["id"] == agents["legacy-integration"],
          "the rotated key still works")
    check(admin.agents.get(agents["contractor-assistant"])["disabled"] is True,
          "the admin still sees contractor-assistant as disabled")

    reader = c["exec-briefing-bot"]
    check(per_diem_at(reader, parse_ts(st["t_before"])) == ["150 EUR"], "historical per-diem still 150 EUR")
    check(per_diem_at(reader, parse_ts(st["t_after"])) == ["175 EUR"], "later per-diem still 175 EUR")
    check(per_diem_now(reader) == ["175 EUR"], "current per-diem still 175 EUR")
    hist = list(reader.memories.iter_versions(st["old_pd"]))
    check([v["change_kind"] for v in hist] == ["create", "update"]
          and hist[1]["change_reason"].startswith(f"superseded by {st['new_pd']}"),
          "the old per-diem's version history survived")
    graph = reader.memories.relationships(st["new_pd"], types=["supersedes"])
    check(any(e["target_id"] == st["old_pd"] for e in graph["edges"]), "the supersedes edge survived")

    events = list(admin.iter_audit())
    check(len(events) >= st["audit_events"],
          f"audit log kept all {st['audit_events']} pre-restart events ({len(events)} now)")
    check(len(admin.audit(action="agent.disable", resource_id=agents["contractor-assistant"])["events"]) == 1,
          "the disable event is still in the audit log")
    print("\nmulti-agent enterprise demo verified after restart: all checks passed.")


def parse_args(argv=None):
    p = argparse.ArgumentParser(description=__doc__.split("\n\n")[0],
                                formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--phase", choices=("write", "verify", "all"), default="all",
                   help="write: steps 1-5 and save state; verify: step 6 (run after a server "
                        "restart); all: both without a restart (default)")
    p.add_argument("--state", default=DEFAULT_STATE,
                   help="state file shared by the phases (holds API keys; default %(default)s)")
    return p.parse_args(argv)


def main(argv=None):
    args = parse_args(argv)
    if args.phase in ("write", "all"):
        write_phase(args.state)
    if args.phase in ("verify", "all"):
        verify_phase(args.state)


if __name__ == "__main__":
    main()
