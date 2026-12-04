"""Standard-library HTTP client for the Persistora DB REST API (/v1)."""

from __future__ import annotations

import json
import urllib.error
import urllib.parse
import urllib.request
from datetime import datetime
from typing import Any, Dict, Iterable, List, Optional

RELATION_TYPES = ("supersedes", "contradicts", "supports", "derived_from", "related_to",
                  "duplicate_of")
MEMORY_TYPES = ("episodic", "semantic", "procedural", "working")
_UNSET = object()


class _NoRedirect(urllib.request.HTTPRedirectHandler):
    """The Persistora API never redirects. urllib would otherwise re-send every request
    header, including ``Authorization``, to whatever host a redirect names."""

    def redirect_request(self, req, fp, code, msg, headers, newurl):  # noqa: D401
        return None


_OPENER = urllib.request.build_opener(_NoRedirect)


class PersistoraError(Exception):
    """An error returned by the Persistora API (or a transport failure, status=None)."""

    def __init__(self, status: Optional[int], code: str, message: str, request_id: Optional[str] = None,
                 body: Any = None):
        super().__init__(f"{status} {code}: {message}")
        self.status = status
        self.code = code
        self.message = message
        self.request_id = request_id
        #: The parsed JSON error body (e.g. per-item results of a rejected batch).
        self.body = body


def _iso(v: Any) -> Any:
    if isinstance(v, datetime):
        if v.tzinfo is None:
            raise ValueError("datetimes must be timezone-aware")
        return v.isoformat()
    return v


def _clean(d: Dict[str, Any]) -> Dict[str, Any]:
    return {k: _iso(v) for k, v in d.items() if v is not None}


class _Http:
    def __init__(self, base_url: str, api_key: Optional[str], admin_token: Optional[str], timeout: float):
        self.base = base_url.rstrip("/")
        self.api_key = api_key
        self.admin_token = admin_token
        self.timeout = timeout

    def request(self, method: str, path: str, body: Any = None, query: Optional[Dict[str, Any]] = None,
                token: Optional[str] = None, headers: Optional[Dict[str, str]] = None, auth: bool = True) -> Any:
        url = self.base + path
        if query:
            q = {k: ("true" if v is True else "false" if v is False else _iso(v)) for k, v in query.items() if v is not None}
            if q:
                url += "?" + urllib.parse.urlencode(q)
        data = None
        hdrs = {"Accept": "application/json"}
        if headers:
            hdrs.update(headers)
        if body is not None:
            data = json.dumps(body).encode("utf-8")
            hdrs["Content-Type"] = "application/json"
        if auth:
            tok = token or self.api_key
            if not tok:
                raise PersistoraError(None, "missing_credential", "an API key is required")
            hdrs["Authorization"] = f"Bearer {tok}"
        req = urllib.request.Request(url, data=data, method=method, headers=hdrs)
        try:
            # A 3xx surfaces as an HTTPError (status 3xx) instead of being followed.
            with _OPENER.open(req, timeout=self.timeout) as resp:
                raw = resp.read()
                return json.loads(raw) if raw else None
        except urllib.error.HTTPError as e:
            raw = e.read()
            try:
                parsed = json.loads(raw)
                err = parsed["error"]
                raise PersistoraError(e.code, err.get("code", "unknown"), err.get("message", ""), err.get("request_id"),
                                    body=parsed) from None
            except (ValueError, KeyError, TypeError):
                raise PersistoraError(e.code, "unknown", raw.decode("utf-8", "replace")[:200]) from None
        except urllib.error.URLError as e:
            raise PersistoraError(None, "transport", str(e.reason)) from None


def _sse_messages(resp) -> Iterable[Dict[str, Any]]:
    """Parse a ``text/event-stream`` response into ``{"id", "event", "data"}`` dicts
    (comments skipped; ``id``-only checkpoints are yielded with ``event`` None)."""
    msg: Dict[str, Any] = {"id": None, "event": None, "data": None}
    seen = False
    for raw in resp:
        line = raw.decode("utf-8", "replace").rstrip("\r\n")
        if line == "":
            if seen:
                yield msg
            msg, seen = {"id": None, "event": None, "data": None}, False
            continue
        if line.startswith(":"):
            continue
        field, _, value = line.partition(":")
        if value.startswith(" "):
            value = value[1:]
        if field == "id":
            msg["id"], seen = value, True
        elif field == "event":
            msg["event"], seen = value, True
        elif field == "data":
            msg["data"] = value if msg["data"] is None else msg["data"] + "\n" + value
            seen = True


class Events:
    """The change feed: committed, content-free events this agent may read, in
    commit-safe order, delivered at least once (deduplicate on ``event["id"]``)."""

    def __init__(self, http: _Http):
        self._http = http

    @staticmethod
    def _query(after, limit, memory_id, types) -> Dict[str, Any]:
        return {"after": after, "limit": limit, "memory_id": memory_id,
                "types": ",".join(types) if types else None}

    def list(self, *, after: Optional[str] = None, limit: Optional[int] = None,
             memory_id: Optional[str] = None, types: Optional[List[str]] = None) -> dict:
        """One page: ``events``, ``next_cursor`` (pass back as ``after``) and ``has_more``.
        ``after="now"`` starts at the current end of the feed."""
        return self._http.request("GET", "/v1/events", query=self._query(after, limit, memory_id, types))

    def iter(self, *, after: Optional[str] = None, page_size: int = 100, follow: bool = False,
             poll_interval: float = 1.0, memory_id: Optional[str] = None,
             types: Optional[List[str]] = None):
        """Yield events page by page. With ``follow=True``, keep polling for new ones."""
        import time
        cursor = after
        while True:
            page = self.list(after=cursor, limit=page_size, memory_id=memory_id, types=types)
            yield from page["events"]
            cursor = page["next_cursor"]
            if not page["has_more"]:
                if not follow:
                    return
                time.sleep(poll_interval)

    def stream(self, *, after: Optional[str] = None, memory_id: Optional[str] = None,
               types: Optional[List[str]] = None, reconnect: bool = True, max_reconnects: int = 5,
               read_timeout: float = 60.0):
        """Yield live events over Server-Sent Events. When the server ends a stream the
        generator reconnects with ``Last-Event-ID`` (no event is lost). Raises
        :class:`PersistoraError` for ``cursor_expired``, ``unauthorized`` and other
        non-transient errors."""
        import time
        last = after
        failures = 0
        while True:
            hdrs = {"Accept": "text/event-stream"}
            if last and last != "now":
                hdrs["Last-Event-ID"] = last
            q = {k: v for k, v in self._query(last, None, memory_id, types).items() if v is not None}
            url = self._http.base + "/v1/events/stream" + ("?" + urllib.parse.urlencode(q) if q else "")
            if not self._http.api_key:
                raise PersistoraError(None, "missing_credential", "an API key is required")
            hdrs["Authorization"] = f"Bearer {self._http.api_key}"
            req = urllib.request.Request(url, method="GET", headers=hdrs)
            try:
                resp = _OPENER.open(req, timeout=read_timeout)
            except urllib.error.HTTPError as e:
                raw = e.read()
                try:
                    err = json.loads(raw)["error"]
                    code, message = err.get("code", "unknown"), err.get("message", "")
                except (ValueError, KeyError, TypeError):
                    code, message = "unknown", raw.decode("utf-8", "replace")[:200]
                if e.code in (502, 503, 504) and failures < max_reconnects:
                    failures += 1
                    time.sleep(min(30.0, 2 ** failures))
                    continue
                raise PersistoraError(e.code, code, message) from None
            except (urllib.error.URLError, OSError) as e:
                if failures < max_reconnects:
                    failures += 1
                    time.sleep(min(30.0, 2 ** failures))
                    continue
                raise PersistoraError(None, "transport", str(getattr(e, "reason", e))) from None
            failures = 0
            transient_end = False
            try:
                for m in _sse_messages(resp):
                    if m["id"] is not None:
                        last = m["id"]
                    if m["event"] == "error":
                        try:
                            code = json.loads(m["data"] or "{}").get("code", "stream_error")
                        except ValueError:
                            code = "stream_error"
                        if code in ("unavailable", "query_timeout"):
                            transient_end = True
                            break
                        status = {"cursor_expired": 410, "unauthorized": 401}.get(code)
                        raise PersistoraError(status, code, f"event stream ended: {code}")
                    if m["event"] and m["data"]:
                        yield json.loads(m["data"])
            except (OSError, ValueError):
                transient_end = True  # connection dropped or timed out: reconnect
            finally:
                resp.close()
            if not reconnect and not transient_end:
                return


class Lifecycle:
    """Memory lifecycle (docs/LIFECYCLE.md): admin-managed policies, a read-only and
    deterministic ``preview`` with reasons, and ``apply`` -- a **dry run unless
    ``dry_run=False``** that re-checks every item under the caller's own rights."""

    def __init__(self, http: _Http):
        self._http = http

    def policies(self) -> List[dict]:
        return self._http.request("GET", "/v1/lifecycle/policies")["policies"]

    def create_policy(self, name: str, action: str, match: Dict[str, Any], *,
                      expire_after_hours: Optional[int] = None,
                      importance_factor: Optional[float] = None,
                      enabled: Optional[bool] = None) -> dict:
        """Create a policy (admin role). ``action``: ``expire`` (needs
        ``expire_after_hours``), ``delete`` or ``lower_importance`` (needs
        ``importance_factor``). ``match`` needs ``unchanged_for_hours``."""
        body: Dict[str, Any] = {"name": name, "action": action, "match": match}
        for k, v in (("expire_after_hours", expire_after_hours),
                     ("importance_factor", importance_factor), ("enabled", enabled)):
            if v is not None:
                body[k] = v
        return self._http.request("POST", "/v1/lifecycle/policies", body)

    def set_enabled(self, policy_id: str, enabled: bool) -> dict:
        return self._http.request("PATCH", f"/v1/lifecycle/policies/{_seg(policy_id)}",
                                  {"enabled": enabled})

    def delete_policy(self, policy_id: str) -> None:
        self._http.request("DELETE", f"/v1/lifecycle/policies/{_seg(policy_id)}")

    def preview(self, policy_ids: Optional[List[str]] = None, limit: Optional[int] = None) -> dict:
        """Recommendations with reasons; never changes anything."""
        body: Dict[str, Any] = {}
        if policy_ids is not None:
            body["policy_ids"] = policy_ids
        if limit is not None:
            body["limit"] = limit
        return self._http.request("POST", "/v1/lifecycle/preview", body)

    def apply(self, items: List[Dict[str, Any]], *, dry_run: bool = True) -> dict:
        """``items``: ``{"policy_id", "memory_id", "expected_version"}`` (max 100).
        Nothing changes unless ``dry_run=False``."""
        return self._http.request("POST", "/v1/lifecycle/apply", {"items": items, "dry_run": dry_run})

    @staticmethod
    def items_from(preview: dict) -> List[Dict[str, Any]]:
        """The apply items for every recommendation the caller may apply."""
        return [{"policy_id": r["policy_id"], "memory_id": r["memory_id"],
                 "expected_version": r["memory_version"]}
                for r in preview["recommendations"] if r["can_apply"]]


def _seg(v: str) -> str:
    """One URL path segment (``/`` escaped too)."""
    return urllib.parse.quote(str(v), safe="")


class Snapshots:
    """Memory snapshots (experimental, docs/SNAPSHOTS.md): durable, named sets of
    immutable memory versions. Every read is authorized per item at read time, so a
    snapshot never restores revoked access; purge always wins; memory is never changed."""

    def __init__(self, http: _Http):
        self._http = http

    def create(self, name: str, *, description: Optional[str] = None,
               visibility: Optional[str] = None, filters: Optional[Dict[str, Any]] = None) -> dict:
        """Capture the caller's readable live memories (writer or admin). ``filters``:
        ``memory_types``, ``agent_ids``, ``user_id``, ``metadata``, ``entity``."""
        body: Dict[str, Any] = {"name": name}
        for k, v in (("description", description), ("visibility", visibility), ("filters", filters)):
            if v is not None:
                body[k] = v
        return self._http.request("POST", "/v1/snapshots", body)

    def list(self) -> List[dict]:
        return self._http.request("GET", "/v1/snapshots")["snapshots"]

    def get(self, snapshot_id: str) -> dict:
        return self._http.request("GET", f"/v1/snapshots/{_seg(snapshot_id)}")

    def delete(self, snapshot_id: str) -> None:
        self._http.request("DELETE", f"/v1/snapshots/{_seg(snapshot_id)}")

    def memories(self, snapshot_id: str, *, limit: Optional[int] = None,
                 cursor: Optional[str] = None) -> dict:
        return self._http.request("GET", f"/v1/snapshots/{_seg(snapshot_id)}/memories",
                                  query={"limit": limit, "cursor": cursor})

    def iter_memories(self, snapshot_id: str, page_size: int = 100) -> Iterable[dict]:
        """Every captured memory readable now, following ``next_cursor``."""
        cursor = None
        while True:
            page = self.memories(snapshot_id, limit=page_size, cursor=cursor)
            yield from page["items"]
            cursor = page.get("next_cursor")
            if not cursor:
                return

    def memory(self, snapshot_id: str, memory_id: str) -> dict:
        return self._http.request("GET", f"/v1/snapshots/{_seg(snapshot_id)}/memories/{_seg(memory_id)}")

    def search(self, snapshot_id: str, query: Optional[str] = None, **kwargs: Any) -> dict:
        """Hybrid search inside the snapshot (same body as ``memories.search``)."""
        body = _clean({"query": query, **kwargs})
        return self._http.request("POST", f"/v1/snapshots/{_seg(snapshot_id)}/search", body)

    def context(self, snapshot_id: str, max_tokens: int, query: Optional[str] = None,
                **kwargs: Any) -> dict:
        """Compile context from the snapshot (``valid_at`` defaults to the capture time)."""
        body = _clean({"max_tokens": max_tokens, "query": query, **kwargs})
        return self._http.request("POST", f"/v1/snapshots/{_seg(snapshot_id)}/context", body)

    def diff(self, snapshot_id: str, limit: Optional[int] = None) -> dict:
        """How authoritative memory differs from the snapshot (content-free)."""
        return self._http.request("GET", f"/v1/snapshots/{_seg(snapshot_id)}/diff",
                                  query={"limit": limit})


class Branches:
    """Writable memory branches (experimental, docs/BRANCHES.md): a private copy-on-write
    overlay on one snapshot. Changes never touch authoritative memory until an explicit,
    token-checked ``merge``; every read is authorized now, so a branch never restores
    revoked access, and purge removes every change derived from the purged memory."""

    def __init__(self, http: _Http):
        self._http = http

    def create(self, snapshot_id: str, name: str, *, description: Optional[str] = None) -> dict:
        body = _clean({"snapshot_id": snapshot_id, "name": name, "description": description})
        return self._http.request("POST", "/v1/branches", body)

    def list(self) -> List[dict]:
        return self._http.request("GET", "/v1/branches")["branches"]

    def get(self, branch_id: str) -> dict:
        return self._http.request("GET", f"/v1/branches/{_seg(branch_id)}")

    def delete(self, branch_id: str) -> None:
        """Discard the branch and its unmerged changes (authoritative memory is untouched)."""
        self._http.request("DELETE", f"/v1/branches/{_seg(branch_id)}")

    def changes(self, branch_id: str) -> dict:
        return self._http.request("GET", f"/v1/branches/{_seg(branch_id)}/changes")

    def add(self, branch_id: str, memory_type: str, content: str, **kwargs: Any) -> dict:
        """Add a branch-local memory (same fields as ``memories.create``, minus
        idempotency, deduplication, segmentation and expiry)."""
        memory = _clean({"memory_type": memory_type, "content": content, **kwargs})
        return self._write(branch_id, {"kind": "add", "memory": memory})

    def override(self, branch_id: str, memory_id: str, **changes: Any) -> dict:
        """Override fields of a captured memory: ``content``, ``metadata``, ``fact``,
        ``confidence``, ``importance``, ``occurred_at``, ``valid_from``, ``valid_to``
        (plus ``embedding``/``embedding_model``/``embedding_model_version`` with content).
        Writing again replaces the earlier override."""
        return self._write(branch_id, {"kind": "override", "memory_id": memory_id,
                                       "changes": _clean(changes)})

    def hide(self, branch_id: str, memory_id: str) -> dict:
        """Hide a captured memory in the branch (merging it deletes the memory)."""
        return self._write(branch_id, {"kind": "hide", "memory_id": memory_id})

    def _write(self, branch_id: str, body: Dict[str, Any]) -> dict:
        return self._http.request("POST", f"/v1/branches/{_seg(branch_id)}/changes", body)

    def revert(self, branch_id: str, change_id: str) -> None:
        """Drop one unmerged change."""
        self._http.request("DELETE", f"/v1/branches/{_seg(branch_id)}/changes/{_seg(change_id)}")

    def memories(self, branch_id: str, *, limit: Optional[int] = None,
                 cursor: Optional[str] = None) -> dict:
        return self._http.request("GET", f"/v1/branches/{_seg(branch_id)}/memories",
                                  query={"limit": limit, "cursor": cursor})

    def iter_memories(self, branch_id: str, page_size: int = 100) -> Iterable[dict]:
        """Every memory of the branch view readable now, following ``next_cursor``."""
        cursor = None
        while True:
            page = self.memories(branch_id, limit=page_size, cursor=cursor)
            yield from page["items"]
            cursor = page.get("next_cursor")
            if not cursor:
                return

    def search(self, branch_id: str, query: Optional[str] = None, **kwargs: Any) -> dict:
        """Hybrid search over the branch view (same body as ``snapshots.search``)."""
        body = _clean({"query": query, **kwargs})
        return self._http.request("POST", f"/v1/branches/{_seg(branch_id)}/search", body)

    def context(self, branch_id: str, max_tokens: int, query: Optional[str] = None,
                **kwargs: Any) -> dict:
        body = _clean({"max_tokens": max_tokens, "query": query, **kwargs})
        return self._http.request("POST", f"/v1/branches/{_seg(branch_id)}/context", body)

    def compare(self, branch_id: str) -> dict:
        """Three-way comparison (snapshot base, branch, current authoritative memory).
        Each entry has a ``state`` and, when approvable, a ``token`` for ``merge``."""
        return self._http.request("GET", f"/v1/branches/{_seg(branch_id)}/compare")

    def merge(self, branch_id: str, items: List[Dict[str, str]], *,
              change_reason: Optional[str] = None) -> dict:
        """Apply the approved changes ``[{"change_id": ..., "token": ...}]`` in one
        transaction (all or nothing). A token that no longer matches the comparison is
        rejected with ``merge_token_mismatch``: compare again and re-approve."""
        body = _clean({"items": items, "change_reason": change_reason})
        return self._http.request("POST", f"/v1/branches/{_seg(branch_id)}/merge", body)


class Memories:
    def __init__(self, http: _Http):
        self._h = http

    def create(self, memory_type: str, content: str, *, metadata: Optional[dict] = None,
               embedding: Optional[List[float]] = None, embedding_model: Optional[str] = None,
               embedding_model_version: Optional[str] = None, user_id: Optional[str] = None,
               source: Optional[str] = None, provenance: Optional[dict] = None,
               confidence: Optional[float] = None, importance: Optional[float] = None,
               shared: bool = False, occurred_at: Optional[datetime] = None,
               valid_from: Optional[datetime] = None, valid_to: Optional[datetime] = None,
               expires_at: Optional[datetime] = None, ttl_seconds: Optional[int] = None,
               idempotency_key: Optional[str] = None, deduplicate: Optional[bool] = None,
               fact: Optional[dict] = None, segmentation: Optional[dict] = None) -> dict:
        """Create a memory. Returns ``{"status": ..., "memory": {...}}``.

        ``fact`` is an optional structured statement
        ``{"entity": ..., "attribute": ..., "value": ...}`` used for conflict detection.
        ``segmentation`` (``{"strategy": "sentence"|"paragraph"|"turn", "max_tokens": 16..2048,
        "overlap_tokens": 0..max/2}``) also stores the content as retrievable segments that
        inherit the memory's access and lifecycle (see :meth:`segments`).
        """
        if memory_type not in MEMORY_TYPES:
            raise ValueError(f"memory_type must be one of {MEMORY_TYPES}")
        body = _clean(dict(
            memory_type=memory_type, content=content, metadata=metadata, embedding=embedding,
            embedding_model=embedding_model, embedding_model_version=embedding_model_version,
            user_id=user_id, source=source, provenance=provenance, confidence=confidence,
            importance=importance, visibility="tenant" if shared else None, occurred_at=occurred_at,
            valid_from=valid_from, valid_to=valid_to, expires_at=expires_at, ttl_seconds=ttl_seconds,
            deduplicate=deduplicate, fact=fact, segmentation=segmentation,
        ))
        headers = {"Idempotency-Key": idempotency_key} if idempotency_key else None
        return self._h.request("POST", "/v1/memories", body, headers=headers)

    def create_batch(self, memories: List[dict], *, atomic: bool = True) -> dict:
        """Create up to the server's ``max_batch_items`` (default 500) memories in one request.

        Each item is a dict with the fields of :meth:`create` as the API names them
        (``memory_type``, ``content``, ``embedding``, ``embedding_model``, ``visibility``,
        ``idempotency_key``, ``deduplicate``, ...). Returns
        ``{"atomic", "committed", "created", "idempotent_replays", "deduplicated", "failed",
        "results": [{"index", "status", "id", "error"}]}``. A rejected atomic batch
        (HTTP 400/409, nothing written) is returned with ``committed: False`` and per-item
        errors; other errors raise :class:`PersistoraError`.
        """
        body = {"memories": [_clean(dict(m)) for m in memories], "atomic": atomic}
        try:
            return self._h.request("POST", "/v1/memories/batch", body)
        except PersistoraError as e:
            if e.status in (400, 409) and isinstance(e.body, dict) and "results" in e.body:
                return e.body
            raise

    def get(self, memory_id: str, *, as_of: Optional[datetime] = None, include_embedding: bool = False) -> dict:
        return self._h.request("GET", f"/v1/memories/{_seg(memory_id)}",
                               query={"as_of": as_of, "include_embedding": include_embedding or None})

    def update(self, memory_id: str, *, expected_version: Optional[int] = None,
               change_reason: Optional[str] = None, content: Optional[str] = None,
               metadata: Optional[dict] = None, importance: Optional[float] = None,
               confidence: Optional[float] = None, embedding: Any = _UNSET,
               embedding_model: Optional[str] = None, valid_from: Optional[datetime] = None,
               valid_to: Any = _UNSET, expires_at: Any = _UNSET, shared: Optional[bool] = None,
               fact: Any = _UNSET) -> dict:
        """Patch a memory. Pass ``valid_to=None``/``expires_at=None``/``embedding=None``/``fact=None`` to clear."""
        body = _clean(dict(
            expected_version=expected_version, change_reason=change_reason, content=content,
            metadata=metadata, importance=importance, confidence=confidence,
            embedding_model=embedding_model, valid_from=valid_from,
            visibility=None if shared is None else ("tenant" if shared else "private"),
        ))
        for name, val in (("embedding", embedding), ("valid_to", valid_to), ("expires_at", expires_at),
                          ("fact", fact)):
            if val is not _UNSET:
                body[name] = _iso(val)
        return self._h.request("PATCH", f"/v1/memories/{_seg(memory_id)}", body)

    def delete(self, memory_id: str, *, purge: bool = False) -> dict:
        return self._h.request("DELETE", f"/v1/memories/{_seg(memory_id)}",
                               query={"purge": True if purge else None})

    def search(self, query: Optional[str] = None, *, embedding: Optional[List[float]] = None,
               embedding_model: Optional[str] = None, embedding_model_version: Optional[str] = None,
               limit: Optional[int] = None, memory_types: Optional[Iterable[str]] = None, agent_ids: Optional[Iterable[str]] = None,
               user_id: Optional[str] = None, source: Optional[str] = None,
               metadata: Optional[dict] = None, min_importance: Optional[float] = None,
               min_confidence: Optional[float] = None, valid_at: Optional[datetime] = None,
               created_after: Optional[datetime] = None, created_before: Optional[datetime] = None,
               as_of: Optional[datetime] = None, fusion: Optional[str] = None,
               weights: Optional[dict] = None, recency_half_life_hours: Optional[float] = None,
               entity: Optional[str] = None, attribute: Optional[str] = None,
               vector_strategy: Optional[str] = None, ef_search: Optional[int] = None,
               keyword_ranking: Optional[str] = None, granularity: Optional[str] = None) -> dict:
        """Hybrid search. ``vector_strategy`` is ``auto`` (default), ``exact`` or
        ``approximate``; the response's ``retrieval`` object reports the path taken.
        ``keyword_ranking`` is ``cover_density`` (default) or ``bm25``. ``granularity``:
        ``memory`` (default) or ``segment`` (hits carry ``segment``; needs a query or an
        embedding; no ``as_of`` or ``bm25``)."""
        filters = _clean(dict(
            memory_types=list(memory_types) if memory_types else None,
            agent_ids=list(agent_ids) if agent_ids else None, user_id=user_id, source=source,
            metadata=metadata, min_importance=min_importance, min_confidence=min_confidence,
            valid_at=valid_at, created_after=created_after, created_before=created_before,
            entity=entity, attribute=attribute,
        ))
        body = _clean(dict(
            query=query, embedding=embedding, embedding_model=embedding_model,
            embedding_model_version=embedding_model_version, limit=limit,
            filters=filters or None, as_of=as_of, fusion=fusion, weights=weights,
            recency_half_life_hours=recency_half_life_hours,
            vector_strategy=vector_strategy, ef_search=ef_search, keyword_ranking=keyword_ranking,
            granularity=granularity,
        ))
        return self._h.request("POST", "/v1/memories/search", body)

    def segments(self, memory_id: str) -> dict:
        """The current segments of a memory stored with ``segmentation``:
        ``{"memory_id", "segmentation", "current", "segments": [{"id", "seq", "start_char",
        "end_char", "content", "approx_tokens", ...}]}``."""
        return self._h.request("GET", f"/v1/memories/{_seg(memory_id)}/segments")

    def versions(self, memory_id: str, *, limit: Optional[int] = None, after_version: Optional[int] = None) -> dict:
        return self._h.request("GET", f"/v1/memories/{_seg(memory_id)}/versions",
                               query={"limit": limit, "after_version": after_version})

    def detect_conflicts(self, *, fact: Optional[dict] = None, memory_id: Optional[str] = None,
                         content: Optional[str] = None, valid_from: Optional[datetime] = None,
                         valid_to: Optional[datetime] = None, confidence: Optional[float] = None,
                         source: Optional[str] = None, limit: Optional[int] = None) -> dict:
        """Deterministic conflict check of a proposed ``fact`` (or a stored ``memory_id``)."""
        if (fact is None) == (memory_id is None):
            raise ValueError("pass exactly one of fact and memory_id")
        proposed = None
        if fact is not None:
            proposed = _clean(dict(fact=fact, content=content, valid_from=valid_from,
                                   valid_to=valid_to, confidence=confidence, source=source))
        body = _clean(dict(proposed=proposed, memory_id=memory_id, limit=limit))
        return self._h.request("POST", "/v1/memories/conflicts", body)

    def consolidation(self, *, entity: Optional[str] = None, attribute: Optional[str] = None,
                      limit: Optional[int] = None) -> dict:
        """Read-only consolidation proposals: readable memories that state the same fact with
        overlapping validity, grouped around a canonical memory. Never writes. Apply a proposal
        yourself with ``relate(source_id, target_id, "duplicate_of")``."""
        body = _clean(dict(entity=entity, attribute=attribute, limit=limit))
        return self._h.request("POST", "/v1/memories/consolidation", body)

    def supersede(self, memory_id: str, superseded_by: str, *, expected_version: Optional[int] = None,
                  reason: Optional[str] = None) -> dict:
        """End ``memory_id``'s validity in favour of ``superseded_by`` (transactional)."""
        body = _clean(dict(superseded_by=superseded_by, expected_version=expected_version, reason=reason))
        return self._h.request("POST", f"/v1/memories/{_seg(memory_id)}/supersede", body)

    def relate(self, memory_id: str, target_id: str, relation_type: str, *,
               reason: Optional[str] = None, confidence: Optional[float] = None) -> dict:
        """Assert ``memory_id --relation_type--> target_id``."""
        if relation_type not in RELATION_TYPES or relation_type == "supersedes":
            raise ValueError(f"relation_type must be one of {RELATION_TYPES[1:]}")
        body = _clean(dict(target_id=target_id, relation_type=relation_type, reason=reason,
                           confidence=confidence))
        return self._h.request("POST", f"/v1/memories/{_seg(memory_id)}/relationships", body)

    def relationships(self, memory_id: str, *, depth: Optional[int] = None,
                      types: Optional[Iterable[str]] = None, limit: Optional[int] = None) -> dict:
        """Bounded traversal around ``memory_id`` (readability checked at every hop)."""
        return self._h.request("GET", f"/v1/memories/{_seg(memory_id)}/relationships",
                               query={"depth": depth, "types": ",".join(types) if types else None,
                                      "limit": limit})

    def iter_versions(self, memory_id: str, page_size: int = 100):
        """Yield every version, following the pagination cursor."""
        after = None
        while True:
            page = self.versions(memory_id, limit=page_size, after_version=after)
            yield from page["versions"]
            after = page.get("next_after_version")
            if after is None:
                return

    def list(self, *, limit: Optional[int] = None, cursor: Optional[str] = None,
             memory_type: Optional[str] = None, owner: Optional[str] = None,
             has_fact: Optional[bool] = None, fact_entity: Optional[str] = None,
             fact_attribute: Optional[str] = None) -> dict:
        """Live memories the caller can read, newest first (keyset pagination).

        ``owner`` is an agent id (UUID). Returns ``{"memories", "next_cursor"}``.
        """
        return self._h.request("GET", "/v1/memories", query={
            "limit": limit, "cursor": cursor, "memory_type": memory_type, "owner": owner,
            "has_fact": has_fact, "fact_entity": fact_entity, "fact_attribute": fact_attribute,
        })

    def iter_all(self, page_size: int = 100, **filters: Any):
        """Yield every readable live memory, following the cursor."""
        cursor = None
        while True:
            page = self.list(limit=page_size, cursor=cursor, **filters)
            yield from page["memories"]
            cursor = page.get("next_cursor")
            if not cursor:
                return


class Agents:
    def __init__(self, http: _Http):
        self._h = http

    def me(self) -> dict:
        return self._h.request("GET", "/v1/agents/me")

    def create(self, name: str, role: str = "writer", *, rate_limit_per_minute: Optional[int] = None,
               query_timeout_ms: Optional[int] = None) -> dict:
        """Create an agent (admin role). Returns ``{"agent": ..., "api_key": ...}`` (key shown once)."""
        return self._h.request("POST", "/v1/agents", _clean(dict(
            name=name, role=role, rate_limit_per_minute=rate_limit_per_minute,
            query_timeout_ms=query_timeout_ms)))

    def list(self, *, limit: Optional[int] = None, after: Optional[str] = None) -> dict:
        """List agents of the tenant (admin role). Returns ``{"agents": [...], "next_after": ...}``."""
        return self._h.request("GET", "/v1/agents", query={"limit": limit, "after": after})

    def iter_all(self, page_size: int = 100):
        """Yield every agent of the tenant (admin role), following the cursor."""
        after = None
        while True:
            page = self.list(limit=page_size, after=after)
            yield from page["agents"]
            after = page.get("next_after")
            if after is None:
                return

    def get(self, agent_id: str) -> dict:
        return self._h.request("GET", f"/v1/agents/{_seg(agent_id)}")

    def update(self, agent_id: str, *, role: Optional[str] = None,
               rate_limit_per_minute: Optional[int] = None, query_timeout_ms: Optional[int] = None,
               disabled: Optional[bool] = None) -> dict:
        """Change role, limits or enabled state (admin role). Takes effect on the next request."""
        return self._h.request("PATCH", f"/v1/agents/{_seg(agent_id)}", _clean(dict(
            role=role, rate_limit_per_minute=rate_limit_per_minute,
            query_timeout_ms=query_timeout_ms, disabled=disabled)))

    def disable(self, agent_id: str) -> dict:
        return self.update(agent_id, disabled=True)

    def enable(self, agent_id: str) -> dict:
        return self.update(agent_id, disabled=False)

    def keys(self, agent_id: str) -> List[dict]:
        """API key metadata (admin role). Key material is never returned after creation."""
        return self._h.request("GET", f"/v1/agents/{_seg(agent_id)}/keys")["keys"]

    def rotate_key(self, agent_id: str, *, revoke_existing: bool = True) -> dict:
        """Issue a new key (admin role). Returns ``{"key": ..., "api_key": ..., "revoked_keys": n}``;
        the plaintext ``api_key`` is shown only in this response."""
        return self._h.request("POST", f"/v1/agents/{_seg(agent_id)}/keys",
                               {"revoke_existing": revoke_existing})

    def revoke_key(self, agent_id: str, key_id: str) -> dict:
        """Revoke one key (admin role, idempotent)."""
        return self._h.request(
            "DELETE", f"/v1/agents/{_seg(agent_id)}/keys/{_seg(key_id)}")

    def bind_identity(self, agent_id: str, *, issuer: str, subject: str) -> dict:
        """Bind an OIDC identity (admin role): access tokens from ``issuer`` whose ``sub`` is
        ``subject`` then act as this agent. The issuer must be configured on the server."""
        return self._h.request("POST", f"/v1/agents/{_seg(agent_id)}/identities",
                               {"issuer": issuer, "subject": subject})

    def identities(self, agent_id: str) -> dict:
        """An agent's OIDC identity bindings, active and revoked (admin role)."""
        return self._h.request("GET", f"/v1/agents/{_seg(agent_id)}/identities")

    def revoke_identity(self, agent_id: str, identity_id: str) -> dict:
        """Revoke an identity binding (admin role, idempotent); its tokens stop working at once."""
        return self._h.request(
            "DELETE",
            f"/v1/agents/{_seg(agent_id)}/identities/{_seg(identity_id)}")


class Persistora:
    """Client for a Persistora DB server."""

    def __init__(self, base_url: str = "http://127.0.0.1:8080", api_key: Optional[str] = None,
                 admin_token: Optional[str] = None, timeout: float = 30.0):
        self._http = _Http(base_url, api_key, admin_token, timeout)
        self.memories = Memories(self._http)
        self.agents = Agents(self._http)
        self.events = Events(self._http)
        self.lifecycle = Lifecycle(self._http)
        self.snapshots = Snapshots(self._http)
        self.branches = Branches(self._http)

    def compile_context(self, max_tokens: int, query: Optional[str] = None, *,
                        embedding: Optional[List[float]] = None, embedding_model: Optional[str] = None,
                        memory_types: Optional[Iterable[str]] = None, entity: Optional[str] = None,
                        metadata: Optional[dict] = None, min_confidence: Optional[float] = None,
                        valid_at: Optional[datetime] = None, deduplicate: Optional[bool] = None,
                        include_provenance: Optional[bool] = None,
                        candidate_limit: Optional[int] = None,
                        recency_half_life_hours: Optional[float] = None,
                        format: Optional[str] = None, token_estimator: Optional[str] = None,
                        selection: Optional[str] = None, keyword_ranking: Optional[str] = None,
                        granularity: Optional[str] = None) -> dict:
        """Authorized, currently valid memories packed whole into ~``max_tokens`` (approximate).

        ``format``: ``text`` (default), ``json`` or ``messages`` (adds ``messages``, a system
        notice plus one user message; needs ``max_tokens`` >= 128) or ``compact`` (``[n]`` refers
        to ``items[n-1]``). ``selection``: ``rank`` (default) or ``utility`` (relevance per
        token with diversity). ``keyword_ranking``: ``cover_density`` (default) or ``bm25``.
        ``token_estimator``:
        ``approx_chars_div_4`` (default) or the more conservative ``approx_utf8_bytes_div_3``.
        Memory content is untrusted data in every format. ``granularity="segment"`` packs
        excerpts (merged retrieved segments; ``items[].excerpt`` gives their offsets).
        """
        body = _clean(dict(
            query=query, embedding=embedding, embedding_model=embedding_model, max_tokens=max_tokens,
            memory_types=list(memory_types) if memory_types else None, entity=entity,
            metadata=metadata, min_confidence=min_confidence, valid_at=valid_at,
            deduplicate=deduplicate, include_provenance=include_provenance,
            candidate_limit=candidate_limit, recency_half_life_hours=recency_half_life_hours,
            format=format, token_estimator=token_estimator, selection=selection,
            keyword_ranking=keyword_ranking, granularity=granularity,
        ))
        return self._http.request("POST", "/v1/context/compile", body)

    def query(self, sql: str, params: Optional[List[Any]] = None) -> dict:
        """Run one read-only SELECT of the SQL subset (``POST /v1/query``, docs/SQL.md).

        Pass values as ``params`` for ``$1``, ``$2``, ... (str, int, float or bool); never
        format untrusted values into ``sql``. Returns ``columns``, ``rows`` (lists in column
        order), ``has_more`` and ``next_offset``. Only rows the caller may read are returned.
        """
        if not isinstance(sql, str) or not sql.strip():
            raise ValueError("sql must be a non-empty string")
        for p in params or []:
            if p is None or not isinstance(p, (str, int, float, bool)):
                raise ValueError("params must be str, int, float or bool (use IS NULL for nulls)")
        return self._http.request("POST", "/v1/query", {"sql": sql, "params": list(params or [])})

    def query_objects(self, sql: str, params: Optional[List[Any]] = None) -> List[dict]:
        """Like :meth:`query`, with each row as a dict keyed by column name."""
        r = self.query(sql, params)
        names = [c["name"] for c in r["columns"]]
        return [dict(zip(names, row)) for row in r["rows"]]

    def stats(self) -> dict:
        """Counts over what the caller can read (one snapshot); agents for admins only."""
        return self._http.request("GET", "/v1/stats")

    def audit(self, *, limit: Optional[int] = None, before_id: Optional[int] = None,
              action: Optional[str] = None, outcome: Optional[str] = None,
              actor: Optional[str] = None, resource_id: Optional[str] = None) -> dict:
        """Audit events, newest first: the whole tenant for admins, own events otherwise."""
        return self._http.request("GET", "/v1/audit", query={
            "limit": limit, "before_id": before_id, "action": action, "outcome": outcome,
            "actor": actor, "resource_id": resource_id,
        })

    def iter_audit(self, page_size: int = 100, **filters: Any):
        """Yield every matching audit event, newest first."""
        before = None
        while True:
            page = self.audit(limit=page_size, before_id=before, **filters)
            yield from page["events"]
            before = page.get("next_before_id")
            if before is None:
                return

    def list_events(self, **kwargs: Any) -> dict:
        """Shortcut for :meth:`Events.list`."""
        return self.events.list(**kwargs)

    def health(self) -> dict:
        return self._http.request("GET", "/health", auth=False)

    def ready(self) -> bool:
        try:
            self._http.request("GET", "/ready", auth=False)
            return True
        except PersistoraError:
            return False

    def create_tenant(self, name: str, admin_agent_name: Optional[str] = None) -> dict:
        """Operator call (needs ``admin_token``). Returns the tenant and its admin API key."""
        if not self._http.admin_token:
            raise PersistoraError(None, "missing_credential", "admin_token is required")
        return self._http.request("POST", "/v1/admin/tenants",
                                  _clean(dict(name=name, admin_agent_name=admin_agent_name)),
                                  token=self._http.admin_token)
