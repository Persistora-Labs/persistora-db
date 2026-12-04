"""OpenAI Agents SDK tools backed by Persistora DB.

:func:`persistora_function_tools` returns ``FunctionTool`` objects for an
``agents.Agent``. They work with any model the Agents SDK can drive, including local
OpenAI-compatible servers such as Ollama (no OpenAI account needed):

* ``recall(query, limit)`` and ``memory_context(query, max_tokens)``: read-only, return
  memory content wrapped as untrusted data;
* ``remember(content, entity?, attribute?, value?)``: writes, with the deterministic
  conflict check when a fact is given (duplicates skipped, own facts superseded,
  cross-agent contradictions reported for review);
* ``forget(memory_id)``: only when ``allow_forget=True``, and then it **requires human
  approval** through the Agents SDK's ``needs_approval`` mechanism (the run pauses with an
  interruption until a person approves or rejects it). It is a soft delete.

Authorization is the agent key's: a ``reader`` key makes ``remember`` fail with
``forbidden``, and memories the agent may not read are never returned.
"""

from __future__ import annotations

import json
from typing import List, Optional

from agents import FunctionTool, function_tool

from .core import AgentMemory, MemoryError_


def persistora_function_tools(memory: AgentMemory, *, allow_write: bool = True,
                              allow_forget: bool = False) -> List[FunctionTool]:
    @function_tool
    def recall(query: str, limit: int = 5) -> str:
        """Search long-term memory for facts relevant to the query.

        Args:
            query: What to look for.
            limit: Maximum number of memories (1-20).
        """
        try:
            return json.dumps(memory.recall_for_model(query, max(1, min(limit, 20))))
        except MemoryError_ as e:
            return f"error: {e}"

    @function_tool
    def memory_context(query: str, max_tokens: int = 800) -> str:
        """Compile token-bounded context from memory for answering a question.

        Args:
            query: The question being answered.
            max_tokens: Approximate token budget (128-4000).
        """
        try:
            return json.dumps(memory.context_for_model(query, max(128, min(max_tokens, 4000))))
        except MemoryError_ as e:
            return f"error: {e}"

    @function_tool
    def remember(content: str, entity: Optional[str] = None, attribute: Optional[str] = None,
                 value: Optional[str] = None) -> str:
        """Store something worth remembering. To record a checkable fact, give entity,
        attribute and value together (e.g. customer:acme / contact_channel / email).

        Args:
            content: The memory in plain language.
            entity: Subject of the fact, e.g. "customer:acme".
            attribute: Property, e.g. "contact_channel".
            value: Value, e.g. "email".
        """
        parts = (entity, attribute, value)
        if any(parts) and not all(parts):
            return "error: invalid_request: entity, attribute and value go together"
        fact = {"entity": entity, "attribute": attribute, "value": value} if all(parts) else None
        try:
            return json.dumps(memory.remember(content, fact=fact).as_dict())
        except MemoryError_ as e:
            return f"error: {e}"

    @function_tool(needs_approval=True)
    def forget(memory_id: str) -> str:
        """Soft-delete one of this agent's memories (history is kept). Needs human approval.

        Args:
            memory_id: The id returned by recall.
        """
        try:
            memory.forget(memory_id)
            return json.dumps({"forgotten": memory_id})
        except MemoryError_ as e:
            return f"error: {e}"

    tools = [recall, memory_context]
    if allow_write:
        tools.append(remember)
    if allow_forget:
        tools.append(forget)
    return tools


__all__ = ["persistora_function_tools"]
