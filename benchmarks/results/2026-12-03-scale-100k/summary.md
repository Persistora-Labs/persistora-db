# Scale benchmark: Cognivex vs plain pgvector vs Qdrant (100,000 records, dim 384, k 10)

**Conditions: shared GitHub runner (ubuntu-latest), not authoritative.** Label `smoke`. One runner; the client, Cognivex, both PostgreSQL containers and Qdrant share its CPUs and disk, and run one system at a time. Means over repeats, `[min–max]` and coefficient of variation (CV = sample stdev / mean). Not a ranking of the engines on dedicated hardware.

- Commit: `12a6d017ff30081b2802f1560b09cc3d23bf4711`; started 2026-12-03T04:56:59.888229+00:00
- Runner: AMD EPYC 9V74 80-Core Processor; 4 vCPU (2 threads/core); RAM 15983 MiB; root disk 147814 MiB (84663 MiB free at start); image ubuntu26 20261122.9.1; kernel 7.0.0-1020-azure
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
| cognivex | 581.7 [547.2–625.5] CV 6.9% | 10.58 [10.25–11.21] CV 5.2% | 23.39 (CV 20.8%) | 99.47 (CV 14.7%) | ANALYZE memories |
| pgvector | 1296.8 [1208.4–1374.1] CV 6.4% | 4.79 [4.78–4.82] CV 0.5% | 8.83 (CV 2.1%) | 47.11 (CV 39.1%) | ANALYZE bench_items |
| qdrant | 1328.4 [1296.5–1350.7] CV 2.1% | 3.15 [3.09–3.22] CV 2.0% | 11.25 (CV 5.0%) | 69.92 (CV 2.7%) | wait for status green / optimizer ok (7.046 s) |

### Sequential vector top-k (one client connection)

| Workload (rows) | System | Strategy | p50 ms | p95 ms | p99 ms | Recall@k mean / min | Path (Cognivex) |
|---|---|---|---|---|---|---|---|
| all (100,000) | cognivex | approximate | 4.27 [4.25–4.28] CV 0.4% | 5.10 (CV 8.7%) | 9.55 (CV 69.5%) | 0.9905 / 0.30 | approximate/requested: 200 |
| all (100,000) | cognivex | exact | 77.33 [77.16–77.54] CV 0.2% | 99.84 (CV 16.4%) | 148.82 (CV 25.1%) | 1.0000 / 1.00 | exact/requested: 200 |
| all (100,000) | cognivex | auto | 4.28 [4.21–4.38] CV 2.0% | 4.87 (CV 4.9%) | 65.71 (CV 91.6%) | 0.9905 / 0.30 | approximate/large_candidate_set: 200 |
| all (100,000) | pgvector | approximate | 1.37 [1.37–1.38] CV 0.3% | 1.53 (CV 7.1%) | 1.65 (CV 7.5%) | 0.9907 / 0.30 | – |
| all (100,000) | pgvector | exact | 40.69 [40.05–41.13] CV 1.4% | 42.31 (CV 3.1%) | 45.63 (CV 3.8%) | 1.0000 / 1.00 | – |
| all (100,000) | qdrant | approximate | 1.15 [1.11–1.22] CV 5.0% | 1.23 (CV 8.1%) | 1.30 (CV 7.8%) | 0.9998 / 0.97 | – |
| all (100,000) | qdrant | exact | 6.58 [6.41–6.75] CV 2.6% | 7.24 (CV 8.5%) | 7.66 (CV 9.5%) | 1.0000 / 1.00 | – |
| filtered (2,000) | cognivex | approximate | 4.60 [4.54–4.67] CV 1.4% | 5.86 (CV 18.4%) | 69.75 (CV 106.6%) | 1.0000 / 1.00 | approximate/requested: 200 |
| filtered (2,000) | cognivex | exact | 4.32 [4.30–4.34] CV 0.5% | 7.75 (CV 41.0%) | 60.12 (CV 107.9%) | 1.0000 / 1.00 | exact/requested: 200 |
| filtered (2,000) | cognivex | auto | 57.96 [57.74–58.25] CV 0.5% | 70.60 (CV 7.0%) | 127.64 (CV 27.1%) | 1.0000 / 1.00 | exact/small_candidate_set: 200 |
| filtered (2,000) | pgvector | approximate | 2.87 [2.86–2.88] CV 0.4% | 3.60 (CV 0.5%) | 3.96 (CV 1.9%) | 0.9918 / 0.50 | – |
| filtered (2,000) | pgvector | exact | 1.55 [1.53–1.56] CV 1.2% | 1.59 (CV 0.5%) | 1.67 (CV 3.0%) | 1.0000 / 1.00 | – |
| filtered (2,000) | qdrant | approximate | 0.80 [0.76–0.83] CV 4.7% | 0.87 (CV 8.0%) | 0.91 (CV 9.0%) | 0.9980 / 0.80 | – |
| filtered (2,000) | qdrant | exact | 0.72 [0.70–0.74] CV 3.3% | 0.83 (CV 10.4%) | 1.29 (CV 52.0%) | 1.0000 / 1.00 | – |

### Concurrent queries (approximate, `all`)

| System | Processes | Queries/s | p50 ms under load | p99 ms under load |
|---|---|---|---|---|
| cognivex | 8 | 518.2 [472.0–590.8] CV 12.3% | 12.77 [12.61–13.00] CV 1.6% | 106.63 (CV 79.3%) |
| pgvector | 8 | 1989.8 [1950.5–2021.9] CV 1.8% | 3.66 [3.63–3.70] CV 1.1% | 8.61 (CV 10.0%) |
| qdrant | 8 | 1992.1 [1802.3–2091.1] CV 8.2% | 3.71 [3.52–4.06] CV 8.2% | 8.14 (CV 14.5%) |

### Resources (CPU % of one core; mean of per-repeat means / max of maxima)

| System | Phase | Component | CPU % mean | CPU % max | RAM MiB mean | RAM MiB max |
|---|---|---|---|---|---|---|
| cognivex | load | cognivex-server | 29.3 | 46.0 | 26 | 27 |
| cognivex | load | host | 290.9 | 390.9 | n/a | n/a |
| cognivex | load | postgres | 195.2 | 340.6 | 865 | 1090 |
| cognivex | query | cognivex-server | 7.4 | 50.0 | 25 | 25 |
| cognivex | query | host | 201.1 | 362.7 | n/a | n/a |
| cognivex | query | postgres | 172.4 | 318.3 | 1027 | 1048 |
| pgvector | load | host | 306.8 | 383.7 | n/a | n/a |
| pgvector | load | postgres | 239.2 | 319.3 | 467 | 542 |
| pgvector | query | host | 264.6 | 344.2 | n/a | n/a |
| pgvector | query | postgres | 250.3 | 277.0 | 522 | 528 |
| qdrant | load | host | 221.6 | 358.1 | n/a | n/a |
| qdrant | load | qdrant | 125.2 | 275.4 | 407 | 758 |
| qdrant | query | host | 209.6 | 346.3 | n/a | n/a |
| qdrant | query | qdrant | 162.2 | 232.1 | 458 | 728 |

### Disk after load and queries (last repeat)

| System | Total MiB | Details |
|---|---|---|
| cognivex | 726.1 (CV 0.1%) | memories_bytes 450.8 MiB, memories_rows 100000, memory_versions_bytes 206.3 MiB, memory_versions_rows 100000, audit_events_bytes 68.9 MiB, audit_events_rows 103480, memory_relations_bytes 0.0 MiB, memory_relations_rows 0, memories_heap_bytes 187.6 MiB, memories_indexes_bytes 245.6 MiB, hnsw_bytes 195.3 MiB |
| pgvector | 394.3 (CV 0.0%) | table_bytes 195.4 MiB, indexes_bytes 198.8 MiB, hnsw_bytes 195.3 MiB, toast_bytes 0.1 MiB |
| qdrant | 599.6 (CV 48.6%) | points 100000, indexed_vectors 100000, segments 2, index_wait_s 7.046 |

### Updates and history growth

| System | Updates | Updates/s | p50 / p99 ms | Growth per update | Notes |
|---|---|---|---|---|---|
| cognivex | 1000 x 5 | 533.6 | 9.18 / 214.51 | memory_versions 3098 B (1.0 rows), memories 1574 B, audit 644 B, total 5317 B | PATCH content + same embedding; every update appends a memory_versions row and an audit row in the same transaction |
| pgvector | 1000 x 5 | 1776.0 | 2.23 / 59.933 | table+indexes 911 B | plain UPDATE of content + same embedding (no history kept) |

### Ratios (Cognivex / other, means; > 1 means Cognivex is slower or larger)

| Metric | vs pgvector | vs Qdrant |
|---|---|---|
| Write time per record (1 / writes/s) | 2.23x | 2.28x |
| Concurrent query time (1 / qps) | 3.84x | 3.84x |
| Disk total | 1.84x | 1.21x |
| all approximate p50 | 3.11x | 3.71x |
| all approximate p99 | 5.80x | 7.36x |
| all exact p50 | 1.90x | 11.76x |
| all exact p99 | 3.26x | 19.42x |
| filtered approximate p50 | 1.60x | 5.79x |
| filtered approximate p99 | 17.61x | 76.71x |
| filtered exact p50 | 2.79x | 6.02x |
| filtered exact p99 | 36.11x | 46.65x |

## uniform (100,000 records, 1 repeat(s))

### Insert (empty store, index present, one record per request)

| System | Writes/s | Write p50 ms | p95 ms | p99 ms | After-load step |
|---|---|---|---|---|---|
| cognivex | 442.4 | 14.77 | 25.31 (CV –) | 121.42 (CV –) | ANALYZE memories |
| pgvector | 606.0 | 9.60 | 19.41 (CV –) | 117.71 (CV –) | ANALYZE bench_items |
| qdrant | 1087.5 | 3.56 | 15.09 (CV –) | 71.69 (CV –) | wait for status green / optimizer ok (13.021 s) |

### Sequential vector top-k (one client connection)

| Workload (rows) | System | Strategy | p50 ms | p95 ms | p99 ms | Recall@k mean / min | Path (Cognivex) |
|---|---|---|---|---|---|---|---|
| all (100,000) | cognivex | approximate | 6.49 | 7.49 (CV –) | 8.89 (CV –) | 0.1280 / 0.00 | approximate/requested: 200 |
| all (100,000) | cognivex | exact | 69.52 | 75.88 (CV –) | 101.53 (CV –) | 1.0000 / 1.00 | exact/requested: 200 |
| all (100,000) | cognivex | auto | 6.49 | 7.24 (CV –) | 7.67 (CV –) | 0.1280 / 0.00 | approximate/large_candidate_set: 200 |
| all (100,000) | pgvector | approximate | 3.05 | 3.68 (CV –) | 4.04 (CV –) | 0.1170 / 0.00 | – |
| all (100,000) | pgvector | exact | 40.87 | 43.24 (CV –) | 48.61 (CV –) | 1.0000 / 1.00 | – |
| all (100,000) | qdrant | approximate | 1.41 | 1.74 (CV –) | 1.97 (CV –) | 0.1455 / 0.00 | – |
| all (100,000) | qdrant | exact | 6.42 | 7.16 (CV –) | 7.67 (CV –) | 1.0000 / 1.00 | – |
| filtered (2,000) | cognivex | approximate | 4.30 | 4.74 (CV –) | 7.04 (CV –) | 1.0000 / 1.00 | approximate/requested: 200 |
| filtered (2,000) | cognivex | exact | 4.04 | 6.79 (CV –) | 12.78 (CV –) | 1.0000 / 1.00 | exact/requested: 200 |
| filtered (2,000) | cognivex | auto | 5.34 | 7.77 (CV –) | 10.71 (CV –) | 1.0000 / 1.00 | exact/small_candidate_set: 200 |
| filtered (2,000) | pgvector | approximate | 12.45 | 18.87 (CV –) | 21.31 (CV –) | 0.3410 / 0.00 | – |
| filtered (2,000) | pgvector | exact | 1.52 | 1.60 (CV –) | 1.86 (CV –) | 1.0000 / 1.00 | – |
| filtered (2,000) | qdrant | approximate | 0.86 | 0.98 (CV –) | 1.03 (CV –) | 0.9565 / 0.60 | – |
| filtered (2,000) | qdrant | exact | 0.70 | 0.78 (CV –) | 0.92 (CV –) | 1.0000 / 1.00 | – |

### Concurrent queries (approximate, `all`)

| System | Processes | Queries/s | p50 ms under load | p99 ms under load |
|---|---|---|---|---|
| cognivex | 8 | 393.6 | 18.00 | 99.72 (CV –) |
| pgvector | 8 | 842.1 | 9.12 | 18.15 (CV –) |
| qdrant | 8 | 1655.3 | 4.52 | 9.62 (CV –) |

### Resources (CPU % of one core; mean of per-repeat means / max of maxima)

| System | Phase | Component | CPU % mean | CPU % max | RAM MiB mean | RAM MiB max |
|---|---|---|---|---|---|---|
| cognivex | load | cognivex-server | 23.2 | 42.0 | 27 | 27 |
| cognivex | load | host | 308.4 | 377.4 | n/a | n/a |
| cognivex | load | postgres | 227.6 | 298.1 | 1046 | 1120 |
| cognivex | query | cognivex-server | 10.6 | 37.0 | 25 | 25 |
| cognivex | query | host | 251.3 | 374.2 | n/a | n/a |
| cognivex | query | postgres | 212.7 | 273.7 | 1066 | 1071 |
| pgvector | load | host | 288.0 | 394.9 | n/a | n/a |
| pgvector | load | postgres | 252.9 | 354.0 | 531 | 597 |
| pgvector | query | host | 249.3 | 397.0 | n/a | n/a |
| pgvector | query | postgres | 251.2 | 301.5 | 533 | 544 |
| qdrant | load | host | 270.8 | 380.4 | n/a | n/a |
| qdrant | load | qdrant | 190.2 | 326.3 | 242 | 426 |
| qdrant | query | host | 184.5 | 315.0 | n/a | n/a |
| qdrant | query | qdrant | 151.5 | 214.4 | 183 | 194 |

### Disk after load and queries (last repeat)

| System | Total MiB | Details |
|---|---|---|
| cognivex | 719.9 (CV –) | memories_bytes 444.6 MiB, memories_rows 100000, memory_versions_bytes 206.3 MiB, memory_versions_rows 100000, audit_events_bytes 68.9 MiB, audit_events_rows 103480, memory_relations_bytes 0.0 MiB, memory_relations_rows 0, memories_heap_bytes 192.1 MiB, memories_indexes_bytes 244.0 MiB, hnsw_bytes 195.3 MiB |
| pgvector | 394.4 (CV –) | table_bytes 195.4 MiB, indexes_bytes 198.9 MiB, hnsw_bytes 195.3 MiB, toast_bytes 0.1 MiB |
| qdrant | 336.4 (CV –) | points 100000, indexed_vectors 100000, segments 2, index_wait_s 13.021 |

### Updates and history growth

| System | Updates | Updates/s | p50 / p99 ms | Growth per update | Notes |
|---|---|---|---|---|---|
| cognivex | 1000 x 5 | 515.3 | 12.223 / 39.995 | memory_versions 3195 B (1.0 rows), memories 1863 B, audit 664 B, total 5721 B | PATCH content + same embedding; every update appends a memory_versions row and an audit row in the same transaction |
| pgvector | 1000 x 5 | 1087.5 | 3.59 / 90.683 | table+indexes 1001 B | plain UPDATE of content + same embedding (no history kept) |

### Ratios (Cognivex / other, means; > 1 means Cognivex is slower or larger)

| Metric | vs pgvector | vs Qdrant |
|---|---|---|
| Write time per record (1 / writes/s) | 1.37x | 2.46x |
| Concurrent query time (1 / qps) | 2.14x | 4.21x |
| Disk total | 1.83x | 2.14x |
| all approximate p50 | 2.13x | 4.61x |
| all approximate p99 | 2.20x | 4.51x |
| all exact p50 | 1.70x | 10.82x |
| all exact p99 | 2.09x | 13.23x |
| filtered approximate p50 | 0.35x | 5.02x |
| filtered approximate p99 | 0.33x | 6.84x |
| filtered exact p50 | 2.66x | 5.77x |
| filtered exact p99 | 6.87x | 13.83x |

Files: `results/scale-cognivex-clustered.json`, `results/scale-pgvector-clustered.json`, `results/scale-qdrant-clustered.json`, `results/scale-cognivex-uniform.json`, `results/scale-pgvector-uniform.json`, `results/scale-qdrant-uniform.json`

## benchmarks/summarize.py view (means over repeats)

| File | System | Label | Dataset | Workload (rows) | Strategy | p50 ms | p95 ms | p99 ms | Recall@k mean / p05 / min | Writes/s |
|---|---|---|---|---|---|---|---|---|---|---|
| results/scale-cognivex-clustered.json | cognivex | smoke | clustered | all (100000) | approximate | 4.2667 | 5.102 | 9.5457 | 0.9905 / 1.0 / 0.3 | 581.7 |
| results/scale-cognivex-clustered.json | cognivex | smoke | clustered | all (100000) | exact | 77.3293 | 99.8443 | 148.8207 | 1.0 / 1.0 / 1.0 | 581.7 |
| results/scale-cognivex-clustered.json | cognivex | smoke | clustered | all (100000) | auto | 4.28 | 4.8683 | 65.7117 | 0.9905 / 1.0 / 0.3 | 581.7 |
| results/scale-cognivex-clustered.json | cognivex | smoke | clustered | filtered (2000) | approximate | 4.6033 | 5.859 | 69.7537 | 1.0 / 1.0 / 1.0 | 581.7 |
| results/scale-cognivex-clustered.json | cognivex | smoke | clustered | filtered (2000) | exact | 4.3217 | 7.747 | 60.1173 | 1.0 / 1.0 / 1.0 | 581.7 |
| results/scale-cognivex-clustered.json | cognivex | smoke | clustered | filtered (2000) | auto | 57.956 | 70.5973 | 127.639 | 1.0 / 1.0 / 1.0 | 581.7 |
| results/scale-cognivex-uniform.json | cognivex | smoke | uniform | all (100000) | approximate | 6.49 | 7.494 | 8.886 | 0.128 / 0.0 / 0.0 | 442.4 |
| results/scale-cognivex-uniform.json | cognivex | smoke | uniform | all (100000) | exact | 69.523 | 75.878 | 101.531 | 1.0 / 1.0 / 1.0 | 442.4 |
| results/scale-cognivex-uniform.json | cognivex | smoke | uniform | all (100000) | auto | 6.49 | 7.241 | 7.665 | 0.128 / 0.0 / 0.0 | 442.4 |
| results/scale-cognivex-uniform.json | cognivex | smoke | uniform | filtered (2000) | approximate | 4.303 | 4.741 | 7.041 | 1.0 / 1.0 / 1.0 | 442.4 |
| results/scale-cognivex-uniform.json | cognivex | smoke | uniform | filtered (2000) | exact | 4.04 | 6.788 | 12.782 | 1.0 / 1.0 / 1.0 | 442.4 |
| results/scale-cognivex-uniform.json | cognivex | smoke | uniform | filtered (2000) | auto | 5.339 | 7.774 | 10.71 | 1.0 / 1.0 / 1.0 | 442.4 |
| results/scale-pgvector-clustered.json | pgvector | smoke | clustered | all (100000) | approximate | 1.371 | 1.5333 | 1.647 | 0.9907 / 0.9667 / 0.3 | 1296.7667 |
| results/scale-pgvector-clustered.json | pgvector | smoke | clustered | all (100000) | exact | 40.686 | 42.3137 | 45.6287 | 1.0 / 1.0 / 1.0 | 1296.7667 |
| results/scale-pgvector-clustered.json | pgvector | smoke | clustered | filtered (2000) | approximate | 2.8743 | 3.6037 | 3.9603 | 0.9918 / 0.9333 / 0.5 | 1296.7667 |
| results/scale-pgvector-clustered.json | pgvector | smoke | clustered | filtered (2000) | exact | 1.548 | 1.5913 | 1.665 | 1.0 / 1.0 / 1.0 | 1296.7667 |
| results/scale-pgvector-uniform.json | pgvector | smoke | uniform | all (100000) | approximate | 3.046 | 3.677 | 4.039 | 0.117 / 0.0 / 0.0 | 606.0 |
| results/scale-pgvector-uniform.json | pgvector | smoke | uniform | all (100000) | exact | 40.866 | 43.239 | 48.611 | 1.0 / 1.0 / 1.0 | 606.0 |
| results/scale-pgvector-uniform.json | pgvector | smoke | uniform | filtered (2000) | approximate | 12.447 | 18.872 | 21.314 | 0.341 / 0.1 / 0.0 | 606.0 |
| results/scale-pgvector-uniform.json | pgvector | smoke | uniform | filtered (2000) | exact | 1.518 | 1.597 | 1.86 | 1.0 / 1.0 / 1.0 | 606.0 |
| results/scale-qdrant-clustered.json | qdrant | smoke | clustered | all (100000) | approximate | 1.1487 | 1.2287 | 1.2967 | 0.9998 / 1.0 / 0.9667 | 1328.4 |
| results/scale-qdrant-clustered.json | qdrant | smoke | clustered | all (100000) | exact | 6.578 | 7.242 | 7.6637 | 1.0 / 1.0 / 1.0 | 1328.4 |
| results/scale-qdrant-clustered.json | qdrant | smoke | clustered | filtered (2000) | approximate | 0.795 | 0.8743 | 0.9093 | 0.998 / 1.0 / 0.8 | 1328.4 |
| results/scale-qdrant-clustered.json | qdrant | smoke | clustered | filtered (2000) | exact | 0.718 | 0.831 | 1.2887 | 1.0 / 1.0 / 1.0 | 1328.4 |
| results/scale-qdrant-uniform.json | qdrant | smoke | uniform | all (100000) | approximate | 1.408 | 1.736 | 1.971 | 0.1455 / 0.0 / 0.0 | 1087.5 |
| results/scale-qdrant-uniform.json | qdrant | smoke | uniform | all (100000) | exact | 6.424 | 7.161 | 7.674 | 1.0 / 1.0 / 1.0 | 1087.5 |
| results/scale-qdrant-uniform.json | qdrant | smoke | uniform | filtered (2000) | approximate | 0.858 | 0.984 | 1.03 | 0.9565 / 0.8 / 0.6 | 1087.5 |
| results/scale-qdrant-uniform.json | qdrant | smoke | uniform | filtered (2000) | exact | 0.7 | 0.778 | 0.924 | 1.0 / 1.0 / 1.0 | 1087.5 |
