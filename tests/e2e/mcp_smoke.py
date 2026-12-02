#!/usr/bin/env python3
"""MCP end-to-end smoke test: drives the real `cognivex-mcp` binary over stdio
against a running server. Usage: mcp_smoke.py <path-to-cognivex-mcp> (env:
COGNIVEX_URL, COGNIVEX_API_KEY)."""

import json
import subprocess
import sys


def main():
    proc = subprocess.Popen([sys.argv[1]], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
    n = 0

    def rpc(method, params=None, notify=False):
        nonlocal n
        msg = {"jsonrpc": "2.0", "method": method}
        if params is not None:
            msg["params"] = params
        if not notify:
            n += 1
            msg["id"] = n
        proc.stdin.write(json.dumps(msg) + "\n")
        proc.stdin.flush()
        if notify:
            return None
        resp = json.loads(proc.stdout.readline())
        assert resp.get("id") == n, resp
        return resp

    init = rpc("initialize", {"protocolVersion": "2025-06-18", "capabilities": {},
                              "clientInfo": {"name": "smoke", "version": "0"}})
    assert init["result"]["protocolVersion"] == "2025-06-18", init
    rpc("notifications/initialized", notify=True)
    tools = [t["name"] for t in rpc("tools/list")["result"]["tools"]]
    assert "memory_store" in tools and "memory_search" in tools and "memory_delete" not in tools, tools

    stored = rpc("tools/call", {"name": "memory_store", "arguments": {
        "memory_type": "semantic", "content": "MCP smoke test: the build server is named atlas"}})
    assert stored["result"]["isError"] is False, stored
    found = rpc("tools/call", {"name": "memory_search", "arguments": {"query": "build server name"}})
    data = found["result"]["structuredContent"]
    assert "untrusted" in data["notice"], data
    assert any("atlas" in r["content"] for r in data["data"]["results"]), data
    bad = rpc("tools/call", {"name": "memory_store", "arguments": {"memory_type": "semantic",
                                                                  "content": "x", "tenant_id": "evil"}})
    assert bad["result"]["isError"] is True, bad
    proc.stdin.close()
    proc.wait(timeout=10)
    print("mcp smoke: ok")


if __name__ == "__main__":
    main()
