# Benchmarks

**No benchmark results have been published.** Only CI smoke runs exist (§5), which are
explicitly not comparable. This document defines the methodology so that results, when
produced, are reproducible and honestly comparable.

## 1. Harness

[`benchmarks/run_bench.py`](../benchmarks/run_bench.py) (Python standard library + the
in-repo SDK) runs against a live server:

```bash
PERSISTORA_URL=http://127.0.0.1:8080 PERSISTORA_ADMIN_TOKEN=... \
  python benchmarks/run_bench.py --records 10000 --dim 384 --queries 200 --k 10 \
  --concurrency 8 --seed 42 --out benchmarks/results/<date>-<host>.json
```

It creates a fresh tenant and a `writer` agent with a very high rate limit (so the
limiter does not distort results) and a 60 s query timeout, then measures:

| Metric | Definition |
|---|---|
| Write throughput | `records / wall-clock seconds` for creates with client-supplied embeddings, `deduplicate=false`, `--concurrency` threads |
| Write latency | p50/p95/p99 per create, client-side |
| Vector search latency | p50/p95/p99, embedding only, weights `vector=1`, others 0, **per `vector_strategy`** (`--strategies`, default `auto,approximate,exact`; `approximate` = the pre-0.3 behaviour) |
| Recall@k | `|returned top-k ∩ exact top-k| / k`, mean, p05 and min over queries; exact = brute-force cosine in Python over the vectors the caller may read |
| Retrieval paths | count of `retrieval.vector_path/reason` per strategy (what `auto` actually chose) |
| Workloads | `all` (every record); with `--agents N > 1`, records belong privately to N agents and two more run: `own` (agent 0 searching among all rows, reading only its 1/N) and `filtered` (an admin with `agent_ids=[agent 0]`) |
| Hybrid search latency | p50/p95/p99 for 3 random words + the query embedding, default weights |

Data (seeded, deterministic) and 12-word synthetic texts; `--distribution`:

- `clustered` (default, the **defined representative workload**): text embeddings sit
  near a low-dimensional manifold with topical clusters. Points are drawn from a
  50-component Gaussian mixture in a 24-dimensional latent space (`--clusters`,
  `--latent-dim`, `--spread 0.5`), mapped to `--dim` by a fixed random projection, plus
  isotropic noise (`--noise 0.5`), then normalized. Queries are fresh draws from the
  same distribution. Resulting cosine similarities resemble sentence embeddings: best
  match ≈ 0.85–0.92, same-topic ≈ 0.75–0.85, unrelated ≈ 0.1.
- `uniform` (stress test only): isotropic random unit vectors with unrelated random
  queries. In 384 dimensions all distances concentrate, so the exact top-k is nearly
  arbitrary; every approximate index scores poorly. It bounds the worst case and says
  nothing about semantic quality.

Neither is a labeled retrieval-quality dataset; recall here is ANN-vs-exact agreement.

Output JSON includes parameters, Python/OS/machine info, the server `/health` body,
`label` (`smoke` on GitHub Actions, else `local`) and `raw` per-query latencies and
recalls for every workload and strategy.

## 2. Rules for publishing results

1. Record hardware (CPU, RAM, disk), OS, PostgreSQL and pgvector versions and settings
   (`shared_buffers`, `maintenance_work_mem`, `max_parallel_workers`), Persistora commit.
2. Client and server on the same host must be stated; latencies include HTTP and JSON.
3. Report warm-up policy and run at least 3 times; report the median run and spread.
   The harness runs `--warmup` untimed queries (default 20, drawn from the same
   distribution but not the measured ones) for every workload and strategy, on both
   Persistora and Qdrant. CI runs `ANALYZE memories` after loading (`--after-load`,
   recorded as `after_load` in the JSON), so plans do not race autovacuum.
4. **CI numbers are not comparable**: shared GitHub runners are noisy. CI may run the
   harness as a smoke test only.
5. Do not compare against other systems unless they ran on the same hardware with
   equivalent recall targets and their configuration is published.
6. Commit raw JSON under `benchmarks/results/` alongside any summary.

## 3. Planned comparisons

| Comparison | Question |
|---|---|
| Persistora vs. raw pgvector SQL | Overhead of the API, ranking and audit layer |
| Filtered recall (1 agent among N) | Problem P1 in [COMPETITIVE_ANALYSIS.md](COMPETITIVE_ANALYSIS.md): does iterative scan keep recall? |
| `as_of` search vs. current search | Cost of unindexed history scans as history grows |
| hash vs. external embeddings | Retrieval quality on a labeled agent-memory dataset (dataset TBD) |
| Other memory stores / vector DBs | Only under rule 5 |
| Conflict detection (v0.3) | Precision/recall on a labeled set of fact pairs (contradiction / duplicate / temporal change / unrelated), vs. an LLM-judged baseline; LLM calls per decision; run-to-run agreement |
| Temporal correctness (v0.3) | Fraction of `valid_at` queries returning exactly the facts valid at that instant after N supersessions |
| Context compilation (v0.3) | Tokens used and answer-relevant facts included vs. naive top-k at equal budget; p50/p95/p99 latency |

## 3a. Query plans

`scripts/explain-plans.sh` captures `EXPLAIN (ANALYZE, BUFFERS)` for the vector channel
(as implemented, and with a distance-only `ORDER BY` for comparison), the keyword
channel, the filter channel and the reaper scan, executed as the runtime role under RLS
on the database the benchmark just populated. It then runs an **SQL-level recall sweep**
(R1): for every 384-d dataset with ≥ 1,000 rows, 50 perturbed stored vectors as queries,
exact top-10 by sequential scan versus the server's ANN query shape at `ef_search` 40,
64, 100, 200 and 400, with mean/min recall@10 and SQL time per query (R2 shows the probe
uses the HNSW index). CI uploads it with the benchmark JSON (`benchmark-results`
artifact: `bench.json`, `bench-uniform.json`, `explain.txt`).

## 3b. Recall tuning

Vector search uses pgvector HNSW with iterative scans (`relaxed_order`) and
`hnsw.ef_search = max(PERSISTORA_HNSW_EF_SEARCH, candidate_k)`; `candidate_k =
clamp(4 × limit, 50, 400)`. Because `relaxed_order` may return candidates slightly out
of order, the candidates are materialized and re-sorted by exact distance (then id)
before ranking — the pattern pgvector documents. Default `PERSISTORA_HNSW_EF_SEARCH` = 100 (pgvector's own
default is 40). Measure recall@k against the exact baseline with your embeddings before
lowering it; raise it (≤ 1000) if recall matters more than database CPU.

## 3c. Not yet run (needed before any comparative claim)

| Run | Status |
|---|---|
| 100K and 1M records, dims 384/768/1536, documented dedicated hardware | 100K at 384-d on a shared runner (§5, PR #19); 1M, other dims and dedicated hardware not run |
| Plain pgvector SQL baseline (same PostgreSQL, same vectors, same `ef_search`) | `benchmarks/compare_pgvector.py` (PR #19); shared-runner results in §5. Also `scripts/explain-plans.sh` R1 |
| Qdrant on the same hardware with equivalent recall targets | Smoke harness ready (`benchmarks/compare_qdrant.py`, CI job `benchmark comparison smoke`): same seeded vectors, same runner, HNSW m=16/ef_construct=64, `hnsw_ef` 100 and `exact`; no dedicated-hardware run |
| Filtered recall: one agent among many / tenant visibility filters | Smoke only (2% selectivity, §5); more selective filters and > 10K rows not run |
| Concurrent read/write mix, soak, history growth for `as_of` | Not run |
| v0.3 memory-intelligence evaluations (conflict P/R, temporal correctness, context tokens) | Not run — no labeled dataset yet; correctness is covered by DB tests only |
| Clustered vs. uniform recall gap investigation | Not run in v0.3 (see §3b for the observation) |
| Multi-tenant HNSW cost (one global index, tenant predicate in the iterative scan) | Observed in the smoke above (uniform after clustered); not isolated |

## 3d. Memory-system comparisons (Mem0, Zep / Graphiti)

| System | Status | Why |
|---|---|---|
| Qdrant (vector DB) | Smoke harness (§3c) | Same vectors, run in CI; measures engine + API overhead, not memory semantics |
| pgvector (raw SQL) | SQL-level only (R1) | Persistora is built on it; the difference is the API, auth, RLS, audit and ranking layer |
| Mem0 OSS | Not run | Requires an LLM for every add (README: "Mem0 requires an LLM to function"; `infer=False` stores raw text). An LLM-free comparison would measure only its vector store (Qdrant by default), and an LLM run is not reproducible offline |
| Zep | Not run | Community Edition discontinued 2025-04-02; Zep Cloud is a hosted service (cannot be run on the same hardware) |
| Graphiti | Not run | Needs Neo4j / FalkorDB / Neptune plus an LLM for extraction; a fair run needs the same LLM and a labelled task |

The comparable axis across memory systems is task quality on public datasets. Those vendors publish
end-to-end QA scores with an LLM reader and judge (LoCoMo, LongMemEval); Persistora
publishes none. `benchmarks/evaluations/public_retrieval.py` measures only evidence
retrieval, which is a necessary input to QA and not comparable with those scores.

## 4. Known gaps in the harness

- One host and one tenant per run; multi-agent and `agent_ids` workloads exist
  (`--agents`), multi-tenant load does not.
- No mixed read/write load, no long-running soak, no update/history workload.
- Exact baseline is O(N) Python per query — slow above ~50k records.

## 5. Recorded runs

### Phase 8 (2026-12-03): no new benchmark results

Phase 8 added interfaces (SQL subset, change feed, lifecycle), not performance work.
**No performance improvement is claimed**, and the brief's ≥30% target was not
attempted. The `benchmark smoke (release build)` CI job passed on the per-piece heads
(#31 [47208937406](https://github.com/Persistora-Labs/persistora-db/actions/runs/47208937406),
#32 [47208860037](https://github.com/Persistora-Labs/persistora-db/actions/runs/47208860037)).
It is a smoke run on a shared runner, so its numbers are not recorded as results.

Costs the new features add (by design, not measured):
- Every memory mutation inserts one `memory_events` row from a trigger.
- Each open SSE stream runs one indexed poll per `PERSISTORA_EVENTS_POLL_MS` while idle.
- Lifecycle preview runs one bounded query per policy.

Measure these before making capacity claims.

### CI — 2026-12-03, 100K scale, same runner: Phase 7 reads (PR #29)

Workflow `benchmarks-scale.yml` used the same data and harness as the PR #19 entry below:
100K clustered records, 384-d, 8 concurrent clients, read audit on. The baseline and
candidate run on one runner in their own target dirs, and the binaries were verified to
differ. (Earlier Phase 7 comparisons measured one binary twice; see DEVELOPMENT_STATUS,
Phase 7.)

| Run | Baseline → candidate | Concurrent QPS | filtered `exact` p50 | filtered `auto` p50 |
|---|---|---|---|---|
| [47143912245](https://github.com/Persistora-Labs/persistora-db/actions/runs/47143912245) | candidate only, `d985829` (PR merge) | 482.9 | 10.34 | 11.26 |
| [47143894806](https://github.com/Persistora-Labs/persistora-db/actions/runs/47143894806) | `27447ec` → `fd8b06c` | 453.0 → 471.9 (+4.2%) | 11.33 → 10.74 | 12.51 → 11.90 |
| [47143910042](https://github.com/Persistora-Labs/persistora-db/actions/runs/47143910042) | `27447ec` → `fd8b06c` with `PERSISTORA_READ_AUDIT_ASYNC_COMMIT=true` | 669.4 → 729.1 (+8.9%) | 7.10 → 6.62 | 8.36 → 7.89 |

- Recall@k for every filtered strategy is 1.0 in all three runs.
- Absolute numbers differ by about 1.5× between runners. Only same-run ratios are
  comparable.

### CI — 2026-12-03, LoCoMo + LongMemEval-S: no provider vs a local embedding model (PR #27, [47133016318](https://github.com/Persistora-Labs/persistora-db/actions/runs/47133016318), commit `7d929db`)

Workflow `semantic-evals.yml`, one shared runner, both profiles on the same data:
- no provider: keyword + filters, the CI profile;
- `nomic-embed-text:v1.5` (Ollama 0.40.19 pinned by digest, model digest
  `0a109f422b47`, 768-d) through the OpenAI-compatible provider; no hosted service.

Retrieval only: there is no LLM reader or judge, so the numbers are **not comparable**
with published QA scores. LoCoMo uses all 1,982 questions; LongMemEval-S uses its first
30 questions, stored with `turn:256:0` segmentation. Context budget 1,000 approximate
tokens.

| Metric (retrieval only, no LLM) | No provider | `nomic-embed-text:v1.5` |
|---|---|---|
| LoCoMo recall@10, default search (1,982 questions) | 0.588 | 0.655 |
| LoCoMo recall@10, `bm25` (best configuration) | 0.649 | 0.675 |
| LoCoMo MRR@10, default search | 0.430 | 0.492 |
| LoCoMo context coverage, default / `utility_compact` | 0.603 / 0.639 | 0.693 / 0.693 |
| LongMemEval-S recall@10, default / `segments` search (30 questions) | 1.000 / 0.967 | 1.000 / 0.967 |
| LongMemEval-S context coverage, default context | 0.000 | 0.000 |
| LongMemEval-S context coverage, `segments` context | 0.567 | 0.433 |
| LongMemEval-S answer-turn coverage, `segments` context | 0.250 | 0.283 |

- LoCoMo moves toward the 0.75 goal but does not reach it.
- LongMemEval-S default context covers no evidence although retrieval finds every
  evidence session: those sessions do not fit the budget whole, and context never
  truncates a memory. Segments make coverage non-zero.
- The model lowers segment context coverage on LongMemEval-S while raising answer-turn
  coverage. With 30 questions this is a small sample.
- Reproduced on this PR's head `6639cd2` ([47154381712](https://github.com/Persistora-Labs/persistora-db/actions/runs/47154381712)): every recall and coverage figure is
  identical; MRR@10 and mean context tokens differ in the fourth decimal.

### CI smoke — 2026-12-03, ingestion: single-record API vs `POST /v1/memories/batch` (PR #24, [run 47123111245](https://github.com/Persistora-Labs/persistora-db/actions/runs/47123111245), commit `e8db4dd`)

Job "benchmark smoke (release build)", `benchmarks/batch_ingest.py`:
- 20,000 records per mode, 384-d client-supplied embeddings, 8 client threads with one keep-alive connection each;
- each mode loads into a fresh tenant;
- the tables are not emptied between modes, so later modes insert into larger indexes (the order is recorded).

Every mode has the same per-record guarantees: one `memories` row, one `memory_versions` row and one `audit_events` row in the creating transaction, under RLS. The harness verified, for every mode, that each of the three tables grew by exactly 20,000 rows for the mode's tenant. Shared GitHub runner (4 vCPU), smoke label, not authoritative.

| Mode | No keys: records/s | Speedup | Idempotency keys + dedup: records/s | Speedup |
|---|---|---|---|---|
| single-record API | 1,168.7 | 1.00× | 496.9 | 1.00× |
| batch 10 | 3,364.1 | 2.88× | 2,062.0 | 4.15× |
| batch 50 | 3,875.1 | 3.32× | 3,143.6 | 6.33× |
| batch 100 | 3,837.0 | 3.28× | 3,625.5 | 7.30× |
| batch 500 | 4,208.5 | 3.60× | 2,791.5 | 5.62× |

- The ≥2× target is met for every batch size, in both modes.
- With keys, batches of 500 were slower than batches of 100. This was not investigated. One untested explanation is that a 500-record transaction holds its dedup and idempotency locks longer while 8 such transactions run at once. Until it is measured, batches of 50–100 are the recommended size.
- Bytes per record (three tables with all indexes, measured growth) were 5.3–6.5 KB. The breakdown is in STORAGE_EFFICIENCY.md.


### CI — 2026-12-03, 100K scale: Persistora vs plain pgvector vs Qdrant (PR #19, [run 47038585451](https://github.com/Persistora-Labs/persistora-db/actions/runs/47038585451))

The full method, resources, disk and history growth are in `docs/benchmarks/SCALE_RESULTS.md`, and the raw JSON is in `benchmarks/results/2026-12-03-scale-100k/`. Both land with PR #19.

Conditions:
- **Shared runner, not authoritative.** One 4-vCPU ubuntu-latest VM ran all three systems, one at a time.
- 100,000 records, 384-d, clustered data.
- Means over 3 repeats; uniform data ran once.
- HNSW m 16, ef_construction 64, ef_search 100 on all three systems.

| Metric | Persistora (HTTP) | Plain pgvector (SQL) | Qdrant (REST) |
|---|---|---|---|
| Writes/s, one record per request, 8 clients | 582 (CV 6.9%) | 1297 (6.4%) | 1328 (2.1%) |
| Approximate top-10, `all`, p50 / p99 ms | 4.27 / 9.55 | 1.37 / 1.65 | 1.15 / 1.30 |
| Recall@10 (mean) | 0.9905 | 0.9907 | 0.9998 |
| Exact top-10, `all`, p50 ms | 77.3 | 40.7 | 6.6 |
| Filtered (2% selectivity), best strategy, p50 ms | 4.32 (exact) | 1.55 (exact) | 0.72 (exact) |
| QPS with 8 client processes | 518 (12.3%) | 1990 (1.8%) | 1992 (8.2%) |
| Disk after load | 726 MiB | 394 MiB | 330–933 MiB |
| History growth per update | 5,317 B (version + audit + MVCC) | 911 B (no history) | — |

Repeat run [47044379391](https://github.com/Persistora-Labs/persistora-db/actions/runs/47044379391) used a different CPU (EPYC 7763 instead of 9V74). Absolute numbers moved by up to ~45%, but no comparison changed direction. Persistora: 573 writes/s, approximate p50 5.49 ms, 484 QPS.

Unfavorable results, published as rule 2 requires:
- Persistora is slower and larger on every throughput, latency and disk metric here. The one exception is approximate filtered search on uniform data (see SCALE_RESULTS.md).
- Filtered `auto` chose the exact path and took **58 ms** p50 (39.8 ms in the repeat), against 4.3 ms (6.3 ms) when `exact` is requested.
- Persistora p99 spikes of 60–150 ms (CV up to 108%); cause not investigated. This is not yet explained and is tracked in DEVELOPMENT_STATUS.md.

### CI — 2026-12-03, retrieval and context strategies A/B (PR #16, [run 47044268000](https://github.com/Persistora-Labs/persistora-db/actions/runs/47044268000), commit `1f36369`)

This run measures retrieval only (no LLM reader or judge), with no embedding provider (the CI `evaluations` job sets none, so retrieval is keyword and filters only; earlier revisions of this page said "offline hash embedder", which was wrong), labelled `smoke`.

Splits:
- LoCoMo (1,982 questions): dev is the first half of the conversations, held-out the second half.
- LongMemEval-S (50 questions): split by the parity of sha256(question_id).

**LoCoMo search**

| Config | R@5 | R@10 (dev / held-out) | R@20 | Hit@10 | MRR@10 | nDCG@10 | p50 / p95 / p99 ms |
|---|---|---|---|---|---|---|---|
| default (`cover_density`, weighted) | 0.513 | 0.588 (0.591 / 0.586) | 0.660 | 0.644 | 0.430 | 0.455 | 4.9 / 8.1 / 9.8 |
| `fusion: rrf` | 0.515 | 0.603 (0.607 / 0.599) | 0.670 | 0.657 | 0.429 | 0.456 | 4.8 / 8.1 / 9.8 |
| `keyword_ranking: bm25` | 0.581 | 0.649 (0.648 / 0.650) | 0.706 | 0.705 | 0.489 | 0.512 | 6.4 / 8.4 / 9.1 |
| `bm25` + `rrf` | 0.582 | 0.650 (0.650 / 0.649) | 0.706 | 0.706 | 0.489 | 0.512 | 6.3 / 8.4 / 8.9 |

**LoCoMo context** (1,000-token budget; coverage = share of evidence turns in the context)

| Config | Coverage (dev / held-out) | Mean tokens | Mean items | p50 ms |
|---|---|---|---|---|
| default (`rank`, `text`) | 0.603 (0.606 / 0.600) | 980 | 12.0 | 5.8 |
| `utility` | 0.616 (0.618 / 0.613) | 976 | 13.8 | 6.8 |
| `compact` | 0.621 (0.624 / 0.618) | 983 | 14.9 | 5.8 |
| `utility` + `compact` | 0.639 (0.642 / 0.637) | 978 | 17.5 | 7.3 |
| `utility` + `compact` + `bm25` | 0.686 (0.685 / 0.686) | 982 | 18.7 | 8.8 |

**LongMemEval-S search**:
- default: R@10 0.98, MRR 0.798, nDCG 0.842, p50 4.0 ms.
- `bm25`: R@10 1.0, MRR 0.957, nDCG 0.967, p50 7.4 ms.
- Context coverage is 0.0 for every config. A whole session (up to ~60 KB) never fits 1,000 tokens, and memories are never truncated.

Observations:
- The gains hold on both splits.
- The first BM25 implementation (run [47036931004](https://github.com/Persistora-Labs/persistora-db/actions/runs/47036931004)) had the same recall, but p50 was 216 ms and p95 699 ms.
- The **0.75 recall@10 target is not reached.**
- The defaults stay unchanged until there is an evaluation with a real embedding model.

### CI — 2026-12-03, LoCoMo with length-normalized keyword rank (reverted)

Same data, embedder (`hash`) and harness as run 47016302750 below; the only change was
`ts_rank_cd(..., 2)` (rank divided by memory length) in the keyword channel.

| Run | Keyword rank | Recall@10 | Hit@10 | Context evidence coverage |
|---|---|---|---|---|
| [47016302750](https://github.com/Persistora-Labs/persistora-db/actions/runs/47016302750) | `ts_rank_cd` (as on `main`) | 0.588 | 0.644 | 0.603 |
| [47028718557](https://github.com/Persistora-Labs/persistora-db/actions/runs/47028718557) | `ts_rank_cd`, flag 2 | **0.386** | **0.428** | **0.451** |
| [47030713991](https://github.com/Persistora-Labs/persistora-db/actions/runs/47030713991) | reverted | 0.588 | 0.644 | 0.603 |

Very short dialogue turns that share one word with a question outranked the evidence.
The change made the synthetic context fixture pack all three required facts, but the
regression on real conversations is larger, so it was reverted.

### CI — 2026-12-03, commit `fbd5331` ([run 47016302750](https://github.com/Persistora-Labs/persistora-db/actions/runs/47016302750)) — LoCoMo, retrieval only

This run measures retrieval only. There is no LLM reader or judge, so the numbers are
**not comparable** with published LoCoMo QA scores (COMPETITIVE_ANALYSIS.md §9.3).

Setup:
- data: `locomo10.json` from a pinned commit (sha256 `79fa87e9…`, CC BY-NC 4.0),
  downloaded at run time and never committed;
- one fresh tenant per conversation;
- no embedding provider: keyword + filter retrieval. (First recorded as the offline
  `hash` provider; the job sets no provider, corrected in Phase 7.)
- top 10 for recall and hit; a 1,000-token compiled context for evidence coverage.

| Category (LoCoMo numbering) | Questions | Recall@10 | Hit@10 | Context evidence coverage |
|---|---|---|---|---|
| all | 1982 | 0.588 | 0.644 | 0.603 |
| 1 | 282 | 0.327 | 0.592 | 0.342 |
| 2 | 321 | 0.671 | 0.704 | 0.689 |
| 3 | 92 | 0.305 | 0.413 | 0.310 |
| 4 | 841 | 0.671 | 0.687 | 0.685 |
| 5 | 446 | 0.595 | 0.601 | 0.611 |

Reading:
- About 4 in 10 questions do not get all their evidence turns into the top 10 with
  lexical retrieval. Categories 1 and 3 are the weakest, at about 0.3 recall. The
  dataset numbers its categories; this table does not map them to question types.
- The compiled context (mean 980 approximate tokens) covers slightly more evidence
  than the top 10, because it packs whole turns up to the budget.
- A local semantic model was run in Phase 7 (entry above): recall@10 0.655, context
  coverage 0.693.
- LongMemEval is not run in the per-PR CI (its 277 MB download); it runs in
  `semantic-evals.yml` (entry above).

### CI smoke — 2026-12-03, commit `b62357d` ([run 47013000215](https://github.com/Persistora-Labs/persistora-db/actions/runs/47013000215), job "benchmark comparison smoke") — with warm-up and ANALYZE

This is the same setup as the run below (10,000 records, 384-d, k = 10, seed 42, one
shared runner, Persistora `exact_threshold` 2000, Qdrant HNSW m 16, ef_construct 64,
`hnsw_ef` 100). Two steps were added:
- 20 untimed warm-up queries per workload and strategy, for both systems;
- `ANALYZE memories` after each Persistora load (`after_load` in the JSON).

Smoke numbers, not a benchmark (rule 4).

| Dataset / workload (rows) | System, strategy (path) | p50 ms | p95 ms | Recall@10 mean / min |
|---|---|---|---|---|
| clustered / all (10000) | Persistora auto (approximate, large set) | 2.90 | 3.30 | 1.0 / 1.0 |
| clustered / all (10000) | Persistora approximate | 2.78 | 3.44 | 1.0 / 1.0 |
| clustered / all (10000) | Persistora exact | 12.78 | 14.82 | 1.0 / 1.0 |
| clustered / all (10000) | Qdrant approximate / exact | 0.86 / 1.33 | 0.94 / 1.43 | 1.0 / 1.0 |
| clustered / own 200 among 10000 (writer) | Persistora auto (exact, small set) / approximate / exact | 4.10 / 4.69 / 3.95 | 7.17 / 6.75 / 7.00 | 1.0 / 1.0 |
| clustered / one agent's 200 (admin filter) | Persistora auto (exact, small set) / approximate / exact | 2.60 / 2.81 / 2.66 | 3.19 / 3.14 / 2.90 | 1.0 / 1.0 |
| clustered / one agent's 200 (filter) | Qdrant approximate / exact | 0.76 / 0.73 | 0.82 / 0.79 | 1.0 / 1.0 |
| uniform / all (10000) | Persistora auto (approximate, large set) | 5.61 | 6.80 | **0.388 / 0.1** |
| uniform / all (10000) | Persistora approximate / exact | 5.60 / 14.41 | 6.91 / 17.65 | 0.388 / 0.1 and 1.0 / 1.0 |
| uniform / all (10000) | Qdrant approximate / exact | 0.94 / 1.00 | 1.02 / 1.08 | 0.568 / 0.2 and 1.0 / 1.0 |

Client-observed writes per second: Persistora 884.7 (clustered) and 657.3 (uniform), one
memory per request, 8 concurrent. Qdrant 4878.4 and 4651.5, batched upserts of 256.
These do not measure the same operation.

What this run settles:
- **The `auto` anomaly below was a harness artifact.** With warm-up and ANALYZE, `auto`
  costs the same as `approximate` on the same path (2.90 vs 2.78 ms). On the
  small-candidate workloads it picks exact search, at the latency of the other
  strategies, with recall 1.0.
- **Exact versus HNSW at 10,000 rows:** exact is about 4.6× slower on clustered data
  (12.8 vs 2.8 ms) at equal recall. This supports keeping the threshold at 2000, not
  10,000.
- **Unfavorable for Persistora:**
  - Qdrant was faster at p50 on every workload here: 3.2–6.0× for approximate search
    and 3.6–14× for exact search.
  - On uniform random data, `auto` returns HNSW results with recall@10 0.388 (Qdrant:
    0.568 at `hnsw_ef` 100). Persistora used its default `ef_search`, so the two systems
    are not at equal effort. Pass `vector_strategy: "exact"` or a higher `ef_search`
    when recall matters more than latency.
  - Uniform 384-d data is a worst case for HNSW; the clustered data is closer to real
    embeddings (§3b).
- These are smoke figures from one shared runner, not a ranking of the engines.


### CI smoke — 2026-12-03, merge `ca71f64` ([run 47010965927](https://github.com/Persistora-Labs/persistora-db/actions/runs/47010965927), job "benchmark comparison smoke") — Persistora vs Qdrant, same runner

These are smoke numbers, not a benchmark (rule 4). The setup was 10,000 records,
384-d, k = 10, seed 42, one shared runner, run one after the other. Persistora ran with
`exact_threshold` 2000. Qdrant v1.20.3 ran with HNSW m 16 and ef_construct 64,
`hnsw_ef` 100, and full-scan and indexing thresholds of 1000 KB. This run predates
the warm-up and ANALYZE steps (rule 3): see the caveats.

| Dataset / workload (rows) | System, strategy | p50 ms | p95 ms | Recall@10 mean / min |
|---|---|---|---|---|
| clustered / all (10000) | Persistora auto (path: approximate) | 19.10 | 22.14 | 1.0 / 1.0 |
| clustered / all (10000) | Persistora approximate | 4.43 | 5.16 | 1.0 / 1.0 |
| clustered / all (10000) | Persistora exact | 13.47 | 14.59 | 1.0 / 1.0 |
| clustered / all (10000) | Qdrant approximate | 1.19 | 1.31 | 1.0 / 1.0 |
| clustered / all (10000) | Qdrant exact | 1.75 | 2.00 | 1.0 / 1.0 |
| clustered / one agent's 200 (filter) | Persistora auto / approximate / exact | 4.65 / 4.17 / 3.78 | 5.63 / 4.90 / 4.13 | 1.0 / 1.0 |
| clustered / one agent's 200 (filter) | Qdrant approximate / exact | 1.14 / 1.13 | 1.21 / 1.21 | 1.0 / 1.0 |
| uniform / all (10000) | Persistora auto / approximate / exact | 17.23 / 18.54 / 15.86 | 19.85 / 20.76 / 19.76 | 1.0 / 1.0 |
| uniform / all (10000) | Qdrant approximate | 1.51 | 1.70 | 0.59 / 0.10 |
| uniform / all (10000) | Qdrant exact | 1.76 | 2.04 | 1.0 / 1.0 |

Writes per second (client-observed, 8 concurrent): Persistora 627.5 (clustered) and
384.7 (uniform); Qdrant 3650.3 and 3219.9 (batched upserts of 256, so the two
figures do not measure the same thing).

What it shows, and what it does not:
- On this runner Qdrant answered vector queries about 3.7–16× faster (p50) than Persistora's HTTP API.
  Persistora does authentication, RLS, readability predicates, ranking, audit and JSON
  memory objects on every query. The smoke does not separate those costs from
  PostgreSQL's. It does not show which engine is faster on dedicated hardware.
- **Anomaly: `auto` cost about 4× `approximate` on the same path** (clustered/all, both
  `approximate/large_candidate_set`). `auto` was measured first, straight after the
  bulk load, with no warm-up and before any explicit ANALYZE. **Resolved:** the run
  above, with warm-up and ANALYZE, shows no gap, so this was a harness artifact.
- **The uniform run shares the database with the clustered tenant** (20,000 rows in one
  global HNSW index; the tenant predicate filters during the iterative scan). Persistora
  `approximate` then reached recall 1.0 at 18.5 ms, an exact-scan profile. With
  warm-up and ANALYZE (run above, same shared database) it was 0.388 at 5.6 ms, which
  matches the single-tenant run 47007386550 (0.356 at 6.7 ms). The likely cause is
  stale statistics right after the bulk load; no plan was captured. Qdrant's single-collection HNSW reached 0.59 mean recall on
  uniform data, while its exact search gave 1.0.


### CI smoke — 2026-12-03, commit `5cf34ee` ([run 47007386550](https://github.com/Persistora-Labs/persistora-db/actions/runs/47007386550)) — adaptive retrieval

**Not a benchmark result** (rule 4): one run on a shared GitHub runner, client and
server on the same host, PostgreSQL 18 + pgvector 0.8.7 service container, 10,000
records, 384-d, k = 10, seed 42, `ef_search` 100, exact threshold **10 000** (the
default at that commit). `clustered`: 200 queries, `--agents 50` (200 private rows per
agent); `uniform`: 100 queries, one agent. HTTP latency, ms.

| Dataset / workload | Strategy | Path chosen | p50 | p95 | p99 | Recall@10 mean / p05 / min |
|---|---|---|---|---|---|---|
| clustered / all (10 000 rows) | approximate (pre-0.3) | index | 3.40 | 4.18 | 34.03 | 1.0 / 1.0 / 1.0 |
| clustered / all | exact | exact | 13.48 | 15.93 | 21.69 | 1.0 / 1.0 / 1.0 |
| clustered / all | auto | exact (`small_candidate_set`) | 13.71 | 17.18 | 30.24 | 1.0 / 1.0 / 1.0 |
| clustered / own (agent reads 200 of 10 000) | approximate | index | 8.69 | 9.21 | 10.12 | 1.0 / 1.0 / 1.0 |
| clustered / own | auto | exact | 8.28 | 8.88 | 9.90 | 1.0 / 1.0 / 1.0 |
| clustered / filtered (`agent_ids`, 200 rows) | approximate | index | 3.16 | 3.45 | 5.04 | 1.0 / 1.0 / 1.0 |
| clustered / filtered | auto | exact | 3.23 | 3.96 | 4.45 | 1.0 / 1.0 / 1.0 |
| uniform / all (10 000 rows) | approximate (pre-0.3) | index | 6.68 | 8.44 | 10.36 | **0.356** / 0.1 / 0.0 |
| uniform / all | exact | exact | 16.92 | 17.95 | 27.88 | 1.0 / 1.0 / 1.0 |
| uniform / all | auto | exact | 13.97 | 20.72 | 28.48 | **1.0** / 1.0 / 1.0 |

Writes: 903 /s (clustered), 504 /s (uniform). Hybrid p50 31.4 / 37.3 ms.

Reading:

- At 2% selectivity, HNSW with iterative scans already reached recall 1.0. The under-fill fallback was not exercised here; the DB tests cover it.
- On `clustered` data, exact search at 10 000 rows cost about 4× the index latency for no recall gain. On `uniform` it raised recall@10 from 0.356 to 1.0 for about 7 ms more.
- Exact latency grew with the rows scanned: about 2.8 ms at 200 rows and about 13.5 ms at 10 000.
- **Decision:** the default threshold was lowered to 2 000 (QUERY_ENGINE.md §5). Small tenants and selective filters keep recall 1.0, and large unfiltered sets use the index again.
- Expected effect, not yet measured: `auto` at 10 000 rows now matches `approximate`. The next run records it.


### CI smoke — 2026-12-02, commit `cc10389` ([run 46934544664](https://github.com/Persistora-Labs/persistora-db/actions/runs/46934544664))

**Not a benchmark result** (rule 4). Same setup as the `539b92f` run below, with the
server forcing custom plans for search (`plan_cache_mode = force_custom_plan`).

| Dataset (HTTP) | Write/s | Vector p50 / p95 / p99 ms | Recall@10 mean / p05 / min | Hybrid p50 ms |
|---|---|---|---|---|
| `clustered`, 200 queries | 377.7 | 4.49 / 19.90 / 105.42 | **1.0 / 1.0 / 1.0** | 25.90 |
| `uniform`, 100 queries | 447.0 | 7.87 / 9.28 / 40.49 | 0.342 / 0.1 / 0.0 | 34.01 |

SQL sweep (R1) unchanged: `clustered` 1.000 at every `ef_search` 40–400 (0.43–2.07 ms
SQL/query); `uniform` 0.394–0.548. V4 (custom plan of the prepared statement): HNSW
index scan, 1.7 ms.

Reading: with custom plans the HTTP results now agree with the index's own recall
(uniform 0.34 ≈ SQL 0.42) and vector p50 fell from 21.25 ms to 4.49 ms (clustered),
consistent with the earlier run having used sequential scans. The psql generic plan
(V3) chose the index too, so the fallback was not reproduced directly; the evidence is
this before/after change from that one setting. On the representative workload,
recall@10 meets the ≥ 0.95 target at the default `ef_search` 100, measured both over
HTTP and in SQL. Single CI run on a shared runner; not comparable, no throughput claim.

### CI smoke — 2026-12-02, commit `539b92f` ([run 46933221800](https://github.com/Persistora-Labs/persistora-db/actions/runs/46933221800))

**Not a benchmark result** (rule 4). 10,000 records per dataset (two tenants, 20,000
rows in total), dim 384, k = 10, concurrency 8, seed 42, `ef_search` 100, PostgreSQL
18.7 + pgvector 0.8.7.

| Dataset (HTTP) | Write/s | Vector p50 / p95 / p99 ms | Recall@10 mean / p05 / min | Hybrid p50 ms |
|---|---|---|---|---|
| `clustered`, 200 queries | 671.4 | 21.25 / 23.20 / 24.72 | 1.0 / 1.0 / 1.0 | 46.98 |
| `uniform`, 100 queries | 412.8 | 18.62 / 20.84 / 21.19 | 0.957 / 0.5 / 0.2 | 42.13 |

SQL recall sweep (R1; 50 perturbed stored vectors per dataset, server query shape,
index plan confirmed by R2):

| Dataset | ef_search 40 | 64 | 100 | 200 | 400 |
|---|---|---|---|---|---|
| `clustered` recall@10 mean (min) | 1.000 (1.0) | 1.000 (1.0) | 1.000 (1.0) | 1.000 (1.0) | 1.000 (1.0) |
| `clustered` SQL ms/query | 0.48 | 0.41 | 0.49 | 0.75 | 1.73 |
| `uniform` recall@10 mean (min) | 0.386 (0.1) | 0.396 (0.1) | 0.416 (0.1) | 0.448 (0.1) | 0.534 (0.2) |
| `uniform` SQL ms/query | 1.94 | 1.95 | 2.14 | 2.40 | 3.31 |

Analysis:
- On the representative `clustered` workload the HNSW index returns the exact top-10
  for every sampled query at every `ef_search` from 40 to 400; 100 costs ≈ 0.5 ms of SQL.
- The HTTP numbers do **not** measure the index. The uniform recall over HTTP (0.957,
  p05 0.5) is far above the index's 0.42, and vector latency tripled versus `45608dd`
  (6.4 → ~20 ms). Both fit PostgreSQL switching the reused prepared statement to a
  generic plan (vector and LIMIT unknown) that scans the tenant sequentially, i.e. exact
  search: a few early queries used the index, the rest were exact. Exact scans do not
  scale with tenant size, so the next commit makes the server force custom plans in the
  search transaction, and EXPLAIN now also captures the generic plan (V3) and the
  custom plan (V4) of the prepared statement. To be re-measured.
- `uniform` remains a worst case: no index setting tested reaches useful recall there.

### CI smoke — 2026-12-02, commit `45608dd` ([run 46928864379](https://github.com/Persistora-Labs/persistora-db/actions/runs/46928864379))

**Not a benchmark result** (rule 4). 10,000 records, dim 384, **`uniform` random
vectors** (the only distribution the harness had then), 200 queries, k = 10,
concurrency 8, seed 42, `ef_search` 100, PostgreSQL 18.7 + pgvector 0.8.7.

| Workload | p50 ms | p95 ms | p99 ms | Other |
|---|---|---|---|---|
| Write | 12.97 | 36.70 | 203.89 | 417.1 writes/s |
| Vector search | 6.40 | 39.50 | 155.21 | **recall@10 mean 0.621, min 0.1** vs. exact |
| Hybrid search | 27.23 | 45.22 | 92.24 | — |

EXPLAIN (same run): the vector channel is an `Index Scan using memories_hnsw_384` (41
rows, 2,809 shared buffer hits, 2.5 ms execution); keyword channel a sequential scan
with a full-text filter (21.8 ms; GIN index not chosen at 10K rows with a 3-term OR
query matching 77% of rows); filter channel and reaper use their B-tree indexes
(< 0.1 ms).

Analysis: low recall on isotropic random 384-d vectors with unrelated queries is
expected for any HNSW configuration (distance concentration); the queries were not
drawn from the data distribution. This run did **not** show whether recall meets the
≥ 0.95 target on a representative workload. Follow-up in the next commit: the
`clustered` workload, an exact re-sort of `relaxed_order` candidates, and the SQL recall
sweep across `ef_search`. Results are recorded here once CI has run them.

### CI smoke — 2026-12-02, commit `cde11c4` ([run 46922781068](https://github.com/Persistora-Labs/persistora-db/actions/runs/46922781068))

**Not a benchmark result** (rule 4). Same environment and parameters as the run below
(2,000 records, dim 384, 100 queries, k = 10, concurrency 8, seed 42).

| Workload | p50 ms | p95 ms | p99 ms | Other |
|---|---|---|---|---|
| Write | 14.09 | 19.72 | 25.11 | 545.6 writes/s |
| Vector search | 6.02 | 9.90 | 11.25 | **recall@10 mean 0.813, min 0.5** vs. exact |
| Hybrid search | 11.69 | 15.35 | 20.32 | — |

Recall fell from 1.0 (below) after search started binding one snapshot `now()` instead
of the volatile `clock_timestamp()` (DEVELOPMENT_STATUS finding F8). The likely cause is
that the planner can now use the HNSW index, with `ef_search` = 50 at this limit, where it
previously scanned exactly. Mitigation: configurable `ef_search`, default 100 (§3b); the
10,000-record CI run with EXPLAIN capture is meant to confirm the plan and the new recall.

### CI smoke — 2026-12-02, commit `92ea00e` ([run 46830943082](https://github.com/Persistora-Labs/persistora-db/actions/runs/46830943082))

**Not a benchmark result** (rule 4). Shared GitHub-hosted `ubuntu-latest` x86_64 runner,
client and server on the same host, PostgreSQL 18 + pgvector 0.8.7 service container
with default settings, release build, single run, no warm-up. Hardware details beyond
the runner class were not recorded. Raw JSON is uploaded as the `benchmark-results` CI artifact.

Parameters: 2,000 records, dim 384 (client-supplied random unit vectors), 100 queries,
k = 10, concurrency 8, seed 42.

| Workload | p50 ms | p95 ms | p99 ms | Other |
|---|---|---|---|---|
| Write (`POST /v1/memories`) | 12.27 | 27.42 | 88.69 | 538.9 writes/s |
| Vector search | 8.37 | 11.39 | 17.00 | recall@10 mean 1.0, min 1.0 vs. exact |
| Hybrid search | 14.27 | 20.60 | 26.29 | — |

Recall of 1.0 at 2,000 records says only that HNSW + iterative scan is exact at this
tiny scale for a single tenant/agent; it says nothing about filtered recall or larger N.
