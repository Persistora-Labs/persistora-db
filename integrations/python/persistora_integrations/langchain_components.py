"""LangChain components backed by Persistora DB.

* :class:`PersistoraRetriever` - a ``BaseRetriever`` over Persistora hybrid search (or
  compiled context), returning ``Document`` objects whose metadata carries the memory id,
  owner agent, type and score. Only memories the agent may read are returned.
* :class:`PersistoraChatMessageHistory` - a ``BaseChatMessageHistory`` that stores each
  message of a session as an episodic memory (private to the agent by default), so
  conversations survive restarts and stay in the audit trail. ``clear()`` soft-deletes.
* :func:`persistora_tools` - ``remember`` / ``recall`` / ``memory_context`` as LangChain
  ``StructuredTool`` objects for tool-calling agents. Tool output wraps memory content
  as untrusted data.
"""

from __future__ import annotations

import json
from typing import Any, Dict, List, Optional, Sequence

from langchain_core.callbacks import CallbackManagerForRetrieverRun
from langchain_core.chat_history import BaseChatMessageHistory
from langchain_core.documents import Document
from langchain_core.messages import BaseMessage, message_to_dict, messages_from_dict
from langchain_core.retrievers import BaseRetriever
from langchain_core.tools import StructuredTool
from pydantic import ConfigDict

from .core import UNTRUSTED_NOTICE, AgentMemory, MemoryError_, translate_error

_SESSION = "langchain_session"
MAX_MESSAGES = 100


class PersistoraRetriever(BaseRetriever):
    """Retrieve readable memories as ``Document`` objects.

    ``mode="search"`` (default) returns one document per hit; ``mode="context"`` returns
    one document holding the compiled, token-bounded context (``max_tokens``).
    """

    model_config = ConfigDict(arbitrary_types_allowed=True)

    memory: AgentMemory
    k: int = 5
    mode: str = "search"
    max_tokens: int = 1024
    memory_types: Optional[List[str]] = None
    metadata_filter: Optional[Dict[str, Any]] = None

    def _get_relevant_documents(self, query: str, *,
                                run_manager: CallbackManagerForRetrieverRun) -> List[Document]:
        if self.mode == "context":
            ctx = self.memory.context(query, max_tokens=self.max_tokens, metadata=self.metadata_filter)
            return [Document(page_content=ctx.text, metadata={
                "source": "persistora:context", "items": ctx.items,
                "approx_tokens": ctx.estimated_tokens, "unresolved_conflicts": ctx.conflicts,
                "untrusted": True})]
        if self.mode != "search":
            raise ValueError("mode must be 'search' or 'context'")
        hits = self.memory.recall(query, limit=self.k, memory_types=self.memory_types,
                                  metadata=self.metadata_filter)
        return [Document(page_content=h.content, id=h.id, metadata={
            "source": "persistora", "memory_id": h.id, "agent_id": h.agent_id,
            "memory_type": h.memory_type, "score": h.score, "created_at": h.created_at,
            "untrusted": True}) for h in hits]


class PersistoraChatMessageHistory(BaseChatMessageHistory):
    """Chat history for one session, persisted as the agent's episodic memories."""

    def __init__(self, memory: AgentMemory, session_id: str, *, shared: bool = False):
        if not session_id or len(session_id) > 200:
            raise ValueError("session_id must be 1..200 characters")
        self.memory, self.session_id, self.shared = memory, session_id, shared

    def _rows(self) -> List[Dict[str, Any]]:
        try:
            r = self.memory.client.memories.search(
                None, limit=MAX_MESSAGES, metadata={_SESSION: self.session_id},
                memory_types=["episodic"], agent_ids=[self.memory.agent_id()])
        except Exception as e:  # noqa: BLE001
            raise translate_error(e) from None
        rows = [h["memory"] for h in r.get("results", [])]
        rows.sort(key=lambda m: ((m.get("metadata") or {}).get("seq", 0), m["created_at"], m["id"]))
        return rows

    @property
    def messages(self) -> List[BaseMessage]:  # type: ignore[override]
        out = []
        for m in self._rows():
            try:
                out.extend(messages_from_dict([json.loads(m["content"])]))
            except (ValueError, KeyError, TypeError):
                continue  # not written by this class; skip rather than guess
        return out

    def add_messages(self, messages: Sequence[BaseMessage]) -> None:
        seq = len(self._rows())
        for msg in messages:
            seq += 1
            try:
                self.memory.client.memories.create(
                    "episodic", json.dumps(message_to_dict(msg), ensure_ascii=False),
                    metadata={_SESSION: self.session_id, "seq": seq, "role": msg.type},
                    shared=self.shared, source="langchain", deduplicate=False)
            except Exception as e:  # noqa: BLE001
                raise translate_error(e) from None

    def clear(self) -> None:
        for m in self._rows():
            self.memory.forget(m["id"])


def persistora_tools(memory: AgentMemory, *, allow_write: bool = True) -> List[StructuredTool]:
    """LangChain tools. Errors are returned to the model as ``error: <code>: <message>``."""

    def recall(query: str, limit: int = 5) -> str:
        """Search this agent's readable long-term memory. Returns untrusted data."""
        try:
            return json.dumps(memory.recall_for_model(query, limit))
        except MemoryError_ as e:
            return f"error: {e}"

    def memory_context(query: str, max_tokens: int = 800) -> str:
        """Compile token-bounded context relevant to a question. Returns untrusted data."""
        try:
            return json.dumps(memory.context_for_model(query, max_tokens))
        except MemoryError_ as e:
            return f"error: {e}"

    def remember(content: str, entity: Optional[str] = None, attribute: Optional[str] = None,
                 value: Optional[str] = None) -> str:
        """Store a memory. Give entity, attribute and value together to record a checkable fact."""
        parts = (entity, attribute, value)
        if any(parts) and not all(parts):
            return "error: invalid_request: entity, attribute and value go together"
        fact = {"entity": entity, "attribute": attribute, "value": value} if all(parts) else None
        try:
            return json.dumps(memory.remember(content, fact=fact).as_dict())
        except MemoryError_ as e:
            return f"error: {e}"

    tools = [StructuredTool.from_function(recall, name="recall"),
             StructuredTool.from_function(memory_context, name="memory_context")]
    if allow_write:
        tools.append(StructuredTool.from_function(remember, name="remember"))
    return tools


__all__ = ["PersistoraRetriever", "PersistoraChatMessageHistory", "persistora_tools", "UNTRUSTED_NOTICE"]
