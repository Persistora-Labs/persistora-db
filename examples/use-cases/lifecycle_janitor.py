#!/usr/bin/env python3
"""Use case: a "janitor" agent keeps working memory tidy with lifecycle policies --
deterministic, explainable, dry-run first, and never beyond its own rights.

  1. A tenant admin defines two policies (configuration only; they never act alone):
     expire stale working notes, and demote low-confidence observations.
  2. The janitor previews: every recommendation carries one reason per criterion and
     no content; it sees only memories it may read, and `can_apply` says which ones
     it may change (its own). A peer's tenant-visible note is listed but not applicable.
  3. Applying without `dry_run=False` changes nothing (default dry run).
  4. Applying for real re-checks each item: the janitor's own notes change (a new,
     audited version with the policy as the reason; history kept), the peer's note is
     refused (`forbidden`), and a note edited after the preview is skipped
     (`version_conflict`) instead of being changed on stale information.

    PERSISTORA_URL=http://127.0.0.1:8080 PERSISTORA_ADMIN_TOKEN=... \\
        python3 examples/use-cases/lifecycle_janitor.py

Fully offline. Every claim printed below is checked; the script exits non-zero at the
first mismatch. All data is SYNTHETIC: "Orbit Labs" and its tasks are invented.
"""

from __future__ import annotations

import json
import os
import sys
import uuid

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "sdk", "python"))
from persistora import Persistora  # noqa: E402

URL = os.environ.get("PERSISTORA_URL", "http://127.0.0.1:8080")


def step(n, title):
    print(f"\n[{n}] {title}")


def check(cond, msg):
    if not cond:
        print(f"FAIL: {msg}")
        sys.exit(1)
    print(f"    ok: {msg}")


def main() -> None:
    token = os.environ.get("PERSISTORA_ADMIN_TOKEN")
    if not token:
        sys.exit("set PERSISTORA_ADMIN_TOKEN")
    run = uuid.uuid4().hex[:8]

    step(1, "An admin defines lifecycle policies (configuration, never actions)")
    t = Persistora(URL, admin_token=token).create_tenant(f"orbit-labs-{run}")
    admin = Persistora(URL, api_key=t["api_key"])
    janitor = Persistora(URL, api_key=admin.agents.create(f"janitor-{run}", "writer")["api_key"])
    peer = Persistora(URL, api_key=admin.agents.create(f"planner-{run}", "writer")["api_key"])
    admin.lifecycle.create_policy(
        "expire-working-notes", "expire", {"unchanged_for_hours": 0, "memory_types": ["working"]},
        expire_after_hours=12)
    admin.lifecycle.create_policy(
        "demote-low-confidence", "lower_importance",
        {"unchanged_for_hours": 0, "memory_types": ["episodic"], "max_confidence": 0.4},
        importance_factor=0.5)
    check(len(janitor.lifecycle.policies()) == 2, "every agent of the tenant can read the policies")

    secret = f"ORB-{run} scratch: compare cache hit rates"
    note = janitor.memories.create("working", secret, ttl_seconds=7 * 24 * 3600)["memory"]
    guess = janitor.memories.create("episodic", "Build 418 may be flaky (unconfirmed).", confidence=0.3,
                                    importance=0.6)["memory"]
    stale = janitor.memories.create("episodic", "Deploy window might be Friday (rumour).", confidence=0.2,
                                    importance=0.5)["memory"]
    theirs = peer.memories.create("working", "Planner scratch: sprint capacity draft.", shared=True,
                                  ttl_seconds=7 * 24 * 3600)["memory"]

    step(2, "The janitor previews: explained, content-free, within its own read rights")
    pre = janitor.lifecycle.preview()
    recs = {r["memory_id"]: r for r in pre["recommendations"]}
    check(set(recs) == {note["id"], guess["id"], stale["id"], theirs["id"]},
          "four recommendations: its three notes and the planner's shared scratch note")
    check(recs[theirs["id"]]["can_apply"] is False and recs[note["id"]]["can_apply"] is True,
          "can_apply is true only for memories the janitor may modify")
    check(any("confidence 0.3 <= 0.4" in s for s in recs[guess["id"]]["reasons"]),
          "each recommendation explains the values it compared")
    check(secret not in json.dumps(pre) and "Build 418" not in json.dumps(pre), "no content in the preview")
    check(pre["applied"] is False, "preview never applies")
    for r in pre["recommendations"]:
        print(f"    - {r['policy_name']}: {r['memory_id'][:8]}… -> {r['change']['action']}; "
              + "; ".join(r["reasons"]))

    step(3, "Apply without dry_run=False: a dry run, nothing changes")
    items = [{"policy_id": r["policy_id"], "memory_id": r["memory_id"], "expected_version": r["memory_version"]}
             for r in pre["recommendations"]]
    dry = janitor.lifecycle.apply(items)
    check(dry["dry_run"] and dry["applied"] == 0, "dry run reported, nothing applied")
    check(janitor.memories.get(guess["id"])["version"] == 1, "memory untouched")

    step(4, "Apply for real: re-checked per item under the janitor's rights")
    janitor.memories.update(stale["id"], content="Deploy window confirmed: Friday 10:00 UTC.", confidence=0.95)
    done = janitor.lifecycle.apply(items, dry_run=False)
    outcome = {r["memory_id"]: r["outcome"] for r in done["results"]}
    check(outcome[note["id"]] == "applied" and outcome[guess["id"]] == "applied", "its own notes changed")
    check(outcome[theirs["id"]] == "forbidden", "the planner's note is refused (not the janitor's to change)")
    check(outcome[stale["id"]] == "version_conflict", "a note edited after the preview is not changed")
    g = janitor.memories.get(guess["id"])
    check((g["version"], g["importance"]) == (2, 0.3), "demoted: importance 0.6 -> 0.3 in version 2")
    n = janitor.memories.get(note["id"])
    check(n["version"] == 2 and n["expires_at"] < note["expires_at"], "working note now expires sooner")
    versions = janitor.memories.versions(guess["id"])["versions"]
    check(versions[-1]["change_reason"].startswith("lifecycle policy demote-low-confidence"),
          "the new version names the policy; version 1 is kept")
    check(peer.memories.get(theirs["id"])["version"] == 1, "the planner's note is unchanged")

    print("\nlifecycle janitor demo: all checks passed")


if __name__ == "__main__":
    main()
