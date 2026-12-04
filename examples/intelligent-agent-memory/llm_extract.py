#!/usr/bin/env python3
"""OPTIONAL: let a language model propose a structured fact, then let Persistora judge it.

Not run in CI and not needed for the offline demo. It shows the provider model of
docs/AI_PROVIDER_MODEL.md: model output is an untrusted *proposal*. It is parsed
strictly, validated, checked deterministically for conflicts, and only stored or
superseded when the caller passes --apply. Authorization is still enforced by the
server for the agent key used.

Works with any OpenAI-compatible chat endpoint, including a local Ollama
(`LLM_BASE_URL=http://127.0.0.1:11434/v1 LLM_MODEL=llama3.1`). No paid API is required.

  LLM_BASE_URL=... LLM_MODEL=... [LLM_API_KEY=...] PERSISTORA_API_KEY=cvx_... \
    python examples/intelligent-agent-memory/llm_extract.py "Acme now wants annual billing" [--apply]
"""

import json
import os
import re
import sys
import urllib.request

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "..", "sdk", "python"))
from persistora import Persistora  # noqa: E402

PROMPT = (
    "Extract at most one fact from the user's text as JSON with exactly the keys "
    '"entity", "attribute", "value" (short strings). Use entity ids like "customer:acme-corp". '
    'If there is no clear fact, answer {"none": true}. Answer with JSON only.'
)
FIELD = re.compile(r"^[\w:.\- ]{1,128}$")


def propose(text):
    base = os.environ["LLM_BASE_URL"].rstrip("/")
    body = {
        "model": os.environ["LLM_MODEL"],
        "temperature": 0,
        "messages": [{"role": "system", "content": PROMPT}, {"role": "user", "content": text}],
    }
    req = urllib.request.Request(f"{base}/chat/completions", data=json.dumps(body).encode(),
                                 headers={"Content-Type": "application/json"})
    if os.environ.get("LLM_API_KEY"):
        req.add_header("Authorization", f"Bearer {os.environ['LLM_API_KEY']}")
    with urllib.request.urlopen(req, timeout=30) as resp:  # strict timeout
        raw = resp.read(64 * 1024)  # bounded response
    content = json.loads(raw)["choices"][0]["message"]["content"]
    match = re.search(r"\{.*\}", content, re.S)
    if not match:
        return None
    data = json.loads(match.group(0))
    if data.get("none") or set(data) != {"entity", "attribute", "value"}:
        return None
    if not all(isinstance(data[k], str) and FIELD.match(data[k]) for k in data):
        return None  # reject anything that is not a short, plain field
    return data


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    if not args:
        sys.exit(__doc__)
    text, apply = args[0], "--apply" in sys.argv
    db = Persistora(os.environ.get("PERSISTORA_URL", "http://127.0.0.1:8080"),
                  api_key=os.environ["PERSISTORA_API_KEY"])
    fact = propose(text)
    if fact is None:
        print("model proposed no valid fact; nothing to do")
        return
    print(f"model proposal (untrusted): {fact}")
    result = db.memories.detect_conflicts(fact=fact, content=text, confidence=0.6)
    for c in result["conflicts"]:
        print(f"- {c['conflict_type']}: {c['explanation']} -> {c['recommended_resolution']}")
    if not apply:
        print("dry run: pass --apply to store the memory and apply supersede_existing recommendations")
        return
    if any(c["conflict_type"] == "duplicate" for c in result["conflicts"]):
        print("duplicate: not stored")
        return
    new = db.memories.create("semantic", text, fact=fact, confidence=0.6, source="llm-extraction",
                             provenance={"model": os.environ["LLM_MODEL"]})["memory"]
    print(f"stored {new['id']}")
    for c in result["conflicts"]:
        if c["recommended_resolution"] == "supersede_existing":
            # The server still checks that this agent may modify the old memory.
            db.memories.supersede(c["existing_memory_id"], new["id"], reason="llm-assisted update")
            print(f"superseded {c['existing_memory_id']}")


if __name__ == "__main__":
    main()
