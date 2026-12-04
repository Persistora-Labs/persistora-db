"""Offline unit tests for the agents' deterministic decisions (no server needed).

    python3 -m unittest discover -s examples/persistora-agent-platform -v
"""

import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import brains  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))


def conflict(resolution, agent="intake", mid="m1", version=1):
    return {"recommended_resolution": resolution, "existing_agent_id": agent,
            "existing_memory_id": mid, "existing_version": version}


class ExtractFacts(unittest.TestCase):
    def setUp(self):
        with open(os.path.join(HERE, "data", "transcript.txt"), encoding="utf-8") as f:
            self.transcript = f.read()

    def test_transcript_yields_three_facts_in_order(self):
        got = [(f.attribute, f.value) for f in brains.extract_facts(self.transcript)]
        self.assertEqual(got, [("data_region", "eu-central-1"), ("plan_tier", "enterprise"),
                               ("renewal_owner", "Dana Whitfield")])

    def test_agent_turns_are_not_customer_statements(self):
        self.assertEqual(brains.extract_facts("Agent: are you still on the basic plan?"), [])

    def test_deterministic(self):
        self.assertEqual(brains.extract_facts(self.transcript), brains.extract_facts(self.transcript))


class DecideWrite(unittest.TestCase):
    def test_duplicate_is_skipped(self):
        d = brains.decide_write([conflict("skip_duplicate")], "me")
        self.assertEqual((d["action"], d["outcome"]), ("skip", "duplicate"))

    def test_never_supersedes_another_agents_memory(self):
        d = brains.decide_write([conflict("supersede_existing", agent="intake")], "me")
        self.assertEqual((d["action"], d["outcome"], d["supersede"]), ("store", "review", []))

    def test_supersedes_own_memory_with_expected_version(self):
        d = brains.decide_write([conflict("supersede_existing", agent="me", mid="m9", version=3)], "me")
        self.assertEqual(d["outcome"], "superseded")
        self.assertEqual(d["supersede"], [{"id": "m9", "expected_version": 3}])

    def test_no_conflicts_stores(self):
        self.assertEqual(brains.decide_write([], "me")["outcome"], "stored")

    def test_temporal_change_keeps_both(self):
        self.assertEqual(brains.decide_write([conflict("keep_both")], "me")["outcome"], "stored")


def item(attr, value, valid_from, mid):
    return {"fact": {"entity": "e", "attribute": attr, "value": value},
            "valid_from": valid_from, "memory_id": mid}


class Plan(unittest.TestCase):
    def test_conflicts_hold_the_plan(self):
        plan = brains.make_plan({"conflicts": [{"attribute": "data_region"}], "items": []})
        self.assertEqual(plan, ["HOLD: conflicting statements about data_region; request steward review"])

    def test_facts_map_to_actions(self):
        ctx = {"conflicts": [], "items": [
            item("plan_tier", "enterprise", "2026-01-01T00:00:00Z", "a"),
            item("data_region", "eu-central-1", "2026-01-20T00:00:00Z", "b"),
            item("renewal_owner", "Dana Whitfield", "2026-01-20T00:00:00Z", "c")]}
        self.assertEqual(brains.make_plan(ctx), [
            "route tickets to the EU support queue (data_region=eu-central-1)",
            "assign a named technical account manager (plan_tier=enterprise)",
            "send the renewal brief to Dana Whitfield"])

    def test_latest_valid_from_wins_then_id(self):
        items = [item("data_region", "us-east-1", "2026-01-01T00:00:00Z", "z"),
                 item("data_region", "eu-central-1", "2026-01-20T00:00:00Z", "a")]
        self.assertEqual(brains.current_facts(items), {"data_region": "eu-central-1"})
        self.assertEqual(brains.current_facts(list(reversed(items))), {"data_region": "eu-central-1"})

    def test_empty_context(self):
        self.assertEqual(brains.make_plan({"items": []}), ["NO ACTION: nothing known about this customer"])


class Lifecycle(unittest.TestCase):
    def test_only_applicable_items_of_the_approved_policy(self):
        preview = {"recommendations": [
            {"policy_id": "p1", "policy_name": "expire-scratch-notes", "memory_id": "m1",
             "memory_version": 2, "can_apply": True},
            {"policy_id": "p1", "policy_name": "expire-scratch-notes", "memory_id": "m2",
             "memory_version": 1, "can_apply": False},
            {"policy_id": "p2", "policy_name": "other", "memory_id": "m3",
             "memory_version": 1, "can_apply": True}]}
        self.assertEqual(brains.pick_lifecycle_items(preview, "expire-scratch-notes"),
                         [{"policy_id": "p1", "memory_id": "m1", "expected_version": 2}])

    def test_diff_summary(self):
        self.assertEqual(brains.summarize_diff([{"kind": "changed"}, {"kind": "added"}, {"kind": "changed"}]),
                         {"added": 1, "changed": 2, "removed": 0})


if __name__ == "__main__":
    unittest.main()
