#!/usr/bin/env python3
"""Seed a fresh demo tenant with realistic synthetic data (Python standard library only).

Creates a tenant and three agents, then the memories of the Studio demo
("AI agents that remember correctly"): two agents disagree about a customer's billing
plan, so Studio has a real conflict to resolve. Nothing is resolved for you.

    PERSISTORA_URL=http://127.0.0.1:8080 PERSISTORA_ADMIN_TOKEN=... python3 scripts/seed-demo.py

The agent API keys are printed ONCE to this terminal and stored nowhere. Every value
here is synthetic; no real customer data.
"""

from __future__ import annotations

import json
import os
import sys
import time
import urllib.error
import urllib.request

URL = os.environ.get("PERSISTORA_URL", "http://127.0.0.1:8080").rstrip("/")


def call(token: str, method: str, path: str, body: dict | None = None) -> dict:
    data = None if body is None else json.dumps(body).encode()
    req = urllib.request.Request(URL + path, data=data, method=method)
    req.add_header("Authorization", f"Bearer {token}")
    if data is not None:
        req.add_header("Content-Type", "application/json")
    try:
        with urllib.request.urlopen(req, timeout=15) as resp:
            raw = resp.read()
            return json.loads(raw) if raw else {}
    except urllib.error.HTTPError as e:
        # The error body never contains a credential; print it for the operator.
        sys.exit(f"{method} {path} failed: HTTP {e.code} {e.read().decode(errors='replace')[:300]}")


def main() -> None:
    admin_token = os.environ.get("PERSISTORA_ADMIN_TOKEN")
    if not admin_token:
        sys.exit("set PERSISTORA_ADMIN_TOKEN (the operator token from .env)")

    tenant = call(admin_token, "POST", "/v1/admin/tenants", {"name": f"demo-{int(time.time())}"})
    admin = tenant["api_key"]

    def agent(name: str, role: str) -> str:
        return call(admin, "POST", "/v1/agents", {"name": name, "role": role})["api_key"]

    support, billing, auditor = agent("support-agent", "writer"), agent("billing-agent", "writer"), agent("auditor", "reader")
    acme = {"entity": "customer:acme", "attribute": "billing_plan"}

    def mem(key: str, body: dict) -> dict:
        return call(key, "POST", "/v1/memories", {"deduplicate": False, **body})["memory"]

    monthly = mem(support, {
        "memory_type": "semantic", "visibility": "tenant", "source": "support-call",
        "content": "Acme Corp is on the monthly billing plan (from the onboarding call).",
        "fact": {**acme, "value": "monthly"}, "confidence": 0.9, "importance": 0.7,
    })
    mem(support, {
        "memory_type": "episodic", "visibility": "private",
        "content": "Private: Acme's CFO prefers phone calls on Fridays.",
    })
    contact = mem(support, {
        "memory_type": "semantic", "visibility": "tenant", "source": "support-call",
        "content": "Acme Corp's billing contact is the finance team, reachable by email.",
        "fact": {"entity": "customer:acme", "attribute": "billing_contact", "value": "finance team (email)"},
        "importance": 0.6,
    })
    mem(support, {
        "memory_type": "procedural", "visibility": "tenant",
        "content": "Before changing a customer's plan, confirm the change with the billing system.",
        "importance": 0.8,
    })
    annual = mem(billing, {
        "memory_type": "semantic", "visibility": "tenant", "source": "billing-system",
        "content": "Acme Corp switched to the annual billing plan (signed renewal).",
        "fact": {**acme, "value": "annual"}, "confidence": 0.95, "importance": 0.8,
    })
    call(billing, "POST", f"/v1/memories/{annual['id']}/relationships",
         {"target_id": contact["id"], "relation_type": "related_to", "reason": "same customer account"})

    print(f"""
Seeded tenant {tenant['tenant_name']} ({tenant['tenant_id']}) with 5 memories. The billing-plan statements of
{monthly['id'][:8]} (monthly) and {annual['id'][:8]} (annual) conflict on purpose:
resolve it in Studio > Conflict Resolution.

Agent API keys (shown once, stored nowhere: copy what you need now):
  admin          {admin}
  support-agent  {support}
  billing-agent  {billing}
  auditor        {auditor}
""")


if __name__ == "__main__":
    main()
