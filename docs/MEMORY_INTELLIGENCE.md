# Memory intelligence: facts, conflicts and supersession

Status: v0.3.0-alpha (unreleased). Code: `crates/persistora-core/src/intelligence.rs`
(pure rules), `crates/persistora-storage/src/intelligence.rs` (transactions),
`crates/persistora-server/src/routes/intelligence.rs` (HTTP). Tests:
`tests/intelligence/memory_intelligence.rs` (PostgreSQL-backed) plus unit tests in the
core module.

Persistora decides when two memories disagree **deterministically, from structured
facts**. A language model can *propose* a fact (see [AI_PROVIDER_MODEL.md](AI_PROVIDER_MODEL.md)),
but no model output makes the decision, and no model output can bypass authorization.

## 1. Structured facts

A memory can carry an optional fact: `{"entity", "attribute", "value"}`.

```json
{"entity": "customer:acme-corp", "attribute": "billing_preference", "value": "annual"}
```

| Rule | Detail |
|---|---|
| Storage | `memories.fact_entity/fact_attribute/fact_value`. All three are set or none is (`memories_fact_complete` check). History rows copy them. |
| Canonical form | Surrounding whitespace is trimmed and internal whitespace runs collapse to one space. Case is kept. |
| Comparison | Case-insensitive (`lower()`), on the canonical form. `"Annual"` equals `"annual "`. |
| Limits | Entity and attribute are 1–256 characters, value is 1–1024 characters, and no field may contain NUL. Validation is in `persistora-core::validation::validate_fact`. |
| Index | `memories_fact_key (tenant_id, lower(fact_entity), lower(fact_attribute))` on live rows. |
| Search | `filters.entity` / `filters.attribute` (exact, case-insensitive). |

A fact is **not** extracted from content by Persistora. The writer supplies it: an
agent, an application, or a reviewed model proposal. Memories without a fact are never
reported as conflicting. This is a deliberate trade-off, covered in §6.

## 2. Conflict detection — `POST /v1/memories/conflicts`

Input is either a **proposed** fact (with optional validity period and confidence) or
the id of a **stored** memory to check against the others. Persistora compares it with
the caller's *readable*, live (not deleted, not expired) memories about the same
entity and attribute, in one REPEATABLE READ snapshot, using the
`(tenant_id, lower(fact_entity), lower(fact_attribute))` index. Candidates are generated
per validity class instead of "newest N":

| Class | Bound | Can be |
|---|---|---|
| validity overlaps the proposal's | all, up to 1000 (newest `valid_from` first) | contradiction, duplicate |
| same value, any time | 50 | duplicate |
| ends at or before the proposal starts, other value | the 25 that end last | temporal change |
| starts at or after the proposal ends, other value | the 25 that start first | temporal change |

So an old but still valid contradiction is found however many newer, closed statements
exist (before v0.3.0-alpha.1 only the newest 500 were read). `compared` counts the
distinct memories compared; `candidates_truncated: true` means more than 1000 readable
memories overlap the proposal and the earliest-starting ones were not compared.

| Same value? | Validity periods overlap? | Type | Base score | Recommended resolution |
|---|---|---|---|---|
| yes | — | `duplicate` | 0.95 | `skip_duplicate` |
| no | no | `temporal_change` | 0.10 | `keep_both` (the value changed over time) |
| no | yes, proposal newer and at least as confident | `contradiction` | 0.90 | `supersede_existing` |
| no | yes, proposal not newer | `contradiction` | 0.90 | `review` |
| no | yes, proposal newer but less confident | `contradiction` | 0.90 | `review` |

- **Periods** are half-open `[valid_from, valid_to)`, and an unset `valid_to` means
  "still valid". A proposal without `valid_from` is treated as starting at the
  database's `now()`. A proposal without a confidence is treated as 1.0.
- **Score** = base × min(existing confidence, proposal confidence). It is a
  **rule-based heuristic for ordering, not a calibrated probability**, and must not be
  presented as "x% likely to conflict".
- **Order** is total and deterministic: contradiction, then duplicate, then
  temporal change; then score descending, existing `valid_from` descending, id
  ascending. The same database state and request always give the same response.
- **Basis**: every assessment carries `basis: "structured_fact_match"` and a
  human-readable `explanation` naming the stored memory and the rule that fired.
- **Not inputs**: vector similarity, keyword overlap and content wording. Similar
  wording is not evidence of contradiction. "Acme prefers monthly billing" and "Acme
  no longer prefers monthly billing" embed close together.
- **Authorization**: candidates are filtered by the same read predicate as search.
  An agent never learns that an unreadable memory exists, not even through a count
  (`compared` counts readable candidates only). Checking a stored memory the caller
  cannot read returns 404.
- **Audit**: `memory.conflicts` with counts only, when read auditing is enabled.

The response is advice. Detecting a conflict changes nothing; the caller decides,
then stores, skips or supersedes.

## 3. Supersession — `POST /v1/memories/{id}/supersede`

`{"superseded_by": "<new id>", "expected_version": 3, "reason": "customer confirmed by email"}`

Within **one transaction**:

1. A per-tenant advisory lock serializes supersession graph changes. Both memories
   are then locked `FOR UPDATE` in id order, so concurrent calls cannot deadlock.
2. Checks, in order:
   - both memories exist and are readable (404 otherwise);
   - the caller may modify the **old** memory (403 otherwise);
   - `expected_version` matches when given (409 `version_conflict`);
   - the old memory is not already superseded by a different memory (409 `already_superseded`);
   - the new memory's validity starts after the old one's (409 `invalid_supersession`);
   - no cycle is formed, checked by a recursive walk bounded at depth 256 (409 `supersession_cycle`);
   - a memory cannot supersede itself (400).
3. The old memory's `valid_to` is set to the new memory's `valid_from`. A new version
   row is recorded with `change_reason = "superseded by <id>[: reason]"`, and the
   previous version gets its `superseded_at`.
4. A `supersedes` relationship (new → old) is inserted. A unique index allows **one
   successor** per memory.
5. One audit event `memory.supersede` records ids and the version only.

Repeating the same supersession returns `200 {"status": "already_applied"}` and
changes nothing, so retries are safe. Under concurrency exactly one of N competing
supersessions of the same memory wins. The others get `already_superseded`; the DB
test `concurrent_supersessions_have_exactly_one_winner` runs 8.

Nothing is deleted. A query with `filters.valid_at` inside the old period still
returns the old memory, and its version history shows why it ended.

## 4. Who may approve

The server enforces authorization exactly as for any update. A *writer* may supersede
only memories it may modify (its own); an *admin* may supersede any memory in its
tenant; a *reader* may not supersede. The recommendation `supersede_existing` is not
a permission. It is advice that an authorized caller may act on.

## 4a. Consolidation proposals — `POST /v1/memories/consolidation`

Read-only. It finds live memories **the caller can read** that state the same fact
(entity, attribute and value, case-insensitive) during **overlapping** validity
periods, and proposes linking them with `duplicate_of`. Nothing is changed, merged or
deleted. A proposal takes effect only when an authorized agent creates the relationship
itself, with `POST /v1/memories/{source_id}/relationships` and
`{"target_id": ..., "relation_type": "duplicate_of"}`. That call is audited, versioned
and cycle-checked like any other relationship.

```json
{ "entity": "customer:acme", "attribute": "billing_preference", "limit": 50 }
```

All fields are optional. `limit` is the number of groups, 1–200 (default 50).

The rule is `same_fact_overlapping_validity`. It is deterministic, and the same data
always gives the same groups:

1. Group memories by fact key and value, case-insensitive.
2. Sort each group by `valid_from`, then `created_at`, then `id`.
3. The canonical memory is the first one that is not already `duplicate_of` another
   member. Every member whose validity overlaps it forms the group.
4. Repeat with the members that are left.

Consequences:

- **The same value in separate periods is not a duplicate.** "Annual" in 2024 and
  "annual" again in 2026, after a monthly period, are distinct facts. Half-open
  periods that only touch, `[a, b)` and `[b, c)`, do not overlap.
- **Existing links are respected.** Members already `duplicate_of` another member are
  listed in `already_linked`. Fully linked groups are not returned.
- **No access is widened.** Only readable memories are examined, and only
  `duplicate_of` edges between them are consulted. A private memory of another agent
  never appears, not even as the reason a proposal is missing.
- `can_apply` says whether *this caller* may create the link: an admin, or a writer
  that owns the source memory. Otherwise that memory's owner, or an admin, has to
  approve it.
- The scan is bounded: 500 fact keys and 100 memories per key, earliest valid first.
  Beyond that, `truncated` is set; narrow the request with `entity` or `attribute`.
- Free-text memories without a fact are not considered. Near-duplicate *wording* is
  a semantic judgement, and this endpoint does not make it.

The audit event `memory.consolidation` records only counts: examined, groups,
proposals, truncated.

## 5. Scores and confidence: four separate quantities

| Quantity | Where | Meaning |
|---|---|---|
| Source confidence | `memory.confidence` (0–1) | What the writer asserted about its source. Stored, never changed by Persistora. |
| Relevance | `score` / `relevance` in search and context | Ranking score for one query (ADR 0005). Comparable only within one response. |
| Conflict score | `ConflictAssessment.score` | Heuristic in §2, for ordering conflicts. |
| Validity | `valid_from` / `valid_to` | When the fact holds in the world. Ending validity is not lowering confidence. |

None of these is a calibrated probability. Model confidence, if a model is ever used,
is a fifth quantity. It is not stored in `memory.confidence` unless the caller
explicitly chooses to store it.

## 6. Limitations (honest)

- **Free-text contradictions are not detected.** Two memories without facts, such as
  "Acme pays monthly" and "Acme switched to annual", are not compared. Detecting those
  needs extraction (a model) or a caller-supplied fact. Graphiti has an LLM judge
  this; Mem0 Platform's "Supersede" does it by an undocumented method. Both cost model
  calls and are not deterministic. See
  [COMPETITIVE_ANALYSIS.md §8](COMPETITIVE_ANALYSIS.md).
- **Exact matching only.** `"customer:acme"` and `"customer:acme-corp"` are different
  entities, and `"annual"` and `"yearly"` are different values. No entity resolution
  or synonym handling exists.
- **One value per attribute is assumed.** Multi-valued attributes, such as "speaks
  English" plus "speaks French" for `language`, read as contradictions. Use distinct
  attributes, or treat the result as `review`.
- The conflict check is advisory and not atomic with a later write. Two agents can
  both check, both see no conflict, and both write. Supersession itself is atomic, and
  the context engine reports any remaining contradiction (§ CONTEXT_ENGINE).
- At most 1000 overlapping candidates per check (`candidates_truncated` reports more);
  temporal changes are limited to the 25 nearest on each side, so `compared` is not the
  total number of statements about the subject.
- Not yet built: reviewable consolidation proposals (merge duplicates under
  `derived_from` edges) and confidence decay or freshness scoring. See
  [ROADMAP.md](ROADMAP.md).
