#!/usr/bin/env python3
"""Use case: enterprise knowledge agents with department-level memory.

Pattern: one **company tenant** for knowledge everyone may read, and one **tenant per
department** for that department's memory. A department assistant holds two keys: a
writer key in its department tenant and a reader key in the company tenant. Tenant
isolation is enforced by PostgreSQL row-level security plus explicit tenant filters, so
department boundaries do not depend on metadata tags. Inside a tenant, memories are
private to one agent unless shared.

The script shows, and checks:

  1. shared company knowledge: a wiki agent publishes policies; every department
     assistant can read them but not change them (reader keys, 403);
  2. department memory: HR and Finance each keep shared department knowledge, and an
     id from one department is not even readable from the other (404 across tenants);
  3. private information inside a department: an assistant's private case note is
     invisible to the department's other assistant;
  4. historical queries: a quarter-close snapshot answers "what did Finance know at
     close?" after the numbers change; valid-time queries answer "which travel policy
     applied on a date?"; version history records who changed what;
  5. context compilation for a department assistant mixes company and department
     knowledge only from the keys it holds.

    PERSISTORA_URL=http://127.0.0.1:8080 PERSISTORA_ADMIN_TOKEN=... \
        python3 examples/use-cases/enterprise_knowledge.py

Fully offline (server embedding provider `hash` or `none`). Every claim printed below is
checked; the script exits non-zero at the first mismatch.

All data is SYNTHETIC: the company, departments, people and figures are invented.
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
TRAVEL = "policy:synthco/travel"
FORECAST = "finance:synthco/fy2026-q3"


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


def facts(ctx):
    return {i["fact"]["attribute"]: str(i["fact"]["value"]) for i in ctx["items"] if i.get("fact")}


def tenant(op, name, agents):
    t = op.create_tenant(f"synthco-{name}-{uuid.uuid4().hex[:6]}")
    admin = Persistora(URL, api_key=t["api_key"])
    keys = {n: admin.agents.create(n, role)["api_key"] for n, role in agents.items()}
    return t["tenant_id"], admin, {n: Persistora(URL, api_key=k) for n, k in keys.items()}


def main(argv=None) -> None:
    parse_args(argv)
    token = os.environ.get("PERSISTORA_ADMIN_TOKEN")
    if not token:
        sys.exit("set PERSISTORA_ADMIN_TOKEN (operator token)")
    op = Persistora(URL, admin_token=token)
    wait_ready(op)
    print("== Use case: enterprise knowledge agents (synthetic data, offline)")

    company_id, _, company = tenant(op, "company", {"wiki-agent": "writer", "hr-reader": "reader",
                                                     "finance-reader": "reader"})
    hr_id, _, hr = tenant(op, "hr", {"hr-assistant-1": "writer", "hr-assistant-2": "writer"})
    fin_id, _, fin = tenant(op, "finance", {"finance-assistant": "writer"})
    say(f"company tenant {company_id}, HR tenant {hr_id}, Finance tenant {fin_id}")

    now = datetime.now(timezone.utc)

    # ------------------------------------------------------------------ 1
    step(1, "company knowledge: the wiki agent publishes the travel policy")
    wiki = company["wiki-agent"]
    old_travel = wiki.memories.create(
        "procedural", "Travel policy TP-1: economy class for flights under 6 hours; hotel cap 180 per night.",
        fact={"entity": TRAVEL, "attribute": "hotel_cap", "value": "180"}, shared=True,
        valid_from=now - timedelta(days=400), confidence=1.0, source="wiki:TP-1")["memory"]
    new_travel = wiki.memories.create(
        "procedural", "Travel policy TP-2: economy class for flights under 6 hours; hotel cap 220 per night.",
        fact={"entity": TRAVEL, "attribute": "hotel_cap", "value": "220"}, shared=True,
        valid_from=now - timedelta(days=20), confidence=1.0, source="wiki:TP-2")["memory"]
    wiki.memories.supersede(old_travel["id"], new_travel["id"], reason="TP-2 approved")
    for name in ("hr-reader", "finance-reader"):
        check(facts(company[name].compile_context(400, entity=TRAVEL)) == {"hotel_cap": "220"},
              f"{name} reads the current company policy")
    expect_error(403, lambda: company["hr-reader"].memories.update(new_travel["id"], content="cap 999"),
                 "department readers cannot change company policy")

    # ------------------------------------------------------------------ 2
    step(2, "department memory is isolated by tenant")
    hr1, hr2 = hr["hr-assistant-1"], hr["hr-assistant-2"]
    onboarding = hr1.memories.create(
        "procedural", "HR: new hires get laptop and badge on day 1; benefits enrolment closes after 30 days.",
        shared=True, source="hr:handbook", metadata={"department": "hr"})["memory"]
    fa = fin["finance-assistant"]
    q3 = fa.memories.create(
        "semantic", "FY2026-Q3 revenue forecast (synthetic): 12.4M.",
        fact={"entity": FORECAST, "attribute": "revenue_forecast", "value": "12.4M"}, shared=True,
        valid_from=now - timedelta(days=40), confidence=0.8, source="fin:forecast-v3")["memory"]
    check(hr2.memories.get(onboarding["id"])["id"] == onboarding["id"], "HR assistants share HR knowledge")
    expect_error(404, lambda: fa.memories.get(onboarding["id"]), "Finance cannot read an HR memory id")
    expect_error(404, lambda: hr1.memories.get(q3["id"]), "HR cannot read a Finance memory id")
    check(all(h["memory"]["id"] != q3["id"] for h in hr1.memories.search("revenue forecast", limit=20)["results"]),
          "Finance numbers never appear in HR search")

    # ------------------------------------------------------------------ 3
    step(3, "private information inside a department")
    case = hr1.memories.create(
        "episodic", "Private case note: employee E-2291 (synthetic) requested medical leave; documents pending.",
        source="hr:case-5512")["memory"]
    expect_error(404, lambda: hr2.memories.get(case["id"]), "hr-assistant-2 cannot read hr-assistant-1's case note")
    ctx2 = hr2.compile_context(600, "employee medical leave documents")
    check(case["id"] not in {i["memory_id"] for i in ctx2["items"]} and "E-2291" not in ctx2["context"],
          "the case note is not in hr-assistant-2's context")

    # ------------------------------------------------------------------ 4
    step(4, "historical queries: quarter close, valid time, version history")
    close = fa.snapshots.create("fy2026-q3-close", description="numbers as known at quarter close")
    q3b = fa.memories.create(
        "semantic", "FY2026-Q3 revenue (restated, synthetic): 11.9M after a late credit note.",
        fact={"entity": FORECAST, "attribute": "revenue_forecast", "value": "11.9M"}, shared=True,
        valid_from=now - timedelta(days=2), confidence=0.95, source="fin:restatement-1")["memory"]
    fa.memories.supersede(q3["id"], q3b["id"], expected_version=1, reason="restatement 1")
    check(facts(fa.compile_context(400, entity=FORECAST)) == {"revenue_forecast": "11.9M"},
          "today Finance knows the restated 11.9M")
    at_close = facts(fa.snapshots.context(close["id"], 400, entity=FORECAST))
    check(at_close == {"revenue_forecast": "12.4M"}, "the quarter-close snapshot still answers 12.4M")
    diff = fa.snapshots.diff(close["id"])
    check(any(e["memory_id"] == q3["id"] and e["kind"] == "changed" for e in diff["entries"]),
          "the snapshot diff names what changed since close (content-free)")
    then = company["finance-reader"].memories.search(entity=TRAVEL, attribute="hotel_cap",
                                                     valid_at=now - timedelta(days=60))["results"]
    check([h["memory"]["fact"]["value"] for h in then] == ["180"], "60 days ago the hotel cap was 180")
    vs = list(fa.memories.iter_versions(q3["id"]))
    check([v["change_kind"] for v in vs] == ["create", "update"] and vs[1]["change_reason"],
          "version history records the restatement and its reason")

    # ------------------------------------------------------------------ 5
    step(5, "a Finance assistant answers with company + department context")
    budget = 500
    company_ctx = company["finance-reader"].compile_context(budget // 2, "travel hotel cap policy")
    dept_ctx = fa.compile_context(budget // 2, "Q3 revenue forecast restated")
    combined = company_ctx["estimated_tokens"] + dept_ctx["estimated_tokens"]
    say(f"company ~{company_ctx['estimated_tokens']} + finance ~{dept_ctx['estimated_tokens']} "
        f"of {budget} tokens (approximate)")
    check(combined <= budget, "combined context within the budget")
    check(new_travel["id"] in {i["memory_id"] for i in company_ctx["items"]}, "current travel policy included")
    check(q3b["id"] in {i["memory_id"] for i in dept_ctx["items"]}, "restated forecast included")
    check("E-2291" not in company_ctx["context"] + dept_ctx["context"], "no HR case data reaches Finance")

    print("\nenterprise knowledge demo: all checks passed.")


if __name__ == "__main__":
    main()
