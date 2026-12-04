"""Unit tests against a local mock server, plus optional live tests.

Live tests run when PERSISTORA_TEST_URL and PERSISTORA_TEST_ADMIN_TOKEN are set.
"""

import json
import os
import sys
import threading
import unittest
import uuid
from datetime import datetime, timezone
from http.server import BaseHTTPRequestHandler, HTTPServer

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from persistora import Persistora, PersistoraError  # noqa: E402


class _Handler(BaseHTTPRequestHandler):
    calls = []

    def log_message(self, *args):
        pass

    def _reply(self, status, body):
        data = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def _record(self):
        length = int(self.headers.get("Content-Length") or 0)
        body = json.loads(self.rfile.read(length)) if length else None
        _Handler.calls.append((self.command, self.path, dict(self.headers), body))
        return body

    def do_GET(self):
        self._record()
        if self.path == "/health":
            return self._reply(200, {"status": "ok", "version": "0.1.0"})
        if self.path.startswith("/v1/memories/redirect"):
            self.send_response(302)
            self.send_header("Location", f"http://127.0.0.1:{self.server.server_port}/elsewhere")
            self.send_header("Content-Length", "0")
            self.end_headers()
            return None
        if self.headers.get("Authorization") != "Bearer cvx_test":
            return self._reply(401, {"error": {"code": "unauthorized", "message": "no", "request_id": "r1"}})
        if self.path.startswith("/v1/events/stream"):
            n = sum(1 for c in _Handler.calls if c[1].startswith("/v1/events/stream"))
            ev = {"id": n, "cursor": f"e1.9.{n}", "event_type": "memory.created", "memory_id": f"m{n}",
                  "occurred_at": "2026-12-03T00:00:00Z"}
            nl = chr(10)
            text = (": keep-alive" + nl + nl + f"id: e1.9.{n}" + nl + "event: memory.created" + nl
                    + "data: " + json.dumps(ev) + nl + nl)
            if n == 1:
                text += "id: e1.20.0" + nl + nl  # checkpoint: resume position past skipped events
            if n == 3:
                text = "event: error" + nl + 'data: {"code":"cursor_expired"}' + nl + nl
            data = text.encode()
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)
            return None
        if self.path.startswith("/v1/events"):
            return self._reply(200, {"events": [{"id": 1}], "next_cursor": "e1.4.0", "has_more": False})
        if self.path.startswith("/v1/snapshots/s1/memories"):
            page2 = "cursor=m2" in self.path
            return self._reply(200, {"snapshot_id": "s1",
                                     "items": [{"memory": {"id": "m3" if page2 else "m2"}}],
                                     "next_cursor": None if page2 else "m2"})
        self._reply(200, {"id": "m1", "path": self.path})

    def do_POST(self):
        body = self._record()
        if self.path == "/v1/lifecycle/apply":
            return self._reply(200, {"dry_run": body["dry_run"], "results": [], "applied": 0,
                                     "would_apply": 0, "skipped": 0})
        if self.path == "/v1/query":
            return self._reply(200, {"table": "memories",
                                     "columns": [{"name": "content", "type": "text"},
                                                 {"name": "version", "type": "integer"}],
                                     "rows": [["annual", 2]], "row_count": 1, "has_more": False,
                                     "snapshot_time": "2026-12-03T00:00:00Z", "took_ms": 1})
        if self.path == "/v1/memories/batch":
            if any(m.get("content") == "" for m in body["memories"]):
                return self._reply(400, {
                    "atomic": True, "committed": False, "created": 0, "idempotent_replays": 0,
                    "deduplicated": 0, "failed": 1,
                    "results": [{"index": 0, "error": {"code": "validation_error", "message": "content"}}],
                    "error": {"code": "batch_rejected", "message": "rejected", "request_id": "r2"}})
            if body["memories"][0].get("content") == "oversized":
                return self._reply(400, {"error": {"code": "bad_request", "message": "too many"}})
            return self._reply(201, {"atomic": body["atomic"], "committed": True, "created": len(body["memories"]),
                                     "idempotent_replays": 0, "deduplicated": 0, "failed": 0,
                                     "results": [{"index": i, "status": "created", "id": f"m{i}"}
                                                 for i in range(len(body["memories"]))]})
        self._reply(201, {"status": "created", "memory": {"id": "m1", **body}})

    def do_PATCH(self):
        body = self._record()
        self._reply(200, {"id": "m1", "patch": body})

    def do_DELETE(self):
        self._record()
        self._reply(200, {"id": "m1", "purged": "purge=true" in self.path, "version": 2})


class MockTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.srv = HTTPServer(("127.0.0.1", 0), _Handler)
        threading.Thread(target=cls.srv.serve_forever, daemon=True).start()
        cls.url = f"http://127.0.0.1:{cls.srv.server_port}"

    @classmethod
    def tearDownClass(cls):
        cls.srv.shutdown()

    def setUp(self):
        _Handler.calls.clear()
        self.db = Persistora(self.url, api_key="cvx_test")

    def test_health_needs_no_auth(self):
        self.assertEqual(Persistora(self.url).health()["status"], "ok")

    def test_create_sends_idempotency_header_and_omits_nulls(self):
        self.db.memories.create("semantic", "hello", importance=0.5, idempotency_key="k1",
                                occurred_at=datetime(2026, 1, 1, tzinfo=timezone.utc))
        method, path, headers, body = _Handler.calls[-1]
        self.assertEqual((method, path), ("POST", "/v1/memories"))
        self.assertEqual(headers.get("Idempotency-Key"), "k1")
        self.assertEqual(headers.get("Authorization"), "Bearer cvx_test")
        self.assertNotIn("metadata", body)
        self.assertEqual(body["occurred_at"], "2026-01-01T00:00:00+00:00")

    def test_create_batch_sends_items_and_returns_results(self):
        r = self.db.memories.create_batch([
            {"memory_type": "semantic", "content": "a", "idempotency_key": "k1", "metadata": None},
            {"memory_type": "episodic", "content": "b"},
        ], atomic=False)
        method, path, headers, body = _Handler.calls[-1]
        self.assertEqual((method, path), ("POST", "/v1/memories/batch"))
        self.assertIsNone(headers.get("Idempotency-Key"))
        self.assertFalse(body["atomic"])
        self.assertEqual(body["memories"][0], {"memory_type": "semantic", "content": "a", "idempotency_key": "k1"})
        self.assertEqual(r["created"], 2)
        self.assertEqual([x["id"] for x in r["results"]], ["m0", "m1"])

    def test_create_batch_returns_rejected_atomic_batch(self):
        r = self.db.memories.create_batch([{"memory_type": "semantic", "content": ""}])
        self.assertFalse(r["committed"])
        self.assertEqual(r["results"][0]["error"]["code"], "validation_error")
        # Other errors still raise.
        with self.assertRaises(PersistoraError) as ctx:
            self.db.memories.create_batch([{"memory_type": "semantic", "content": "oversized"}])
        self.assertEqual(ctx.exception.code, "bad_request")
        self.assertEqual(ctx.exception.body["error"]["code"], "bad_request")

    def test_invalid_memory_type(self):
        with self.assertRaises(ValueError):
            self.db.memories.create("bogus", "x")

    def test_naive_datetime_rejected(self):
        with self.assertRaises(ValueError):
            self.db.memories.create("semantic", "x", occurred_at=datetime(2026, 1, 1))

    def test_update_can_clear_fields(self):
        self.db.memories.update("m1", valid_to=None, importance=0.2)
        body = _Handler.calls[-1][3]
        self.assertIn("valid_to", body)
        self.assertIsNone(body["valid_to"])
        self.assertNotIn("expires_at", body)

    def test_search_builds_filters(self):
        self.db.memories.search("q", memory_types=["semantic"], metadata={"a": 1}, limit=3)
        body = _Handler.calls[-1][3]
        self.assertEqual(body["filters"], {"memory_types": ["semantic"], "metadata": {"a": 1}})
        self.assertEqual(body["limit"], 3)

    def test_delete_purge_query(self):
        self.assertTrue(self.db.memories.delete("m1", purge=True)["purged"])

    def test_api_error_is_raised(self):
        with self.assertRaises(PersistoraError) as cm:
            Persistora(self.url, api_key="cvx_wrong").memories.get("m1")
        self.assertEqual(cm.exception.status, 401)
        self.assertEqual(cm.exception.code, "unauthorized")
        self.assertEqual(cm.exception.request_id, "r1")

    def test_agent_governance_requests(self):
        self.db.agents.update("a1", disabled=True, rate_limit_per_minute=30)
        method, path, _, body = _Handler.calls[-1]
        self.assertEqual((method, path), ("PATCH", "/v1/agents/a1"))
        self.assertEqual(body, {"disabled": True, "rate_limit_per_minute": 30})
        self.db.agents.rotate_key("a1", revoke_existing=False)
        method, path, _, body = _Handler.calls[-1]
        self.assertEqual((method, path), ("POST", "/v1/agents/a1/keys"))
        self.assertEqual(body, {"revoke_existing": False})
        self.db.agents.revoke_key("a1", "k1")
        self.assertEqual(_Handler.calls[-1][:2], ("DELETE", "/v1/agents/a1/keys/k1"))
        self.db.agents.list(limit=5)
        self.assertEqual(_Handler.calls[-1][:2], ("GET", "/v1/agents?limit=5"))

    def test_search_sends_embedding_space(self):
        self.db.memories.search(embedding=[0.1, 0.2], embedding_model="m", embedding_model_version="v2")
        body = _Handler.calls[-1][3]
        self.assertEqual((body["embedding_model"], body["embedding_model_version"]), ("m", "v2"))

    def test_context_format(self):
        self.db.compile_context(500, "q", format="messages", token_estimator="approx_utf8_bytes_div_3")
        body = _Handler.calls[-1][3]
        self.assertEqual((body["format"], body["token_estimator"]), ("messages", "approx_utf8_bytes_div_3"))

    def test_search_sends_vector_strategy(self):
        self.db.memories.search("q", vector_strategy="exact", ef_search=200)
        body = _Handler.calls[-1][3]
        self.assertEqual((body["vector_strategy"], body["ef_search"]), ("exact", 200))
        self.db.memories.search("q")
        self.assertNotIn("vector_strategy", _Handler.calls[-1][3])

    def test_segmentation_requests(self):
        cfg = {"strategy": "turn", "max_tokens": 128, "overlap_tokens": 16}
        self.db.memories.create("episodic", "User: hi\nAssistant: hello", segmentation=cfg)
        self.assertEqual(_Handler.calls[-1][3]["segmentation"], cfg)
        self.db.memories.search("hi", granularity="segment")
        self.assertEqual(_Handler.calls[-1][3]["granularity"], "segment")
        self.db.compile_context(500, "hi", granularity="segment")
        self.assertEqual(_Handler.calls[-1][3]["granularity"], "segment")
        self.db.memories.segments("abc")
        self.assertEqual(_Handler.calls[-1][:2], ("GET", "/v1/memories/abc/segments"))
        self.db.memories.create("episodic", "plain")
        self.assertNotIn("segmentation", _Handler.calls[-1][3])

    def test_intelligence_requests(self):
        fact = {"entity": "customer:acme", "attribute": "billing", "value": "annual"}
        self.db.memories.detect_conflicts(fact=fact, limit=5)
        method, path, _, body = _Handler.calls[-1]
        self.assertEqual((method, path), ("POST", "/v1/memories/conflicts"))
        self.assertEqual(body, {"proposed": {"fact": fact}, "limit": 5})
        with self.assertRaises(ValueError):
            self.db.memories.detect_conflicts()
        with self.assertRaises(ValueError):
            self.db.memories.detect_conflicts(fact=fact, memory_id="m1")
        self.db.memories.consolidation(entity="customer:acme", limit=10)
        self.assertEqual(_Handler.calls[-1][:2], ("POST", "/v1/memories/consolidation"))
        self.assertEqual(_Handler.calls[-1][3], {"entity": "customer:acme", "limit": 10})
        self.db.memories.consolidation()
        self.assertEqual(_Handler.calls[-1][3], {})
        self.db.memories.supersede("m1", "m2", reason="changed")
        method, path, _, body = _Handler.calls[-1]
        self.assertEqual((method, path), ("POST", "/v1/memories/m1/supersede"))
        self.assertEqual(body, {"superseded_by": "m2", "reason": "changed"})
        self.db.memories.relate("m1", "m2", "derived_from")
        self.assertEqual(_Handler.calls[-1][3], {"target_id": "m2", "relation_type": "derived_from"})
        with self.assertRaises(ValueError):
            self.db.memories.relate("m1", "m2", "supersedes")
        self.db.memories.relationships("m1", depth=2, types=["supports", "related_to"])
        self.assertEqual(_Handler.calls[-1][:2],
                         ("GET", "/v1/memories/m1/relationships?depth=2&types=supports%2Crelated_to"))
        self.db.compile_context(300, "billing", entity="customer:acme")
        method, path, _, body = _Handler.calls[-1]
        self.assertEqual((method, path), ("POST", "/v1/context/compile"))
        self.assertEqual(body, {"query": "billing", "max_tokens": 300, "entity": "customer:acme"})
        self.db.memories.create("semantic", "x", fact=fact)
        self.assertEqual(_Handler.calls[-1][3]["fact"], fact)
        self.db.memories.update("m1", fact=None)
        self.assertIsNone(_Handler.calls[-1][3]["fact"])

    def test_listing_stats_and_audit_requests(self):
        owner = "0190f2a4-0000-7000-8000-000000000001"
        self.db.memories.list(limit=2, owner=owner, has_fact=True, fact_entity="customer:acme")
        self.assertEqual(_Handler.calls[-1][:2],
                         ("GET", f"/v1/memories?limit=2&owner={owner}&has_fact=true&fact_entity=customer%3Aacme"))
        self.db.stats()
        self.assertEqual(_Handler.calls[-1][:2], ("GET", "/v1/stats"))
        self.db.audit(limit=5, before_id=10, action="memory.create", outcome="denied")
        self.assertEqual(_Handler.calls[-1][:2],
                         ("GET", "/v1/audit?limit=5&before_id=10&action=memory.create&outcome=denied"))

    def test_query_sends_bound_params(self):
        rows = self.db.query_objects("SELECT content, version FROM memories WHERE entity = $1", ["customer-1"])
        self.assertEqual(rows, [{"content": "annual", "version": 2}])
        self.assertEqual(_Handler.calls[-1][:2], ("POST", "/v1/query"))
        self.assertEqual(_Handler.calls[-1][3],
                         {"sql": "SELECT content, version FROM memories WHERE entity = $1", "params": ["customer-1"]})
        with self.assertRaises(ValueError):
            self.db.query("SELECT 1", [None])
        with self.assertRaises(ValueError):
            self.db.query("  ")

    def test_event_feed_requests(self):
        page = self.db.events.list(after="now", limit=10, types=["memory.created", "relation.created"])
        self.assertEqual(page["next_cursor"], "e1.4.0")
        self.assertEqual(_Handler.calls[-1][:2],
                         ("GET", "/v1/events?after=now&limit=10&types=memory.created%2Crelation.created"))
        self.assertEqual([e["id"] for e in self.db.events.iter()], [1])

    def test_event_stream_resumes_with_last_event_id(self):
        got = []
        with self.assertRaises(PersistoraError) as cm:
            for ev in self.db.events.stream(after="now"):
                got.append(ev["memory_id"])
        self.assertEqual(cm.exception.code, "cursor_expired")
        self.assertEqual(cm.exception.status, 410)
        self.assertEqual(got, ["m1", "m2"])
        streams = [(c[1], {k.lower(): v for k, v in c[2].items()})
                   for c in _Handler.calls if c[1].startswith("/v1/events/stream")]
        self.assertEqual(streams[0][0], "/v1/events/stream?after=now")
        self.assertNotIn("last-event-id", streams[0][1])
        # The checkpoint moved the resume position past the first event.
        self.assertEqual(streams[1][1].get("last-event-id"), "e1.20.0")
        self.assertEqual(streams[2][1].get("last-event-id"), "e1.9.2")

    def test_lifecycle_apply_is_a_dry_run_by_default(self):
        preview = {"recommendations": [
            {"policy_id": "p", "memory_id": "m1", "memory_version": 3, "can_apply": True},
            {"policy_id": "p", "memory_id": "m2", "memory_version": 1, "can_apply": False}]}
        items = self.db.lifecycle.items_from(preview)
        self.assertEqual(items, [{"policy_id": "p", "memory_id": "m1", "expected_version": 3}])
        self.assertTrue(self.db.lifecycle.apply(items)["dry_run"])
        self.assertEqual(_Handler.calls[-1][1], "/v1/lifecycle/apply")
        self.assertEqual(_Handler.calls[-1][3], {"items": items, "dry_run": True})
        self.assertFalse(self.db.lifecycle.apply(items, dry_run=False)["dry_run"])
        self.db.lifecycle.set_enabled("p/1", False)
        self.assertEqual(_Handler.calls[-1][:2], ("PATCH", "/v1/lifecycle/policies/p%2F1"))
        self.assertEqual(_Handler.calls[-1][3], {"enabled": False})

    def test_snapshot_pages_and_escaped_ids(self):
        got = [i["memory"]["id"] for i in self.db.snapshots.iter_memories("s1", page_size=1)]
        self.assertEqual(got, ["m2", "m3"])
        self.assertEqual(_Handler.calls[-1][1], "/v1/snapshots/s1/memories?limit=1&cursor=m2")
        self.db.snapshots.create("before", filters={"memory_types": ["semantic"]})
        self.assertEqual(_Handler.calls[-1][:2], ("POST", "/v1/snapshots"))
        self.assertEqual(_Handler.calls[-1][3], {"name": "before", "filters": {"memory_types": ["semantic"]}})
        self.db.snapshots.search("a/b", "billing", limit=3)
        self.assertEqual(_Handler.calls[-1][1], "/v1/snapshots/a%2Fb/search")
        self.assertEqual(_Handler.calls[-1][3], {"query": "billing", "limit": 3})

    def test_branch_requests(self):
        self.db.branches.create("s1", "what-if", description="trial")
        self.assertEqual(_Handler.calls[-1][:2], ("POST", "/v1/branches"))
        self.assertEqual(_Handler.calls[-1][3], {"snapshot_id": "s1", "name": "what-if", "description": "trial"})
        self.db.branches.add("b/1", "semantic", "new plan", importance=0.5)
        self.assertEqual(_Handler.calls[-1][1], "/v1/branches/b%2F1/changes")
        self.assertEqual(_Handler.calls[-1][3], {"kind": "add", "memory": {
            "memory_type": "semantic", "content": "new plan", "importance": 0.5}})
        self.db.branches.override("b1", "m1", content="annual", confidence=None)
        self.assertEqual(_Handler.calls[-1][3], {"kind": "override", "memory_id": "m1",
                                                 "changes": {"content": "annual"}})
        self.db.branches.hide("b1", "m2")
        self.assertEqual(_Handler.calls[-1][3], {"kind": "hide", "memory_id": "m2"})
        self.db.branches.compare("b1")
        self.assertEqual(_Handler.calls[-1][:2], ("GET", "/v1/branches/b1/compare"))
        items = [{"change_id": "c1", "token": "0" * 32}]
        self.db.branches.merge("b1", items)
        self.assertEqual(_Handler.calls[-1][1], "/v1/branches/b1/merge")
        self.assertEqual(_Handler.calls[-1][3], {"items": items})
        self.db.branches.revert("b1", "c/1")
        self.assertEqual(_Handler.calls[-1][:2], ("DELETE", "/v1/branches/b1/changes/c%2F1"))
        self.db.branches.delete("b1")
        self.assertEqual(_Handler.calls[-1][:2], ("DELETE", "/v1/branches/b1"))

    def test_identity_requests(self):
        self.db.agents.bind_identity("a/1", issuer="https://idp.example.test", subject="svc-7")
        self.assertEqual(_Handler.calls[-1][:2], ("POST", "/v1/agents/a%2F1/identities"))
        self.assertEqual(_Handler.calls[-1][3], {"issuer": "https://idp.example.test", "subject": "svc-7"})
        self.db.agents.identities("a1")
        self.assertEqual(_Handler.calls[-1][:2], ("GET", "/v1/agents/a1/identities"))
        # Ids are one path segment each: "/" and ".." cannot reach another route.
        self.db.agents.revoke_key("../memories", "k/1")
        self.assertEqual(_Handler.calls[-1][1], "/v1/agents/..%2Fmemories/keys/k%2F1")
        self.db.memories.get("x/../y")
        self.assertEqual(_Handler.calls[-1][1].split("?")[0], "/v1/memories/x%2F..%2Fy")
        self.db.agents.revoke_identity("a1", "i/1")
        self.assertEqual(_Handler.calls[-1][:2], ("DELETE", "/v1/agents/a1/identities/i%2F1"))

    def test_redirects_are_not_followed(self):
        # The key must never be re-sent to a redirect target (same or another host).
        with self.assertRaises(PersistoraError) as cm:
            self.db.memories.get("redirect")
        self.assertEqual(cm.exception.status, 302)
        self.assertFalse(any(path == "/elsewhere" for _, path, _, _ in _Handler.calls))

    def test_transport_error(self):
        with self.assertRaises(PersistoraError) as cm:
            Persistora("http://127.0.0.1:1", api_key="cvx_x", timeout=2).memories.get("m1")
        self.assertIsNone(cm.exception.status)


@unittest.skipUnless(os.environ.get("PERSISTORA_TEST_URL") and os.environ.get("PERSISTORA_TEST_ADMIN_TOKEN"),
                     "live server not configured")
class LiveTests(unittest.TestCase):
    def setUp(self):
        url = os.environ["PERSISTORA_TEST_URL"]
        op = Persistora(url, admin_token=os.environ["PERSISTORA_TEST_ADMIN_TOKEN"])
        t = op.create_tenant(f"py-{uuid.uuid4().hex[:12]}")
        self.db = Persistora(url, api_key=t["api_key"])

    def test_round_trip(self):
        r = self.db.memories.create("semantic", "Python SDK live test fact", importance=0.7)
        mid = r["memory"]["id"]
        self.assertEqual(r["status"], "created")
        self.assertEqual(self.db.memories.get(mid)["content"], "Python SDK live test fact")
        self.db.memories.update(mid, content="Python SDK live test fact (corrected)", change_reason="test")
        versions = list(self.db.memories.iter_versions(mid, page_size=1))
        self.assertEqual([v["version"] for v in versions], [1, 2])
        hits = self.db.memories.search("live test fact")["results"]
        self.assertEqual(hits[0]["memory"]["id"], mid)
        with self.assertRaises(PersistoraError) as cm:
            self.db.memories.update(mid, importance=0.1, expected_version=1)
        self.assertEqual(cm.exception.code, "version_conflict")
        self.db.memories.delete(mid)
        with self.assertRaises(PersistoraError) as cm:
            self.db.memories.get(mid)
        self.assertEqual(cm.exception.status, 404)

    def test_agent_key_rotation_live(self):
        url = os.environ["PERSISTORA_TEST_URL"]
        created = self.db.agents.create(f"py-agent-{uuid.uuid4().hex[:8]}", "writer")
        agent_id, old_key = created["agent"]["id"], created["api_key"]
        rotated = self.db.agents.rotate_key(agent_id)
        self.assertEqual(rotated["revoked_keys"], 1)
        with self.assertRaises(PersistoraError) as cm:
            Persistora(url, api_key=old_key).agents.me()
        self.assertEqual(cm.exception.status, 401)
        self.assertEqual(Persistora(url, api_key=rotated["api_key"]).agents.me()["id"], agent_id)
        self.db.agents.disable(agent_id)
        with self.assertRaises(PersistoraError):
            Persistora(url, api_key=rotated["api_key"]).agents.me()
        self.assertIn(agent_id, [a["id"] for a in self.db.agents.iter_all(page_size=1)])
        keys = self.db.agents.keys(agent_id)
        self.assertTrue(all("api_key" not in k and "key_hash" not in k for k in keys))

    def test_listing_stats_and_audit_live(self):
        url = os.environ["PERSISTORA_TEST_URL"]
        fact = {"entity": "customer:py", "attribute": "plan", "value": "monthly"}
        ids = [self.db.memories.create("semantic", f"Python listing {i}", deduplicate=False,
                                       fact=fact if i == 0 else None)["memory"]["id"] for i in range(3)]
        listed = [m["id"] for m in self.db.memories.iter_all(page_size=2)]
        self.assertEqual(listed, list(reversed(ids)))  # newest first, across pages
        self.assertEqual([m["id"] for m in self.db.memories.iter_all(has_fact=True)], [ids[0]])
        # A reader cannot see the admin's private memory, in the list or in the counts.
        reader = self.db.agents.create(f"py-reader-{uuid.uuid4().hex[:8]}", "reader")
        rdb = Persistora(url, api_key=reader["api_key"])
        secret = self.db.memories.create("episodic", "private note")["memory"]["id"]  # private by default
        self.assertNotIn(secret, [m["id"] for m in rdb.memories.iter_all()])
        self.assertEqual(rdb.stats()["memories"]["private"], 0)
        self.assertIsNone(rdb.stats().get("agents"))
        admin_stats = self.db.stats()
        self.assertEqual(admin_stats["scope"], "tenant")
        self.assertGreaterEqual(admin_stats["memories"]["live"], 4)
        events = list(self.db.iter_audit(page_size=2, action="memory.create"))
        self.assertGreaterEqual(len(events), 4)
        self.assertTrue(all("content" not in json.dumps(e["details"] or {}) for e in events))
        self.assertEqual(rdb.audit()["scope"], "own_agent")


if __name__ == "__main__":
    unittest.main()
