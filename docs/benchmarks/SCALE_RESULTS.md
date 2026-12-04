# Scale results: Persistora vs plain pgvector vs Qdrant at 100,000 records

> **Conditions: shared GitHub runner (ubuntu-latest), not authoritative.** All numbers
> come from one workflow run on one shared 4-vCPU VM. The client, Persistora, both
> PostgreSQL containers and Qdrant all ran on that VM, one system at a time. This
> is a same-host comparison under docs/BENCHMARKS.md rules 4–5 and AGENTS.md
> invariant 23. It does not rank the engines on dedicated hardware.

| | |
|---|---|
| Date | 2026-12-03 (run started 04:56 UTC) |
| Workflow run | [47038585451](https://github.com/Persistora-Labs/persistora-db/actions/runs/47038585451), job "scale benchmark (Persistora vs pgvector vs Qdrant, same runner)", conclusion success |
| Code | branch `perf/scale-benchmarks` head `aaaffe7`; measured as PR merge commit `12a6d017` (`aaaffe7` merged into `main` `d2bd008`) |
| Raw data | [`benchmarks/results/2026-12-03-scale-100k/`](../../benchmarks/results/2026-12-03-scale-100k/): the six JSON files, `summary.md` (generated) and `runner.txt` |
| Runner | AMD EPYC 9V74 (Microsoft hypervisor); 4 vCPU (2 cores × 2 threads); 15,983 MiB RAM; 145 GB root disk (86 GB free); image ubuntu26 20261122.9.1; kernel 7.0.0-1020-azure; Python 3.14.4 |
| PostgreSQL (both instances) | 18.7 + pgvector 0.8.7 (`pgvector/pgvector:0.8.7-pg18-bookworm`); same settings in both: `shared_buffers` 2GB, `effective_cache_size` 6GB, `maintenance_work_mem` 512MB, `work_mem` 4MB, `max_parallel_workers_per_gather` 2, `synchronous_commit` on |
| Persistora | 0.3.0-alpha.1, release build; `PERSISTORA_AUDIT_READS=true` (one audit row per search), default `ef_search` 100, default exact threshold 2000, DB pool 20 |
| Qdrant | v1.20.3 (`0e7061a7`), the image pinned in ci.yml |

## Method

The harness is `benchmarks/compare_pgvector.py` together with `benchmarks/scale/`
(`harness.py`, `scale_persistora.py`, `scale_qdrant.py`, `report.py`), run by the
workflow `.github/workflows/benchmarks-scale.yml`.

**Data.** All three systems get the run_bench.py dataset: 100,000 records, 384
dimensions, seed 42, 200 measured queries and 20 warm-up queries. The arguments are
the same as for run_bench.py and compare_qdrant.py, so the vectors are the same. The
vectors are cached as float32, which is what all three systems store, so they store
identical values. Each record belongs to one of 50 agents (`i % 50`).

**Ground truth.** Exact cosine top-10, computed with numpy over the stored float32
values, with ties broken by record index.

**Workloads.**
- `all`: all 100,000 records.
- `filtered`: agent 0's 2,000 records, which is 2% selectivity.
  - Persistora: admin reader with `filters.agent_ids`.
  - Plain pgvector: `WHERE agent = 0`, with a B-tree index on `agent`.
  - Qdrant: payload filter on the keyword index (`is_tenant`).

**Equivalent settings.**
- HNSW m 16, ef_construction / ef_construct 64, cosine distance, ef_search / hnsw_ef 100.
- The plain-pgvector session uses Persistora's settings: `hnsw.iterative_scan = relaxed_order` and `plan_cache_mode = force_custom_plan`.
- Plain-pgvector query shapes:
  - approximate: `ORDER BY embedding <=> q LIMIT 10`
  - exact: `ORDER BY (embedding <=> q) + 0 LIMIT 10`
- Captured plain-pgvector plans:
  - approximate: HNSW index scan on both workloads.
  - exact: parallel seq scan + sort on `all`, and agent bitmap scan + sort on `filtered`.
- Persistora runs `weights` vector=1 with `vector_strategy` approximate, exact and auto. It fetches 50 candidates (4 × limit) internally.

**Steps per repeat.** Each repeat starts from an empty store:
1. Reset the store.
   - Persistora: `TRUNCATE` of the memory, version, relation and audit tables, then `CHECKPOINT`.
   - Plain pgvector: drop and re-create the table, then `CHECKPOINT`.
   - Qdrant: delete and re-create the collection.
2. Load 100,000 records, one per request or statement, from 8 client processes. The index exists during the load.
3. Prepare for queries: `ANALYZE` on both PostgreSQL databases; for Qdrant, wait until the collection is green and the optimizer is idle.
4. Run 20 untimed warm-up queries, then 200 timed sequential queries per workload and strategy over one keep-alive connection.
5. Run 2,000 approximate `all` queries from 8 client processes.
6. Measure disk size.

**Repeats.** 3 on clustered (the representative dataset), 1 on uniform (the stress
test). Values below are the mean over repeats, written as `[min–max]` with CV = sample
stdev / mean.

**Resources.**
- `docker stats --no-stream` every ~2 s for the database or Qdrant container.
- `/proc` every 1 s for the `persistora-server` process and for the whole host.
- CPU % is of one core; 400% = all 4 vCPUs.

**Disk.**
- PostgreSQL: `pg_total_relation_size` (heap, TOAST and indexes).
- Qdrant: `du -sb` of the collection directory in the container.

**Clients.** Plain pgvector uses psycopg 3.2.10. Persistora and Qdrant use `http.client`
with keep-alive.

## Results — clustered (representative), 3 repeats

### Insert: empty store, index present, one record per request, 8 client processes

| System | Writes/s | Write p50 ms | p95 ms | p99 ms |
|---|---|---|---|---|
| Persistora (HTTP) | **581.7** [547.2–625.5] CV 6.9% | 10.58 [10.25–11.21] CV 5.2% | 23.39 (CV 20.8%) | 99.47 (CV 14.7%) |
| Plain pgvector (SQL) | 1296.8 [1208.4–1374.1] CV 6.4% | 4.79 [4.78–4.82] CV 0.5% | 8.83 (CV 2.1%) | 47.11 (CV 39.1%) |
| Qdrant (REST, `wait=true`) | 1328.4 [1296.5–1350.7] CV 2.1% | 3.15 [3.09–3.22] CV 2.0% | 11.25 (CV 5.0%) | 69.92 (CV 2.7%) |

### Sequential vector top-10, one connection

| Workload (rows) | System, strategy | p50 ms | p95 ms (CV) | p99 ms (CV) | Recall@10 mean / min |
|---|---|---|---|---|---|
| all (100,000) | Persistora approximate | 4.27 [4.25–4.28] CV 0.4% | 5.10 (8.7%) | 9.55 (69.5%) | 0.9905 / 0.30 |
| all | Persistora auto (chose approximate) | 4.28 [4.21–4.38] CV 2.0% | 4.87 (4.9%) | 65.71 (91.6%) | 0.9905 / 0.30 |
| all | Persistora exact | 77.33 [77.16–77.54] CV 0.2% | 99.84 (16.4%) | 148.82 (25.1%) | 1.0 / 1.0 |
| all | pgvector approximate | 1.37 [1.37–1.38] CV 0.3% | 1.53 (7.1%) | 1.65 (7.5%) | 0.9907 / 0.30 |
| all | pgvector exact | 40.69 [40.05–41.13] CV 1.4% | 42.31 (3.1%) | 45.63 (3.8%) | 1.0 / 1.0 |
| all | Qdrant approximate | 1.15 [1.11–1.22] CV 5.0% | 1.23 (8.1%) | 1.30 (7.8%) | 0.9998 / 0.97 |
| all | Qdrant exact | 6.58 [6.41–6.75] CV 2.6% | 7.24 (8.5%) | 7.66 (9.5%) | 1.0 / 1.0 |
| filtered (2,000) | Persistora approximate | 4.60 [4.54–4.67] CV 1.4% | 5.86 (18.4%) | 69.75 (106.6%) | 1.0 / 1.0 |
| filtered | Persistora exact | 4.32 [4.30–4.34] CV 0.5% | 7.75 (41.0%) | 60.12 (107.9%) | 1.0 / 1.0 |
| filtered | **Persistora auto (chose exact, `small_candidate_set`)** | **57.96** [57.74–58.25] CV 0.5% | 70.60 (7.0%) | 127.64 (27.1%) | 1.0 / 1.0 |
| filtered | pgvector approximate | 2.87 [2.86–2.88] CV 0.4% | 3.60 (0.5%) | 3.96 (1.9%) | 0.9918 / 0.50 |
| filtered | pgvector exact | 1.55 [1.53–1.56] CV 1.2% | 1.59 (0.5%) | 1.67 (3.0%) | 1.0 / 1.0 |
| filtered | Qdrant approximate | 0.80 [0.76–0.83] CV 4.7% | 0.87 (8.0%) | 0.91 (9.0%) | 0.998 / 0.80 |
| filtered | Qdrant exact | 0.72 [0.70–0.74] CV 3.3% | 0.83 (10.4%) | 1.29 (52.0%) | 1.0 / 1.0 |

### Concurrent queries: 8 client processes, 2,000 approximate queries on `all`

| System | Queries/s | p50 ms under load | p99 ms under load (CV) |
|---|---|---|---|
| Persistora | **518.2** [472.0–590.8] CV 12.3% | 12.77 [12.61–13.00] CV 1.6% | 106.63 (79.3%) |
| Plain pgvector | 1989.8 [1950.5–2021.9] CV 1.8% | 3.66 [3.63–3.70] CV 1.1% | 8.61 (10.0%) |
| Qdrant | 1992.1 [1802.3–2091.1] CV 8.2% | 3.71 [3.52–4.06] CV 8.2% | 8.14 (14.5%) |

### Resources

Each cell is the mean of the per-repeat means, with the maximum of the per-repeat maxima after the slash.

| System | Phase | Database / engine CPU % | Persistora server CPU % | Host CPU % | Engine RAM MiB mean / max | Server RSS MiB |
|---|---|---|---|---|---|---|
| Persistora | load | 195 / 341 (PostgreSQL) | 29 / 46 | 291 / 391 | 865 / 1090 | 26 / 27 |
| Persistora | query | 172 / 318 (PostgreSQL) | 7 / 50 | 201 / 363 | 1027 / 1048 | 25 |
| Plain pgvector | load | 239 / 319 | – | 307 / 384 | 467 / 542 | – |
| Plain pgvector | query | 250 / 277 | – | 265 / 344 | 522 / 528 | – |
| Qdrant | load | 125 / 275 | – | 222 / 358 | 407 / 758 | – |
| Qdrant | query | 162 / 232 | – | 210 / 346 | 458 / 728 | – |

### Disk after load and queries

| System | Total | Breakdown (last repeat) |
|---|---|---|
| Persistora | **726 MiB** (CV 0.1%) | `memories` 451 MiB (heap 188, indexes 246 of which HNSW 195), `memory_versions` 206 MiB (100,000 create rows), `audit_events` 69 MiB (103,480 rows: creates + audited searches), `memory_relations` 0 |
| Plain pgvector | 394 MiB (CV 0.0%) | table 195 MiB, indexes 199 MiB (HNSW 195) |
| Qdrant | 600 MiB mean, **330–933 MiB** across repeats (CV 48.6%) | collection directory after the optimizer reported idle; the size depends on when old segments and WAL were cleaned up, so it is a range, not a footprint |

### Updates and history growth

The update phase ran after the last repeat: 1,000 records × 5 updates. Each update
changed the content and kept the embedding.

| System | Updates/s | p50 / p99 ms | Growth per update |
|---|---|---|---|
| Persistora (`PATCH`; one `memory_versions` row and one audit row per update, same transaction) | 533.6 | 9.18 / 214.51 | `memory_versions` **3,098 B** (1.0 row), `memories` 1,574 B (MVCC), audit 644 B; **total 5,317 B** |
| Plain pgvector (`UPDATE`; no history) | 1776.0 | 2.23 / 59.93 | table + indexes 911 B (dead tuples and index entries, reclaimable by VACUUM) |

History grows linearly: each round of 1,000 updates added 2.97–3.24 MB to
`memory_versions`. Each version row stores the full embedding (~1.5 KB at 384-d) plus
content and metadata. Extrapolated (not measured), 10 updates per memory on 100,000
memories would add about 3 GB of history, plus the audit rows.

## Results — uniform (stress test), 1 repeat (no variance)

| Metric | Persistora | Plain pgvector | Qdrant |
|---|---|---|---|
| Writes/s | 442.4 | 606.0 | 1087.5 |
| all approximate p50 / p99 ms, recall@10 | 6.49 / 8.89, 0.128 | 3.05 / 4.04, 0.117 | 1.41 / 1.97, 0.1455 |
| all exact p50 ms | 69.52 | 40.87 | 6.42 |
| filtered approximate p50 / p99 ms, recall@10 | 4.30 / 7.04, **1.0** | 12.45 / 21.31, **0.341** | 0.86 / 1.03, 0.9565 |
| filtered exact p50 ms | 4.04 | 1.52 | 0.70 |
| filtered auto p50 ms (Persistora) | 5.34 (exact path) | – | – |
| Concurrent queries/s | 393.6 | 842.1 | 1655.3 |
| Disk | 720 MiB | 394 MiB | 336 MiB |
| History growth per update (Persistora) | 3,195 B versions, 5,721 B total | 1,001 B (plain UPDATE) | – |

On uniform 384-d random data, HNSW recall on `all` is about 0.12–0.15 in all three
systems at ef 100. This is the known worst case (docs/BENCHMARKS.md §1), and only
exact search is usable there.

## Where Persistora is slower or larger (on this runner)

These are the main findings of this run.

- **Insert throughput:** 2.2× lower than plain pgvector and 2.3× lower than Qdrant
  (582 vs 1297 vs 1328 writes/s); write p50 10.6 vs 4.8 vs 3.2 ms. Each Persistora
  create does more than a plain insert:
  - HTTP and JSON handling;
  - API-key authentication and an RLS-scoped transaction;
  - a `memory_versions` row and an `audit_events` row in the same transaction;
  - a generated `tsvector` and the GIN and B-tree indexes.
- **Vector search latency:** approximate `all` p50 is 4.27 ms, against 1.37 ms for
  plain pgvector and 1.15 ms for Qdrant (3.1× and 3.7×). The p99 ratio is 5.8× and
  7.4×. On equal recall, Persistora costs about 2.9 ms per query more than the same HNSW
  index queried directly. That covers HTTP, auth, RLS, the audit write per search
  (`PERSISTORA_AUDIT_READS=true`), ranking and full memory JSON. The run does not split
  this cost into its parts.
- **Concurrent throughput:** 518 queries/s against about 1,990 for both plain
  pgvector and Qdrant (3.8× lower). PostgreSQL used about 1.7 cores on average, the
  Persistora server process 0.07 cores on average (0.5 at peak), and the host about 2
  cores. The bottleneck is in the database work per request (audit insert,
  transaction, RLS predicates), not in the Rust server's CPU. That is an inference
  from the samples; no profile was taken.
- **Exact search:** 77 ms against 41 ms for the plain query (1.9×) and 6.6 ms for
  Qdrant (11.8×) at 100,000 rows.
- **Filtered `auto` anomaly (clustered only):** `auto` picked the exact path
  (`small_candidate_set`, 2,000 candidates = the threshold), yet took **58 ms**
  against 4.3 ms for `vector_strategy: exact` on the same path. The difference was
  stable across all 3 repeats (CV 0.5%). The extra step in `auto` is the bounded
  candidate count (`estimate_candidates`, `LIMIT 2001`). The obvious suspect is that
  count query using a different, much slower plan, perhaps a generic plan, since
  `force_custom_plan` is set only on the index path. No plan was captured, so this is
  **unverified**. On uniform data the same path cost 5.3 ms. This needs
  `scripts/explain-plans.sh` E2 on a 100K database before any conclusion.
- **Tail latency:** Persistora p99 varied widely between repeats, with CV 70–108% on
  several workloads and spikes of 60–150 ms. Plain pgvector and Qdrant p99 CVs were
  mostly ≤ 10%. The cause was not investigated; candidates are audit-table writes and
  autovacuum or checkpoints, all unverified.
- **Disk:** 726 MiB against 394 MiB for the plain table (1.8×). The extra comes from
  the create rows in `memory_versions` (206 MiB), audit (69 MiB), and the wider
  `memories` row and its extra indexes. Every update adds about 5.3 KB, against about
  0.9 KB of reclaimable growth for a plain `UPDATE`.
- **Memory:** Persistora's PostgreSQL used about 1.0 GiB in the container, against
  about 0.5 GiB for the plain table and 0.4–0.7 GiB for Qdrant. The Persistora server
  RSS was about 25 MiB.

## Where Persistora was not slower (on this runner only)

- **Uniform, filtered approximate:** Persistora returned recall 1.0 at 4.30 ms; the
  plain pgvector HNSW query returned recall 0.341 at 12.45 ms. The plain query asks
  the iterative index scan for 10 rows, while Persistora asks for 50 candidates and
  re-sorts them. Whether that explains the gap, or whether Persistora's planner used
  another path, was not captured. This is the only workload where Persistora beat the
  plain approximate query. Plain pgvector **exact** on the same filter was faster
  still: 1.52 ms at recall 1.0. Qdrant gave 0.9565 at 0.86 ms.
- **Recall on clustered data:** at equal ef 100, Persistora and the plain table returned
  the same recall (0.9905 vs 0.9907 mean, min 0.30 for both). This is expected: they
  use the same index. Qdrant's HNSW reached 0.9998 (min 0.97).
- **Persistora vs pgvector, filtered approximate (clustered):** recall 1.0 against
  0.9918, but at 4.60 ms against 2.87 ms.

## Second run on another runner (reproducibility check)

The push that added this document triggered the workflow again:
[run 47044379391](https://github.com/Persistora-Labs/persistora-db/actions/runs/47044379391),
merge commit `83283fd6`. Raw JSON is in
[`benchmarks/results/2026-12-03-scale-100k-run2/`](../../benchmarks/results/2026-12-03-scale-100k-run2/).
That runner had a different CPU, an AMD EPYC 7763 (4 vCPU, 15,983 MiB, image
20261129.15.1); the harness and data were unchanged. Below are the clustered results,
means of 3 repeats, set against run 1:

| Metric | Persistora run 1 / run 2 | Plain pgvector run 1 / run 2 | Qdrant run 1 / run 2 |
|---|---|---|---|
| Writes/s | 581.7 / 572.8 | 1296.8 / 1275.8 | 1328.4 / 1629.2 |
| all approximate p50 ms | 4.27 / 5.49 | 1.37 / 1.56 | 1.15 / 1.31 |
| all approximate p99 ms | 9.55 / 8.01 | 1.65 / 1.90 | 1.30 / 1.47 |
| all approximate recall@10 mean | 0.9905 / 0.9908 | 0.9907 / 0.9923 | 0.9998 / 0.999 |
| filtered approximate p50 ms | 4.60 / 6.68 | 2.87 / 3.28 | 0.80 / 0.98 |
| filtered exact p50 ms | 4.32 / 6.26 | 1.55 / 2.03 | 0.72 / 0.94 |
| filtered auto p50 ms (Persistora) | **57.96 / 39.82** | – | – |
| Concurrent queries/s | 518.2 / 483.8 | 1989.8 / 1689.9 | 1992.1 / 1632.2 |
| Disk MiB (per repeat) | 726 / 725–726 | 394 / 394 | 330–933 / 330–599 |
| History growth per update (versions / total) | 3,098 / 3,216 B; 5,317 / 5,174 B | 911 / 900 B (plain UPDATE) | – |

Absolute numbers moved by up to about 45% between the two runners. Some examples:
Persistora filtered p50, and Qdrant insert throughput, which was higher on the second
runner. The direction of every comparison above is unchanged:
- Persistora is slower on inserts, approximate and exact queries, and concurrent
  throughput.
- Persistora is larger on disk.
- Filtered `auto` is again about 6–13× slower than `exact` on the same path.

## Caveats

- **Shared runner.** Shared GitHub runner (ubuntu-latest), not authoritative: one run
  on a noisy, shared VM. CVs are across 3 repeats inside that one job, not across
  machines.
- **Client contention.** The Python client competes for the same 4 vCPUs. The host
  averaged 2–3 of 4 cores busy during the timed phases. The client cost is similar
  for all three systems, but it limits the absolute throughput numbers, especially
  the ~2,000 queries/s of plain pgvector and Qdrant.
- **Durability differs.** PostgreSQL commits with `synchronous_commit=on` (WAL flush
  per insert, in both PostgreSQL setups). Qdrant `wait=true` waits for the update to
  be applied, not for an fsync; its default WAL flushing was not changed.
- **What is not in plain pgvector and Qdrant.** Neither has authentication, RLS,
  audit, history or ranking. Qdrant has no SQL or transactions. The comparison
  measures what those features cost, not engine quality.
- **Same storage, separate containers.** The plain-pgvector table runs in a second
  PostgreSQL container with identical settings (`shared_buffers` 2GB raised from the
  default in both). Both share the runner's disk.
- **Memory figures.** Docker memory figures exclude the page cache. PostgreSQL's
  shared buffers count only once they have been touched.
- **Uniform data.** One repeat; no variance available.
- **Scale and settings not covered.** Only 100,000 records at 384-d were run; 1M
  records and higher dimensions were not run. Only one `ef_search` (100) was run, so
  recall/latency trade-offs at other settings are not covered.
- **Concurrent phase.** Approximate queries on `all` only. Mixed read/write load was
  not run.

## Reproduce

Run the workflow manually: `Actions → Scale benchmarks → Run workflow`, with inputs
`records` (default 100000), `repeats` (3) and `uniform` (true). This is possible once
the workflow is on the default branch; until then it runs on PRs that touch the
harness. To run locally, start PostgreSQL + pgvector (two instances), Qdrant and
`persistora-server`, set `PERSISTORA_URL`, `PERSISTORA_ADMIN_TOKEN`,
`PERSISTORA_MAINT_DATABASE_URL`, `PGVECTOR_URL` and `QDRANT_URL`, and run:

```bash
pip install numpy "psycopg[binary]"
A="--distribution clustered --records 100000 --dim 384 --k 10 --seed 42 --queries 200 --agents 50 --repeats 3"
python benchmarks/scale/scale_persistora.py $A --out scale-persistora-clustered.json
python benchmarks/compare_pgvector.py   $A --out scale-pgvector-clustered.json
python benchmarks/scale/scale_qdrant.py  $A --out scale-qdrant-clustered.json
python benchmarks/scale/report.py scale-*.json > summary.md
```
