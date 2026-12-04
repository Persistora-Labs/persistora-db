#!/usr/bin/env python3
"""LangChain + Persistora: an SRE runbook assistant with persistent chat history and
retrieval over shared team memory.

SYNTHETIC data. No model and no AI service: the "LLM" is a deterministic
``RunnableLambda`` that answers from retrieved documents, so the example runs offline
and in CI. Swap it for any chat model (for example ``ChatOllama``); the memory part does
not change.

What it shows (each line is checked):
  1. persistent chat history (``PersistoraChatMessageHistory``) that survives a restart;
  2. retrieval (``PersistoraRetriever``) over runbooks shared by a platform agent, and a
     compiled-context retriever with a token budget;
  3. agent authorization: the on-call agent's private notes stay private; a reader-role
     agent's ``remember`` tool call returns ``error: forbidden``;
  4. tools for tool-calling agents (``persistora_tools``) with the untrusted-data notice;
  5. cleanup: ``history.clear()`` soft-deletes the session.

    pip install "langchain-core>=0.3"
    PERSISTORA_URL=http://127.0.0.1:8080 PERSISTORA_ADMIN_TOKEN=... python3 langchain_runbook_assistant.py
"""

from __future__ import annotations

import json

from _setup import check, tenant_with_agents
from langchain_core.messages import AIMessage, HumanMessage
from langchain_core.runnables import RunnableLambda

from persistora_integrations import AgentMemory
from persistora_integrations.langchain_components import (
    PersistoraChatMessageHistory,
    PersistoraRetriever,
    persistora_tools,
)


def answer_from(docs) -> str:
    """Deterministic stand-in for an LLM: quote the best runbook line."""
    return f"Runbook says: {docs[0].page_content}" if docs else "No runbook found."


def main() -> None:
    agents = tenant_with_agents("langchain-demo", {"platform-agent": "writer", "oncall-agent": "writer",
                                                   "viewer": "reader"})
    platform, oncall = agents["platform-agent"], agents["oncall-agent"]

    # The platform agent shares runbooks with the tenant (procedural memory).
    platform.remember("Runbook payments-api 5xx spike: roll back the last deploy, then check the "
                      "connection pool saturation dashboard.", memory_type="procedural", shared=True,
                      metadata={"service": "payments-api"})
    platform.remember("Runbook search-indexer lag: scale the consumer group to 6 replicas.",
                      memory_type="procedural", shared=True, metadata={"service": "search-indexer"})
    oncall.remember("Private note: I suspect the pool size change from Tuesday.")  # private

    retriever = PersistoraRetriever(memory=oncall, k=1, memory_types=["procedural"],
                                    metadata_filter={"service": "payments-api"})
    chain = retriever | RunnableLambda(answer_from)
    reply = chain.invoke("payments-api 5xx spike what do I do")
    check(reply.startswith("Runbook says: Runbook payments-api 5xx spike"), "retrieval chain answers from the runbook")

    history = PersistoraChatMessageHistory(oncall, "incident-7731")
    history.add_messages([HumanMessage("payments-api is throwing 5xx"), AIMessage(reply)])

    # "Restart": new objects, same agent key.
    restored = PersistoraChatMessageHistory(AgentMemory(oncall.client), "incident-7731")
    check([m.type for m in restored.messages] == ["human", "ai"], "chat history restored after restart")
    check(PersistoraChatMessageHistory(platform, "incident-7731").messages == [],
          "platform-agent cannot read on-call's private session")
    docs = PersistoraRetriever(memory=platform, k=5).invoke("suspect pool size Tuesday")
    check(all("Private note" not in d.page_content for d in docs), "on-call's private note is not retrievable by others")

    ctx_docs = PersistoraRetriever(memory=oncall, mode="context", max_tokens=200).invoke("search-indexer lag")
    check(ctx_docs[0].metadata["approx_tokens"] <= 200 and ctx_docs[0].metadata["untrusted"],
          "context retriever respects the token budget and marks content untrusted")

    tools = {t.name: t for t in persistora_tools(oncall)}
    out = json.loads(tools["recall"].invoke({"query": "search-indexer lag", "limit": 2}))
    check("untrusted" in out["notice"] and out["data"], "recall tool wraps content as untrusted data")
    viewer_tools = {t.name: t for t in persistora_tools(agents["viewer"])}
    check(viewer_tools["remember"].invoke({"content": "x"}).startswith("error: forbidden"),
          "reader-role viewer cannot write through the tool")

    history.clear()
    check(PersistoraChatMessageHistory(oncall, "incident-7731").messages == [], "session cleared (soft delete)")
    print("OK: LangChain example passed")


if __name__ == "__main__":
    main()
