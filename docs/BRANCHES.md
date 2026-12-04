# Writable memory branches (experimental, v0.4)

A branch is a private, writable workspace on top of one [snapshot](SNAPSHOTS.md). An
agent can add, change and hide memories in the branch and then read the result with
search, context and paging. None of this touches authoritative memory. Changes reach
authoritative memory only through an explicit merge: the approver compares the branch
with current memory and approves selected changes with tokens. Design and alternatives:
[ADR 0015 §5](adr/0015-memory-snapshots-and-branches.md).

Status: **experimental**. The API may change before v0.4.

## Model

The branch stores only its changes (copy-on-write). Captured memories stay references
to immutable `memory_versions` rows.

| Change | Stores | Branch view | Merge action |
|---|---|---|---|
| `add` | a complete new memory (the `POST /v1/memories` body, minus `idempotency_key`, `deduplicate`, `segmentation`, `expires_at`, `ttl_seconds`) | an extra memory (`origin: added`) | create (the approver owns the new memory) |
| `override` | new values for some of `content`, `metadata`, `fact`, `confidence`, `importance`, `occurred_at`, `valid_from`, `valid_to`; NULL means inherited from the captured version. The embedding is stored only when `content` changes. | the captured memory with these fields replaced (`origin: overridden`) | update of the changed fields with the expected version |
| `hide` | nothing but the target | the captured memory is left out | soft delete with the expected version |

- There is at most one change per captured memory and branch. Writing again replaces
  the change and bumps its `revision`.
- Every override and hide records the `base_version` it was made against (the captured
  version).
- An override that changes nothing is rejected (`400 override_changes_nothing`).

## Three-way comparison and merge

`GET /v1/branches/{id}/compare` compares, for every change, the **base** (captured
version), the **branch** and the **current** authoritative memory. Fields are compared
one by one. The result is deterministic and changes nothing.

| State | Meaning | Approvable |
|---|---|---|
| `ready` | Current memory is still at the base version (and every `add`) | yes |
| `rebasable` | Memory changed since the base, but not in any field the branch changed. Only the branch's fields are written; concurrent changes to other fields are kept. | yes |
| `conflict` | A field changed in both the branch and memory, to different values (`fields[].status = conflict`) | no |
| `stale` | A hide whose memory changed since the base. Deleting a memory that changed after the experiment started is never implied. | no |
| `unavailable` | The memory was deleted, expired or purged, or the caller can no longer read it | no |
| `applied` | Already merged | no |

Each field also reports `both_same` (both sides made the same change; nothing is
written for it) or `branch_only`. `fact_conflicts` lists readable live memories with the
same fact entity and attribute but another value. It is informational and uses
structured facts only (invariant 18).

Each approvable entry carries a **token**: a hash of the branch, change, revision,
base version, current version and state. `POST /v1/branches/{id}/merge` with
`{items: [{change_id, token}], change_reason?}`:

- runs in **one transaction, all or nothing**, serialized per branch by an advisory lock;
- locks the change rows and the memories, then **recomputes** every decision. If any
  token no longer matches (the memory or the change moved since the comparison), nothing
  is written: `409 merge_token_mismatch`. Compare again and re-approve.
- refuses non-approvable states (`409 merge_not_approvable`) and changes already
  merged (`409 change_applied`);
- applies each change through the normal versioned, audited write path: a
  `memory_versions` row, an `audit_events` row (`memory.create`, `memory.update` or
  `memory.delete` with `branch_id` and `change_id`), and change-feed events. Updates
  re-check the approver's modify rights and validity ordering (as `PATCH`). Created
  memories carry `provenance.cognivex_branch = {branch_id, snapshot_id, change_id}`.

There is no automatic merge, merge-all or background apply (invariants 22 and 26).

## Guarantees

| Property | How |
|---|---|
| **Isolation** | Branch rows live in `memory_branches` / `memory_branch_changes`. Authoritative search, context, SQL and the change feed read `memories` only, so branch content never appears there before a merge (tested). |
| **Never restores access** | Every branch read and write re-checks that the caller can still open the branch (creator or admin) **and** its snapshot. Captured items use `can_read_version` now. Overrides and hides of memories the caller can no longer read are omitted from views, counts and comparisons. |
| **Purge wins** | Override and hide rows reference the snapshot item (`ON DELETE CASCADE`), which references the memory and version. Purging a memory removes every change derived from it, so purged content cannot come back through a branch (tested). |
| **Snapshot stays** | A snapshot with branches cannot be deleted (`409 snapshot_has_branches`). Delete the branches first. |
| **Tenant-closed** | All keys are composite with `tenant_id`. FORCE RLS plus explicit tenant filters. A cross-tenant change row cannot exist (tested). |
| **Bounded** | `PERSISTORA_MAX_BRANCHES_PER_TENANT` (default 100), `PERSISTORA_MAX_BRANCH_CHANGES` (default 1,000 per branch), `PERSISTORA_MAX_BRANCH_BYTES` (default 8 MiB per branch: content, metadata, fact and embedding bytes). Writes are serialized per branch and creates per tenant, so quotas hold under concurrency. `409 branch_quota_exceeded`. |
| **Audited** | `branch.create`, `branch.delete`, `branch.change`, `branch.revert` and `branch.merge` always. Reads (`branch.list_changes`, `branch.list_memories`, `branch.compare`, and searches with `branch_id`) are audited when read auditing is on. Audit records hold ids, kinds and counts only. |
| **Deterministic** | Comparison and tokens are pure functions in `persistora-core::branches` (property-tested: a merge never overwrites a concurrent change to a field the branch did not change, and never applies a conflicting field). |

## Who can do what

| Action | Who |
|---|---|
| Create | Writers and admins who can open the snapshot |
| Open (get, changes, memories, search, context, compare) | The creator and tenant admins. Otherwise `404`. |
| Add, override, hide, revert | The creator, with the writer or admin role (`403` otherwise for a caller who can open it) |
| Merge | Writers and admins who can open the branch. Updates and deletes also need modify rights on each memory (`403`). |
| Delete | The creator or an admin. Memories are never touched. |

## API

| Method and path | Purpose |
|---|---|
| `POST /v1/branches` | `{snapshot_id, name, description?}` → `201 Branch`. `409 branch_name_taken` (names are unique per creator), `409 branch_quota_exceeded` |
| `GET /v1/branches` | Your branches (every branch for admins), newest first, with change counts and stored bytes |
| `GET /v1/branches/{id}` | Inspect |
| `DELETE /v1/branches/{id}` | `204`. Discards the branch and its unmerged changes. |
| `GET /v1/branches/{id}/changes` | The changes, each with the branch view of its memory and `applied` (when merged) |
| `POST /v1/branches/{id}/changes` | `{kind: add, memory}`, `{kind: override, memory_id, changes}` or `{kind: hide, memory_id}` → `201 BranchChange`. Content is embedded by the configured provider when no embedding is given. |
| `DELETE /v1/branches/{id}/changes/{change_id}` | Revert an unmerged change |
| `GET /v1/branches/{id}/memories?limit&cursor` | The branch view readable now, keyset by memory id, with `origin` (`base`, `overridden`, `added`) |
| `POST /v1/branches/{id}/search` | The `/v1/memories/search` body over the branch view. The vector channel is exact and limited to one embedding space. `as_of`, `snapshot_id` and `granularity: segment` are rejected. |
| `POST /v1/branches/{id}/context` | The `/v1/context/compile` body over the branch view |
| `GET /v1/branches/{id}/compare` | Three-way comparison with tokens (above) |
| `POST /v1/branches/{id}/merge` | `{items: [{change_id, token}] (1–100), change_reason?}` → `200 {applied: [{change_id, action, memory_id, version}]}` |

Clients:

- Rust: `Client::create_branch`, `write_branch_change`, `compare_branch`, `merge_branch`, …
- Python: `db.branches.create/add/override/hide/compare/merge/…`
- TypeScript: `client.branches.*`. A merge is never retried automatically.
- CLI: `persistora branch create|list|get|delete|changes|add|override|hide|revert|memories|search|context|compare|merge`.
  A merge needs `--item CHANGE_ID:TOKEN` from `compare`.
- MCP: `branch_create`, `branch_list`, `branch_changes`, `branch_add`, `branch_override`,
  `branch_hide`, `branch_revert`, `branch_search`, `branch_context`, `branch_compare`,
  `branch_merge`. `branch_merge` is refused unless the operator sets
  `PERSISTORA_MCP_ALLOW_BRANCH_MERGE=true`. Branch delete is not exposed over MCP.

```bash
SNAP=$(curl -sX POST "$CVX/v1/snapshots" -H "authorization: Bearer $KEY" \
  -H 'content-type: application/json' -d '{"name":"before-pricing"}' | jq -r .id)
BR=$(persistora branch create --snapshot "$SNAP" --name pricing-trial | jq -r .id)
persistora branch override "$BR" "$MEMORY_ID" --content "Acme now pays annually"
persistora branch context "$BR" "acme billing" --max-tokens 400 --text
persistora branch compare "$BR"        # state + token per change
persistora branch merge "$BR" --item "$CHANGE_ID:$TOKEN" --reason "pricing approved"
```

## Limitations

- A branch has one base snapshot. There are no branches of branches and no cross-branch
  merge.
- The branch view is computed per read (a `UNION ALL` of captured versions and changes).
  Search inside a branch does not use the HNSW index. Cost is bounded by the snapshot
  item quota plus the change quota.
- An override cannot change `memory_type`, visibility, owner, user or source. Changing
  those needs a new memory (`add`) plus a `hide`.
- No segment-level search inside branches. Branch changes are not in the change feed or
  the SQL interface. Merged results are, like every other write.
- `fact_conflicts` is informational: approving an `add` does not supersede the memories
  it contradicts. Use `/supersede` explicitly.
