# Cognivex Python SDK

Dependency-free (standard library only) client for the Cognivex DB REST API.

```python
from cognivex import Cognivex

db = Cognivex("http://127.0.0.1:8080", api_key="cvx_...")
m = db.memories.create("semantic", "The user prefers dark mode", importance=0.8)
hits = db.memories.search("what theme does the user like?", limit=5)
db.memories.update(m["memory"]["id"], content="The user prefers light mode",
                   change_reason="user corrected")
history = db.memories.versions(m["memory"]["id"])
```

Errors raise `cognivex.CognivexError` with `.status`, `.code`, `.message`, `.request_id`.

Run tests: `python -m unittest discover -s tests` (unit tests use a local mock HTTP
server; set `COGNIVEX_TEST_URL` and `COGNIVEX_TEST_ADMIN_TOKEN` to also run live tests).
