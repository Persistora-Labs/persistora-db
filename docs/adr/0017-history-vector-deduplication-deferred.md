# ADR 0017: Deduplicating embeddings in version history — designed, deferred to v0.5

- Status: Accepted (deferral). The design below is the plan of record. Nothing in the
  schema changes in Phase 10.
- Date: 2026-12-04
- Related: ADR 0004 (bitemporal history), DATA_MODEL.md §7, STORAGE_EFFICIENCY.md §2–§4,
  NATIVE_ENGINE_FEASIBILITY.md §7, AGENTS.md invariants 4, 12, 13, 14.

## Context

Every memory mutation writes a `memory_versions` row, and each row stores the full
embedding, even when only metadata, importance or visibility changed. STORAGE_EFFICIENCY.md
estimates the cost:

- **Per version row.** At 384 dimensions this is about 1.55 KB.
- **Share of the record.** Three vector copies (current row, version row, HNSW entry)
  make up about 4.8 KB of the 5.3–6.5 KB per record measured in the CI smoke (run
  47123111245).
- **Growth.** Each metadata-only update adds another full copy.

Option 1 there, storing a version's embedding only when it changed, is the largest
saving with no recall risk. The Phase 10 brief asked for `perf/history-vector-dedup` *or*
an ADR deferring it.

## Decision

Defer the implementation to v0.5. Phase 10 capacity went to the P1 items (writable
branches, Studio, OIDC/MCP authentication). The change touches the hottest invariants:

- append-only history (4);
- one-snapshot reads (12);
- one embedding space per comparison (13);
- mixed-version safety (14).

It deserves its own reviewed PR with drills, not a deadline merge.

### The design to implement

1. **Additive column.** Add `memory_versions.embedding_from_version INT NULL`.
   - `embedding` stays nullable. A version row either stores its embedding, or leaves it
     NULL and names the earlier version of the same memory that holds it.
   - The row keeps `embedding_dim`, `embedding_model` and `embedding_model_version`, so
     the embedding space is known without the join.
   - A CHECK enforces
     `embedding IS NOT NULL OR embedding_dim IS NULL OR embedding_from_version IS NOT NULL`
     and `embedding_from_version < version`: no missing vectors, no forward references.
   - Composite FK `(tenant_id, memory_id, embedding_from_version)` →
     `memory_versions (tenant_id, memory_id, version)`.
2. **Writers.** A new binary writes `embedding = NULL, embedding_from_version = v` when
   the embedding, model, version and dimension are unchanged since version `v`. Old
   binaries keep copying the full embedding, which stays correct. There is no rewrite of
   existing rows: history is append-only.
3. **Readers.** Historical reads and `as_of` vector search resolve
   `COALESCE(v.embedding, src.embedding)` with one join to the source row inside the same
   statement, so the one-snapshot rule holds. A source row is never superseded or
   deleted independently: purge removes all versions of a memory together.
4. **Mixed versions.** An older binary that reads `memory_versions.embedding` directly
   would see NULL for deduplicated rows and silently drop them from `as_of` vector
   search. So the migration is named `NNNN_breaking_history_vector_refs.sql`, and older
   binaries fail readiness against it (invariant 14).
5. **Exports and snapshots.** These resolve the same way. Snapshot items reference
   `(memory_id, version)` and are unaffected.

### Acceptance criteria (all required before merge)

- Storage: the CI benchmark smoke shows the version-row share falling by ≥ 1.2 KB per
  record at 384-d for a create + 2 metadata-update workload, measured on the same runner
  as the baseline. Report the numbers whether they are favourable or not (invariant 23).
- Correctness: property tests show that resolved embeddings equal the full-copy
  embeddings for random histories, including purge and supersede. DB tests show `as_of`
  vector search returns identical results before and after, on a fixture with
  metadata-only updates.
- Latency: `as_of` search p95 regresses by no more than 10 % in the benchmark smoke (the
  extra join is on a primary key).
- Drills: the mixed-version drill proves an older binary refuses readiness, and the
  upgrade drill from v0.3 keeps every historical read identical.
- Evaluations: the LoCoMo and synthetic evaluation scores are unchanged (exactness is by
  construction; the run proves no path was missed).

## Alternatives considered

- **`halfvec` for history only.** Halves the copy but changes historical vectors (lossy)
  and splits the embedding space (invariant 13). Rejected for history. It remains a
  separate, evaluation-gated option for current rows.
- **Content-addressed embedding table** (`embeddings(hash) ← versions`). Saves more
  across memories with identical vectors, which is rare outside duplicates. It adds a
  shared table that complicates tenant closure and purge. Revisit only if measurements
  show cross-memory duplication.
- **Rewriting existing history to deduplicate.** Rejected: history is append-only
  (invariant 4), and an UPDATE of millions of rows is an operational risk.

## Consequences

- v0.4 keeps the known storage cost. DATA_MODEL.md §7 and STORAGE_EFFICIENCY.md stay
  accurate.
- The v0.5 implementation has a reviewed design, a migration name and pass/fail gates.
