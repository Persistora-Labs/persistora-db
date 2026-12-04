#!/usr/bin/env python3
"""Cognivex agent platform: five agents share one governed memory.

    COGNIVEX_URL=http://127.0.0.1:8080 COGNIVEX_ADMIN_TOKEN=... \
        python3 examples/cognivex-agent-platform/agent_platform.py [--report report.json]

Five agents, each with its own API key, role and audit trail, handle one customer
escalation (all data SYNTHETIC; see data/):

  intake      writer  ingests CRM records in one atomic batch and a support-call
                      transcript split into turn segments
  researcher  writer  reads segment-level context, extracts facts with rules, checks
                      each against stored memory, and stores what is new, citing the
                      transcript (derived_from); it never overwrites another agent
  planner     writer  freezes what it planned from in a snapshot, plans, and later
                      replays the snapshot and diffs it against live memory; tries a
                      what-if in a branch of the snapshot and merges it only after an
                      explicit, token-checked comparison
  steward     admin   reviews conflicts and duplicates and decides explicitly:
                      supersedes, links duplicates, previews lifecycle (dry run only)
  auditor     reader  follows the content-free change feed, reports with the read-only
                      SQL subset, and is refused every write

Deterministic and offline: every decision is a rule in brains.py (unit-tested in
test_brains.py), no external AI service is called, and the server can run with
COGNIVEX_EMBEDDING_PROVIDER=hash or none. The final report contains no ids or
timestamps and must equal EXPECTED; any mismatch exits non-zero.
"""

from __future__ import annotations

import argparse
import json
import os
import sys
import time
import uuid
from datetime import datetime, timedelta, timezone

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "sdk", "python"))
sys.path.insert(0, HERE)
from cognivex import Cognivex, CognivexError  # noqa: E402

import brains  # noqa: E402

URL = os.environ.get("COGNIVEX_URL", "http://127.0.0.1:8080")

EXPECTED = {
    "intake": {"batch_created": 3, "transcript_segmented": True},
    "researcher": {
        "segment_context_cites_transcript": True,
        "outcomes": {"data_region": "review", "plan_tier": "duplicate", "renewal_owner": "stored"},
        "derived_from_links": 2,
    },
    "planner": {
        "snapshot_captured": 5,
        "baseline_plan": ["HOLD: conflicting statements about data_region; request steward review"],
        "replay_matches_baseline": True,
        "diff_shows_resolved_fact_changed": True,
        "live_plan": [
            "route tickets to the EU support queue (data_region=eu-central-1)",
            "assign a named technical account manager (plan_tier=enterprise)",
            "send the renewal brief to Dana Whitfield",
        ],
        "branch_change_private": True,
        "branch_compare": [["add", "create", "ready"]],
        "branch_merged": 1,
        "branch_merge_live": True,
    },
    "steward": {
        "duplicate_groups": 1,
        "duplicate_links_applied": 1,
        "duplicate_groups_after": 0,
        "conflicts_resolved_by_supersede": 1,
        "lifecycle_recommendations": 1,
        "lifecycle_applied": 0,
        "audit_has_no_content": True,
    },
    "auditor": {
        "current_data_region": ["eu-central-1"],
        "region_history_versions": 2,
        "sees_relation_events": True,
        "sees_private_note_event": False,
        "write_status": 403,
        "private_note_status": 404,
        "snapshot_readable": 5,
        "snapshot_captured_count_hidden": True,
    },
}


def log(agent: str, msg: str) -> None:
    print(f"[{agent:<10}] {msg}")


def status_of(fn) -> int:
    try:
        fn()
    except CognivexError as e:
        return e.status or 0
    return 200


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--report", help="also write the outcome report (JSON) to this file")
    args = ap.parse_args()
    token = os.environ.get("COGNIVEX_ADMIN_TOKEN")
    if not token:
        sys.exit("set COGNIVEX_ADMIN_TOKEN (operator token, used once to create a demo tenant)")

    with open(os.path.join(HERE, "data", "crm.json"), encoding="utf-8") as f:
        crm = json.load(f)
    with open(os.path.join(HERE, "data", "transcript.txt"), encoding="utf-8") as f:
        transcript = f.read()
    ent = crm["entity"]
    crm_date = datetime.now(timezone.utc).replace(microsecond=0) - timedelta(days=30)
    report: dict = {k: {} for k in EXPECTED}

    # --- identities: one tenant, five agents, least privilege ----------------------------
    run = uuid.uuid4().hex[:8]
    tenant = Cognivex(URL, admin_token=token).create_tenant(f"agent-platform-{run}", "steward")
    steward = Cognivex(URL, api_key=tenant["api_key"])
    keys = {n: steward.agents.create(f"{n}-{run}", role)["api_key"]
            for n, role in (("intake", "writer"), ("researcher", "writer"),
                            ("planner", "writer"), ("auditor", "reader"))}
    intake, researcher, planner, auditor = (Cognivex(URL, api_key=keys[n])
                                            for n in ("intake", "researcher", "planner", "auditor"))
    log("steward", f"tenant ready; agents: {', '.join(sorted(keys))} (one key each)")
    policy = steward.lifecycle.create_policy(
        "expire-scratch-notes", "expire", {"unchanged_for_hours": 0, "memory_types": ["working"]},
        expire_after_hours=12)

    # --- 1. intake ------------------------------------------------------------------------
    batch = intake.memories.create_batch([
        {"memory_type": "semantic", "content": r["content"], "source": r["source"],
         "visibility": "tenant", "confidence": 0.9, "valid_from": crm_date.isoformat(),
         "fact": {"entity": ent, "attribute": r["attribute"], "value": r["value"]},
         "deduplicate": False}
        for r in crm["records"]])
    if not batch["committed"]:
        sys.exit(f"batch rejected: {batch}")
    crm_ids = {(crm["records"][res["index"]]["attribute"], crm["records"][res["index"]]["source"]): res["id"]
               for res in batch["results"]}
    call = intake.memories.create("episodic", transcript, source="support-call", shared=True,
                                  occurred_at=crm_date + timedelta(days=20),
                                  segmentation={"strategy": "turn", "max_tokens": 32})["memory"]
    segs = intake.memories.segments(call["id"])["segments"]
    report["intake"] = {"batch_created": batch["created"],
                        "transcript_segmented": len(segs) >= 2
                        and any("eu-central-1" in s["content"] for s in segs)}
    log("intake", f"batch: {batch['created']} CRM records (atomic); transcript in {len(segs)} turn segments")

    # --- 2. researcher --------------------------------------------------------------------
    me = researcher.agents.me()["id"]
    ctx = researcher.compile_context(400, "data residency region", memory_types=["episodic"],
                                     granularity="segment")
    cites = any(i["memory_id"] == call["id"] and i.get("excerpt") for i in ctx["items"]) \
        and "eu-central-1" in ctx["context"]
    outcomes, links = {}, 0
    source_text = researcher.memories.get(call["id"])["content"]
    for fact in brains.extract_facts(source_text):
        proposed = {"entity": ent, "attribute": fact.attribute, "value": fact.value}
        valid_from = crm_date + timedelta(days=fact.valid_from_offset_days)
        check = researcher.memories.detect_conflicts(fact=proposed, valid_from=valid_from,
                                                     confidence=fact.confidence, source="support-call")
        decision = brains.decide_write(check["conflicts"], me)
        outcomes[fact.attribute] = decision["outcome"]
        if decision["action"] == "skip":
            log("researcher", f"{fact.attribute}={fact.value}: already known, skipped")
            continue
        new = researcher.memories.create(
            "semantic", f"From the support call: {fact.evidence}", fact=proposed, shared=True,
            valid_from=valid_from, confidence=fact.confidence, source="support-call",
            deduplicate=False)["memory"]
        researcher.memories.relate(new["id"], call["id"], "derived_from", reason="extracted by rule")
        links += 1
        for s in decision["supersede"]:
            researcher.memories.supersede(s["id"], new["id"], expected_version=s["expected_version"],
                                          reason="newer statement from the customer")
        log("researcher", f"{fact.attribute}={fact.value}: {decision['outcome']}"
            + (" (another agent's memory: left for the steward)" if decision["outcome"] == "review" else ""))
    report["researcher"] = {"segment_context_cites_transcript": cites, "outcomes": outcomes,
                            "derived_from_links": links}

    # --- 3. planner: freeze, plan --------------------------------------------------------
    snap = planner.snapshots.create("escalation-baseline", visibility="tenant",
                                    description="what the plan was based on", filters={"entity": ent})
    baseline = brains.make_plan(planner.snapshots.context(snap["id"], 800, "support plan", entity=ent))
    note = planner.memories.create("working", "scratch: plan draft for Tessellate escalation",
                                   ttl_seconds=7 * 24 * 3600)["memory"]
    for line in baseline:
        log("planner", f"plan (from snapshot): {line}")

    # --- 4. steward: explicit decisions --------------------------------------------------
    cons = steward.memories.consolidation(entity=ent)
    applied = 0
    for g in cons["groups"]:
        for p in g["proposals"]:
            if p["can_apply"]:
                steward.memories.relate(p["source_id"], p["target_id"], "duplicate_of",
                                        reason="steward: same fact from CRM and billing")
                applied += 1
    after = steward.memories.consolidation(entity=ent)
    log("steward", f"duplicates: {len(cons['groups'])} group(s), linked {applied}; remaining {len(after['groups'])}")

    resolved = 0
    for c in context_conflicts(steward, ent):
        stored = [steward.memories.get(m) for m in c["memory_ids"]]
        newest = max(stored, key=lambda m: (m["valid_from"], m["id"]))
        check = steward.memories.detect_conflicts(memory_id=newest["id"])
        for x in check["conflicts"]:
            if x["recommended_resolution"] == "supersede_existing":
                steward.memories.supersede(x["existing_memory_id"], newest["id"],
                                           expected_version=x["existing_version"],
                                           reason="steward review: newer customer statement")
                resolved += 1
                log("steward", f"approved: {c['attribute']} superseded by the newer statement")

    preview = steward.lifecycle.preview(policy_ids=[policy["id"]])
    items = brains.pick_lifecycle_items(preview, "expire-scratch-notes")
    dry = steward.lifecycle.apply(items)  # dry run: nothing changes without dry_run=False
    log("steward", f"lifecycle: {len(preview['recommendations'])} recommendation(s), dry run applied "
        f"{dry['applied']}; left for a human to approve")
    audit = list(steward.iter_audit(page_size=100))
    audit_text = json.dumps(audit)
    report["steward"] = {
        "duplicate_groups": len(cons["groups"]), "duplicate_links_applied": applied,
        "duplicate_groups_after": len(after["groups"]), "conflicts_resolved_by_supersede": resolved,
        "lifecycle_recommendations": len(preview["recommendations"]),
        "lifecycle_applied": dry["applied"] if dry["dry_run"] else -1,
        "audit_has_no_content": "eu-central-1" not in audit_text and "Dana" not in audit_text
        and {"snapshot.create", "memory.supersede", "memory.relate", "lifecycle.apply"}
        <= {e["action"] for e in audit},
    }

    # --- 5. planner: replay and re-plan ---------------------------------------------------
    replay = brains.make_plan(planner.snapshots.context(snap["id"], 800, "support plan", entity=ent))
    diff = planner.snapshots.diff(snap["id"])
    region_crm = crm_ids[("data_region", "crm")]
    live = brains.make_plan(planner.compile_context(800, "support plan", entity=ent))
    log("planner", f"snapshot diff: {brains.summarize_diff(diff['entries'])}")
    for line in live:
        log("planner", f"plan (live): {line}")
    report["planner"] = {
        "snapshot_captured": snap["captured_count"], "baseline_plan": baseline,
        "replay_matches_baseline": replay == baseline,
        "diff_shows_resolved_fact_changed": any(e["memory_id"] == region_crm and e["kind"] == "changed"
                                                for e in diff["entries"]),
        "live_plan": live,
    }

    # What-if in a branch of the snapshot: private until an explicit, token-checked merge.
    note_text = f"Escalation drill for {ent}: page the EU on-call rota before the account team"
    br = planner.branches.create(snap["id"], "what-if-escalation", description="trial escalation path")
    planner.branches.add(br["id"], "procedural", note_text)
    def has_note(res: dict) -> bool:
        return any(h["memory"]["content"] == note_text for h in res["results"])
    private = (has_note(planner.branches.search(br["id"], "escalation drill on-call rota"))
               and not has_note(planner.memories.search("escalation drill on-call rota")))
    cmp = planner.branches.compare(br["id"])
    approved = [{"change_id": e["change_id"], "token": e["token"]}
                for e in cmp["entries"] if e["state"] == "ready" and e["token"]]
    merged = planner.branches.merge(br["id"], approved, change_reason="escalation drill approved")
    planner.branches.delete(br["id"])
    log("planner", f"branch: {len(cmp['entries'])} change(s) compared, {len(merged['applied'])} merged")
    report["planner"].update({
        "branch_change_private": private,
        "branch_compare": [[e["kind"], e["action"], e["state"]] for e in cmp["entries"]],
        "branch_merged": len(merged["applied"]),
        "branch_merge_live": has_note(planner.memories.search("escalation drill on-call rota")),
    })

    # --- 6. auditor -----------------------------------------------------------------------
    rows = auditor.query_objects(
        "SELECT attribute, value FROM memories WHERE entity = $1 "
        "AND (valid_to IS NULL OR valid_to > NOW()) ORDER BY attribute, value", [ent])
    hist = auditor.query_objects(
        "SELECT version, value, valid_to FROM memory_versions WHERE memory_id = $1 ORDER BY version",
        [region_crm])
    events = feed_until(auditor, lambda ev: sum(e["event_type"] == "relation.created" for e in ev) >= 3)
    snap_seen = auditor.snapshots.get(snap["id"])
    report["auditor"] = {
        "current_data_region": [r["value"] for r in rows if r["attribute"] == "data_region"],
        "region_history_versions": len(hist),
        "sees_relation_events": sum(e["event_type"] == "relation.created" for e in events) >= 3,
        "sees_private_note_event": any(e["memory_id"] == note["id"] for e in events),
        "write_status": status_of(lambda: auditor.memories.create("semantic", "auditor write attempt")),
        "private_note_status": status_of(lambda: auditor.memories.get(note["id"])),
        "snapshot_readable": snap_seen["readable_count"],
        "snapshot_captured_count_hidden": snap_seen.get("captured_count") is None,
    }
    log("auditor", f"SQL: current facts {[(r['attribute'], r['value']) for r in rows]}")
    log("auditor", f"feed: {len(events)} events; write refused ({report['auditor']['write_status']}); "
        f"private note hidden ({report['auditor']['private_note_status']})")

    print(json.dumps(report, indent=2, sort_keys=True))
    if args.report:
        with open(args.report, "w", encoding="utf-8") as f:
            json.dump(report, f, indent=2, sort_keys=True)
    if report != EXPECTED:
        for k in EXPECTED:
            if report.get(k) != EXPECTED[k]:
                print(f"MISMATCH {k}:\n  got      {report.get(k)}\n  expected {EXPECTED[k]}")
        sys.exit(1)
    print("agent platform: every outcome matches EXPECTED")


def context_conflicts(db: Cognivex, entity: str) -> list:
    """Conflicts the server reports among currently valid facts about ``entity``."""
    return db.compile_context(800, "conflict review", entity=entity)["conflicts"]


def feed_until(db: Cognivex, done, timeout: float = 30.0) -> list:
    """Read the whole change feed from the start until ``done(events)`` holds. The feed is
    delivered below the snapshot xmin, so the newest commits can take a moment."""
    deadline = time.monotonic() + timeout
    while True:
        events = list(db.events.iter())
        if done(events) or time.monotonic() > deadline:
            return events
        time.sleep(0.5)


if __name__ == "__main__":
    main()
