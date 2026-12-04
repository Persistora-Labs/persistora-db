#!/usr/bin/env python3
"""An agent that remembers correctly, with no external AI service.

The pattern any agent framework (LangGraph node, OpenAI-compatible tool loop, custom
loop) can follow with Persistora:

  1. Before writing a fact, ask Persistora whether it conflicts with what is stored
     (deterministic rules, no model involved).
  2. Act on the recommendation: skip duplicates, keep temporal changes, supersede only
     what this agent may modify, and leave everything else for human review.
  3. Before answering, compile token-bounded context and refuse to guess while
     conflicts are unresolved.

The "reasoning" here is a few lines of rules so the example runs offline and in CI
(`live clients` job). To use a model instead, send `context["context"]` to any
OpenAI-compatible endpoint (for example a local Ollama at http://127.0.0.1:11434/v1):
see docs/INTEGRATIONS.md.

    PERSISTORA_URL=http://127.0.0.1:8080 PERSISTORA_ADMIN_TOKEN=... python3 examples/integrations/offline_agent.py

All data is synthetic. Exits non-zero if any expectation fails.
"""

from __future__ import annotations

import os
import sys
import uuid
from datetime import datetime, timedelta, timezone

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "..", "sdk", "python"))
from persistora import Persistora  # noqa: E402

URL = os.environ.get("PERSISTORA_URL", "http://127.0.0.1:8080")


class MemoryAgent:
    """Minimal agent: remembers facts through Persistora and answers from compiled context."""

    def __init__(self, db: Persistora, name: str):
        self.db, self.name = db, name

    def learn(self, entity: str, attribute: str, value: str, content: str, *,
              valid_from: datetime, confidence: float, source: str) -> str:
        fact = {"entity": entity, "attribute": attribute, "value": value}
        check = self.db.memories.detect_conflicts(fact=fact, valid_from=valid_from,
                                                  confidence=confidence, source=source)
        recs = {c["recommended_resolution"] for c in check["conflicts"]}
        if "skip_duplicate" in recs:
            print(f"[{self.name}] already known: {entity}.{attribute} = {value}")
            return "duplicate"
        created = self.db.memories.create("semantic", content, fact=fact, valid_from=valid_from,
                                          confidence=confidence, source=source, shared=True,
                                          deduplicate=False)["memory"]
        me = self.db.agents.me()["id"]
        outcome = "stored"
        for c in check["conflicts"]:
            if c["recommended_resolution"] != "supersede_existing":
                continue
            if c["existing_agent_id"] != me:
                # Another agent's statement: this agent may not rewrite it. Leave it for an
                # operator (Studio > Conflict Resolution) instead of guessing.
                print(f"[{self.name}] conflict with another agent's memory left for review: {c['explanation']}")
                outcome = "review"
                continue
            self.db.memories.supersede(c["existing_memory_id"], created["id"],
                                       expected_version=c["existing_version"],
                                       reason=f"{source}: {attribute} changed to {value}")
            print(f"[{self.name}] superseded {c['existing_memory_id'][:8]}: {c['explanation']}")
            outcome = "superseded"
        return outcome

    def answer(self, question: str, entity: str) -> str:
        ctx = self.db.compile_context(400, question, entity=entity)
        if ctx["conflicts"]:
            return "UNSURE: my memory holds conflicting statements; asking a human."
        facts = [i["fact"] for i in ctx["items"] if i.get("fact")]
        if not facts:
            return "UNKNOWN"
        return f"{facts[0]['attribute']} = {facts[0]['value']} (context ~{ctx['estimated_tokens']} tokens)"


def main() -> None:
    op = Persistora(URL, admin_token=os.environ["PERSISTORA_ADMIN_TOKEN"])
    tenant = op.create_tenant(f"offline-agent-{uuid.uuid4().hex[:8]}")
    admin = Persistora(URL, api_key=tenant["api_key"])
    keys = {n: admin.agents.create(n, "writer")["api_key"] for n in ("account-agent", "sales-agent")}
    account = MemoryAgent(Persistora(URL, api_key=keys["account-agent"]), "account-agent")
    sales = MemoryAgent(Persistora(URL, api_key=keys["sales-agent"]), "sales-agent")

    t0 = datetime.now(timezone.utc) - timedelta(days=30)
    q, ent = "What support tier does Globex have?", "customer:globex"
    results = []

    # The account agent records the tier, then learns it was upgraded: it supersedes its own memory.
    results.append(account.learn(ent, "support_tier", "standard", "Globex is on the standard support tier.",
                                 valid_from=t0, confidence=0.9, source="contract-2026"))
    results.append(account.learn(ent, "support_tier", "standard", "Globex: standard support (re-read).",
                                 valid_from=t0, confidence=0.9, source="contract-2026"))
    results.append(account.learn(ent, "support_tier", "premium", "Globex upgraded to premium support.",
                                 valid_from=t0 + timedelta(days=20), confidence=0.95, source="upgrade-order"))
    first = account.answer(q, ent)
    print(f"[account-agent] {q} -> {first}")

    # The sales agent believes something else. It may not rewrite the account agent's memory,
    # so the conflict stays visible and agents answer UNSURE until an operator resolves it.
    results.append(sales.learn(ent, "support_tier", "enterprise", "Globex is moving to enterprise support.",
                               valid_from=t0 + timedelta(days=25), confidence=0.95, source="sales-call"))
    second = sales.answer(q, ent)
    print(f"[sales-agent] {q} -> {second}")

    expected = (["stored", "duplicate", "superseded", "review"], "support_tier = premium", "UNSURE")
    ok = results == expected[0] and first.startswith(expected[1]) and second.startswith(expected[2])
    if not ok:
        sys.exit(f"unexpected outcome: {results}, {first!r}, {second!r}")
    print("OK: duplicate skipped, own memory superseded, cross-agent conflict left for review")


if __name__ == "__main__":
    main()
