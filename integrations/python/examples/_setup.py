"""Shared setup for the integration examples: a fresh tenant with per-agent keys.

Needs a running Persistora server (any embedding provider, including ``none``/``hash``)
and the operator token:

    PERSISTORA_URL=http://127.0.0.1:8080 PERSISTORA_ADMIN_TOKEN=... python3 <example>.py

All data is SYNTHETIC. Every example checks what it prints and exits non-zero on the
first mismatch.
"""

from __future__ import annotations

import os
import sys
import uuid

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, ".."))
sys.path.insert(0, os.path.join(HERE, "..", "..", "..", "sdk", "python"))

from persistora import Persistora  # noqa: E402

from persistora_integrations import AgentMemory  # noqa: E402

URL = os.environ.get("PERSISTORA_URL", "http://127.0.0.1:8080")


def check(cond: bool, what: str) -> None:
    print(("ok    " if cond else "FAIL  ") + what)
    if not cond:
        sys.exit(1)


def tenant_with_agents(prefix: str, agents: dict) -> dict:
    """Create a tenant and the named agents ({name: role}); return {name: AgentMemory}.

    Each agent gets its own API key, so identity, visibility and audit are per agent.
    The keys live only in this process.
    """
    token = os.environ.get("PERSISTORA_ADMIN_TOKEN")
    if not token:
        sys.exit("set PERSISTORA_ADMIN_TOKEN (operator token) to create the demo tenant")
    op = Persistora(URL, admin_token=token)
    tenant = op.create_tenant(f"{prefix}-{uuid.uuid4().hex[:8]}")
    admin = Persistora(URL, api_key=tenant["api_key"])
    out = {"admin": AgentMemory(admin)}
    for name, role in agents.items():
        key = admin.agents.create(name, role)["api_key"]
        out[name] = AgentMemory(Persistora(URL, api_key=key), source=name)
    print(f"tenant {tenant['tenant_name']} ({tenant['tenant_id']}): agents {', '.join(agents)}")
    return out
