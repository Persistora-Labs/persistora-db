# Native storage engine: feasibility

Status: analysis (Phase 7, P3). Decision requested: **do not start a native engine now**;
revisit when one of the triggers in §6 is met with measured evidence.

## 1. Question

Should Cognivex replace PostgreSQL + pgvector (ADR 0001) with its own storage engine?
Such an engine would have its own log, its own pages and vector index, and an
LSM-backed or columnar history. The goals would be latency, footprint or
memory-specific features.

## 2. What PostgreSQL gives Cognivex today (and a native engine would have to re-earn)

| Guarantee | How it is met now | Native-engine cost |
|---|---|---|
| Durability, crash recovery, PITR | WAL, `synchronous_commit`, base backups; backup/restore drill in CI | Write-ahead log, checkpoints, torn-page handling, recovery tests, backup tooling |
| Transactions across memory, version, relation, segment and audit rows (invariant 4) | One SQL transaction; `REPEATABLE READ` snapshots for multi-statement reads (invariant 12) | MVCC or OCC, snapshot isolation, deadlock handling |
| Tenant isolation as defence in depth (invariant 2) | FORCEd RLS plus explicit filters; no superuser; tests assert both | An authorization layer inside the engine, equally provable |
| Rolling upgrades (invariant 14) | Additive sqlx migrations, triggers for older writers, readiness on checksums; mixed-version drill | On-disk format versioning, online format migration |
| Operations | Managed offerings (RDS/Aurora, Cloud SQL, AlloyDB, Azure), CNPG on Kubernetes, standard monitoring | Every operational tool built and documented in-house |
| Query features | Full-text (GIN), JSONB containment, B-tree filters, HNSW with iterative scans, `EXPLAIN` | Re-implemented or embedded |

Each row took the project weeks of verified work in PostgreSQL. A native engine
restarts all of them at once, and most design partners will also ask "can we run it on
our managed Postgres?".

## 3. Where PostgreSQL measurably costs Cognivex

These come from measured, smoke-labelled runs:

- **Plan choice, not storage.** The filtered `auto` anomaly (57.96 ms vs 4.32 ms exact,
  PR #23) was a cached generic plan. auto_explain captured it: a sequential scan whose
  filter still holds `$n` parameters. Per-transaction `plan_cache_mode =
  force_custom_plan` removes it, with the same data and the same PostgreSQL. The
  measurements are in DEVELOPMENT_STATUS.md, Phase 7. This was a query-planning issue,
  not something a storage engine would have avoided.
- **Write amplification.** Each create writes a memory row, a version row and an audit
  row, each with indexes. The single-record API reached 497–1,169 records/s on a shared
  4-vCPU runner (PR #24). Batching the same guarantees reached 2,062–4,209 records/s.
  The cost is round trips and per-statement overhead, which batching removes inside
  PostgreSQL.
- **Footprint.** About 5.3–6.5 KB per 384-d record, mostly three copies of the vector
  (STORAGE_EFFICIENCY.md). Options inside PostgreSQL (no vector copy in unchanged
  versions, `halfvec`, quantized indexes) address most of it.
- **Filtered ANN.** HNSW post-filtering under-fills selective filters. The adaptive
  exact/approximate strategy and pgvector iterative scans handle the measured cases;
  recall is 1.0 for exact by construction.

None of these needs a new engine today. Each has a cheaper, measurable fix in place.

## 4. What a native engine could do better (in principle)

- Tenant-partitioned vector indexes (one small graph per tenant or agent) with
  filter-aware traversal. This removes under-fill without exact fallbacks.
- Append-only history stored once, with vectors deduplicated across versions.
- Co-locating segments with their parent for locality.
- Lower per-request overhead for tiny transactions.

Most of these can be approached first inside PostgreSQL:
- partitioning by tenant hash;
- per-tenant partial indexes for very large tenants;
- the history change in STORAGE_EFFICIENCY.md option 1;
- the batch API.

## 5. Effort and risk (order of magnitude)

| Component | Effort (engineer-months) | Main risk |
|---|---|---|
| WAL + recovery + checkpoints | 4–6 | Data loss bugs found late |
| MVCC / snapshot isolation | 3–5 | Subtle anomalies across version, audit and relation writes |
| Vector index with filtered search | 3–4 | Recall/latency regressions vs pgvector |
| Full-text, JSONB filters | 2–3 | Feature gaps |
| Backup, restore, replication | 3–6 | Operational trust |
| Format versioning, online upgrade | 2–3 | Breaking rolling upgrades |

Total: roughly **17–27 engineer-months** before parity, plus a long hardening period.
These are planning estimates, not measurements.

## 6. Triggers to revisit (all need evidence from the repository's own harnesses)

1. A design partner workload where PostgreSQL tuning, partitioning and batching leave
   p95 search latency above target at the partner's scale, on dedicated hardware.
2. Storage cost after STORAGE_EFFICIENCY.md options 1–2 still blocks adoption.
3. A feature that cannot be expressed transactionally in PostgreSQL (none is known
   today).

## 7. Recommendation

- Stay on PostgreSQL + pgvector.
- Invest in:
  1. version-row vector de-duplication;
  2. `halfvec`/quantization behind evaluation gates;
  3. tenant partitioning for the largest tenants;
  4. keeping the storage layer behind `cognivex-storage`, so an engine change would
     stay contained if a trigger is ever met.
- Re-assess at the first trigger, with the scale harness on dedicated hardware.

## 8. Go / no-go criteria (Phase 10)

These criteria decide whether a native engine moves from "feasibility" to a funded
prototype. They are **gates to measure, not results**. No run so far has measured them on
dedicated hardware. All of them must hold, measured with the repository's harnesses on
the same dedicated host for both engines, and published whether favourable or not
(invariant 23):

1. **Exhausted alternatives.** The v0.5 storage work is merged and measured first:
   version-row vector deduplication (ADR 0017), the `halfvec` evaluation and tenant
   partitioning for the largest tenants.
2. **A real workload misses its target.** A design partner's workload (or the 1M-record
   scale harness shaped like it) misses an agreed p95 search or write target after tuning,
   at the partner's scale, with recall@10 held at the evaluation gate.
3. **A prototype wins by a margin.** It beats PostgreSQL + pgvector by at least 2× on
   that target, or by at least 40 % on storage per record, at equal recall@10 (within
   1 point) on the LoCoMo and synthetic evaluations.
4. **Guarantees are kept.** The prototype keeps every AGENTS.md invariant that PostgreSQL
   gives today:
   - tenant isolation with a negative test;
   - transactional version and audit rows;
   - one-snapshot reads;
   - backup and point-in-time restore;
   - replication or a documented HA story.
   Otherwise the design names the replacement for each one.
5. **People and process.** Two maintainers can own it. The crash-recovery and fuzz
   testing plan (Jepsen-style fault injection, file-format fuzzing) is in the design
   before code.

Until all five hold, the recommendation in §7 stands. The storage layer stays behind
`cognivex-storage`, so meeting the gates later does not require an API change.

