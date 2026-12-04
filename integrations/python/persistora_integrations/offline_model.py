"""A deterministic, scripted ``agents.Model`` for offline demos and CI.

It is not an AI model: it replays a fixed list of steps (tool calls, then a final
answer), so the OpenAI Agents SDK examples run with no API key, no network and the same
output every time. To use a real model instead, pass any Agents SDK model, e.g. a local
Ollama through ``OpenAIChatCompletionsModel`` (see integrations/python/README.md).

Each step is either ``("tool", name, args_dict)`` or ``("say", text_or_callable)``; a
callable receives the list of tool outputs seen so far and returns the final text.
"""

from __future__ import annotations

import json
from typing import Any, Callable, List, Sequence, Tuple, Union

from agents import ModelResponse, Usage
from agents.models.interface import Model
from openai.types.responses import ResponseFunctionToolCall, ResponseOutputMessage, ResponseOutputText

Step = Union[Tuple[str, str, dict], Tuple[str, Union[str, Callable[[List[str]], str]]]]


def _tool_outputs(items: Any) -> List[str]:
    out = []
    if isinstance(items, list):
        for it in items:
            d = it if isinstance(it, dict) else getattr(it, "model_dump", lambda: {})()
            if d.get("type") == "function_call_output":
                out.append(str(d.get("output", "")))
    return out


class ScriptedModel(Model):
    def __init__(self, steps: Sequence[Step]):
        self.steps = list(steps)
        self.i = 0

    async def get_response(self, system_instructions, input, model_settings, tools, output_schema,
                           handoffs, tracing, *, previous_response_id=None, conversation_id=None,
                           prompt=None) -> ModelResponse:
        if self.i >= len(self.steps):
            raise RuntimeError("ScriptedModel ran out of steps")
        step = self.steps[self.i]
        self.i += 1
        if step[0] == "tool":
            _, name, args = step
            item = ResponseFunctionToolCall(type="function_call", id=f"fc_{self.i}", call_id=f"call_{self.i}",
                                            name=name, arguments=json.dumps(args))
        else:
            text = step[1](_tool_outputs(input)) if callable(step[1]) else step[1]
            item = ResponseOutputMessage(type="message", id=f"msg_{self.i}", role="assistant", status="completed",
                                         content=[ResponseOutputText(type="output_text", text=text, annotations=[])])
        return ModelResponse(output=[item], usage=Usage(requests=1), response_id=None)

    def stream_response(self, *args: Any, **kwargs: Any):  # pragma: no cover - not used offline
        raise NotImplementedError("ScriptedModel does not stream")
