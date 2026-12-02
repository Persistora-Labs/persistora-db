# Benchmarks

**No benchmark results have been published.** Only CI smoke runs exist (§5), which are
explicitly not comparable. This document defines the methodology so that results, when
produced, are reproducible and honestly comparable.

## 1. Harness

[`benchmarks/run_bench.py`](../benchmarks/run_bench.py) (Python standard library + the
in-repo SDK) runs against a live server:

```bash
COGNIVEX_URL=http://127.0.0.1:8080 COGNIVEX_ADMIN_TOKEN=... \
  python benchmarks/run_bench.py --records 10000 --dim 384 --queries 200 --k 10 \
  --concurrency 8 --seed 42 --out benchmarks/results/<date>-<host>.json
```

It creates a fresh tenant and a `writer` agent with a very high rate limit (so the
limiter does not distort results) and a 60 s query timeout, then measures:

| Metric | Definition |
|---|---|
| Write throughput | `records / wall-clock seconds` for creates with client-supplied embeddings, `deduplicate=false`, `--concurrency` threads |
| Write latency | p50/p95/p99 per create, client-side |
| Vector search latency | p50/p95/p99, embedding only, weights `vector=1`, others 0 |
| Recall@k | `|ANN top-k ∩ exact top-k| / k`, mean and min over queries; exact = brute-force cosine in Python over the same vectors |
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

Output JSON includes parameters, Python/OS/machine info and the server `/health` body.

## 2. Rules for publishing results

1. Record hardware (CPU, RAM, disk), OS, PostgreSQL and pgvector versions and settings
   (`shared_buffers`, `maintenance_work_mem`, `max_parallel_workers`), Cognivex commit.
2. Client and server on the same host must be stated; latencies include HTTP and JSON.
3. Report warm-up policy and run at least 3 times; report the median run and spread.
4. **CI numbers are not comparable**: shared GitHub runners are noisy. CI may run the
   harness as a smoke test only.
5. Do not compare against other systems unless they ran on the same hardware with
   equivalent recall targets and their configuration is published.
6. Commit raw JSON under `benchmarks/results/` alongside any summary.

## 3. Planned comparisons

| Comparison | Question |
|---|---|
| Cognivex vs. raw pgvector SQL | Overhead of the API, ranking and audit layer |
| Filtered recall (1 agent among N) | Problem P1 in [COMPETITIVE_ANALYSIS.md](COMPETITIVE_ANALYSIS.md): does iterative scan keep recall? |
| `as_of` search vs. current search | Cost of unindexed history scans as history grows |
| hash vs. external embeddings | Retrieval quality on a labeled agent-memory dataset (dataset TBD) |
| Other memory stores / vector DBs | Only under rule 5 |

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
`hnsw.ef_search = max(COGNIVEX_HNSW_EF_SEARCH, candidate_k)`; `candidate_k =
clamp(4 × limit, 50, 400)`. Because `relaxed_order` may return candidates slightly out
of order, the candidates are materialized and re-sorted by exact distance (then id)
before ranking — the pattern pgvector documents. Default `COGNIVEX_HNSW_EF_SEARCH` = 100 (pgvector's own
default is 40). Measure recall@k against the exact baseline with your embeddings before
lowering it; raise it (≤ 1000) if recall matters more than database CPU.

## 3c. Not yet run (needed before any comparative claim)

| Run | Status |
|---|---|
| 100K and 1M records, dims 384/768/1536, documented dedicated hardware | Not run |
| Plain pgvector SQL baseline (same PostgreSQL, same vectors, same `ef_search`) | Not run |
| Qdrant on the same hardware with equivalent recall targets | Not run |
| Filtered recall: one agent among many / tenant visibility filters | Not run |
| Concurrent read/write mix, soak, history growth for `as_of` | Not run |

## 4. Known gaps in the harness

- Only one host, one tenant, one agent; no multi-tenant or filtered workloads yet.
- No mixed read/write load, no long-running soak, no update/history workload.
- Exact baseline is O(N) Python per query — slow above ~50k records.

## 5. Recorded runs

### CI smoke — 2026-12-02, commit `45608dd` ([run 46928864379](https://github.com/vsakati6691/COGNIVEX/actions/runs/46928864379))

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

### CI smoke — 2026-12-02, commit `cde11c4` ([run 46922781068](https://github.com/vsakati6691/COGNIVEX/actions/runs/46922781068))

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

### CI smoke — 2026-12-02, commit `92ea00e` ([run 46830943082](https://github.com/vsakati6691/COGNIVEX/actions/runs/46830943082))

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
