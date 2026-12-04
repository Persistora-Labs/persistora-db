#!/usr/bin/env python3
"""MCP end-to-end smoke test: drives the real `persistora-mcp` binary over stdio, then
over Streamable HTTP (`--http`), against a running server. Usage:
mcp_smoke.py <path-to-persistora-mcp> (env: PERSISTORA_URL, PERSISTORA_API_KEY)."""

import json
import os
import socket
import subprocess
import sys
import time
import urllib.error
import urllib.request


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
    assert {"memory_context", "memory_conflicts", "memory_supersede"} <= set(tools), tools

    stored = rpc("tools/call", {"name": "memory_store", "arguments": {
        "memory_type": "semantic", "content": "MCP smoke test: the build server is named atlas"}})
    assert stored["result"]["isError"] is False, stored
    found = rpc("tools/call", {"name": "memory_search", "arguments": {"query": "build server name"}})
    data = found["result"]["structuredContent"]
    assert "untrusted" in data["notice"], data
    assert any("atlas" in r["content"] for r in data["data"]["results"]), data
    # Memory intelligence: fact -> conflict check -> supersede -> compiled context.
    def call(name, args):
        r = rpc("tools/call", {"name": name, "arguments": args})
        assert r["result"]["isError"] is False, r
        return r["result"]["structuredContent"]

    def fact(v):
        return {"entity": "service:atlas", "attribute": "region", "value": v}

    old = call("memory_store", {"memory_type": "semantic", "content": "atlas runs in eu-west-1",
                                "fact": fact("eu-west-1")})
    check = call("memory_conflicts", {"fact": fact("us-east-2")})["data"]
    assert check["conflicts"][0]["conflict_type"] == "contradiction", check
    assert check["conflicts"][0]["existing_memory_id"] == old["id"], check
    new = call("memory_store", {"memory_type": "semantic", "content": "atlas moved to us-east-2",
                                "fact": fact("us-east-2")})
    sup = call("memory_supersede", {"id": old["id"], "superseded_by": new["id"], "reason": "migration"})
    assert sup["status"] == "superseded" and sup["valid_to"], sup
    ctx = call("memory_context", {"max_tokens": 200, "entity": "service:atlas"})["data"]
    assert ctx["memory_ids"] == [new["id"]] and "us-east-2" in ctx["context"], ctx
    assert ctx["tokens_are_approximate"] is True and ctx["estimated_tokens"] <= 200, ctx

    # Phase 9 tools over existing capabilities.
    assert {"memory_store_batch", "memory_query", "memory_events", "lifecycle_apply",
            "snapshot_create", "snapshot_search", "snapshot_diff", "branch_create",
            "branch_compare", "branch_merge"} <= set(tools), tools
    assert "branch_delete" not in tools and "snapshot_delete" not in tools, tools
    batch = call("memory_store_batch", {"memories": [
        {"memory_type": "semantic", "content": "MCP batch: the deploy window is Tuesday"},
        {"memory_type": "semantic", "content": "MCP batch: the on-call rota is weekly"}]})
    assert batch["created"] == 2 and batch["failed"] == 0, batch
    rows = call("memory_query", {"sql": "SELECT id, content FROM memories WHERE entity = $1 AND valid_to IS NULL",
                                 "params": ["service:atlas"]})
    assert "untrusted" in rows["notice"], rows
    ids = [r[0] for r in rows["data"]["rows"]]
    assert new["id"] in ids and old["id"] not in ids, rows
    assert call("memory_events", {"memory_id": new["id"]})["events"], "no events for the new memory"
    snap = call("snapshot_create", {"name": "mcp-smoke", "entity": "service:atlas"})
    later = call("memory_store", {"memory_type": "semantic", "content": "atlas also runs in ap-south-1",
                                  "fact": {"entity": "service:atlas", "attribute": "dr_region",
                                           "value": "ap-south-1"}})
    hits = call("snapshot_search", {"id": snap["id"], "query": "atlas region"})["data"]["results"]
    assert hits and later["id"] not in [h["id"] for h in hits], hits
    diff = call("snapshot_diff", {"id": snap["id"]})
    assert any(e["memory_id"] == later["id"] and e["kind"] == "added" for e in diff["entries"]), diff
    # Branches: write in the branch, compare; merging is refused without the operator opt-in.
    br = call("branch_create", {"snapshot_id": snap["id"], "name": "mcp-smoke"})
    ch = call("branch_override", {"id": br["id"], "memory_id": new["id"],
                                  "content": "atlas moved to us-east-2 and eu-central-1"})
    assert ch["kind"] == "override" and ch["memory_id"] == new["id"], ch
    bhits = call("branch_search", {"id": br["id"], "query": "atlas eu-central-1"})["data"]["results"]
    assert any("eu-central-1" in h["content"] for h in bhits), bhits
    cmp = call("branch_compare", {"id": br["id"]})["data"]
    assert [e["state"] for e in cmp["entries"]] == ["ready"] and cmp["entries"][0]["token"], cmp
    refused = rpc("tools/call", {"name": "branch_merge", "arguments": {
        "id": br["id"], "items": [{"change_id": ch["change_id"], "token": cmp["entries"][0]["token"]}]}})
    assert refused["result"]["isError"] is True, refused
    live = call("memory_search", {"query": "atlas eu-central-1"})["data"]["results"]
    assert not any("eu-central-1" in r["content"] for r in live), live
    # Lifecycle apply is a dry run unless the operator allowed otherwise.
    denied = rpc("tools/call", {"name": "lifecycle_apply", "arguments": {"items": [], "dry_run": False}})
    assert denied["result"]["isError"] is True, denied

    bad =rpc("tools/call", {"name": "memory_store", "arguments": {"memory_type": "semantic",
                                                                  "content": "x", "tenant_id": "evil"}})
    assert bad["result"]["isError"] is True, bad
    proc.stdin.close()
    proc.wait(timeout=10)
    print("mcp smoke (stdio): ok")
    http_smoke(sys.argv[1], os.environ["PERSISTORA_API_KEY"])


def http_smoke(binary, key):
    """Streamable HTTP: the process holds no key; each request brings the caller's."""
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    env = {k: v for k, v in os.environ.items() if k != "PERSISTORA_API_KEY"}
    proc = subprocess.Popen([binary, "--http", f"127.0.0.1:{port}"], env=env)
    url = f"http://127.0.0.1:{port}/mcp"

    def post(msg, bearer=key, origin=None, method="POST"):
        headers = {"Content-Type": "application/json", "Accept": "application/json, text/event-stream",
                   "MCP-Protocol-Version": "2025-06-18"}
        if bearer:
            headers["Authorization"] = f"Bearer {bearer}"
        if origin:
            headers["Origin"] = origin
        data = None if msg is None else json.dumps(msg).encode()
        req = urllib.request.Request(url, data=data, headers=headers, method=method)
        try:
            with urllib.request.urlopen(req, timeout=30) as r:
                body = r.read()
                return r.status, json.loads(body) if body else None
        except urllib.error.HTTPError as e:
            return e.code, None

    try:
        for _ in range(100):
            try:
                with socket.create_connection(("127.0.0.1", port), timeout=1):
                    break
            except OSError:
                time.sleep(0.1)
        status, init = post({"jsonrpc": "2.0", "id": 1, "method": "initialize",
                             "params": {"protocolVersion": "2025-06-18", "capabilities": {},
                                        "clientInfo": {"name": "smoke", "version": "0"}}})
        assert status == 200 and init["result"]["protocolVersion"] == "2025-06-18", (status, init)
        assert post({"jsonrpc": "2.0", "method": "notifications/initialized"})[0] == 202
        status, found = post({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
                              "params": {"name": "memory_search", "arguments": {"query": "build server name"}}})
        data = found["result"]["structuredContent"]
        assert status == 200 and any("atlas" in r["content"] for r in data["data"]["results"]), found
        # No key, a forged key, a foreign browser origin, and GET (no SSE stream).
        assert post({"jsonrpc": "2.0", "id": 3, "method": "ping"}, bearer=None)[0] == 401
        status, forged = post({"jsonrpc": "2.0", "id": 4, "method": "tools/call",
                               "params": {"name": "memory_search", "arguments": {"query": "atlas"}}},
                              bearer="cvx_forged")
        assert status == 200 and forged["result"]["isError"] is True, forged
        assert post({"jsonrpc": "2.0", "id": 5, "method": "ping"}, origin="http://evil.example")[0] == 403
        assert post(None, method="GET")[0] == 405
    finally:
        proc.terminate()
        proc.wait(timeout=10)
    print("mcp smoke (Streamable HTTP): ok")
    http_oauth_smoke(binary, key)


def http_oauth_smoke(binary, key):
    """OAuth resource mode: RFC 9728 metadata, 401 challenges, credentials checked by the API."""
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    base = f"http://127.0.0.1:{port}"
    env = {k: v for k, v in os.environ.items() if k != "PERSISTORA_API_KEY"}
    env["PERSISTORA_MCP_RESOURCE"] = f"{base}/mcp"
    env["PERSISTORA_MCP_AUTHORIZATION_SERVERS"] = "https://idp.example.test/realms/agents"
    proc = subprocess.Popen([binary, "--http", f"127.0.0.1:{port}"], env=env)

    def post(bearer):
        headers = {"Content-Type": "application/json", "Accept": "application/json",
                   "MCP-Protocol-Version": "2025-06-18"}
        if bearer:
            headers["Authorization"] = f"Bearer {bearer}"
        msg = {"jsonrpc": "2.0", "id": 1, "method": "tools/call",
               "params": {"name": "memory_search", "arguments": {"query": "build server name"}}}
        req = urllib.request.Request(f"{base}/mcp", data=json.dumps(msg).encode(), headers=headers)
        try:
            with urllib.request.urlopen(req, timeout=30) as r:
                return r.status, r.headers.get("WWW-Authenticate"), json.loads(r.read())
        except urllib.error.HTTPError as e:
            return e.code, e.headers.get("WWW-Authenticate"), None

    try:
        for _ in range(100):
            try:
                with socket.create_connection(("127.0.0.1", port), timeout=1):
                    break
            except OSError:
                time.sleep(0.1)
        with urllib.request.urlopen(f"{base}/.well-known/oauth-protected-resource/mcp", timeout=10) as r:
            meta = json.loads(r.read())
        assert meta["resource"] == f"{base}/mcp", meta
        assert meta["authorization_servers"] == ["https://idp.example.test/realms/agents"], meta
        link = f'resource_metadata="{base}/.well-known/oauth-protected-resource/mcp"'
        status, challenge, _ = post(None)
        assert status == 401 and link in challenge, (status, challenge)
        # A forged credential is refused at the transport (the API said 401).
        status, challenge, _ = post("cvx_forged")
        assert status == 401 and 'error="invalid_token"' in challenge and link in challenge, (status, challenge)
        # Agent API keys keep working in OAuth mode.
        status, _, found = post(key)
        data = found["result"]["structuredContent"]
        assert status == 200 and any("atlas" in r["content"] for r in data["data"]["results"]), found
    finally:
        proc.terminate()
        proc.wait(timeout=10)
    print("mcp smoke (OAuth resource mode): ok")


if __name__ == "__main__":
    main()
