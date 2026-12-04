#!/usr/bin/env python3
"""Use case: AI cybersecurity agents with governed incident memory.

A triage agent, a remediation agent, the tenant admin acting as incident-response lead,
and a read-only contractor agent share one tenant. The script shows, and checks:

  1. security findings stored as structured facts with evidence provenance (scanner,
     evidence hash) and linked to their evidence with `derived_from` relationships;
  2. remediation history: the remediation agent reports a finding fixed; because the
     finding belongs to the triage agent, the change is a cross-agent conflict that the
     remediation agent may NOT resolve itself (403); the IR lead (admin) approves the
     supersession; the full version history stays queryable;
  3. policy changes: the patch SLA policy is replaced; a valid-time query still answers
     "what was the SLA when the finding was opened?";
  4. controlled access to incident information: a private incident note is invisible to
     the other agents (404, absent from search and context); the read-only contractor
     can read shared findings but cannot write (403);
  5. audit: the IR lead sees who did what, and audit events never contain memory
     content (ids, actions and outcomes only);
  6. context for the next question, within a token budget, without the private note.

    PERSISTORA_URL=http://127.0.0.1:8080 PERSISTORA_ADMIN_TOKEN=... \
        python3 examples/use-cases/cybersecurity_ir.py

Fully offline (server embedding provider `hash` or `none`). Every claim printed below is
checked; the script exits non-zero at the first mismatch.

All data is SYNTHETIC: hosts, finding ids (SYNTH-…), hashes and people are invented and
do not refer to real vulnerabilities.
"""

from __future__ import annotations

import argparse
import hashlib
import os
import sys
import time
import uuid
from datetime import datetime, timedelta, timezone

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "sdk", "python"))
from persistora import Persistora, PersistoraError  # noqa: E402

URL = os.environ.get("PERSISTORA_URL", "http://127.0.0.1:8080")
ASSET = "asset:web-gw-03"
FINDING = "finding:SYNTH-2026-0042"
POLICY = "policy:patch-sla-critical"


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


def facts_now(db, entity):
    """Values of the facts about `entity` that are valid now (server time) and readable."""
    ctx = db.compile_context(1000, entity=entity)
    return sorted(str(i["fact"]["value"]) for i in ctx["items"] if i.get("fact"))


def parse_args(argv=None):
    p = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    return p.parse_args(argv)


def wait_ready(db, seconds=60):
    deadline = time.time() + seconds
    while time.time() < deadline:
        if db.ready():
            return
        time.sleep(0.5)
    print(f"FAIL: server at {URL} not ready")
    sys.exit(1)


def main(argv=None) -> None:
    parse_args(argv)
    token = os.environ.get("PERSISTORA_ADMIN_TOKEN")
    if not token:
        sys.exit("set PERSISTORA_ADMIN_TOKEN (operator token)")
    op = Persistora(URL, admin_token=token)
    wait_ready(op)

    print("== Use case: AI cybersecurity incident memory (synthetic data, offline)")
    tenant = op.create_tenant(f"synthetic-secops-{uuid.uuid4().hex[:8]}", admin_agent_name="ir-lead")
    lead = Persistora(URL, api_key=tenant["api_key"])
    lead_id = tenant["admin_agent"]["id"]
    made = {n: lead.agents.create(n, r) for n, r in
            (("triage-agent", "writer"), ("remediation-agent", "writer"), ("contractor-agent", "reader"))}
    triage = Persistora(URL, api_key=made["triage-agent"]["api_key"])
    remed = Persistora(URL, api_key=made["remediation-agent"]["api_key"])
    contractor = Persistora(URL, api_key=made["contractor-agent"]["api_key"])
    say(f"tenant {tenant['tenant_id']}: ir-lead (admin), triage-agent, remediation-agent, contractor-agent (reader)")

    now = datetime.now(timezone.utc)
    opened = now - timedelta(days=10)

    # ------------------------------------------------------------------ 1
    step(1, "triage-agent records a finding with evidence provenance")
    evidence_text = "synthscan 4.1 report: web-gw-03 TLS terminator SYNTH-2026-0042, banner synth-proxy/2.3"
    digest = hashlib.sha256(evidence_text.encode()).hexdigest()
    evidence = triage.memories.create(
        "episodic", f"Scanner evidence for {FINDING} on {ASSET}: {evidence_text}",
        shared=True, source="scanner:synthscan", occurred_at=opened,
        provenance={"scanner": "synthscan 4.1", "evidence_sha256": digest, "scan_id": "SCAN-88120"},
        metadata={"asset": "web-gw-03", "kind": "evidence"})["memory"]
    finding = triage.memories.create(
        "semantic", f"{FINDING} on {ASSET} (critical, synthetic) is OPEN.",
        fact={"entity": FINDING, "attribute": "status", "value": "open"},
        shared=True, valid_from=opened, confidence=0.9, source="scanner:synthscan",
        provenance={"evidence_memory": evidence["id"], "evidence_sha256": digest},
        metadata={"asset": "web-gw-03", "severity": "critical", "kind": "finding"})["memory"]
    triage.memories.relate(finding["id"], evidence["id"], "derived_from", reason="scanner evidence")
    graph = contractor.memories.relationships(finding["id"], depth=1)
    say(f"finding {finding['id']} derived_from evidence {evidence['id']} (sha256 {digest[:12]}…)")
    check(finding["provenance"]["evidence_sha256"] == digest, "provenance carries the evidence hash")
    targets = {e["target_id"] for e in graph["edges"] if e["relation_type"] == "derived_from"}
    check(evidence["id"] in targets, "the read-only contractor can follow the finding to its evidence")

    # ------------------------------------------------------------------ 2
    step(2, "remediation-agent reports the fix; ownership decides who may close the finding")
    proposal = {"entity": FINDING, "attribute": "status", "value": "remediated"}
    check_ = remed.memories.detect_conflicts(fact=proposal, confidence=0.95, source="change:CHG-7781")
    c0 = check_["conflicts"][0] if check_["conflicts"] else {}
    say(f"{c0.get('conflict_type')}: {c0.get('explanation')} -> {c0.get('recommended_resolution')}")
    check(c0.get("existing_memory_id") == finding["id"] and c0.get("existing_agent_id") == made["triage-agent"]["agent"]["id"],
          "the open finding belongs to triage-agent")
    fixed = remed.memories.create(
        "semantic", f"{FINDING} on {ASSET} remediated by change CHG-7781 (proxy upgraded to synth-proxy/2.4).",
        fact=proposal, shared=True, confidence=0.95, source="change:CHG-7781",
        provenance={"change": "CHG-7781", "verified_by": "rescan SCAN-88191"})["memory"]
    expect_error(403, lambda: remed.memories.supersede(finding["id"], fixed["id"]),
                 "remediation-agent may not close triage-agent's finding itself")
    ctx = lead.compile_context(600, entity=FINDING)
    check(any(c["attribute"].lower() == "status" for c in ctx["conflicts"]),
          "until a human decides, context flags open-vs-remediated instead of picking one")
    r = lead.memories.supersede(finding["id"], fixed["id"], expected_version=finding["version"],
                                reason="IR lead verified rescan SCAN-88191")
    check(r["status"] == "superseded", "the IR lead (admin) approved the closure")
    versions = list(lead.memories.iter_versions(finding["id"]))
    for v in versions:
        say(f"v{v['version']} {v['change_kind']:<6} by {v['changed_by']} reason={v['change_reason']!r}")
    check([v["change_kind"] for v in versions] == ["create", "update"] and versions[1]["changed_by"] == lead_id,
          "history: created by triage, closed by the IR lead, nothing overwritten")
    now_vals = facts_now(contractor, FINDING)
    check(now_vals == ["remediated"], "current status (valid now, server time) is remediated")
    past = contractor.memories.search(entity=FINDING, attribute="status", valid_at=opened + timedelta(days=1))
    check([h["memory"]["fact"]["value"] for h in past["results"]] == ["open"],
          "valid-time query: it was open the day after it was found")

    # ------------------------------------------------------------------ 3
    step(3, "policy change: critical patch SLA tightened from 14 to 7 days")
    old_policy = lead.memories.create(
        "procedural", "Policy SEC-PATCH-1: critical findings must be remediated within 14 days.",
        fact={"entity": POLICY, "attribute": "max_days", "value": "14"}, shared=True,
        valid_from=now - timedelta(days=200), confidence=1.0, source="policy:SEC-PATCH-1")["memory"]
    new_policy = lead.memories.create(
        "procedural", "Policy SEC-PATCH-2: critical findings must be remediated within 7 days.",
        fact={"entity": POLICY, "attribute": "max_days", "value": "7"}, shared=True,
        valid_from=now - timedelta(days=5), confidence=1.0, source="policy:SEC-PATCH-2")["memory"]
    lead.memories.supersede(old_policy["id"], new_policy["id"], reason="policy board 2026-11")
    at_open = triage.memories.search(entity=POLICY, attribute="max_days", valid_at=opened)["results"]
    today = facts_now(triage, POLICY)
    say(f"SLA when the finding was opened: {[h['memory']['fact']['value'] for h in at_open]} days; "
        f"today: {today} days")
    check([h["memory"]["fact"]["value"] for h in at_open] == ["14"], "SLA in force when opened: 14 days")
    check(today == ["7"], "SLA in force today: 7 days")

    # ------------------------------------------------------------------ 4
    step(4, "controlled access to incident information")
    note = lead.memories.create(
        "episodic", "Private IR note: suspected insider account synth-user-17; legal hold requested.",
        source="ir:INC-3310")["memory"]
    for name, db in (("triage-agent", triage), ("remediation-agent", remed), ("contractor-agent", contractor)):
        expect_error(404, lambda db=db: db.memories.get(note["id"]), f"{name} cannot read the private IR note")
    hits = contractor.memories.search("insider legal hold", limit=20)["results"]
    check(all(h["memory"]["id"] != note["id"] for h in hits), "the note never appears in others' search")
    expect_error(403, lambda: contractor.memories.create("episodic", "contractor note", shared=True),
                 "the read-only contractor cannot write")
    check(contractor.memories.get(fixed["id"])["id"] == fixed["id"], "the contractor can read shared findings")

    # ------------------------------------------------------------------ 5
    step(5, "audit trail (content-free)")
    events = []
    for _ in range(20):  # audit rows are written in the same transaction; poll briefly for the denial
        events = list(lead.iter_audit())
        if any(e["outcome"] == "denied" for e in events):
            break
        time.sleep(0.25)
    by_action = {}
    for e in events:
        by_action[e["action"]] = by_action.get(e["action"], 0) + 1
    say(f"{len(events)} events; by action: {dict(sorted(by_action.items()))}")
    check(any(e["action"] == "memory.supersede" and e["agent_id"] == lead_id for e in events),
          "the IR lead's supersession is audited under the lead's identity")
    check(any(e["outcome"] == "denied" for e in events), "refused operations are audited as denied")
    blob = repr(events)
    check("insider" not in blob and "synth-proxy" not in blob and digest not in blob,
          "audit events carry no memory content, evidence text or hashes")

    # ------------------------------------------------------------------ 6
    step(6, "context for the question: is web-gw-03 still exposed?")
    budget = 500
    ctx = triage.compile_context(budget, "web-gw-03 SYNTH-2026-0042 status remediation patch SLA")
    ids = {i["memory_id"] for i in ctx["items"]}
    say(f"~{ctx['estimated_tokens']} of {budget} tokens (approximate), {len(ctx['items'])} items")
    check(ctx["estimated_tokens"] <= budget and ctx["tokens_are_approximate"], "within the token budget")
    check(fixed["id"] in ids and finding["id"] not in ids, "current status in context, closed finding not")
    check(new_policy["id"] in ids and old_policy["id"] not in ids, "current SLA in context, old one not")
    check(note["id"] not in ids and "insider" not in ctx["context"], "the private IR note is not in context")
    check(not ctx["conflicts"], "no unresolved conflicts remain")

    print("\ncybersecurity demo: all checks passed.")


if __name__ == "__main__":
    main()
