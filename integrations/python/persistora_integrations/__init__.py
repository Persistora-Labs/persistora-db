"""Persistora DB integrations for agent frameworks.

Framework adapters are imported from their own modules so that installing one framework
never requires the others:

    from persistora_integrations import AgentMemory
    from persistora_integrations.langgraph_store import PersistoraStore             # pip install langgraph
    from persistora_integrations.langchain_components import PersistoraRetriever    # pip install langchain-core
    from persistora_integrations.openai_agents_tools import persistora_function_tools  # pip install openai-agents
"""

from .core import (
    UNTRUSTED_NOTICE,
    AgentMemory,
    Context,
    MemoryError_,
    Recalled,
    Remembered,
    translate_error,
)

__version__ = "0.1.0.dev0"

__all__ = ["AgentMemory", "Context", "MemoryError_", "Recalled", "Remembered",
           "UNTRUSTED_NOTICE", "translate_error", "__version__"]
