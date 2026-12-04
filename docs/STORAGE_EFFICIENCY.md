# Storage efficiency (Phase 7 analysis)

Status: analysis. Nothing in this document changes the schema. The measured numbers
are smoke results from a shared GitHub runner. The per-component figures are
**estimates** computed from PostgreSQL and pgvector type sizes, and are labelled as such.

## 1. What was measured

The CI benchmark smoke job of PR #24 (run
[47123111245](https://github.com/vsakati6691/COGNIVEX/actions/runs/47123111245)) loaded
20,000 records five times into fresh tenants. Each record had a short synthetic text
and a client-supplied 384-d float32 embedding. After each mode the job measured the
growth of `pg_total_relation_size` (heap, TOAST and every index) of `memories`,
`memory_versions` and `audit_events` together.

| Load mode | Bytes per record (3 tables, all indexes) |
|---|---|
| Single-record API, no keys | 6,437 |
| Batches of 10/50/100/500, no keys | 5,325 – 5,340 |
| Single-record API, idempotency keys + dedup | 5,255 |
| Batches, idempotency keys + dedup | 5,444 – 6,526 |

Modes ran one after another into the same tables, so the figures include index page
splits and free space left by earlier modes. They are totals, not a breakdown. The
spread (5.3–6.5 KB) is mostly index layout, not record content.

## 2. Where the bytes go (estimate, 384-d)

| Component | Estimate per record | Why |
|---|---|---|
| `memories.embedding` | ~1.55 KB | 384 × 4 B + 8 B header, stored inline (under the TOAST threshold) |
| `memory_versions.embedding` | ~1.55 KB | Every version row stores the embedding (DATA_MODEL.md §7: correctness over storage efficiency) |
| HNSW `memories_hnsw_384` | ~1.7–1.9 KB | Each index tuple holds the vector plus neighbour lists (m = 16, so up to 32 neighbours on layer 0) |
| Heap overhead, ids, timestamps, JSONB `{}` ×2, hashes | ~0.4–0.6 KB per table row | Two table rows per memory (current + version) |
| `search_tsv` + GIN | ~0.1–0.3 KB | Short synthetic texts; grows with content |
| Other B-tree indexes | ~0.3–0.5 KB | Tenant/agent/created, dedup, idempotency, expiry, the (tenant_id, id) key |
| `audit_events` row + indexes | ~0.3–0.4 KB | One row per create, ids and flags only |

Three copies of the vector (current row, version row, index) make up about 4.8 KB of the
roughly 5.3 KB measured. **Vectors dominate**. Text, metadata and audit do not.

## 3. Options, ranked by effect and risk

1. **Do not copy unchanged embeddings into version rows.** Store the embedding in a
   version row only when it changed, and resolve it from the nearest earlier version
   that has one. This saves ~1.5 KB per record at create and per metadata-only update.
   - Cost: `as_of` vector search and historical reads need that resolution.
   - Mixed versions: older binaries copy the embedding (still correct) and newer ones
     would not.
   - Needs an ADR. Expand/contract makes it additive.
2. **`halfvec` storage** (pgvector ≥ 0.7, float16). This halves all three vector copies
   (about −2.4 KB/record at 384-d). Recall loss is usually small for normalized
   embeddings, but it **must be measured** with the evaluation harness before adoption.
   It would be an opt-in per embedding space (a model with a declared precision), not
   a silent change.
3. **Binary quantization for the index only** (`binary_quantize` expression index plus
   exact re-rank). The index shrinks about 32× for the vector part. This changes the
   recall/latency trade-off and needs the scale harness with recall gates.
4. **Keep segmentation opt-in.** Segments (ADR 0010) add a second copy of the content
   and one embedding per segment. A conversation of N segments costs about N × (1.55 KB
   + its HNSW entry) at 384-d. This is the price of turn-level retrieval and is
   documented as such.
5. **Partition audit and history by time** for retention (drop old partitions rather
   than delete rows). This is an operational win, not a per-record one.

## 4. Recommendation

- Pursue option 1 first. It is the largest saving with no quality risk, and is exact
  by construction. Its design, migration name and acceptance gates are in
  [ADR 0017](adr/0017-history-vector-deduplication-deferred.md) (deferred to v0.5).
- Evaluate option 2 with the LoCoMo/LongMemEval harness and the 100K scale harness on
  the same runner. Publish the recall delta whether it is favourable or not
  (AGENTS.md invariant 23).
- Do not change defaults without that evidence.
