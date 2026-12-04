#!/usr/bin/env python3
"""Use case: two agents coordinating through the change feed (no polling of memories,
no message broker).

An *intake* agent records shipment exceptions; a *reviewer* agent watches the change
feed (Server-Sent Events) and reacts to every change it is allowed to see. The script
shows, and checks:

  1. the reviewer receives live, committed events for tenant-visible memories, never
     for the intake agent's private notes, and the events carry no content;
  2. it reads the content it needs through the normal, authorized API and records a
     follow-up memory linked to the original (`derived_from`), which the intake agent
     sees in its own feed;
  3. delivery is resumable: after a pause the reviewer continues from its last cursor
     and receives exactly the changes it missed;
  4. revocation: once a memory is made private, its events (even earlier ones)
     disappear from the reviewer's feed.

    PERSISTORA_URL=http://127.0.0.1:8080 PERSISTORA_ADMIN_TOKEN=... \\
        python3 examples/use-cases/event_feed_two_agents.py

Fully offline (PERSISTORA_EMBEDDING_PROVIDER=hash or none). Every claim printed below is
checked; the script exits non-zero at the first mismatch. All data is SYNTHETIC:
"Lumen Freight" and its shipments are invented.
"""

from __future__ import annotations

import json
import os
import queue
import sys
import threading
import time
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


def wait_for(q: "queue.Queue[dict]", pred, timeout=20.0):
    """Collect streamed events until `pred(collected)` holds or the timeout passes."""
    got = []
    deadline = time.monotonic() + timeout
    while not pred(got) and time.monotonic() < deadline:
        try:
            got.append(q.get(timeout=0.25))
        except queue.Empty:
            pass
    return got


def main() -> None:
    token = os.environ.get("PERSISTORA_ADMIN_TOKEN")
    if not token:
        sys.exit("set PERSISTORA_ADMIN_TOKEN")
    run = uuid.uuid4().hex[:8]

    step(1, "A tenant with an intake agent (writer) and a reviewer agent (writer)")
    t = Persistora(URL, admin_token=token).create_tenant(f"lumen-freight-{run}")
    admin = Persistora(URL, api_key=t["api_key"])
    intake = Persistora(URL, api_key=admin.agents.create(f"intake-{run}", "writer")["api_key"])
    reviewer = Persistora(URL, api_key=admin.agents.create(f"reviewer-{run}", "writer")["api_key"])
    reviewer_id = reviewer.agents.me()["id"]

    step(2, "The reviewer subscribes to live events (SSE), starting now")
    inbox: "queue.Queue[dict]" = queue.Queue()

    def listen():
        for ev in reviewer.events.stream(after="now"):
            inbox.put(ev)

    threading.Thread(target=listen, daemon=True).start()
    time.sleep(1.0)  # let the subscription start before writing

    step(3, "The intake agent records a shared exception and a private note")
    shared_text = f"Shipment LF-{run}-17 held at customs: missing commercial invoice."
    shared = intake.memories.create("episodic", shared_text, shared=True)["memory"]
    private = intake.memories.create("episodic", "Private: carrier contact is on leave until Friday.",
                                     shared=False)["memory"]
    intake.memories.update(shared["id"], content=shared_text + " Broker notified.")
    events = wait_for(inbox, lambda g: sum(e["memory_id"] == shared["id"] for e in g) >= 2)
    kinds = [e["event_type"] for e in events if e["memory_id"] == shared["id"]]
    check(kinds == ["memory.created", "memory.updated"], f"reviewer saw {kinds} for the shared exception")
    check(all(e["memory_id"] != private["id"] for e in events), "the private note never reached the reviewer")
    raw = json.dumps(events)
    check("customs" not in raw and "content" not in raw, "events carry identifiers only, no content")

    step(4, "The reviewer reads what it needs through the API and records a follow-up")
    current = reviewer.memories.get(shared["id"])
    check("Broker notified" in current["content"], "authorized read returns the latest version")
    follow = reviewer.memories.create("procedural",
                                      f"Action for LF-{run}-17: request the invoice from the shipper today.",
                                      shared=True)["memory"]
    reviewer.memories.relate(follow["id"], shared["id"], "derived_from", reason="review of customs hold")
    seen_by_intake = []
    cursor = None
    deadline = time.monotonic() + 20
    while time.monotonic() < deadline and not any(e["event_type"] == "relation.created" for e in seen_by_intake):
        page = intake.events.list(after=cursor, limit=500)
        seen_by_intake += page["events"]
        cursor = page["next_cursor"]
        time.sleep(0.2)
    rel = [e for e in seen_by_intake if e["event_type"] == "relation.created"]
    check(len(rel) == 1 and rel[0]["memory_id"] == follow["id"] and rel[0]["related_id"] == shared["id"]
          and rel[0]["actor_id"] == reviewer_id, "the intake agent sees the reviewer's derived_from link")

    step(5, "Resume: the reviewer pauses, misses two changes, and catches up from its cursor")
    saved = reviewer.events.list(after="now")["next_cursor"]
    a = intake.memories.create("episodic", f"Shipment LF-{run}-18 delayed by weather.", shared=True)["memory"]
    b = intake.memories.create("episodic", f"Shipment LF-{run}-19 delivered.", shared=True)["memory"]
    caught = []
    deadline = time.monotonic() + 20
    while time.monotonic() < deadline and len({e["memory_id"] for e in caught} & {a["id"], b["id"]}) < 2:
        page = reviewer.events.list(after=saved, limit=500)
        caught += page["events"]
        saved = page["next_cursor"]
        time.sleep(0.2)
    ids = [e["memory_id"] for e in caught if e["memory_id"] in (a["id"], b["id"])]
    check(ids == [a["id"], b["id"]], "exactly the two missed changes, in order")
    check(len({e["id"] for e in caught}) == len(caught), "no duplicates within one cursor walk")

    step(6, "Revocation: making the exception private hides its whole event history")
    intake.memories.update(shared["id"], shared=False)
    history = list(reviewer.events.iter())
    check(all(e["memory_id"] != shared["id"] for e in history),
          "no event of the now-private memory is delivered to the reviewer any more")
    check(any(e["memory_id"] == shared["id"] for e in intake.events.iter()), "the owner still sees them")

    print("\nevent feed demo: all checks passed")


if __name__ == "__main__":
    main()
