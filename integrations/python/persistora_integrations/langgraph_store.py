"""LangGraph long-term memory store backed by Persistora DB.

``PersistoraStore`` implements LangGraph's ``BaseStore`` (``get``/``put``/``delete``/
``search``/``list_namespaces`` and their async forms), so any graph compiled with
``graph.compile(store=PersistoraStore(...))`` and any node that takes ``store`` gets
durable, per-agent, audited memory:

* each ``(namespace, key)`` item is one Persistora memory owned by the agent whose API
  key the store uses; the item's value is the memory content (canonical JSON);
* ``put`` on an existing key is a **versioned update** (the previous value stays in
  ``/v1/memories/{id}/versions``); ``delete`` is a soft delete; nothing is ever purged;
* ``search`` with a ``query`` uses Persistora's hybrid search (keyword, plus vectors when
  the server has an embedding provider); without one it lists by namespace prefix;
* items are private to the agent unless the store is created with ``shared=True``
  (tenant-visible; other agents in the tenant can read but not modify them);
* ``get``/``put``/``delete`` address the store agent's **own** items; ``search`` returns
  every item the agent may read, including items other agents shared with the tenant.

Limits (by design, documented): at most 100 results per search (``offset + limit``),
values up to the server's content limit (64 KiB by default), ``filter`` supports
top-level equality only, TTLs are not supported (use Persistora lifecycle policies),
``list_namespaces`` scans the agent's readable memories (fine for thousands, not millions).
"""

from __future__ import annotations

import asyncio
import json
from datetime import datetime, timezone
from typing import Any, Dict, Iterable, List, Optional, Tuple

from langgraph.store.base import (
    BaseStore,
    GetOp,
    Item,
    ListNamespacesOp,
    PutOp,
    SearchItem,
    SearchOp,
)

from .core import AgentMemory, translate_error

_MD = "langgraph"  # metadata key that holds the item address
_SEP = "."  # LangGraph forbids "." inside namespace labels, so the join is unambiguous
MAX_RESULTS = 100


def _ns(namespace: Tuple[str, ...]) -> str:
    for label in namespace:
        if not isinstance(label, str) or not label or _SEP in label:
            raise ValueError(f"invalid namespace label: {label!r}")
    return _SEP.join(namespace)


def _prefixes(namespace: Tuple[str, ...]) -> List[str]:
    return [_SEP.join(namespace[: i + 1]) for i in range(len(namespace))]


def _ts(v: Optional[str]) -> datetime:
    if not v:
        return datetime.now(timezone.utc)
    return datetime.fromisoformat(v.replace("Z", "+00:00"))


def _to_item(m: Dict[str, Any], score: Optional[float] = None):
    addr = (m.get("metadata") or {}).get(_MD) or {}
    ns = tuple(addr.get("ns", "").split(_SEP)) if addr.get("ns") else tuple()
    try:
        value = json.loads(m["content"])
    except ValueError:
        value = {"content": m["content"]}
    common = dict(namespace=ns, key=addr.get("key", m["id"]), value=value,
                  created_at=_ts(m.get("created_at")), updated_at=_ts(m.get("updated_at")))
    if score is None:
        return Item(**common)
    return SearchItem(score=score, **common)


class PersistoraStore(BaseStore):
    """A LangGraph ``BaseStore`` over one agent's Persistora memories."""

    supports_ttl = False

    def __init__(self, memory: AgentMemory, *, shared: bool = False,
                 memory_type: str = "semantic"):
        self.memory = memory
        self.client = memory.client
        self.shared = shared
        self.memory_type = memory_type

    # ---- addressing -------------------------------------------------------------
    def _find(self, namespace: Tuple[str, ...], key: str) -> Optional[Dict[str, Any]]:
        md = {_MD: {"ns": _ns(namespace), "key": key}}
        r = self.client.memories.search(None, limit=MAX_RESULTS, metadata=md,
                                        agent_ids=[self.memory.agent_id()])
        hits = [h["memory"] for h in r.get("results", [])]
        # The newest live memory for this address wins (there is normally exactly one).
        hits.sort(key=lambda m: (m.get("updated_at", ""), m["id"]), reverse=True)
        return hits[0] if hits else None

    # ---- ops --------------------------------------------------------------------
    def _get(self, op: GetOp) -> Optional[Item]:
        m = self._find(op.namespace, op.key)
        return _to_item(m) if m else None

    def _put(self, op: PutOp) -> None:
        existing = self._find(op.namespace, op.key)
        if op.value is None:
            if existing:
                self.client.memories.delete(existing["id"])
            return
        content = json.dumps(op.value, sort_keys=True, ensure_ascii=False, default=str)
        md = {_MD: {"ns": _ns(op.namespace), "key": op.key, "prefixes": _prefixes(op.namespace)}}
        if existing:
            if existing["content"] != content:
                self.client.memories.update(existing["id"], content=content,
                                            expected_version=existing["version"],
                                            change_reason="langgraph put")
            return
        self.client.memories.create(self.memory_type, content, metadata=md, shared=self.shared,
                                    source="langgraph", deduplicate=False)

    def _search(self, op: SearchOp) -> List[SearchItem]:
        want = op.offset + op.limit
        if want > MAX_RESULTS:
            raise ValueError(f"offset + limit must be <= {MAX_RESULTS}")
        md: Dict[str, Any] = {_MD: {"prefixes": [_SEP.join(op.namespace_prefix)]}} if op.namespace_prefix else {}
        r = self.client.memories.search(op.query or None, limit=MAX_RESULTS if op.filter else want,
                                        metadata=md or None)
        out: List[SearchItem] = []
        for h in r.get("results", []):
            m = h["memory"]
            if _MD not in (m.get("metadata") or {}):
                continue
            item = _to_item(m, float(h.get("score", 0.0)))
            if op.filter and any(item.value.get(k) != v for k, v in op.filter.items()):
                continue
            out.append(item)
        if not op.query:  # no relevance signal: newest first, deterministic
            out.sort(key=lambda i: (i.updated_at, i.key), reverse=True)
        return out[op.offset: want]

    def _list_namespaces(self, op: ListNamespacesOp) -> List[Tuple[str, ...]]:
        seen = set()
        for m in self.client.memories.iter_all(page_size=100):
            addr = (m.get("metadata") or {}).get(_MD)
            if not addr or not addr.get("ns"):
                continue
            ns = tuple(addr["ns"].split(_SEP))
            ok = True
            for cond in op.match_conditions or ():
                path = tuple(cond.path)
                part = ns[: len(path)] if cond.match_type == "prefix" else ns[-len(path):]
                if len(ns) < len(path) or any(p != "*" and p != q for p, q in zip(path, part)):
                    ok = False
                    break
            if ok:
                seen.add(ns[: op.max_depth] if op.max_depth else ns)
        return sorted(seen)[op.offset: op.offset + op.limit]

    def batch(self, ops: Iterable[Any]) -> List[Any]:
        results: List[Any] = []
        try:
            for op in ops:
                if isinstance(op, GetOp):
                    results.append(self._get(op))
                elif isinstance(op, PutOp):
                    results.append(self._put(op))
                elif isinstance(op, SearchOp):
                    results.append(self._search(op))
                elif isinstance(op, ListNamespacesOp):
                    results.append(self._list_namespaces(op))
                else:
                    raise ValueError(f"unsupported operation: {type(op).__name__}")
        except ValueError:
            raise
        except Exception as e:  # noqa: BLE001
            raise translate_error(e) from None
        return results

    async def abatch(self, ops: Iterable[Any]) -> List[Any]:
        return await asyncio.to_thread(self.batch, list(ops))
