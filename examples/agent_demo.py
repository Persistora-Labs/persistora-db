#!/usr/bin/env python3
"""Persistora DB demo: a support agent with persistent, versioned memory.

Phases (run `seed`, restart the server, then run `recall` to prove persistence):

  python examples/agent_demo.py seed     # bootstrap tenant/agent, store + correct memories
  python examples/agent_demo.py recall   # after a restart: retrieve, time-travel, verify
  python examples/agent_demo.py all      # both phases without a restart

Environment:
  PERSISTORA_URL           server URL (default http://127.0.0.1:8080)
  PERSISTORA_ADMIN_TOKEN   operator token, used once to create the demo tenant
  PERSISTORA_DEMO_STATE    where to keep the demo agent key (default ./.persistora-demo-state.json)

The demo works fully offline: run the server with PERSISTORA_EMBEDDING_PROVIDER=hash
(or supply your own embedding model). Exits non-zero if any check fails.
"""

import json
import os
import sys
import time
import uuid
from datetime import datetime, timezone

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "sdk", "python"))
from persistora import Persistora, PersistoraError  # noqa: E402

URL = os.environ.get("PERSISTORA_URL", "http://127.0.0.1:8080")
STATE = os.environ.get("PERSISTORA_DEMO_STATE", ".persistora-demo-state.json")


def say(msg):
    print(f"  {msg}")


def check(cond, msg):
    if not cond:
        print(f"FAIL: {msg}")
        sys.exit(1)
    print(f"  ok: {msg}")


def wait_ready(db, seconds=60):
    deadline = time.time() + seconds
    while time.time() < deadline:
        if db.ready():
            return
        time.sleep(0.5)
    print("FAIL: server not ready")
    sys.exit(1)


def seed():
    token = os.environ.get("PERSISTORA_ADMIN_TOKEN")
    if not token:
        sys.exit("PERSISTORA_ADMIN_TOKEN is required for the seed phase")
    op = Persistora(URL, admin_token=token)
    wait_ready(op)
    print("== seed: bootstrap identities")
    tenant = op.create_tenant(f"demo-{uuid.uuid4().hex[:8]}")
    admin = Persistora(URL, api_key=tenant["api_key"])
    agent = admin.agents.create("support-agent", role="writer")
    db = Persistora(URL, api_key=agent["api_key"])
    say(f"tenant {tenant['tenant_id']} / agent {agent['agent']['id']} (key shown once, stored in {STATE})")

    print("== seed: the agent learns from a conversation")
    ep = db.memories.create(
        "episodic", "Alice said her team is migrating their analytics service from MongoDB to PostgreSQL",
        user_id="alice", source="chat:session-1", importance=0.6,
        occurred_at=datetime.now(timezone.utc), idempotency_key="session-1-turn-3")
    replay = db.memories.create(
        "episodic", "Alice said her team is migrating their analytics service from MongoDB to PostgreSQL",
        user_id="alice", source="chat:session-1", importance=0.6,
        occurred_at=datetime.fromisoformat(ep["memory"]["occurred_at"].replace("Z", "+00:00")),
        idempotency_key="session-1-turn-3")
    check(replay["status"] == "idempotent_replay" and replay["memory"]["id"] == ep["memory"]["id"],
          "retried write with the same idempotency key did not create a duplicate")
    fact = db.memories.create("semantic", "Alice's team runs PostgreSQL version 18 in production",
                              user_id="alice", metadata={"entity": "alice", "topic": "stack"},
                              importance=0.8, confidence=0.7, source="chat:session-1")
    db.memories.create("semantic", "Alice prefers short answers with code examples",
                       user_id="alice", metadata={"entity": "alice", "topic": "preferences"}, importance=0.9)
    db.memories.create("procedural",
                       "Migration checklist: export collections, map documents to JSONB, add pgvector "
                       "indexes, dual-write, verify counts, cut over",
                       metadata={"topic": "migration"}, importance=0.7)
    db.memories.create("working", "Currently drafting a migration plan for Alice", ttl_seconds=3600)
    say("stored episodic, semantic, procedural and working memories")

    time.sleep(1.0)
    before_correction = datetime.now(timezone.utc)
    time.sleep(1.0)
    print("== seed: Alice corrects a fact (new version; old one kept)")
    upd = db.memories.update(fact["memory"]["id"], content="Alice's team runs PostgreSQL version 17 in production",
                             confidence=0.95, change_reason="user corrected version", expected_version=1)
    check(upd["version"] == 2, "correction recorded as version 2")

    with open(STATE, "w", encoding="utf-8") as f:
        json.dump({"api_key": agent["api_key"], "fact_id": fact["memory"]["id"],
                   "before_correction": before_correction.isoformat()}, f)
    print("seed complete")


def recall():
    with open(STATE, encoding="utf-8") as f:
        st = json.load(f)
    db = Persistora(URL, api_key=st["api_key"])
    wait_ready(db)
    me = db.agents.me()
    print(f"== recall as agent '{me['name']}' (state survived the restart)")

    hits = db.memories.search("which PostgreSQL version does Alice's team run", user_id="alice", limit=3)["results"]
    top = hits[0]["memory"]
    say(f"top hit (score {hits[0]['score']:.3f}): {top['content']}")
    check("17" in top["content"], "current knowledge reflects the correction")

    past = db.memories.search("which PostgreSQL version does Alice's team run", user_id="alice", limit=3,
                              as_of=datetime.fromisoformat(st["before_correction"]))["results"]
    say(f"as of {st['before_correction']}: {past[0]['memory']['content']}")
    check("18" in past[0]["memory"]["content"], "time-travel query returns what the agent believed then")

    hist = list(db.memories.iter_versions(st["fact_id"]))
    for v in hist:
        say(f"v{v['version']} {v['change_kind']:<7} recorded {v['recorded_at']}  {v['memory']['content']}")
    check([v["change_kind"] for v in hist] == ["create", "update"], "full version history retained")
    check(hist[1]["change_reason"] == "user corrected version", "correction reason recorded")

    prefs = db.memories.search("how should I format answers for Alice", limit=1,
                               metadata={"entity": "alice"})["results"]
    say(f"answer style: {prefs[0]['memory']['content']}")
    check("short answers" in prefs[0]["memory"]["content"], "preference retrieved with metadata filter")

    steps = db.memories.search("how do we migrate MongoDB collections", memory_types=["procedural"])["results"]
    check(len(steps) == 1, "procedural memory retrieved by type")

    try:
        Persistora(URL, api_key="cvx_" + "0" * 64).agents.me()
        check(False, "invalid key rejected")
    except PersistoraError as e:
        check(e.status == 401, "invalid key rejected with 401")
    print("recall complete: all checks passed")


if __name__ == "__main__":
    phase = sys.argv[1] if len(sys.argv) > 1 else "all"
    if phase in ("seed", "all"):
        seed()
    if phase in ("recall", "all"):
        recall()
