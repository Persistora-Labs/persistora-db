# Memory lifecycle (`/v1/lifecycle/*`)

Status: experimental (v0.4 development). Policies that say which memories should be
expired, soft-deleted or demoted, a **read-only preview that explains every
recommendation**, and an **apply that is a dry run unless explicitly asked** and
re-checks every item under the caller's own rights. Design and alternatives:
[ADR 0014](adr/0014-memory-lifecycle.md).

```bash
persistora lifecycle create-policy policy.json      # admin
persistora lifecycle preview > preview.json         # anyone; never changes anything
persistora lifecycle apply --from-preview preview.json            # dry run
persistora lifecycle apply --from-preview preview.json --execute  # apply
```

```python
pre = db.lifecycle.preview()
db.lifecycle.apply(db.lifecycle.items_from(pre))                 # dry run
db.lifecycle.apply(db.lifecycle.items_from(pre), dry_run=False)  # apply
```

Studio: **Lifecycle** screen (policies, preview with reasons, dry run, confirmed
apply). `examples/use-cases/lifecycle_janitor.py` runs in CI.

## What "autonomous" means here

Agents run lifecycle management on their own schedule (a janitor agent calls preview
and apply); **the server never changes a memory because a policy exists**. This keeps
AGENTS.md invariant 22 ("intelligence proposes; agents decide"): every change is an
explicit, authenticated, authorized and audited call, attributable to an agent. There
is no background job that applies policies, and no `auto_apply` flag.

## Policies

Tenant configuration, managed by tenant admins (`POST`, `PATCH {enabled}`, `DELETE`;
others get 403, other tenants 404). Every agent of the tenant may list them. At most 50
per tenant; names are unique (`[A-Za-z0-9_.-]`, 1–128). A policy is immutable except
`enabled`: create a new one to change what it does.

```json
{
  "name": "expire-working-notes",
  "action": "expire",
  "expire_after_hours": 12,
  "match": { "unchanged_for_hours": 72, "memory_types": ["working"] }
}
```

| Criterion (`match`) | Matches when |
|---|---|
| `unchanged_for_hours` (required, 0–87600) | `updated_at` ≤ reference time − hours (`0`: any age) |
| `memory_types` | the memory's type is one of them |
| `max_importance` / `max_confidence` | the value is ≤ the bound |
| `superseded` | `true`: target of a `supersedes` relationship; `false`: not |
| `validity_ended` | `true`: `valid_to` ≤ reference time; `false`: still valid |

All given criteria must hold. Criteria use structured fields only: never content,
metadata, embeddings or similarity (unknown fields such as `content` are rejected).

| `action` | Effect when applied | Skipped (no recommendation) when |
|---|---|---|
| `expire` (`expire_after_hours`, 0–8760) | sets `expires_at` = time of apply + hours; the reaper then tombstones it (`memory.expired`) | it already expires at or before that time (never postpones an expiry) |
| `lower_importance` (`importance_factor`, 0 < f < 1) | `importance` × factor, rounded to 4 decimals | the result would not be lower |
| `delete` | soft delete (tombstone version) | — |

No action purges, merges, rewrites content or changes visibility.

## Preview — `POST /v1/lifecycle/preview`

Body: `policy_ids` (optional; they must exist and be enabled, else 404 / 400
`policy_disabled`), `limit` (1–500, default 100).

- **Read-only:** one `REPEATABLE READ` snapshot and one `reference_time`; writes only
  the optional read-audit row (`lifecycle.preview`, counts only).
- **Authorized:** only live memories the caller may read (own, tenant-visible, or all
  for admins). `can_apply` is true only where the caller may modify the memory (owner
  writer or admin). Readers may preview.
- **Deterministic and explainable:** a pure function (`persistora-core::lifecycle`) of the
  policy, the memory's structured fields and the reference time; one reason per
  criterion with the values compared, e.g. `importance 0.1 <= 0.2 (max_importance)`.
  Order: policy (name, id), then memory (`updated_at`, id). Recommendation ids
  (`l1.` + 32 hex) are stable for one policy, memory and memory version.
- **Content-free:** ids, version, type, reasons and the proposed change only.

## Apply — `POST /v1/lifecycle/apply`

Body: `items` (1–100 of `policy_id`, `memory_id`, `expected_version`), `dry_run`
(**default `true`**; only an explicit `false` changes anything).

Each item runs in its own transaction, in order, and is re-evaluated at apply time:

| `outcome` | When |
|---|---|
| `policy_not_found` / `policy_disabled` | the policy is gone (or in another tenant) / disabled |
| `not_found` | the memory is missing, deleted, expired, or not readable by the caller (no existence leak) |
| `forbidden` | readable but not modifiable by the caller |
| `version_conflict` | the memory changed since the preview (`version` = current) |
| `no_longer_matches` | the policy no longer matches it at apply time |
| `would_apply` | dry run: it would be applied (nothing changed) |
| `applied` | changed: new version (`change_reason` = `lifecycle policy <name> (<id>)`, recorded as the caller), audit event (`memory.update` / `memory.delete` with `lifecycle_policy_id`, `lifecycle_action`, `recommendation_id`), and change-feed event — all in the same transaction |

The memory row is locked (`FOR UPDATE`) during a real apply, so a concurrent edit makes
the item a `version_conflict` instead of racing. Repeating an apply is safe (the version
moved on). One `lifecycle.apply` audit event per call records `dry_run` and the counts.
Applies are never retried automatically by the SDKs.

## Metrics, audit, limits

- `persistora_lifecycle_items_total{action,outcome}`; previews count as
  `persistora_memory_reads_total{op="lifecycle_preview"}`.
- Audit actions: `lifecycle.policy.create|update|delete`, `lifecycle.preview` (when
  read auditing is on), `lifecycle.apply`, and the per-memory `memory.update` /
  `memory.delete` rows. Denied policy changes are audited with outcome `denied`.
  No audit row contains content.
- Preview examines at most `limit` + 1 candidates per policy; `truncated` says more
  exist. Use `policy_ids` to work through policies one at a time.

## Limitations

- No `last_accessed_at` (Persistora does not track reads per memory), so "unused" means
  "unchanged" here.
- Criteria are a fixed, documented set (no expression language).
- Preview pages by `limit` only (no cursor); apply at most 100 items per call (the CLI
  chunks).
- `importance_factor` rounding to 4 decimals stops demotion near 0.0001.
