# ADR 0014: Memory lifecycle as policies, a pure preview and an explicit apply

- Status: Accepted (experimental API, v0.4 development)
- Date: 2026-12-03

## Context

Long-running agents accumulate stale working notes, superseded statements and
low-confidence observations. Operators want this managed "autonomously" (by agents,
without human clicks) but safely: dry-run by default, audited, explainable, never
beyond the acting agent's rights, never losing history, and deterministic
(AGENTS.md invariants 9, 18 and 22: intelligence proposes; agents decide; heuristics are
never presented as calibrated probabilities).

## Decision

1. **Policies are configuration, not actors.** `lifecycle_policies` (tenant-scoped,
   FORCE RLS, admin-managed, at most 50, immutable except `enabled`) holds a fixed set of
   structured criteria (age since last change, type, importance, confidence,
   supersession, validity) and one action: `expire` (set `expires_at`), `delete` (soft
   delete) or `lower_importance`. No expression language, no content, no similarity.
2. **Evaluation is a pure function** (`persistora_core::lifecycle::evaluate`) of the policy,
   the memory's structured fields and an explicit reference time. It returns one
   human-readable reason per criterion with the compared values, and declines no-op
   actions (never postpones an expiry, never "lowers" to the same importance).
   Recommendation ids are a hash of (policy, memory, version).
3. **Preview** evaluates enabled policies over the caller's readable live memories in one
   `REPEATABLE READ` snapshot with one `now()`, with an SQL pre-filter equivalent to the
   criteria (so `LIMIT` cuts matches), and returns content-free recommendations with
   `can_apply` (owner writer or admin).
4. **Apply** is a separate call, a **dry run unless `dry_run: false`**, with
   `expected_version` per item. Each item runs in its own transaction under the row
   lock and is re-checked at apply time: readable (else `not_found`), modifiable (else
   `forbidden`), same version (else `version_conflict`), still matched by the enabled
   policy (else `no_longer_matches`). A real change writes the memory, a version row
   (reason names the policy), an audit row (policy id, action, recommendation id; no
   content) and — through the existing trigger — a change-feed event, atomically.
5. **No server-side automation.** There is no reaper step that applies policies and no
   `auto_apply` flag. "Autonomous" lifecycle management is an agent (for example a
   janitor agent on a schedule) calling preview and apply with its own key, so every
   change has an accountable, rate-limited, revocable actor.

## Alternatives considered

- **Background auto-apply in the reaper.** Rejected: changes without an acting agent
  violate invariant 22, bypass per-agent authorization and make revocation meaningless.
  Expiry by `expires_at` (which the reaper already enforces) is the only time-based
  effect, and it is set by an explicit apply.
- **Free-form rule expressions (SQL/CEL).** Rejected: a second query language to
  secure and bound; the fixed criteria cover the documented use cases and keep
  explanations exact. The SQL interface (ADR 0012) serves ad-hoc analysis.
- **Hard delete / merge actions.** Rejected: purge stays an admin-only, explicit memory
  operation; merging belongs to consolidation's `duplicate_of` proposals.
- **Score-based decay (e.g. importance × e^(−t/τ)).** Deferred: it would present a
  heuristic as a calibrated number. `lower_importance` is an explicit, labelled step.
- **One transaction for all items.** Rejected: one stale item would roll back the
  others; per-item outcomes are clearer and each change is still atomic.

## Consequences

- Policies are additive (new table; older binaries ignore it). The change feed and
  audit log record lifecycle changes like any other update or delete.
- "Unused" means "unchanged" because reads are not tracked per memory.
- Lifecycle throughput is bounded by design (100 items per apply, 500 recommendations
  per preview); large cleanups are a loop of preview and apply.
