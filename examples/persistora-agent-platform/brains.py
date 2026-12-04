"""Deterministic "brains" for the five agents: pure functions, no I/O, no model.

Everything an agent *decides* lives here, so it is unit-tested offline
(``test_brains.py``) and gives the same answer for the same input every time. A model
could replace any function below; its output would then be an untrusted *proposal*
that still goes through Persistora's conflict check and authorization (AGENTS.md
invariants 18 and 22).
"""

from __future__ import annotations

import re
from dataclasses import dataclass
from typing import Dict, Iterable, List, Optional


@dataclass(frozen=True)
class ExtractedFact:
    attribute: str
    value: str
    confidence: float
    # Days after the reference date (the CRM record date) when the statement became true.
    valid_from_offset_days: int
    evidence: str


# (attribute, pattern, confidence, valid_from offset). Offset 0 means "already true at
# the CRM date" (a confirmation), 20 means "true since the call's month began".
_RULES = [
    ("data_region", re.compile(r"data residency moved to (?P<v>[a-z]{2}-[a-z]+-\d)"), 0.95, 20),
    ("plan_tier", re.compile(r"still (?:on )?the (?P<v>[a-z]+) plan", re.I), 0.9, 0),
    ("renewal_owner", re.compile(r"renewal owner is now (?P<v>[A-Z][a-z]+ [A-Z][a-z]+)"), 0.9, 20),
]


def extract_facts(transcript: str) -> List[ExtractedFact]:
    """Rule-based extraction from customer turns only. Agent turns are never treated as
    statements about the customer. Order follows the transcript; repeats are dropped."""
    out: List[ExtractedFact] = []
    seen = set()
    for line in transcript.splitlines():
        speaker, _, text = line.partition(":")
        if speaker.strip().lower() != "customer":
            continue
        for attribute, pattern, confidence, offset in _RULES:
            m = pattern.search(text)
            if m and attribute not in seen:
                seen.add(attribute)
                out.append(ExtractedFact(attribute, m.group("v").lower() if attribute != "renewal_owner"
                                         else m.group("v"), confidence, offset, text.strip()))
    return out


def decide_write(conflicts: Iterable[dict], my_agent_id: str) -> Dict[str, object]:
    """What to do with a proposed fact, from the server's deterministic conflict check.

    Returns ``{"action": "skip" | "store", "outcome": ..., "supersede": [...]}``:
    - a duplicate is skipped;
    - a contradiction the server says to supersede is superseded only if this agent owns
      the stored memory; another agent's memory is left for review (never overwritten);
    - anything else is stored as is.
    """
    conflicts = list(conflicts)
    recs = {c["recommended_resolution"] for c in conflicts}
    if "skip_duplicate" in recs:
        return {"action": "skip", "outcome": "duplicate", "supersede": []}
    mine, review = [], False
    for c in conflicts:
        if c["recommended_resolution"] == "supersede_existing":
            if c["existing_agent_id"] == my_agent_id:
                mine.append({"id": c["existing_memory_id"], "expected_version": c["existing_version"]})
            else:
                review = True
        elif c["recommended_resolution"] == "review":
            review = True
    outcome = "review" if review else ("superseded" if mine else "stored")
    return {"action": "store", "outcome": outcome, "supersede": mine}


def current_facts(items: Iterable[dict]) -> Dict[str, str]:
    """attribute -> value from compiled-context items (latest valid_from wins; ties by
    memory id, so the result is a total order)."""
    best: Dict[str, dict] = {}
    for i in items:
        f = i.get("fact")
        if not f:
            continue
        a = f["attribute"]
        key = (i["valid_from"], i["memory_id"])
        if a not in best or key > (best[a]["valid_from"], best[a]["memory_id"]):
            best[a] = i
    return {a: i["fact"]["value"] for a, i in sorted(best.items())}


def make_plan(context: dict) -> List[str]:
    """A support plan from a compiled context (``/v1/context/compile`` or a snapshot's).

    Unresolved conflicts stop the plan: the agent asks for a human decision instead of
    picking a side. Otherwise each known fact maps to one action."""
    if context.get("conflicts"):
        attrs = sorted({c["attribute"] for c in context["conflicts"]})
        return [f"HOLD: conflicting statements about {', '.join(attrs)}; request steward review"]
    facts = current_facts(context.get("items", []))
    plan: List[str] = []
    region = facts.get("data_region")
    if region:
        queue = "EU" if region.startswith("eu-") else "US"
        plan.append(f"route tickets to the {queue} support queue (data_region={region})")
    if facts.get("plan_tier") == "enterprise":
        plan.append("assign a named technical account manager (plan_tier=enterprise)")
    owner = facts.get("renewal_owner")
    if owner:
        plan.append(f"send the renewal brief to {owner}")
    return plan or ["NO ACTION: nothing known about this customer"]


def summarize_diff(entries: Iterable[dict]) -> Dict[str, int]:
    """Counts per kind of a snapshot diff (content-free by construction)."""
    out = {"added": 0, "changed": 0, "removed": 0}
    for e in entries:
        out[e["kind"]] += 1
    return out


def pick_lifecycle_items(preview: dict, approved_policy: Optional[str] = None) -> List[dict]:
    """Apply items for recommendations the caller may apply, optionally limited to one
    policy name. Applying them stays an explicit, separate call."""
    return [{"policy_id": r["policy_id"], "memory_id": r["memory_id"],
             "expected_version": r["memory_version"]}
            for r in preview["recommendations"]
            if r["can_apply"] and (approved_policy is None or r["policy_name"] == approved_policy)]
