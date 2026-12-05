# Persistora Python SDK

Dependency-free (standard library only) client for the Persistora DB REST API.

```python
from persistora import Persistora

db = Persistora("http://127.0.0.1:8080", api_key="cvx_...")
m = db.memories.create("semantic", "The user prefers dark mode", importance=0.8)
hits = db.memories.search("what theme does the user like?", limit=5)
db.memories.update(m["memory"]["id"], content="The user prefers light mode",
                   change_reason="user corrected")
history = db.memories.versions(m["memory"]["id"])
```

Also covered: memory intelligence (`memories.detect_conflicts`, `memories.supersede`,
`memories.relate`, `memories.relationships`, `compile_context`), listing
(`memories.list` / `memories.iter_all`, newest first, keyset-paginated), `stats()`,
audit (`audit` / `iter_audit`), agent governance (`agents.*`: create, list, update,
disable/enable, keys, rotate, revoke) and the operator call `create_tenant`. Every call
sees only what the key's agent may read. See `examples/integrations/offline_agent.py`.

Errors raise `persistora.PersistoraError` with `.status`, `.code`, `.message`, `.request_id`.

Run tests: `python -m unittest discover -s tests` (unit tests use a local mock HTTP
server; set `PERSISTORA_TEST_URL` and `PERSISTORA_TEST_ADMIN_TOKEN` to also run live tests).

## Packaging

`pip install ./sdk/python` installs from a checkout (use a virtual environment; with the
framework adapters, install both in one command: `pip install -e sdk/python -e
integrations/python`). CI builds the sdist and wheel,
runs `twine check --strict` and imports the installed wheel on every change (job
`python sdk package`; artifact `python-sdk-dist`). The package is **not published**:
publishing to PyPI is a maintainer decision (docs/RELEASE_PROCESS.md), ideally with
PyPI trusted publishing from the tag-triggered release workflow.
