"""In-memory TEST DOUBLE of the subset of the ``persistora`` client the adapters use.

It exists so adapter logic can be unit-tested without a server. It models the rules the
adapters depend on (private vs tenant visibility, owner-only writes, reader role, 404 for
unreadable, versioned updates, metadata containment, structured-fact conflicts) but it is
NOT Persistora: ranking, validation and every guarantee are verified only by the live
tests (``test_live.py``) against a real server.
"""

from __future__ import annotations

import itertools
import uuid
from datetime import datetime, timezone

from persistora import PersistoraError

_clock = itertools.count(1)


def _now():
    # Strictly increasing timestamps so ordering is deterministic.
    return datetime.fromtimestamp(1_800_000_000 + next(_clock), timezone.utc).isoformat()


def contains(a, b):
    if isinstance(b, dict):
        return isinstance(a, dict) and all(k in a and contains(a[k], v) for k, v in b.items())
    if isinstance(b, list):
        return isinstance(a, list) and all(any(contains(x, y) for x in a) for y in b)
    return a == b


class Tenant:
    def __init__(self):
        self.memories = {}
        self.versions = {}

    def client(self, name, role="writer"):
        return FakePersistora(self, str(uuid.uuid4()), name, role)


class _Agents:
    def __init__(self, c):
        self.c = c

    def me(self):
        return {"id": self.c.agent_id, "name": self.c.name, "role": self.c.role}


class _Memories:
    def __init__(self, c):
        self.c, self.t = c, c.tenant

    def _readable(self, m):
        return m["deleted_at"] is None and (m["visibility"] == "tenant" or m["agent_id"] == self.c.agent_id)

    def _get_mod(self, memory_id):
        m = self.t.memories.get(memory_id)
        if not m or not self._readable(m):
            raise PersistoraError(404, "not_found", "memory not found")
        if m["agent_id"] != self.c.agent_id and self.c.role != "admin":
            raise PersistoraError(403, "forbidden", "not the owner")
        return m

    def create(self, memory_type, content, *, metadata=None, shared=False, fact=None, **kw):
        if self.c.role == "reader":
            raise PersistoraError(403, "forbidden", "reader role cannot write")
        now = _now()
        m = {"id": str(uuid.uuid4()), "agent_id": self.c.agent_id, "memory_type": memory_type,
             "content": content, "metadata": metadata or {}, "visibility": "tenant" if shared else "private",
             "fact": fact, "version": 1, "created_at": now, "updated_at": now, "deleted_at": None,
             "valid_to": None, "user_id": kw.get("user_id")}
        self.t.memories[m["id"]] = m
        self.t.versions[m["id"]] = [dict(m)]
        return {"status": "created", "memory": dict(m)}

    def update(self, memory_id, *, expected_version=None, content=None, metadata=None, **kw):
        m = self._get_mod(memory_id)
        if expected_version is not None and expected_version != m["version"]:
            raise PersistoraError(409, "version_conflict", "stale")
        if content is not None:
            m["content"] = content
        if metadata is not None:
            m["metadata"] = metadata
        m["version"] += 1
        m["updated_at"] = _now()
        self.t.versions[memory_id].append(dict(m))
        return dict(m)

    def delete(self, memory_id, purge=False):
        m = self._get_mod(memory_id)
        m["deleted_at"] = _now()
        return {"deleted": True}

    def get(self, memory_id, **kw):
        m = self.t.memories.get(memory_id)
        if not m or not self._readable(m):
            raise PersistoraError(404, "not_found", "memory not found")
        return dict(m)

    def search(self, query=None, *, limit=None, memory_types=None, agent_ids=None, metadata=None,
               entity=None, user_id=None, **kw):
        terms = [w for w in (query or "").lower().split() if w]
        hits = []
        for m in self.t.memories.values():
            if not self._readable(m) or m["valid_to"] is not None:
                continue
            if memory_types and m["memory_type"] not in memory_types:
                continue
            if agent_ids and m["agent_id"] not in agent_ids:
                continue
            if metadata and not contains(m["metadata"], metadata):
                continue
            if entity and (not m["fact"] or m["fact"]["entity"] != entity):
                continue
            score = sum(m["content"].lower().count(t) for t in terms) if terms else 1.0
            if terms and score == 0:
                continue
            hits.append({"memory": dict(m), "score": float(score), "breakdown": {}})
        hits.sort(key=lambda h: (-h["score"], h["memory"]["created_at"], h["memory"]["id"]))
        return {"results": hits[: limit or 10]}

    def detect_conflicts(self, *, fact, **kw):
        out = []
        for m in self.t.memories.values():
            f = m["fact"]
            if not self._readable(m) or not f or m["valid_to"] is not None:
                continue
            if (f["entity"].lower(), f["attribute"].lower()) != (fact["entity"].lower(), fact["attribute"].lower()):
                continue
            same = f["value"] == fact["value"]
            out.append({"existing_memory_id": m["id"], "existing_agent_id": m["agent_id"],
                        "existing_version": m["version"],
                        "conflict_type": "duplicate" if same else "contradiction",
                        "recommended_resolution": "skip_duplicate" if same else "supersede_existing",
                        "explanation": f"{f['attribute']}: {f['value']} vs {fact['value']}"})
        return {"conflicts": out}

    def supersede(self, memory_id, superseded_by, *, expected_version=None, reason=None):
        m = self._get_mod(memory_id)
        m["valid_to"] = _now()
        m["version"] += 1
        self.t.versions[memory_id].append(dict(m))
        return dict(m)

    def iter_versions(self, memory_id, page_size=100):
        self.get(memory_id)
        return iter([dict(v) for v in self.t.versions[memory_id]])

    def iter_all(self, page_size=100, **filters):
        return iter([dict(m) for m in self.t.memories.values() if self._readable(m)])


class FakePersistora:
    def __init__(self, tenant, agent_id, name, role):
        self.tenant, self.agent_id, self.name, self.role = tenant, agent_id, name, role
        self.agents = _Agents(self)
        self.memories = _Memories(self)

    def compile_context(self, max_tokens, query=None, *, entity=None, metadata=None, format=None, **kw):
        hits = self.memories.search(query, limit=50, entity=entity, metadata=metadata)["results"]
        lines, used, items = [], 0, []
        for h in hits:
            cost = len(h["memory"]["content"]) // 4 + 1
            if used + cost > max_tokens:
                continue
            used += cost
            items.append(h["memory"])
            lines.append(f"- {h['memory']['content']}")
        groups = {}
        for m in items:
            if m.get("fact"):
                k = (m["fact"]["entity"].lower(), m["fact"]["attribute"].lower())
                groups.setdefault(k, []).append(m)
        conflicts = [{"entity": k[0], "attribute": k[1], "memory_ids": [m["id"] for m in ms]}
                     for k, ms in groups.items() if len({str(m["fact"]["value"]) for m in ms}) > 1]
        return {"context": "\n".join(lines), "items": items, "estimated_tokens": used,
                "conflicts": conflicts, "omitted": []}
