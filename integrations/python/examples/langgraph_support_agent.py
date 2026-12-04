#!/usr/bin/env python3
"""LangGraph + Persistora: a support graph with durable, per-agent long-term memory.

SYNTHETIC data. No model and no AI service: the "respond" node is a few deterministic
rules so the example runs offline and in CI. Replace it with an LLM node to use a model;
the memory part does not change.

What it shows (each line is checked):
  1. persistent memory: a preference stored in session 1 is used in session 2, by a
     brand-new store object (as after a process restart);
  2. versioned updates: changing the preference keeps the old value in history;
  3. retrieval and context: namespace search plus compiled, token-bounded context;
  4. agent authorization: another agent cannot read this agent's private items, and a
     reader-role agent cannot write;
  5. error handling: a bad key surfaces as `unauthenticated`, never as a crash or a leak.

    pip install "langgraph>=1.0"
    PERSISTORA_URL=http://127.0.0.1:8080 PERSISTORA_ADMIN_TOKEN=... python3 langgraph_support_agent.py
"""

from __future__ import annotations

from datetime import datetime, timedelta, timezone

from _setup import URL, check, tenant_with_agents
from langgraph.graph import END, START, StateGraph
from persistora import Persistora
from typing_extensions import TypedDict

from persistora_integrations import AgentMemory, MemoryError_
from persistora_integrations.langgraph_store import PersistoraStore


class State(TypedDict):
    customer: str
    message: str
    reply: str


def build_graph(store: PersistoraStore):
    def respond(state: State, *, store) -> dict:
        ns = ("customers", state["customer"])
        pref = store.get(ns, "contact_preference")
        msg = state["message"].lower()
        # Learn: "please use X from now on" updates the preference (versioned).
        for channel in ("email", "phone", "chat"):
            if f"use {channel}" in msg:
                store.put(ns, "contact_preference", {"channel": channel, "text": f"prefers {channel}"})
                return {"reply": f"Noted: we will contact you by {channel}."}
        if pref:
            return {"reply": f"We will follow up by {pref.value['channel']} as you prefer."}
        return {"reply": "How would you like us to contact you?"}

    g = StateGraph(State)
    g.add_node("respond", respond)
    g.add_edge(START, "respond")
    g.add_edge("respond", END)
    return g.compile(store=store)


def main() -> None:
    agents = tenant_with_agents("langgraph-demo", {"support-agent": "writer", "sales-agent": "writer",
                                                   "auditor": "reader"})
    support = agents["support-agent"]
    t0 = datetime.now(timezone.utc) - timedelta(days=2)

    # Session 1: the customer states a preference.
    app = build_graph(PersistoraStore(support))
    r = app.invoke({"customer": "cust-1042", "message": "Please use email from now on.", "reply": ""})
    check(r["reply"] == "Noted: we will contact you by email.", "session 1 learns the preference")

    # Session 2: a fresh store object (as after a restart) recalls it.
    app2 = build_graph(PersistoraStore(AgentMemory(support.client)))
    r = app2.invoke({"customer": "cust-1042", "message": "Any update on my ticket?", "reply": ""})
    check(r["reply"] == "We will follow up by email as you prefer.", "session 2 recalls it from Persistora")

    # The preference changes: a versioned update, history kept.
    app2.invoke({"customer": "cust-1042", "message": "Actually, use phone instead.", "reply": ""})
    store = PersistoraStore(support)
    item = store.get(("customers", "cust-1042"), "contact_preference")
    check(item.value["channel"] == "phone", "the preference is now phone")
    mem_id = store._find(("customers", "cust-1042"), "contact_preference")["id"]
    versions = support.history(mem_id)
    check([v["version"] for v in versions] == [1, 2], "history keeps both versions (1: email, 2: phone)")

    # Structured facts get the deterministic conflict check.
    fact = {"entity": "customer:cust-1042", "attribute": "plan", "value": "basic"}
    first = support.remember("cust-1042 is on the basic plan.", fact=fact, shared=True,
                             valid_from=t0, confidence=0.9)
    dup = support.remember("cust-1042: basic plan (re-read).", fact=fact, shared=True,
                           valid_from=t0, confidence=0.9)
    check((first.status, dup.status) == ("stored", "duplicate"), "duplicate fact skipped")

    # Retrieval and context.
    hits = store.search(("customers",))
    check([i.key for i in hits] == ["contact_preference"], "namespace search finds the item")
    ctx = support.context("What plan is cust-1042 on?", max_tokens=300)
    check("basic plan" in ctx.text and ctx.estimated_tokens <= 300, "compiled context within budget")

    # Authorization: another agent cannot see the private item; a reader cannot write.
    sales_store = PersistoraStore(agents["sales-agent"])
    check(sales_store.get(("customers", "cust-1042"), "contact_preference") is None,
          "sales-agent cannot read support-agent's private item")
    try:
        PersistoraStore(agents["auditor"]).put(("customers", "x"), "k", {"v": 1})
        check(False, "reader must not write")
    except MemoryError_ as e:
        check(e.code == "forbidden", "reader-role auditor is refused (forbidden)")

    # Error handling: a wrong key is reported, not leaked.
    bad = PersistoraStore(AgentMemory(Persistora(URL, api_key="cvx_not_a_real_key")))
    try:
        bad.get(("customers", "cust-1042"), "contact_preference")
        check(False, "bad key must fail")
    except MemoryError_ as e:
        check(e.code == "unauthenticated" and "cvx_" not in str(e), "bad key -> unauthenticated, no key in error")

    # Cleanup: soft-delete the demo item (history and audit remain, by design).
    store.delete(("customers", "cust-1042"), "contact_preference")
    check(store.get(("customers", "cust-1042"), "contact_preference") is None, "item deleted (soft)")
    print("OK: LangGraph store example passed")


if __name__ == "__main__":
    main()
