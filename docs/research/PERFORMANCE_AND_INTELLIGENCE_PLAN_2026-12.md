# Performance and memory-intelligence plan (post-alpha, 2026-12-04)

Status: **plan plus measured baselines.** Nothing in this document changes code or
defaults. The targets below are engineering goals, not guarantees. Every number cites
the CI run it comes from. All runs used shared GitHub runners, so only ratios measured
within the same run are comparable (AGENTS.md invariants 11 and 23).

## 1. Goals and constraints

| Goal | Target (engineering goal) | Non-negotiable constraints |
|---|---|---|
| Concurrent reads | +30% queries/s on the 100K scale harness, same runner, read audit **on** | Read audit stays on by default; RLS and explicit tenant filters stay; no cache that can serve a revoked or other-tenant row |
| Avoidable storage | −20% bytes per record for create and metadata-only update | History stays exact and append-only; `as_of` results unchanged; older binaries stay correct (invariant 14) |
| Tail latency | Lower p95/p99 and their run-to-run CV | No change to durability of writes (`synchronous_commit` stays on for memory mutations) |
| Retrieval quality | LoCoMo recall@10 ≥ 0.75 (open since Phase 7) | Determinism (invariant 9); no mandatory model (invariant 10) |
| Answer quality | Measured at all, separately from retrieval | Reader/judge models optional, local, labelled; never in CI as a required gate |

No native storage engine: [NATIVE_ENGINE_FEASIBILITY.md](../NATIVE_ENGINE_FEASIBILITY.md)
§7 recommends staying on PostgreSQL + pgvector, and the measured bottleneck is the
database work per request, not storage layout (§2).

## 2. Baseline evidence (existing)

| Fact | Value | Source |
|---|---|---|
| Concurrent QPS, 8 clients, 100K clustered, approximate `all` | Persistora 518 vs plain pgvector ~1,990 vs Qdrant ~1,992 | [SCALE_RESULTS.md](../benchmarks/SCALE_RESULTS.md), PR #19 runs |
| Where the time goes | PostgreSQL ~1.7 cores, Persistora server ~0.07 cores: per-request DB work (audit insert, transaction, RLS), an inference without a profile | same |
| Phase 7 read path changes | 453.0 → 471.9 QPS (+4.2%) | run [47143894806](https://github.com/Persistora-Labs/persistora-db/actions/runs/47143894806) |
| Same with `PERSISTORA_READ_AUDIT_ASYNC_COMMIT=true` | 669.4 → 729.1 QPS (+8.9%) | run [47143910042](https://github.com/Persistora-Labs/persistora-db/actions/runs/47143910042) |
| p99 instability | CV 70–108%, spikes 60–150 ms (cause not investigated) | SCALE_RESULTS.md |
| Filtered `auto` anomaly | 58 ms vs 4.3 ms for `exact` on the same path (suspected generic plan of the candidate count; unverified) | SCALE_RESULTS.md |
| Bytes per record (3 tables, all indexes, 384-d) | 5,255–6,526 B; three vector copies ≈ 4.8 KB of ≈ 5.3 KB | [STORAGE_EFFICIENCY.md](../STORAGE_EFFICIENCY.md), run 47123111245 |
| Growth per update | ≈ 5.3 KB vs ≈ 0.9 KB for a plain `UPDATE` | SCALE_RESULTS.md |
| LoCoMo recall@10 (1,982 q), default / `bm25` | 0.588 / 0.649 (no provider); 0.655 / 0.675 (local model) | run [47133016318](https://github.com/Persistora-Labs/persistora-db/actions/runs/47133016318) |
| LongMemEval-S (30 q) recall@10 / default context coverage | 1.000 / **0.000** (sessions exceed the budget; context never truncates) | same |
| Answer quality | **Not measured.** No reader or judge exists | benchmarks/evaluations/README.md |

## 3. New measurements (2026-12-04, `main` 31fe48a)

Workflow `benchmarks-scale.yml`, 100K clustered records, 384-d, 8 concurrent clients,
3 repeats, read audit on, baseline and candidate built from the same commit on the same
runner. The two runs landed on different CPUs, so compare **only within a run**.

| Run | Runner CPU | Baseline → candidate | Concurrent QPS | writes/s | p50 change (6 workloads) | Recall@10 |
|---|---|---|---|---|---|---|
| [47427722412](https://github.com/Persistora-Labs/persistora-db/actions/runs/47427722412) (A/A, noise) | Intel Xeon 6975P-C, 4 vCPU | `31fe48a` → `31fe48a` | 705.8 → 686.5 (**−2.7%**) | 797.8 → 788.8 (−1.1%) | +1.2% … +4.6% | 0.9855 / 0.9853 (approx.), 1.0 filtered |
| [47427728195](https://github.com/Persistora-Labs/persistora-db/actions/runs/47427728195) | AMD EPYC 7763, 4 vCPU | `31fe48a` → `31fe48a` + `PERSISTORA_READ_AUDIT_ASYNC_COMMIT=true` | 464.0 → 489.4 (**+5.5%**) | 552.1 → 537.6 (−2.6%) | −3.1% … −4.9% (exact `all` +0.8%) | 0.9898 / 0.9848 (approx.), 1.0 filtered |

Same A/A run, other systems on the same runner (concurrent approximate `all`):
Persistora 686.5 QPS, plain pgvector 1,891.5, Qdrant 2,138.6 (2.76× and 3.12× the
per-query time).

What this shows, and what it does not:

- **Noise floor.** Identical binaries differ by up to 2.7% in QPS and 4.6% in p50 within
  one run. A change must beat roughly ±5% before it is called an improvement.
- **Async read-audit commit** gives +5.5% QPS and 3–5% lower p50 on this runner, about
  twice the noise floor; PR #29's run measured +8.9% for its code change under the same
  setting. It is a real but small gain, far from the +30% goal, and it trades the
  durability of the newest read-audit rows. It stays opt-in.
- **The filtered `auto` anomaly does not reproduce** at `31fe48a`: `auto` p50 8.41 ms vs
  `exact` 7.18 ms (A/A run), and the workflow's filtered-auto gate passed in both runs.
  P2 below becomes "keep the gate", not a fix.
- **Query p99 is stable here, write p99 is not.** Concurrent query p99 CV was 4.7% and
  6.7%, and the 60–150 ms query spikes from the PR #19 runs were not seen. Insert p99
  still varied: CV 14.7% (A/A run) and 48.9% (EPYC run; p99 32.4 ms). P6 (audit and
  version-table maintenance) stays on the list, aimed at writes.
- **Where the database time goes** (`pg_stat_statements`, A/A run, mean execution
  time): approximate search 2.21 ms; hydration of the result rows 0.95 ms (the select
  list includes `m.embedding`); key lookup 0.080 ms; audit insert 0.090 ms; tenant
  `set_config` 0.008 ms. Hydration is therefore the next lead (P5), ahead of audit
  batching (P3). This is an inference from statement means, not a profile.

## 4. Performance work, ranked

Each item lands as its own PR: an A/A run first (baseline_ref = candidate) to measure
noise, then baseline → candidate on one runner, 3 repeats, recall gates, unfavourable
results published.

| # | Change | Hypothesis | Measurement | Safety argument |
|---|---|---|---|---|
| P1 | Capture plans and waits: `scripts/explain-plans.sh` E2 on a 100K DB, `pg_stat_statements`, `pg_stat_wal`, checkpoint and autovacuum logs during the scale run | The 58 ms `auto` path and the p99 spikes have identifiable causes | Plans and wait events attached to the run | Read-only |
| P2 | Keep the filtered-auto gate in the scale workflow (the 58 ms anomaly did not reproduce at `31fe48a`, §3) | Prevents regression | Gate result per run | None |
| P3 | Batch read-audit rows (one multi-row insert per search, or a per-request audit row with result ids array) | Fewer WAL records and index inserts per read | QPS and p99 with audit on | Audit still written in the request's transaction; same content-free fields |
| P4 | Opt-in `PERSISTORA_READ_AUDIT_ASYNC_COMMIT` (exists) | Fewer fsync waits on reads | §3 same-run ratio | **Trades durability of read-audit rows** (a crash can lose the last few hundred ms of read audit, never memory writes). Stays opt-in, documented; not a default |
| P5 | Hydrate result rows without `m.embedding` unless `include_embedding` is set (today the select list includes it; 0.95 ms mean per hydration in §3) | Fewer bytes read and decoded per search (384 × 4 B per row) | QPS, hydration mean in `pg_stat_statements`, A/A first | Column projection only; same predicates and authorization |
| P6 | Audit table fillfactor, time partitioning, autovacuum settings for `audit_events` | Fewer p99 spikes | p99 CV across repeats | Operational; append-only kept |

## 5. Storage work, ranked

| # | Change | Estimated effect | Gate |
|---|---|---|---|
| S1 | Store the embedding in a version row only when it changed (ADR 0017, deferred, on `phase10/unmerged-local-commits`) | ≈ −1.5 KB of ≈ 5.3–6.4 KB per create and per metadata-only update, i.e. **≈ 23–28% (estimate)** | Measured bytes/record before/after; `as_of` vector search equivalence tests; mixed-version drill (old binary writes still correct) |
| S2 | Content de-duplication for unchanged versions | Depends on update mix; not estimated | Same as S1 |
| S3 | `halfvec` per embedding space (opt-in) | ≈ −2.4 KB/record at 384-d (estimate) | LoCoMo/LongMemEval and 100K recall deltas published first |
| S4 | Audit/history time partitioning | Retention without bloat; no per-record change | Drill: drop partition under load |

## 6. Memory-intelligence improvements (proposals only)

All of these keep invariants 18 and 22: they propose, agents decide; candidates are only
memories the caller can read; applying a proposal is a versioned, audited call.

| # | Proposal | Measure (retrieval and answer quality separately) |
|---|---|---|
| I1 | **Answer-quality harness**: optional local reader (Ollama, pinned model and digest) over the compiled context; deterministic exact-match/token-F1 on LoCoMo; optional LLM judge labelled as such; never a required CI gate | Retrieval: recall@k, context coverage (existing). Answer: EM/F1 per category, with the reader model, prompt and seed recorded |
| I2 | Segment-aware default context when segments exist (pack evidence turns, not whole sessions) | LongMemEval-S context coverage (today 0.000 default) and answer-turn coverage |
| I3 | Deterministic temporal query handling (dates in the query → `valid_at` window boost) | LoCoMo temporal category recall@10, held-out half |
| I4 | Entity alias table proposed by consolidation (`customer:acme` ↔ `customer:acme-corp`), accepted by an agent | Labelled synthetic set: precision/recall of alias proposals; zero auto-merges |
| I5 | Free-text contradiction candidates from an optional model, returned as `review` only | Labelled pairs: precision of `review` flags; never `supersede_existing` without structured facts |

Rejected: length-normalized keyword rank (`perf/keyword-length-normalization`) lowered
LoCoMo recall@10 from 0.588 to 0.386 and stays unmerged.

## 7. Datasets and licences

LoCoMo (CC BY-NC 4.0) and LongMemEval (MIT) are downloaded at run time, checksum-pinned,
never committed (benchmarks/evaluations/README.md). Published numbers stay retrieval-only
until I1 exists; results are **not comparable** with published end-to-end QA scores.
