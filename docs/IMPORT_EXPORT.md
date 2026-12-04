# Import and export (JSON Lines)

```bash
persistora memory export --out memories.jsonl          # everything you can read now
persistora memory export --entity customer:acme --type semantic --out acme.jsonl
persistora memory import memories.jsonl                # POST /v1/memories/batch, 100 per request
```

The format is one `POST /v1/memories` create request per line, so an export is valid
input to `memory import`. Studio's Batch Import accepts the same lines.
`persistora_core::portable::export_record` defines the mapping.

| Kept | Not kept |
|---|---|
| type, content, metadata, user id, source, provenance, confidence, importance, visibility, `occurred_at`, `valid_from`, `valid_to`, fact, `expires_at` | ids (new ones are assigned), version history, owner (the importing agent owns what it imports), relations, segments, embeddings (the importing server embeds with its own provider) |

- **Idempotent re-import.** Each line carries `idempotency_key:
  export:<memory id>:v<version>`. Importing the same file twice with the same agent
  creates nothing the second time; the items are reported as `idempotent_replays`. A
  different agent, or a later export of a changed memory, creates new memories.
- **No merging.** Lines set `deduplicate: false`, so two similar memories stay two.
- **Access.** Export lists only what the caller may read: current, not deleted, not
  expired. Admins get the tenant; other agents get their own memories plus
  tenant-visible ones. Purged memories are gone and never exported. An export contains
  memory content: treat the file as sensitive data.
- **Atomicity.** Each batch is all or nothing by default (`--partial` writes the valid
  items). Earlier batches stay committed if a later one fails, and the command stops
  at the first rejected batch.

Tested end to end in CI (`scripts/e2e.sh`, `integration` job). The test exports,
imports into a fresh tenant, imports again (0 created, all replays) and re-exports. The
re-export matches the original except for the idempotency keys. The mapping itself has
unit tests (`portable.rs`).

Not yet: version history and relations in the export, Python/TypeScript helpers, a
server-side streaming export endpoint.
