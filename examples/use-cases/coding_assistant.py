#!/usr/bin/env python3
"""Use case: AI coding assistants with persistent project knowledge.

An architecture agent maintains decisions and conventions for a repository; two
developers' IDE assistants and a read-only review bot use them. The script shows, and
checks:

  1. project knowledge: architecture decisions (structured facts), coding conventions
     (procedural memory) and historical changes (episodic, with commit time);
  2. personal knowledge stays personal: a developer's private preference is invisible to
     the other developer's assistant (404, absent from search and context);
  3. a decision changes (ADR supersedes ADR); "what was the decision when commit X was
     written?" is still answerable with a valid-time query, and history is kept;
  4. a what-if refactor on a writable branch: the proposal is visible only in the branch
     view; authoritative memory is untouched until an explicit, token-checked merge; the
     read-only review bot can neither branch nor merge (403);
  5. context for a coding question, within a token budget, with the current decisions.

    PERSISTORA_URL=http://127.0.0.1:8080 PERSISTORA_ADMIN_TOKEN=... \
        python3 examples/use-cases/coding_assistant.py

Fully offline (server embedding provider `hash` or `none`). Every claim printed below is
checked; the script exits non-zero at the first mismatch.

All data is SYNTHETIC: the repository, people, commits and ADR numbers are invented.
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
REPO = "repo:synth-shop"
ERRORS = "convention:synth-shop/error-handling"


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


def facts_now(db, entity):
    ctx = db.compile_context(1000, entity=entity)
    return {i["fact"]["attribute"]: str(i["fact"]["value"]) for i in ctx["items"] if i.get("fact")}


def main(argv=None) -> None:
    parse_args(argv)
    token = os.environ.get("PERSISTORA_ADMIN_TOKEN")
    if not token:
        sys.exit("set PERSISTORA_ADMIN_TOKEN (operator token)")
    op = Persistora(URL, admin_token=token)
    wait_ready(op)

    print("== Use case: AI coding assistants with project memory (synthetic data, offline)")
    tenant = op.create_tenant(f"synthetic-coding-{uuid.uuid4().hex[:8]}")
    admin = Persistora(URL, api_key=tenant["api_key"])
    made = {n: admin.agents.create(n, r) for n, r in
            (("arch-agent", "writer"), ("ide-alice", "writer"), ("ide-bob", "writer"), ("review-bot", "reader"))}
    arch, alice, bob, review = (Persistora(URL, api_key=made[n]["api_key"])
                                for n in ("arch-agent", "ide-alice", "ide-bob", "review-bot"))
    say(f"tenant {tenant['tenant_id']}: arch-agent, ide-alice, ide-bob (writers), review-bot (reader)")

    now = datetime.now(timezone.utc)
    adr3_from = now - timedelta(days=300)
    adr7_from = now - timedelta(days=30)
    old_commit_at = now - timedelta(days=90)

    # ------------------------------------------------------------------ 1
    step(1, "arch-agent records decisions, conventions and change history")
    adr3 = arch.memories.create(
        "semantic", "ADR-0003: internal services talk over REST/JSON.",
        fact={"entity": REPO, "attribute": "internal_rpc", "value": "rest"}, shared=True,
        valid_from=adr3_from, confidence=1.0, source="adr:0003", metadata={"kind": "adr"})["memory"]
    orm = arch.memories.create(
        "semantic", "ADR-0005: database access uses sqlx with compile-time checked queries; no ORM.",
        fact={"entity": REPO, "attribute": "db_access", "value": "sqlx"}, shared=True,
        valid_from=adr3_from, confidence=1.0, source="adr:0005", metadata={"kind": "adr"})["memory"]
    conv = arch.memories.create(
        "procedural", "Convention: library crates define errors with thiserror; binaries use anyhow at the edge.",
        fact={"entity": ERRORS, "attribute": "library_errors", "value": "thiserror"}, shared=True,
        valid_from=adr3_from, confidence=1.0, source="CONTRIBUTING.md", metadata={"kind": "convention"})["memory"]
    commit = arch.memories.create(
        "episodic", "Commit c0ffee1 (synthetic): added the inventory service REST client with retries.",
        shared=True, occurred_at=old_commit_at, source="git:c0ffee1", metadata={"kind": "change"})["memory"]
    say(f"ADR-0003 {adr3['id']}, ADR-0005 {orm['id']}, convention {conv['id']}, commit {commit['id']}")
    check(facts_now(bob, REPO) == {"internal_rpc": "rest", "db_access": "sqlx"},
          "ide-bob sees the current architecture decisions")

    # ------------------------------------------------------------------ 2
    step(2, "personal preferences stay with their developer")
    pref = alice.memories.create(
        "semantic", "Alice prefers small commits and wants test names in given_when_then style.",
        source="ide-alice")["memory"]
    expect_error(404, lambda: bob.memories.get(pref["id"]), "ide-bob cannot read Alice's private preference")
    hits = bob.memories.search("given_when_then test names small commits", limit=20)["results"]
    check(all(h["memory"]["id"] != pref["id"] for h in hits), "and never finds it in search")
    check(alice.memories.get(pref["id"])["id"] == pref["id"], "ide-alice reads her own preference")

    # ------------------------------------------------------------------ 3
    step(3, "ADR-0007 replaces ADR-0003: internal services move to gRPC")
    proposal = {"entity": REPO, "attribute": "internal_rpc", "value": "grpc"}
    c = arch.memories.detect_conflicts(fact=proposal, valid_from=adr7_from, confidence=1.0, source="adr:0007")
    c0 = c["conflicts"][0] if c["conflicts"] else {}
    say(f"{c0.get('conflict_type')} -> {c0.get('recommended_resolution')}: {c0.get('explanation')}")
    check(c0.get("existing_memory_id") == adr3["id"], "the check finds ADR-0003")
    adr7 = arch.memories.create(
        "semantic", "ADR-0007: internal services talk over gRPC (protobuf contracts in /proto).",
        fact=proposal, shared=True, valid_from=adr7_from, confidence=1.0, source="adr:0007",
        metadata={"kind": "adr"})["memory"]
    arch.memories.supersede(adr3["id"], adr7["id"], expected_version=1, reason="ADR-0007 accepted")
    check(facts_now(bob, REPO)["internal_rpc"] == "grpc", "the current decision is gRPC")
    then = bob.memories.search(entity=REPO, attribute="internal_rpc", valid_at=old_commit_at)["results"]
    check([h["memory"]["fact"]["value"] for h in then] == ["rest"],
          "when commit c0ffee1 was written, the decision was REST (explains the REST client)")
    kinds = [v["change_kind"] for v in bob.memories.iter_versions(adr3["id"])]
    check(kinds == ["create", "update"], "ADR-0003's history is kept (create, then superseded)")

    # ------------------------------------------------------------------ 4
    step(4, "what-if: a branch proposes anyhow-everywhere before anyone adopts it")
    snap = arch.snapshots.create("before-error-refactor", visibility="tenant",
                                 filters={"memory_types": ["procedural", "semantic"]})
    branch = arch.branches.create(snap["id"], "error-refactor-proposal",
                                  description="try anyhow in library crates too")
    arch.branches.override(branch["id"], conv["id"],
                           content="Convention (proposed): all crates use anyhow; drop thiserror.",
                           fact={"entity": ERRORS, "attribute": "library_errors", "value": "anyhow"})
    in_branch = arch.branches.context(branch["id"], 600, "error handling convention", entity=ERRORS)
    check(any(i.get("fact", {}).get("value") == "anyhow" for i in in_branch["items"]),
          "the branch view shows the proposed convention")
    check(facts_now(bob, ERRORS) == {"library_errors": "thiserror"},
          "authoritative memory is unchanged: everyone else still sees thiserror")
    expect_error(403, lambda: review.branches.create(snap["id"], "bot-branch"),
                 "the read-only review bot cannot create branches")
    cmp_ = arch.branches.compare(branch["id"])
    entry = next(e for e in cmp_["entries"] if e["memory_id"] == conv["id"])
    say(f"compare: state={entry['state']} action={entry['action']}")
    check(entry["state"] == "ready" and entry.get("token"), "the change is ready to merge with a token")
    stale = [{"change_id": entry["change_id"], "token": "0" * len(entry["token"])}]
    expect_error(409, lambda: arch.branches.merge(branch["id"], stale), "a wrong merge token is refused")
    merged = arch.branches.merge(branch["id"], [{"change_id": entry["change_id"], "token": entry["token"]}],
                                 change_reason="team accepted the error-handling proposal")
    check(merged["applied"] and merged["applied"][0]["memory_id"] == conv["id"], "merge applied the change")
    check(facts_now(bob, ERRORS) == {"library_errors": "anyhow"}, "after the merge everyone sees anyhow")
    vs = list(bob.memories.iter_versions(conv["id"]))
    check([v["version"] for v in vs] == [1, 2] and vs[1]["changed_by"] == made["arch-agent"]["agent"]["id"],
          "the merge wrote a normal, attributed version (history kept)")
    snap_vals = [str(i["fact"]["value"]) for i in
                 arch.snapshots.context(snap["id"], 600, entity=ERRORS)["items"] if i.get("fact")]
    check(snap_vals == ["thiserror"], "the snapshot still answers what the convention was before")

    # ------------------------------------------------------------------ 5
    step(5, "ide-bob asks: how should I add a call from orders to inventory?")
    budget = 500
    ctx = bob.compile_context(budget, "orders service call inventory service database errors convention")
    ids = {i["memory_id"] for i in ctx["items"]}
    say(f"~{ctx['estimated_tokens']} of {budget} tokens (approximate), {len(ctx['items'])} items")
    check(ctx["estimated_tokens"] <= budget, "within the token budget")
    check(adr7["id"] in ids and orm["id"] in ids and conv["id"] in ids,
          "current RPC decision, DB access decision and error convention are in context")
    check(adr3["id"] not in ids, "the superseded ADR-0003 is not in context")
    check(pref["id"] not in ids, "Alice's private preference is not in Bob's context")
    check(not ctx["conflicts"], "no unresolved conflicts")

    print("\ncoding assistant demo: all checks passed.")


if __name__ == "__main__":
    main()
