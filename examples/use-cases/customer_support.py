#!/usr/bin/env python3
"""Use case: a customer support AI that remembers customers correctly.

Two support agents share one Persistora tenant. The script shows, and checks:

  1. persistent customer preferences, recorded as structured facts;
  2. a second agent retrieving them in a later session;
  3. an updated preference: conflict detected, supersession by an authorized agent;
  4. a historical answer: what was true on a past date (valid time) and what the
     agents believed before the change (transaction time, ``as_of``);
  5. authorized knowledge sharing: a tenant-visible knowledge-base article is
     readable by the second agent, a private note is not (404, existence not revealed);
  6. compiled, token-bounded context for answering a new ticket.

    PERSISTORA_URL=http://127.0.0.1:8080 PERSISTORA_ADMIN_TOKEN=... \
        python3 examples/use-cases/customer_support.py

Fully offline: run the server with PERSISTORA_EMBEDDING_PROVIDER=hash (or none). No AI
service and no API key from any vendor is used. Every claim printed below is checked;
the script exits non-zero at the first mismatch.

All data is SYNTHETIC. "Lumen & Pine Home Goods" and customer C-1042 are invented.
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
CUSTOMER = "customer:C-1042"  # synthetic customer of the fictional Lumen & Pine Home Goods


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


def facts_now(db, attribute=None):
    """Current (valid now, server time) facts about the customer that `db` may read."""
    ctx = db.compile_context(1000, entity=CUSTOMER)
    return {i["fact"]["attribute"]: i["fact"]["value"] for i in ctx["items"]
            if i.get("fact") and (attribute is None or i["fact"]["attribute"] == attribute)}, ctx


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

    print("== Use case: customer support AI (synthetic data, offline)")
    tenant = op.create_tenant(f"synthetic-support-{uuid.uuid4().hex[:8]}")
    admin = Persistora(URL, api_key=tenant["api_key"])
    t1 = admin.agents.create("support-tier1", "writer")
    t2 = admin.agents.create("support-tier2", "writer")
    tier1 = Persistora(URL, api_key=t1["api_key"])
    tier2 = Persistora(URL, api_key=t2["api_key"])
    say(f"fresh tenant {tenant['tenant_id']} with support-tier1 and support-tier2 (writers)")

    now = datetime.now(timezone.utc)
    first_contact = now - timedelta(days=120)  # when the customer first stated preferences
    past_date = now - timedelta(days=60)       # a date for the historical question

    # ------------------------------------------------------------------ 1
    step(1, "support-tier1 records the customer's preferences as structured facts")
    email_pref = tier1.memories.create(
        "semantic", "Customer C-1042 prefers to be contacted by email.",
        fact={"entity": CUSTOMER, "attribute": "contact_channel", "value": "email"},
        shared=True, valid_from=first_contact, confidence=0.9, source="ticket:T-5531",
        provenance={"channel": "chat", "ticket": "T-5531"})["memory"]
    lang_pref = tier1.memories.create(
        "semantic", "Customer C-1042's preferred language is Brazilian Portuguese (pt-BR).",
        fact={"entity": CUSTOMER, "attribute": "preferred_language", "value": "pt-BR"},
        shared=True, valid_from=first_contact, confidence=0.95, source="ticket:T-5531")["memory"]
    history = tier1.memories.create(
        "episodic", "Ticket T-5531: customer C-1042 reported a damaged lamp; a replacement was shipped.",
        shared=True, source="ticket:T-5531", occurred_at=first_contact)["memory"]
    say(f"contact_channel=email  {email_pref['id']}  valid from {email_pref['valid_from']}")
    say(f"preferred_language=pt-BR  {lang_pref['id']}")
    say(f"ticket history  {history['id']}")
    check(email_pref["visibility"] == "tenant" and email_pref["version"] == 1,
          "preference stored tenant-visible, version 1")

    # ------------------------------------------------------------------ 2
    step(2, "a later session: support-tier2 (another agent) retrieves the preferences")
    prefs, _ = facts_now(tier2)
    say(f"current facts for {CUSTOMER}: {prefs}")
    check(prefs == {"contact_channel": "email", "preferred_language": "pt-BR"},
          "support-tier2 sees both preferences recorded by support-tier1")

    # ------------------------------------------------------------------ 3
    step(3, "the customer asks to be texted instead: tier2 checks for conflicts first")
    proposal = {"entity": CUSTOMER, "attribute": "contact_channel", "value": "sms"}
    conflicts = tier2.memories.detect_conflicts(fact=proposal, confidence=0.95, source="ticket:T-5602")
    for c in conflicts["conflicts"]:
        say(f"{c['conflict_type']} (heuristic score {c['score']}, basis {c['basis']}): {c['explanation']}")
    first = conflicts["conflicts"][0] if conflicts["conflicts"] else {}
    check(first.get("conflict_type") == "contradiction", "contradiction detected from structured facts")
    check(first.get("existing_memory_id") == email_pref["id"], "it points at the stored email preference")
    check(first.get("recommended_resolution") == "supersede_existing",
          "recommendation: supersede_existing (proposal is newer and at least as confident)")
    check(first.get("existing_agent_id") == t1["agent"]["id"], "the stored preference belongs to support-tier1")

    sms_pref = tier2.memories.create(
        "semantic", "Customer C-1042 now prefers to be contacted by SMS text message, not email.",
        fact=proposal, shared=True, confidence=0.95, source="ticket:T-5602",
        provenance={"channel": "phone", "ticket": "T-5602"})["memory"]
    say(f"stored the new preference {sms_pref['id']} (valid from {sms_pref['valid_from']})")

    _, ctx = facts_now(tier2)
    flagged = [c for c in ctx["conflicts"] if c["attribute"].lower() == "contact_channel"]
    check(len(flagged) == 1 and set(flagged[0]["memory_ids"]) == {email_pref["id"], sms_pref["id"]},
          "until it is resolved, compiled context flags the disagreement instead of picking a side")

    expect_error(403, lambda: tier2.memories.supersede(email_pref["id"], sms_pref["id"]),
                 "support-tier2 may read but not modify tier1's memory, so it cannot supersede it")
    r = tier1.memories.supersede(email_pref["id"], sms_pref["id"], expected_version=1,
                                 reason="customer asked for SMS on ticket T-5602")
    check(r["status"] == "superseded", "support-tier1 (the owner) approved the supersession")
    check(parse_ts(r["superseded"]["valid_to"]) == parse_ts(sms_pref["valid_from"]),
          "the email preference's validity ends exactly where the SMS preference begins")

    prefs, ctx = facts_now(tier2)
    say(f"current facts now: {prefs}")
    check(prefs.get("contact_channel") == "sms", "the current contact channel is SMS")
    check(not ctx["conflicts"], "no unresolved conflict remains")

    # ------------------------------------------------------------------ 4
    step(4, f"historical answer: how did C-1042 want to be contacted on {past_date.date()}?")
    hist = tier2.memories.search(entity=CUSTOMER, attribute="contact_channel", valid_at=past_date)
    vals = [h["memory"]["fact"]["value"] for h in hist["results"]]
    say(f"valid at {past_date.isoformat()}: {vals}")
    check(vals == ["email"], "valid-time query returns the preference that was true then")
    old_ctx = tier2.compile_context(400, entity=CUSTOMER, valid_at=past_date)
    old_vals = sorted(i["fact"]["value"] for i in old_ctx["items"] if i.get("fact"))
    check(old_vals == ["email", "pt-BR"], f"context compiled for that date holds {old_vals}")

    versions = list(tier2.memories.iter_versions(email_pref["id"]))
    for v in versions:
        say(f"v{v['version']} {v['change_kind']:<6} recorded {v['recorded_at']} "
            f"valid_to={v['memory']['valid_to']} reason={v['change_reason']!r}")
    check([v["change_kind"] for v in versions] == ["create", "update"], "history kept: create, then update")
    check(versions[1]["change_reason"].startswith(f"superseded by {sms_pref['id']}"),
          "the version history records why the preference ended")
    v1_at, v2_at = parse_ts(versions[0]["recorded_at"]), parse_ts(versions[1]["recorded_at"])
    believed_at = v1_at + (v2_at - v1_at) / 2
    before = tier2.memories.get(email_pref["id"], as_of=believed_at)
    check(before["version"] == 1 and before["valid_to"] is None,
          f"as_of {believed_at.isoformat()}: the agents then believed email was still valid")

    # ------------------------------------------------------------------ 5
    step(5, "authorized knowledge sharing: a shared KB article and a private note")
    kb = tier1.memories.create(
        "procedural",
        "Refund policy KB-12: damaged items are refunded or replaced within 30 days of delivery; "
        "refunds go back to the original payment method within 5 business days.",
        shared=True, source="kb:KB-12", metadata={"kb": "KB-12", "topic": "refunds"},
        importance=0.9)["memory"]
    note = tier1.memories.create(
        "episodic",
        "Private note: customer C-1042 mentioned a pending chargeback dispute; keep it within tier1 "
        "until the payments team reviews it.",
        source="ticket:T-5531")["memory"]
    say(f"KB article {kb['id']} (tenant)  private note {note['id']} (private)")
    check(tier2.memories.get(kb["id"])["id"] == kb["id"], "support-tier2 reads the shared KB article")
    check(tier1.memories.get(note["id"])["id"] == note["id"], "support-tier1 reads its own private note")
    expect_error(404, lambda: tier2.memories.get(note["id"]),
                 "support-tier2 cannot read the private note (404: existence not revealed)")
    found = tier2.memories.search("chargeback dispute payments team", limit=20)["results"]
    check(all(h["memory"]["id"] != note["id"] for h in found),
          "the private note never appears in support-tier2's search results")

    # ------------------------------------------------------------------ 6
    step(6, "new ticket T-5610: compile context to answer it")
    ticket = ("Ticket T-5610: customer C-1042 received a second damaged lamp and asks for a refund. "
              "Which contact channel and language should the reply use?")
    say(ticket)
    budget = 600
    ctx = tier2.compile_context(budget, "refund damaged lamp contact channel preferred language")
    print("    --- compiled context (what the support model would see) ---")
    for line in ctx["context"].splitlines():
        print(f"    | {line}")
    say(f"~{ctx['estimated_tokens']} of {budget} tokens ({ctx['token_estimator']}, approximate), "
        f"{len(ctx['items'])} included, {len(ctx['omitted'])} omitted, "
        f"{ctx['candidates_considered']} candidates")
    ids = {i["memory_id"] for i in ctx["items"]}
    check(ctx["tokens_are_approximate"] and ctx["estimated_tokens"] <= budget, "within the token budget")
    check(sms_pref["id"] in ids and kb["id"] in ids and lang_pref["id"] in ids,
          "current contact preference, language and refund policy are in context")
    check(email_pref["id"] not in ids, "the superseded email preference is not in context")
    check(note["id"] not in ids and "chargeback" not in ctx["context"],
          "tier1's private note is not in tier2's context")
    check(all(i["content"] in ctx["context"] for i in ctx["items"]), "every included memory is whole")
    check(not ctx["conflicts"], "context reports no unresolved conflicts")

    # A deterministic stand-in for the model: answer only from the compiled facts.
    facts = {i["fact"]["attribute"]: i["fact"]["value"] for i in ctx["items"] if i.get("fact")}
    reply = (f"reply via {facts.get('contact_channel')} in {facts.get('preferred_language')}; "
             f"cite refund policy KB-12")
    say(f"reply plan: {reply}")
    check(facts.get("contact_channel") == "sms" and facts.get("preferred_language") == "pt-BR",
          "the reply uses the customer's current channel and language")

    print("\ncustomer support demo: all checks passed.")


if __name__ == "__main__":
    main()
