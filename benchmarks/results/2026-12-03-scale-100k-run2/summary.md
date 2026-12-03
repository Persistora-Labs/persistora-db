# Scale benchmark: Cognivex vs plain pgvector vs Qdrant (100,000 records, dim 384, k 10)

**Conditions: shared GitHub runner (ubuntu-latest), not authoritative.** Label `smoke`. One runner; the client, Cognivex, both PostgreSQL containers and Qdrant share its CPUs and disk, and run one system at a time. Means over repeats, `[min–max]` and coefficient of variation (CV = sample stdev / mean). Not a ranking of the engines on dedicated hardware.

- Commit: `83283fd68f63a57f4447d4881bace8cd1aa3ba9d`; started 2026-12-03T05:43:27.937452+00:00
- Runner: AMD EPYC 7763 64-Core Processor; 4 vCPU (2 threads/core); RAM 15983 MiB; root disk 147814 MiB (84585 MiB free at start); image ubuntu26 20261129.15.1; kernel 7.0.0-1020-azure
- cognivex (clustered): PostgreSQL 18.7 (Debian 18.7-1.pgdg12+2), pgvector 0.8.7, settings {"shared_buffers": "2GB", "work_mem": "4MB", "maintenance_work_mem": "512MB", "effective_cache_size": "6GB", "max_parallel_workers": "8", "max_parallel_workers_per_gather": "2", "max_connections": "100", "synchronous_commit": "on"}
- cognivex server: {"status": "ok", "version": "0.3.0-alpha.1"}, env {"COGNIVEX_AUDIT_READS": "true", "COGNIVEX_HNSW_EF_SEARCH": null, "COGNIVEX_DB_MAX_CONNECTIONS": null, "COGNIVEX_EXACT_SEARCH_MAX_ROWS": null}
- pgvector (clustered): PostgreSQL 18.7 (Debian 18.7-1.pgdg12+2), pgvector 0.8.7, settings {"shared_buffers": "2GB", "work_mem": "4MB", "maintenance_work_mem": "512MB", "effective_cache_size": "6GB", "max_parallel_workers": "8", "max_parallel_workers_per_gather": "2", "max_connections": "100", "hnsw.ef_search": "100", "hnsw.iterative_scan": "relaxed_order", "plan_cache_mode": "force_custom_plan", "synchronous_commit": "on"}
- qdrant (clustered): {"version": "1.20.3", "commit": "0e7061a7ad2e0660ca7507ad154eb2e95e6f51c6"}, {"m": 16, "ef_construct": 64, "full_scan_threshold_kb": 1000, "indexing_threshold_kb": 1000}
- cognivex (uniform): PostgreSQL 18.7 (Debian 18.7-1.pgdg12+2), pgvector 0.8.7, settings {"shared_buffers": "2GB", "work_mem": "4MB", "maintenance_work_mem": "512MB", "effective_cache_size": "6GB", "max_parallel_workers": "8", "max_parallel_workers_per_gather": "2", "max_connections": "100", "synchronous_commit": "on"}
- cognivex server: {"status": "ok", "version": "0.3.0-alpha.1"}, env {"COGNIVEX_AUDIT_READS": "true", "COGNIVEX_HNSW_EF_SEARCH": null, "COGNIVEX_DB_MAX_CONNECTIONS": null, "COGNIVEX_EXACT_SEARCH_MAX_ROWS": null}
- pgvector (uniform): PostgreSQL 18.7 (Debian 18.7-1.pgdg12+2), pgvector 0.8.7, settings {"shared_buffers": "2GB", "work_mem": "4MB", "maintenance_work_mem": "512MB", "effective_cache_size": "6GB", "max_parallel_workers": "8", "max_parallel_workers_per_gather": "2", "max_connections": "100", "hnsw.ef_search": "100", "hnsw.iterative_scan": "relaxed_order", "plan_cache_mode": "force_custom_plan", "synchronous_commit": "on"}
- qdrant (uniform): {"version": "1.20.3", "commit": "0e7061a7ad2e0660ca7507ad154eb2e95e6f51c6"}, {"m": 16, "ef_construct": 64, "full_scan_threshold_kb": 1000, "indexing_threshold_kb": 1000}
- Data: run_bench.py dataset, seed 42, 200 queries + 20 warm-up per workload/strategy, 50 agents (filtered = agent 0's records), load 8 client processes (one record per request), concurrent phase 8 processes x 2000 queries; HNSW m 16, ef_construction 64, ef_search 100.

## clustered (100,000 records, 3 repeat(s))

### Insert (empty store, index present, one record per request)

| System | Writes/s | Write p50 ms | p95 ms | p99 ms | After-load step |
|---|---|---|---|---|---|
| cognivex | 572.8 [520.5–605.4] CV 8.0% | 13.25 [12.81–13.86] CV 4.1% | 21.35 (CV 24.3%) | 27.03 (CV 31.1%) | ANALYZE memories |
| pgvector | 1275.8 [1264.2–1282.0] CV 0.8% | 5.94 [5.92–5.97] CV 0.5% | 10.03 (CV 1.3%) | 12.56 (CV 3.3%) | ANALYZE bench_items |
| qdrant | 1629.2 [1626.2–1635.1] CV 0.3% | 4.16 [4.15–4.19] CV 0.5% | 9.98 (CV 1.6%) | 16.92 (CV 1.1%) | wait for status green / optimizer ok (6.014 s) |

### Sequential vector top-k (one client connection)

| Workload (rows) | System | Strategy | p50 ms | p95 ms | p99 ms | Recall@k mean / min | Path (Cognivex) |
|---|---|---|---|---|---|---|---|
| all (100,000) | cognivex | approximate | 5.49 [5.32–5.79] CV 4.8% | 6.42 (CV 9.6%) | 8.01 (CV 6.6%) | 0.9908 / 0.27 | approximate/requested: 200 |
| all (100,000) | cognivex | exact | 84.94 [84.01–85.88] CV 1.1% | 92.44 (CV 3.6%) | 97.22 (CV 4.8%) | 1.0000 / 1.00 | exact/requested: 200 |
| all (100,000) | cognivex | auto | 5.52 [5.37–5.82] CV 4.7% | 6.53 (CV 3.4%) | 8.22 (CV 6.9%) | 0.9908 / 0.27 | approximate/large_candidate_set: 200 |
| all (100,000) | pgvector | approximate | 1.56 [1.53–1.57] CV 1.5% | 1.80 (CV 13.5%) | 1.90 (CV 14.2%) | 0.9923 / 0.30 | – |
| all (100,000) | pgvector | exact | 41.93 [41.58–42.12] CV 0.7% | 45.27 (CV 2.9%) | 50.06 (CV 5.1%) | 1.0000 / 1.00 | – |
| all (100,000) | qdrant | approximate | 1.31 [1.31–1.31] CV 0.1% | 1.38 (CV 1.1%) | 1.47 (CV 4.3%) | 0.9990 / 0.90 | – |
| all (100,000) | qdrant | exact | 9.05 [8.98–9.12] CV 0.8% | 9.69 (CV 3.2%) | 10.89 (CV 8.4%) | 1.0000 / 1.00 | – |
| filtered (2,000) | cognivex | approximate | 6.68 [6.28–7.40] CV 9.3% | 8.51 (CV 12.1%) | 10.70 (CV 13.8%) | 1.0000 / 1.00 | approximate/requested: 200 |
| filtered (2,000) | cognivex | exact | 6.26 [5.85–7.05] CV 11.0% | 7.19 (CV 13.4%) | 7.86 (CV 16.0%) | 1.0000 / 1.00 | exact/requested: 200 |
| filtered (2,000) | cognivex | auto | 39.82 [10.56–54.46] CV 63.6% | 59.31 (CV 1.7%) | 64.86 (CV 0.8%) | 1.0000 / 1.00 | exact/small_candidate_set: 200 |
| filtered (2,000) | pgvector | approximate | 3.28 [3.27–3.30] CV 0.5% | 4.26 (CV 1.6%) | 4.75 (CV 2.7%) | 0.9937 / 0.67 | – |
| filtered (2,000) | pgvector | exact | 2.03 [2.02–2.05] CV 0.6% | 2.25 (CV 5.3%) | 3.03 (CV 13.9%) | 1.0000 / 1.00 | – |
| filtered (2,000) | qdrant | approximate | 0.98 [0.97–0.98] CV 0.4% | 1.02 (CV 0.7%) | 1.06 (CV 2.0%) | 0.9993 / 0.93 | – |
| filtered (2,000) | qdrant | exact | 0.94 [0.93–0.94] CV 0.6% | 1.00 (CV 2.1%) | 1.06 (CV 7.4%) | 1.0000 / 1.00 | – |

### Concurrent queries (approximate, `all`)

| System | Processes | Queries/s | p50 ms under load | p99 ms under load |
|---|---|---|---|---|
| cognivex | 8 | 483.8 [467.3–500.2] CV 3.4% | 16.05 [15.50–16.62] CV 3.5% | 25.53 (CV 6.5%) |
| pgvector | 8 | 1689.9 [1650.9–1716.0] CV 2.0% | 4.31 [4.21–4.42] CV 2.5% | 9.89 (CV 2.3%) |
| qdrant | 8 | 1632.2 [1433.6–1748.9] CV 10.6% | 4.52 [4.18–5.08] CV 10.7% | 10.25 (CV 11.8%) |

### Resources (CPU % of one core; mean of per-repeat means / max of maxima)

| System | Phase | Component | CPU % mean | CPU % max | RAM MiB mean | RAM MiB max |
|---|---|---|---|---|---|---|
| cognivex | load | cognivex-server | 39.7 | 50.0 | 26 | 27 |
| cognivex | load | host | 369.4 | 393.9 | n/a | n/a |
| cognivex | load | postgres | 234.8 | 340.0 | 862 | 1110 |
| cognivex | query | cognivex-server | 9.7 | 56.0 | 25 | 26 |
| cognivex | query | host | 223.2 | 374.5 | n/a | n/a |
| cognivex | query | postgres | 185.0 | 320.7 | 1027 | 1068 |
| pgvector | load | host | 380.3 | 392.9 | n/a | n/a |
| pgvector | load | postgres | 289.7 | 315.8 | 466 | 540 |
| pgvector | query | host | 269.2 | 387.8 | n/a | n/a |
| pgvector | query | postgres | 259.7 | 288.6 | 526 | 534 |
| qdrant | load | host | 346.4 | 375.3 | n/a | n/a |
| qdrant | load | qdrant | 189.4 | 261.2 | 379 | 688 |
| qdrant | query | host | 190.9 | 362.2 | n/a | n/a |
| qdrant | query | qdrant | 95.8 | 112.8 | 360 | 686 |

### Disk after load and queries (last repeat)

| System | Total MiB | Details |
|---|---|---|
| cognivex | 725.9 (CV 0.0%) | memories_bytes 450.6 MiB, memories_rows 100000, memory_versions_bytes 206.4 MiB, memory_versions_rows 100000, audit_events_bytes 68.9 MiB, audit_events_rows 103480, memory_relations_bytes 0.0 MiB, memory_relations_rows 0, memories_heap_bytes 187.5 MiB, memories_indexes_bytes 245.4 MiB, hnsw_bytes 195.3 MiB |
| pgvector | 394.4 (CV 0.0%) | table_bytes 195.4 MiB, indexes_bytes 198.9 MiB, hnsw_bytes 195.3 MiB, toast_bytes 0.1 MiB |
| qdrant | 330.4 (CV 36.9%) | points 100000, indexed_vectors 100000, segments 2, index_wait_s 6.014 |

### Updates and history growth

| System | Updates | Updates/s | p50 / p99 ms | Growth per update | Notes |
|---|---|---|---|---|---|
| cognivex | 1000 x 5 | 583.9 | 11.678 / 20.764 | memory_versions 3216 B (1.0 rows), memories 1293 B, audit 665 B, total 5174 B | PATCH content + same embedding; every update appends a memory_versions row and an audit row in the same transaction |
| pgvector | 1000 x 5 | 2393.4 | 2.676 / 8.484 | table+indexes 900 B | plain UPDATE of content + same embedding (no history kept) |

### Ratios (Cognivex / other, means; > 1 means Cognivex is slower or larger)

| Metric | vs pgvector | vs Qdrant |
|---|---|---|
| Write time per record (1 / writes/s) | 2.23x | 2.84x |
| Concurrent query time (1 / qps) | 3.49x | 3.37x |
| Disk total | 1.84x | 2.20x |
| all approximate p50 | 3.53x | 4.18x |
| all approximate p99 | 4.21x | 5.46x |
| all exact p50 | 2.03x | 9.38x |
| all exact p99 | 1.94x | 8.93x |
| filtered approximate p50 | 2.04x | 6.83x |
| filtered approximate p99 | 2.25x | 10.13x |
| filtered exact p50 | 3.08x | 6.69x |
| filtered exact p99 | 2.59x | 7.43x |

## uniform (100,000 records, 1 repeat(s))

### Insert (empty store, index present, one record per request)

| System | Writes/s | Write p50 ms | p95 ms | p99 ms | After-load step |
|---|---|---|---|---|---|
| cognivex | 423.4 | 18.21 | 26.57 (CV –) | 32.47 (CV –) | ANALYZE memories |
| pgvector | 689.8 | 11.25 | 17.77 (CV –) | 21.58 (CV –) | ANALYZE bench_items |
| qdrant | 1200.7 | 4.95 | 15.83 (CV –) | 21.59 (CV –) | wait for status green / optimizer ok (15.025 s) |

### Sequential vector top-k (one client connection)

| Workload (rows) | System | Strategy | p50 ms | p95 ms | p99 ms | Recall@k mean / min | Path (Cognivex) |
|---|---|---|---|---|---|---|---|
| all (100,000) | cognivex | approximate | 7.56 | 8.68 (CV –) | 9.52 (CV –) | 0.1310 / 0.00 | approximate/requested: 200 |
| all (100,000) | cognivex | exact | 75.08 | 80.02 (CV –) | 87.69 (CV –) | 1.0000 / 1.00 | exact/requested: 200 |
| all (100,000) | cognivex | auto | 7.60 | 8.57 (CV –) | 9.56 (CV –) | 0.1310 / 0.00 | approximate/large_candidate_set: 200 |
| all (100,000) | pgvector | approximate | 3.27 | 3.81 (CV –) | 4.36 (CV –) | 0.1375 / 0.00 | – |
| all (100,000) | pgvector | exact | 41.58 | 44.68 (CV –) | 48.46 (CV –) | 1.0000 / 1.00 | – |
| all (100,000) | qdrant | approximate | 1.60 | 1.76 (CV –) | 1.83 (CV –) | 0.1445 / 0.00 | – |
| all (100,000) | qdrant | exact | 8.97 | 9.49 (CV –) | 10.46 (CV –) | 1.0000 / 1.00 | – |
| filtered (2,000) | cognivex | approximate | 5.95 | 6.66 (CV –) | 7.67 (CV –) | 1.0000 / 1.00 | approximate/requested: 200 |
| filtered (2,000) | cognivex | exact | 5.54 | 7.03 (CV –) | 8.88 (CV –) | 1.0000 / 1.00 | exact/requested: 200 |
| filtered (2,000) | cognivex | auto | 6.78 | 7.37 (CV –) | 9.91 (CV –) | 1.0000 / 1.00 | exact/small_candidate_set: 200 |
| filtered (2,000) | pgvector | approximate | 13.59 | 18.06 (CV –) | 19.59 (CV –) | 0.3550 / 0.00 | – |
| filtered (2,000) | pgvector | exact | 2.02 | 2.12 (CV –) | 2.19 (CV –) | 1.0000 / 1.00 | – |
| filtered (2,000) | qdrant | approximate | 1.11 | 1.24 (CV –) | 1.56 (CV –) | 0.9435 / 0.70 | – |
| filtered (2,000) | qdrant | exact | 0.94 | 0.99 (CV –) | 1.00 (CV –) | 1.0000 / 1.00 | – |

### Concurrent queries (approximate, `all`)

| System | Processes | Queries/s | p50 ms under load | p99 ms under load |
|---|---|---|---|---|
| cognivex | 8 | 335.2 | 23.17 | 38.63 (CV –) |
| pgvector | 8 | 761.8 | 10.01 | 19.67 (CV –) |
| qdrant | 8 | 1440.1 | 5.07 | 11.05 (CV –) |

### Resources (CPU % of one core; mean of per-repeat means / max of maxima)

| System | Phase | Component | CPU % mean | CPU % max | RAM MiB mean | RAM MiB max |
|---|---|---|---|---|---|---|
| cognivex | load | cognivex-server | 29.8 | 45.0 | 27 | 27 |
| cognivex | load | host | 378.6 | 395.0 | n/a | n/a |
| cognivex | load | postgres | 278.3 | 318.9 | 1049 | 1121 |
| cognivex | query | cognivex-server | 12.8 | 41.0 | 26 | 26 |
| cognivex | query | host | 258.9 | 389.9 | n/a | n/a |
| cognivex | query | postgres | 197.5 | 283.7 | 1073 | 1093 |
| pgvector | load | host | 393.6 | 397.0 | n/a | n/a |
| pgvector | load | postgres | 336.1 | 351.6 | 530 | 538 |
| pgvector | query | host | 254.4 | 397.0 | n/a | n/a |
| pgvector | query | postgres | 249.0 | 344.1 | 537 | 544 |
| qdrant | load | host | 365.2 | 387.8 | n/a | n/a |
| qdrant | load | qdrant | 251.1 | 316.1 | 208 | 299 |
| qdrant | query | host | 186.2 | 354.6 | n/a | n/a |
| qdrant | query | qdrant | 81.5 | 100.5 | 169 | 185 |

### Disk after load and queries (last repeat)

| System | Total MiB | Details |
|---|---|---|
| cognivex | 720.0 (CV –) | memories_bytes 444.7 MiB, memories_rows 100000, memory_versions_bytes 206.3 MiB, memory_versions_rows 100000, audit_events_bytes 68.9 MiB, audit_events_rows 103480, memory_relations_bytes 0.0 MiB, memory_relations_rows 0, memories_heap_bytes 192.1 MiB, memories_indexes_bytes 244.1 MiB, hnsw_bytes 195.3 MiB |
| pgvector | 394.3 (CV –) | table_bytes 195.4 MiB, indexes_bytes 198.9 MiB, hnsw_bytes 195.3 MiB, toast_bytes 0.1 MiB |
| qdrant | 336.4 (CV –) | points 100000, indexed_vectors 100000, segments 2, index_wait_s 15.025 |

### Updates and history growth

| System | Updates | Updates/s | p50 / p99 ms | Growth per update | Notes |
|---|---|---|---|---|---|
| cognivex | 1000 x 5 | 485.3 | 14.108 / 23.894 | memory_versions 3188 B (1.0 rows), memories 1889 B, audit 657 B, total 5734 B | PATCH content + same embedding; every update appends a memory_versions row and an audit row in the same transaction |
| pgvector | 1000 x 5 | 1430.1 | 4.153 / 14.968 | table+indexes 947 B | plain UPDATE of content + same embedding (no history kept) |

### Ratios (Cognivex / other, means; > 1 means Cognivex is slower or larger)

| Metric | vs pgvector | vs Qdrant |
|---|---|---|
| Write time per record (1 / writes/s) | 1.63x | 2.84x |
| Concurrent query time (1 / qps) | 2.27x | 4.30x |
| Disk total | 1.83x | 2.14x |
| all approximate p50 | 2.31x | 4.73x |
| all approximate p99 | 2.18x | 5.20x |
| all exact p50 | 1.81x | 8.37x |
| all exact p99 | 1.81x | 8.38x |
| filtered approximate p50 | 0.44x | 5.36x |
| filtered approximate p99 | 0.39x | 4.92x |
| filtered exact p50 | 2.75x | 5.92x |
| filtered exact p99 | 4.06x | 8.86x |

Files: `results/scale-cognivex-clustered.json`, `results/scale-pgvector-clustered.json`, `results/scale-qdrant-clustered.json`, `results/scale-cognivex-uniform.json`, `results/scale-pgvector-uniform.json`, `results/scale-qdrant-uniform.json`

## benchmarks/summarize.py view (means over repeats)

| File | System | Label | Dataset | Workload (rows) | Strategy | p50 ms | p95 ms | p99 ms | Recall@k mean / p05 / min | Writes/s |
|---|---|---|---|---|---|---|---|---|---|---|
| results/scale-cognivex-clustered.json | cognivex | smoke | clustered | all (100000) | approximate | 5.486 | 6.4233 | 8.0103 | 0.9908 / 0.9667 / 0.2667 | 572.7667 |
| results/scale-cognivex-clustered.json | cognivex | smoke | clustered | all (100000) | exact | 84.937 | 92.444 | 97.2193 | 1.0 / 1.0 / 1.0 | 572.7667 |
| results/scale-cognivex-clustered.json | cognivex | smoke | clustered | all (100000) | auto | 5.523 | 6.5317 | 8.219 | 0.9908 / 0.9667 / 0.2667 | 572.7667 |
| results/scale-cognivex-clustered.json | cognivex | smoke | clustered | filtered (2000) | approximate | 6.682 | 8.5127 | 10.7003 | 1.0 / 1.0 / 1.0 | 572.7667 |
| results/scale-cognivex-clustered.json | cognivex | smoke | clustered | filtered (2000) | exact | 6.259 | 7.191 | 7.8573 | 1.0 / 1.0 / 1.0 | 572.7667 |
| results/scale-cognivex-clustered.json | cognivex | smoke | clustered | filtered (2000) | auto | 39.822 | 59.31 | 64.862 | 1.0 / 1.0 / 1.0 | 572.7667 |
| results/scale-cognivex-uniform.json | cognivex | smoke | uniform | all (100000) | approximate | 7.562 | 8.677 | 9.523 | 0.131 / 0.0 / 0.0 | 423.4 |
| results/scale-cognivex-uniform.json | cognivex | smoke | uniform | all (100000) | exact | 75.077 | 80.019 | 87.689 | 1.0 / 1.0 / 1.0 | 423.4 |
| results/scale-cognivex-uniform.json | cognivex | smoke | uniform | all (100000) | auto | 7.604 | 8.574 | 9.558 | 0.131 / 0.0 / 0.0 | 423.4 |
| results/scale-cognivex-uniform.json | cognivex | smoke | uniform | filtered (2000) | approximate | 5.954 | 6.655 | 7.674 | 1.0 / 1.0 / 1.0 | 423.4 |
| results/scale-cognivex-uniform.json | cognivex | smoke | uniform | filtered (2000) | exact | 5.545 | 7.028 | 8.881 | 1.0 / 1.0 / 1.0 | 423.4 |
| results/scale-cognivex-uniform.json | cognivex | smoke | uniform | filtered (2000) | auto | 6.778 | 7.369 | 9.911 | 1.0 / 1.0 / 1.0 | 423.4 |
| results/scale-pgvector-clustered.json | pgvector | smoke | clustered | all (100000) | approximate | 1.556 | 1.8043 | 1.904 | 0.9923 / 1.0 / 0.3 | 1275.8333 |
| results/scale-pgvector-clustered.json | pgvector | smoke | clustered | all (100000) | exact | 41.928 | 45.2703 | 50.0623 | 1.0 / 1.0 / 1.0 | 1275.8333 |
| results/scale-pgvector-clustered.json | pgvector | smoke | clustered | filtered (2000) | approximate | 3.2817 | 4.2597 | 4.7547 | 0.9937 / 0.9667 / 0.6667 | 1275.8333 |
| results/scale-pgvector-clustered.json | pgvector | smoke | clustered | filtered (2000) | exact | 2.033 | 2.2543 | 3.032 | 1.0 / 1.0 / 1.0 | 1275.8333 |
| results/scale-pgvector-uniform.json | pgvector | smoke | uniform | all (100000) | approximate | 3.273 | 3.805 | 4.363 | 0.1375 / 0.0 / 0.0 | 689.8 |
| results/scale-pgvector-uniform.json | pgvector | smoke | uniform | all (100000) | exact | 41.583 | 44.684 | 48.463 | 1.0 / 1.0 / 1.0 | 689.8 |
| results/scale-pgvector-uniform.json | pgvector | smoke | uniform | filtered (2000) | approximate | 13.586 | 18.061 | 19.589 | 0.355 / 0.1 / 0.0 | 689.8 |
| results/scale-pgvector-uniform.json | pgvector | smoke | uniform | filtered (2000) | exact | 2.02 | 2.118 | 2.186 | 1.0 / 1.0 / 1.0 | 689.8 |
| results/scale-qdrant-clustered.json | qdrant | smoke | clustered | all (100000) | approximate | 1.314 | 1.3773 | 1.466 | 0.999 / 1.0 / 0.9 | 1629.1667 |
| results/scale-qdrant-clustered.json | qdrant | smoke | clustered | all (100000) | exact | 9.054 | 9.6897 | 10.8887 | 1.0 / 1.0 / 1.0 | 1629.1667 |
| results/scale-qdrant-clustered.json | qdrant | smoke | clustered | filtered (2000) | approximate | 0.979 | 1.021 | 1.056 | 0.9993 / 1.0 / 0.9333 | 1629.1667 |
| results/scale-qdrant-clustered.json | qdrant | smoke | clustered | filtered (2000) | exact | 0.9357 | 1.0023 | 1.058 | 1.0 / 1.0 / 1.0 | 1629.1667 |
| results/scale-qdrant-uniform.json | qdrant | smoke | uniform | all (100000) | approximate | 1.598 | 1.756 | 1.832 | 0.1445 / 0.0 / 0.0 | 1200.7 |
| results/scale-qdrant-uniform.json | qdrant | smoke | uniform | all (100000) | exact | 8.969 | 9.486 | 10.461 | 1.0 / 1.0 / 1.0 | 1200.7 |
| results/scale-qdrant-uniform.json | qdrant | smoke | uniform | filtered (2000) | approximate | 1.11 | 1.237 | 1.561 | 0.9435 / 0.8 / 0.7 | 1200.7 |
| results/scale-qdrant-uniform.json | qdrant | smoke | uniform | filtered (2000) | exact | 0.937 | 0.986 | 1.002 | 1.0 / 1.0 / 1.0 | 1200.7 |
