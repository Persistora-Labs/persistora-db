# Persistora DB: Competitive Analysis

Status: research document, not a marketing document.
Research date: 2026-12-02. Every URL in [Sources](#sources) was accessed on 2026-12-02 unless noted.
Scope: §§1–7 were written against Persistora v0.1, a single-node persistent AI-agent memory service on PostgreSQL + pgvector, compared with general-purpose databases, vector databases and agent-memory layers. §8 covers the v0.3 memory-intelligence features. **§9 is the launch refresh for `v0.3.0-alpha.1`** (memory-layer competitors, three defensible reasons to choose Persistora with their caveats, and where competitors are stronger). Read §9 first for positioning; the business documents in [business/](business/COMPETITIVE_POSITIONING.md) take their competitor facts from it.

---

## 0. How to read this document

### 0.1 Evidence labels

| Label | Meaning |
|---|---|
| **[V]** | Checked on 2026-12-02 against an official doc, release note, license file or repository. The source is listed. |
| **[B]** | Background knowledge: long-standing, widely documented behavior that was **not** re-checked in this session. Low risk, but check it before citing externally. |
| **[U]** | **Unverified.** Conflicting sources, only third-party or vendor sources, or not found. Do not repeat it externally without checking. |
| **[VC]** | Vendor claim. The vendor said it; nobody independently reproduced it. |

This document contains no benchmark results produced by Persistora. §9.6 quotes one Persistora **CI smoke** run (a shared runner, explicitly not a benchmark, [BENCHMARKS.md](BENCHMARKS.md) rule 4) only to show an unfavorable worst case. §§1–8 repeat no vendor benchmark figures. §9.3 does, so that readers can see what competitors publish: every such figure is labelled **[VC]**, comes with its source, and is not comparable with any other figure in this document.

### 0.2 What Persistora v0.1 actually is (and is not)

A fair comparison has to start from what we ship:

- Persistora v0.1 is **not a database engine yet**. It is a Rust service on top of PostgreSQL + pgvector. It adds a REST API, an MCP server, bitemporal memory versioning, hybrid retrieval (keyword + vector + metadata), per-agent authenticated identities with tenant isolation, an audit log and rate limits.
- As a result, its storage engine, WAL durability, MVCC, replication, crash recovery and ANN index behavior **are PostgreSQL's and pgvector's**. Anything pgvector cannot do (for example, true filter-aware graph traversal), Persistora v0.1 cannot do either. It can only work around it with schema design, query planning and fallbacks.
- The Rust-native engine, DataFusion analytics and Raft replication are roadmap items. Today they are **liabilities, not advantages**. Any future engine starts behind PostgreSQL on durability and correctness track record.
- The direct competition for v0.1 is the **agent-memory layer** category: Mem0, Zep/Graphiti, Letta, LangGraph/LangMem stores, AWS AgentCore Memory and Vertex AI Memory Bank. General-purpose databases matter as the substrate those layers run on, and as the "just use Postgres/Mongo/Redis yourself" alternative.

---

## 1. Compact comparison

### 1.1 Engine, consistency, replication, license

| System | Category | Storage engine | Query model | Consistency / durability | Replication | License (exact) |
|---|---|---|---|---|---|---|
| PostgreSQL + pgvector | OLTP RDBMS + extension | Heap + WAL, MVCC [B] | SQL | ACID, WAL fsync; up to serializable [B] | Physical streaming (async/sync), logical [B] | PostgreSQL License (both) [V] |
| Oracle AI Database 26ai | OLTP/converged RDBMS | Proprietary block storage [B] | SQL, PL/SQL, JSON | ACID [B] | Data Guard, RAC, GoldenGate [B] | Proprietary; vector search included at no extra charge; free dev edition [V] |
| MySQL 9.x / HeatWave | OLTP RDBMS / cloud service | InnoDB [B] | SQL | ACID (InnoDB) [B] | Async/semi-sync, Group Replication [B] | Community: GPLv2 [B]; HeatWave: proprietary cloud service [B] |
| MongoDB (Atlas / Community 8.2+) | Document DB | WiredTiger; search in separate `mongot` process [V] | MQL aggregation, `$vectorSearch` [V] | Tunable write concern, journaled [B] | Replica sets, sharding [B] | Server: SSPL v1 [V]; `mongot`: SSPL [V] |
| Redis 8.x | In-memory KV + query engine | In-memory; RDB/AOF persistence [B] | Commands, Redis Query Engine (FT.*), vector sets [V] | Durability configurable; async replication can lose acknowledged writes [B] | Async primary/replica, Cluster [B] | Tri-license: RSALv2 / SSPLv1 / AGPLv3 (8.0+); BSD-3 for ≤7.2 [V] |
| Valkey 9.x | In-memory KV (Redis fork) | Same lineage as Redis [B] | Commands + valkey-search module [V] | Same as Redis [B] | Same as Redis; atomic slot migration in 9.0 [V] | BSD-3-Clause (core and valkey-search) [V] |
| DynamoDB | Managed KV/document | Proprietary, partitioned [B] | Key/query/scan API, PartiQL [B] | Eventually consistent reads by default, strongly consistent optional [B] | Multi-AZ; Global Tables [B] | Proprietary service |
| Cassandra 5.0 | Wide-column | LSM (commit log, memtable, SSTables) [B] | CQL; `ANN OF` [V] | Tunable per query (ONE…ALL) [B] | Leaderless, multi-DC [B] | Apache-2.0 [V] |
| Snowflake | Cloud data warehouse | Proprietary columnar micro-partitions [B] | SQL; Cortex Search service [V] | ACID within warehouse [B] | Managed; cross-region replication [B] | Proprietary service |
| Databricks (AI Search, Lakebase) | Lakehouse + managed Postgres | Delta Lake; Lakebase = Neon-based Postgres [V] | SQL, Python; AI Search API [V] | Delta ACID [B]; Lakebase = Postgres semantics [V] | Managed [B] | Proprietary service (Delta Lake itself is open source [B]) |
| CockroachDB | Distributed SQL | Pebble LSM [B] | PostgreSQL-wire SQL | Serializable by default; Raft [B] | Raft ranges, multi-region [B] | CockroachDB Software License (proprietary, source-available); Enterprise free under $10M revenue [V] |
| TiDB | Distributed SQL (HTAP) | TiKV (row) + TiFlash (columnar) [V][B] | MySQL-compatible SQL | Snapshot isolation; Raft [B] | Raft (TiKV), learner replicas (TiFlash) [B] | Apache-2.0 [V] |
| ClickHouse | Columnar OLAP | MergeTree [V] | SQL | Eventual for async inserts and replication [B] | ReplicatedMergeTree + Keeper [B] | Apache-2.0 [V] |
| SurrealDB 3.x/4.x | Multi-model | Pluggable KV backends [B] | SurrealQL | Transactional per backend [B][U] | Via distributed KV backend (e.g. TiKV) [B] | BSL 1.1, no "Database Service" use; converts to Apache-2.0 on 2030-01-01 [V] |
| DuckDB + vss | Embedded OLAP | Single-file columnar [B] | SQL | ACID single process; **HNSW lacks WAL recovery** [V] | None (embedded) | MIT (DuckDB and vss) [V] |
| Qdrant | Vector DB (Rust) | Custom segments + WAL [B] | REST/gRPC points API | Configurable write ordering [B][U] | Raft for consensus; replication factor per collection [B] | Apache-2.0 [V] |
| Pinecone | Managed vector DB | Proprietary serverless on object storage [B] | REST/gRPC | Eventually consistent writes [B][U] | Managed | Proprietary service |
| Milvus 2.6 / 3.0 | Distributed vector DB | Object storage + Woodpecker WAL; Storage V3 opt-in in 3.0 [V] | SDK APIs, filter expressions | Tunable (Strong/Bounded/Session/Eventually) [B] | Disaggregated nodes [V][B] | Apache-2.0 [V] |
| Neon | Serverless Postgres | Postgres compute + pageserver + safekeepers (Paxos WAL) [V] | SQL (Postgres) | Postgres ACID; WAL quorum on safekeepers [V] | Storage-layer redundancy; read replicas [B] | Apache-2.0 [V]; service owned by Databricks [V] |
| Mem0 (OSS) | Memory layer | Delegates: vector store (default local Qdrant) + SQLite history; graph store removed from OSS in v3; server mode on PostgreSQL + pgvector [V, §9.2] | Python/TS SDK, REST, MCP | Inherits stores; **no cross-store transaction** [V-third-party][U] | Inherits stores | Apache-2.0 [V] |
| Zep / Graphiti | Temporal KG memory | Neo4j 5.26 / FalkorDB / Neptune (+OpenSearch) (Kuzu deprecated) [V, §9.2] | Python SDK, MCP server | Inherits graph DB | Inherits graph DB | Graphiti: Apache-2.0 [V]; Zep Cloud: proprietary; Zep Community Edition discontinued (announced 2025-04-02) [V] |
| Letta | Agent runtime + memory | Postgres + pgvector (self-hosted); Turbopuffer (cloud); SQLite (desktop) [V] | REST/SDK, agent tools | Inherits Postgres | Inherits Postgres | Apache-2.0 [V] |
| LangGraph / LangMem | Framework + store | `PostgresStore` / `InMemoryStore` [V] | Python/JS `BaseStore` API | Inherits Postgres | Inherits Postgres | MIT (both) [V] |

### 1.2 Vectors, filtering, cost and agent integration

| System | Vector index types | Filtering with ANN | Operational cost model | MCP / agent integration |
|---|---|---|---|---|
| PostgreSQL + pgvector | HNSW, IVFFlat; vector/halfvec/bit/sparsevec [V] | **Post-filter** after index scan; iterative scans since 0.8.0; partial indexes or partitioning recommended [V] | Self-hosted infra, or any managed Postgres | No official server. The archived reference server had a read-only bypass via SQL injection [V]. Third-party servers exist [V] |
| Oracle 26ai | HNSW (in-memory neighbor graph), IVF (neighbor partition), partition-local IVF [V] | Partition-key filters can prune partition-local indexes [V] | Oracle licensing/OCI; vector features at no extra charge [V] | `oracle/mcp` repo (UPL-1.0) [V]; SQLcl MCP [U] |
| MySQL 9.x | Community: **none**. HeatWave: auto-created HNSW (9.5.0+) [V] | Community has no `DISTANCE()` [V] | HeatWave: OCI/cloud consumption [B] | No official MCP found [U] |
| MongoDB | HNSW (Atlas / mongot) [B]; quantization [B] | **Pre-filter** on fields declared `filter` in the index; filtered queries "typically slower"; automatic exact fallback for low recall (self-managed release notes) [V] | Atlas cluster tiers or self-managed | Official `mongodb-mcp-server` (Apache-2.0) [V] |
| Redis 8 | FLAT, HNSW (Query Engine) [B]; vector sets (beta at 8.0 launch) [V] | Hybrid with tag/numeric filters in Query Engine [B] | Memory-bound (RAM is the cost driver) [B] | `redis/mcp-redis` (MIT) [V] |
| Valkey 9.x | valkey-search: vector + full-text + hybrid (Search 1.2 with 9.1) [V] | Numeric and tag filtering with vectors [V] | Memory-bound; ElastiCache / Memorystore [V] | None official found [U] |
| DynamoDB | **None native**; zero-ETL to OpenSearch, or S3 Vectors (GA 2025-12-02) [V] | OpenSearch filters; S3 Vectors filterable metadata with size limits, plus pre-filtering [V] | On-demand / provisioned capacity, plus a separate search service | `awslabs/mcp` monorepo (Apache-2.0) [V]; DynamoDB-specific server [U] |
| Cassandra 5.0 | SAI vector index on JVector (HNSW-family, DiskANN-inspired) [V] | Combine SAI predicates with ANN [B][U] | Self-managed nodes; Astra DB serverless [B] | `datastax/astra-db-mcp` (Apache-2.0, Astra only) [V] |
| Snowflake | VECTOR type (INT/FLOAT, ≤4096 dims), **no vector index** in type docs [V]; Cortex Search managed hybrid service [V] | Cortex Search filters [B] | Credits (compute) + storage [B] | Snowflake-managed MCP server (preview announced 2025-10-02) [V]; Snowflake-Labs/mcp repo archived [V] |
| Databricks | AI Search (formerly Mosaic AI Vector Search): Delta Sync / Direct Access indexes [V]; pgvector in Lakebase [V] | Filters on any column; hybrid keyword + vector [V] | DBUs, endpoint-hours; storage-optimized endpoints only allow triggered sync [V] | Managed MCP servers for AI Search, Genie, UC functions (Beta / Public Preview); Unity Catalog permissions enforced [V] |
| CockroachDB | C-SPANN (hierarchical k-means, SPANN/SPFresh-inspired), since 25.2 preview [V] | **Prefix columns**: index used only when each prefix column is equality-constrained [V] | Per-vCPU enterprise or Cloud consumption [B] | `cockroachdb-mcp-server` (Apache-2.0) [V] |
| TiDB | HNSW, built on a **TiFlash replica** [V] | Vector index cannot be composite [V] | TiDB Cloud (serverless/dedicated) or self-managed [B] | `pytidb` SDK [V]; MCP specifics [U] |
| ClickHouse | HNSW vector similarity index (25.8+), quantization bf16 default [V] | Pre/post filtering strategy details [U] | Self-managed or ClickHouse Cloud compute + storage [B] | `ClickHouse/mcp-clickhouse` (Apache-2.0) [V] |
| SurrealDB | HNSW; DiskANN added in 3.1 [V] | Within SurrealQL `WHERE` [B][U] | Self-hosted (BSL limits) or Surreal Cloud [B] | First-party MCP server since 3.1 [V]; separate `surrealmcp` repo archived [V] |
| DuckDB vss | HNSW (usearch-based [B]); **experimental** persistence [V] | Standard SQL `WHERE` [B] | Free, embedded | `mcp-server-motherduck` (MIT) [V] |
| Qdrant | HNSW with **filterable HNSW** (extra edges per indexed payload value); quantization [V][B] | Payload-aware graph; `is_tenant` (1.11+); `payload_m` with `m: 0` for per-tenant graphs [V] | Self-hosted free; Qdrant Cloud resource-based [B] | `qdrant/mcp-server-qdrant` (Apache-2.0) [V] |
| Pinecone | Proprietary serverless index [B]; dedicated read nodes (Dec 2025) [V] | Metadata filters; namespaces as tenant boundary [V] | **Read units scale with namespace size**, plus storage and writes [V] | `pinecone-io/pinecone-mcp` (Apache-2.0) [V] |
| Milvus | HNSW, IVF family, DiskANN, sparse, etc. [B]; BM25 full text since 2.5 [V] | Scalar filter expressions; partition key for multi-tenancy [B] | Self-hosted (heavy footprint) or Zilliz Cloud [B] | `zilliztech/mcp-server-milvus` (Apache-2.0) [V] |
| Neon | pgvector [B] | Same as pgvector | Compute-hours + storage; scale-to-zero; free plan retained after acquisition [V] | `neondatabase/mcp-server-neon` (MIT) [V] |
| Mem0 | Whatever vector store is configured | Delegated to the store; scope by user/agent/run IDs [B] | OSS free; managed platform paid | OpenMemory MCP [V] |
| Graphiti | Graph DB vector + BM25 + graph traversal [B] | Group IDs / filters; as-of filters are caller-supplied [V-third-party] | OSS free + graph DB; Zep Cloud paid | Graphiti MCP server (releases tagged `mcp-v1.1.5`) [V] |
| Letta | pgvector (self-hosted) [V] | Delegated | OSS + Letta Cloud | MCP client support for tools [B][U] |
| LangGraph store | pgvector via `PostgresStore` index config [V] | `namespace` prefix + `filter` dict + query [V] | OSS free; LangGraph Platform paid | LangMem memory tools; MCP via adapters [B][U] |

---

## 2. System profiles

Each profile covers storage, query model, consistency, replication, vector index, filtering, license, cost, AI/MCP and notable limitations. Only the points relevant to agent memory get detail.

### 2.1 PostgreSQL + pgvector (Persistora's own substrate)

- **Versions:** the latest pgvector tag is v0.8.7 [V]. PostgreSQL 18 is current [B].
- **Index types:** HNSW and IVFFlat. Indexable dimensions: `vector` up to 2,000, `halfvec` up to 4,000, `bit` up to 64,000, `sparsevec` up to 1,000 non-zero elements [V].
- **Filtering:** the README says filtering is applied *after* the index is scanned. With HNSW defaults (`hnsw.ef_search = 40`), a filter matching 10% of rows yields about 4 rows on average [V]. That is the "overfiltering" problem.
- **Iterative index scans (0.8.0, released 2024-10/11):** `hnsw.iterative_scan` takes `strict_order` or `relaxed_order` and keeps scanning up to `hnsw.max_scan_tuples` (default 20,000), with a memory cap set by `hnsw.scan_mem_multiplier` [V]. 0.8.0 also improved cost estimation for choosing an index when filtering [V]. Iterative scans reduce empty or short results but do **not** make the graph filter-aware. At very low selectivity they can hit `max_scan_tuples` and still return fewer than *k* rows [V: implied by README limits; actual frequency is workload-dependent and unmeasured].
- **Tenant guidance:** for filtering on few distinct values the README recommends partial indexes, for many values partitioning, and for tenant isolation list partitioning or separate tables [V]. This is the baseline Persistora has to beat or match.
- **Research context:** a SIGMOD 2026 experiments paper studies filter-agnostic filtered vector search inside a PostgreSQL-compatible system. It finds that graph methods (NaviX/ACORN) can incur prohibitive filter checks and page-access overheads that cancel their theoretical advantage over clustering methods (ScaNN). The best choice is system- and workload-dependent [V]. ACORN itself (2024) shows that plain HNSW degrades when predicates are selective or weakly correlated with the query vector [V].
- **Temporal:** PostgreSQL 18 adds `WITHOUT OVERLAPS` primary/unique keys and `PERIOD` temporal foreign keys. These cover **application time** only, on range types with GiST and `btree_gist` [V]. Core PostgreSQL has **no SQL:2011 system-versioned tables** [B]. Bitemporal modeling must be built by hand or with an extension.
- **Security:** row-level security, roles and the `pgaudit` extension are mature [B]. A careful team can build per-tenant isolation and auditing on stock Postgres today.
- **Hybrid search:** built-in full-text search (tsvector, `ts_rank`) is not BM25 [B]. ParadeDB `pg_search` provides BM25 under **AGPL-3.0** [V], which matters for an Apache-2.0 project that wants to bundle it.
- **License:** PostgreSQL License for pgvector (LICENSE file) [V]. `pgvectorscale` is also under the PostgreSQL License [V].
- **MCP:** the original MCP reference Postgres server was deprecated (2025-07-10) and archived. Datadog showed a stacked-query SQL injection that bypasses its `BEGIN READ ONLY` wrapper [V]. Third-party servers such as Postgres MCP Pro (MIT) exist [V].
- **Implication for Persistora:** we inherit excellent durability and transactional atomicity across vector, text, metadata and version rows. We also inherit pgvector's post-filtering behavior.

### 2.2 Oracle AI Database 26ai

- Oracle Database 23ai was renamed "Oracle AI Database 26ai" in October 2025 as a long-term support release, applied as a release update [V].
- **Vector indexes:** HNSW is an in-memory neighbor graph. Each RAC instance builds its own graph, **so approximate results can differ by instance** [V]. IVF neighbor-partition indexes are disk-based and transactional. Partition-local IVF indexes let partition-key filters prune the search [V]. Default metric is cosine [V].
- **License and cost:** proprietary. AI Vector Search is included at no additional charge. Oracle AI Database Free is available for dev/test [V].
- **Temporal:** Flashback Query/Archive and Temporal Validity give Oracle arguably the most complete built-in temporal feature set of any incumbent [B]. **Persistora has no feature advantage over Oracle on temporal versioning.** Any advantage is cost, license and openness.
- **MCP:** the `oracle/mcp` repository exists (UPL-1.0) [V]. The SQLcl-based MCP server is [U].
- **Limitations:** cost and licensing complexity [B]; the HNSW memory requirement [V]; RAC nondeterminism of ANN results [V].

### 2.3 MySQL 9.x and HeatWave

- The `VECTOR` type has existed since MySQL 9.0 [V]. Per the reference manual, `DISTANCE()` is available **only** in MySQL HeatWave on OCI and MySQL AI, not in Community or Commercial [V].
- User-filed bug reports against 9.7 say Community VECTOR columns are excluded from all index types [V, but user-filed; treat as snapshot]. An Oracle MySQL blog discusses vector indexes in Community as forward-looking work [V].
- HeatWave GenAI auto-creates HNSW indexes on frequently queried VECTOR columns as of 9.5.0 [V].
- **License:** Community GPLv2 [B]. HeatWave is a proprietary cloud service.
- **Takeaway:** MySQL Community is **not** a viable vector-memory substrate today. HeatWave is, but only as an Oracle cloud service.

### 2.4 MongoDB (Atlas Vector Search; Community 8.2+)

- **Architecture:** search and vector search run in a separate process, `mongot`. `mongod` routes `$search` and `$vectorSearch` to it over gRPC [V]. Search and Vector Search for **Community Edition** went from public preview (2025-09-17) to GA, and require 8.2+ [V].
- **Filtering:** fields used in `$vectorSearch` pre-filters must be declared as `filter` type in the vector index [V]. Docs warn that filtered queries are typically slower [V]. Self-managed release notes list automatic fallback from approximate to exact search for low-recall cases [V]. That is a direct, shipped answer to the filtered-recall problem.
- **License:** the server is under **SSPL v1** (`LICENSE-Community.txt`) [V], and `mongot` is under SSPL [V]. SSPL is not OSI-approved [B], and its service-provider clause matters to anyone offering MongoDB as a service.
- **MCP:** official `mongodb-mcp-server` (Apache-2.0) [V].
- **Limitations:** `mongot` is a second process to operate and its index is eventually consistent with `mongod` [B][U]. The vector index must declare its filter fields up front [V].

### 2.5 Redis and Valkey

- **Licensing history:** Redis ≤7.2 was BSD-3. In 2024 Redis moved to dual RSALv2/SSPLv1, and Redis 8 (GA 2025-05-01) added **AGPLv3** as a third option [V]. Valkey forked at the 7.2 BSD code under the Linux Foundation [B] and remains **BSD-3-Clause**, as does `valkey-search` [V]. Latest releases: Redis 8.12.0 (2026-11-22), Valkey 9.2.1 (2026-11-26) [V].
- **Redis 8:** Redis Stack modules (Query Engine, JSON, time series, probabilistic) are merged into Redis Open Source. The new **vector set** type (by antirez) shipped as beta [V].
- **Valkey:** 9.0 GA in October 2025 [V]. Valkey Search 1.2 (with 9.1, May 2026) offers full-text, numeric and tag filtering plus vector search. ElastiCache 9.0 exposes hybrid text + vector queries [V].
- **Consistency:** asynchronous replication, and persistence is configurable (RDB/AOF) [B]. An acknowledged write can be lost on failover [B]. That is a weak fit for an *authoritative* memory-of-record, but fine as a cache or short-term memory.
- **Cost model:** RAM-bound [B].
- **MCP:** `redis/mcp-redis` (MIT) [V].

### 2.6 Amazon DynamoDB

- No native vector index [V: none found in AWS docs; the official path is zero-ETL to OpenSearch].
- The zero-ETL integration uses a PITR export to S3 for the initial snapshot, then DynamoDB Streams for ongoing changes to OpenSearch, plus an optional Bedrock embedding connector [V]. This creates **two systems and a replication lag window** between the record of truth and the searchable copy [V-architecture; lag magnitude unmeasured].
- **S3 Vectors** went GA on 2025-12-02, with filterable and non-filterable metadata (documented limits: up to 40 KB of metadata and 50 keys per vector) and later metadata pre-filtering [V; some cached doc pages still say preview].
- **License/cost:** proprietary; capacity-based pricing plus a separate search service.
- **MCP:** `awslabs/mcp` monorepo (Apache-2.0) [V]. DynamoDB-specific coverage is [U].

### 2.7 Apache Cassandra 5.0

- Cassandra 5.0 (GA September 2024) adds Storage-Attached Indexes and a vector type with an ANN index. The docs say SAI uses **JVector**, an HNSW-family algorithm using Panama SIMD [V]. The CQL operator is `ANN OF`, with cosine, dot product and Euclidean metrics [V].
- **Consistency:** tunable per query, leaderless, LSM storage [B].
- **License:** Apache-2.0 [V].
- **MCP:** `datastax/astra-db-mcp` targets the managed Astra DB [V].
- **Limitations:** ANN combined with other predicates and paging has restrictions [U, details not re-checked]. Read-before-write patterns such as versioning are expensive in Cassandra's data model [B].

### 2.8 Snowflake

- The `VECTOR(INT|FLOAT, dim)` type allows up to 4,096 dimensions. It cannot be a clustering key and is unsupported in VARIANT, Iceberg tables, the search optimization service and Snowpipe [V]. The type docs describe **no vector index**: similarity functions run as scans [V].
- **Cortex Search** is the managed hybrid retrieval service [V].
- A **Snowflake-managed MCP server** entered preview on 2025-10-02. It can expose Cortex Search services and Cortex Analyst over semantic views [V]. The earlier `Snowflake-Labs/mcp` repo is archived [V].
- Time Travel gives system-time history over a retention window [B]. It is not bitemporal and not unlimited.
- **Cost:** credits [B]. Snowflake is an analytical platform, not a low-latency per-turn memory store.

### 2.9 Databricks (AI Search, Lakebase / Neon)

- **AI Search (formerly Mosaic AI Vector Search):** Delta Sync indexes track a Delta table, with filters on any column, hybrid keyword + vector search and reranking [V]. Storage-optimized endpoints support only triggered sync. Sources disagree on whether a sync is a full or partial rebuild [V-conflict].
- **Neon acquisition:** announced May 2025 at a reported ~$1B [V, trade press]. **Lakebase** (Neon-based managed Postgres) launched in preview June 2025. GA dates: AWS 2026-01-22, Azure 2026-03-03, GCP October/November 2026 (dates conflict) [V]. It includes autoscaling, scale-to-zero, branching and pgvector [V]. Databricks also acquired Mooncake Labs [V].
- **Managed MCP servers** for AI Search, Genie and Unity Catalog functions are marked Beta or Public Preview depending on the doc page. **Unity Catalog permissions are enforced** for agent access [V]. This is an incumbent answer to per-agent data-layer authorization *inside Databricks*.
- **License:** proprietary platform.

### 2.10 CockroachDB

- **License:** Core was retired on 2024-11-18 with v24.3. A single Enterprise license is free for individuals and companies under $10M annual revenue, with mandatory telemetry on the free tier [V]. The repository LICENSE is the "CockroachDB Software License", a proprietary source-available license [V].
- **Vector indexing:** the C-SPANN algorithm (hierarchical k-means, SPANN/SPFresh/ScaNN ideas) has been in preview since 25.2 (June 2025), gated by a cluster setting [V]. **Prefix columns** (e.g. `tenant_id`) pre-partition the index, but the index is used only if every prefix column is equality-constrained [V]. That is a clean design for tenant-scoped ANN. GA status in 25.4+ is [U].
- `AS OF SYSTEM TIME` gives historical reads within the GC window [B]. That is system time only, not bitemporal.
- **MCP:** `cockroachdb-mcp-server` (Apache-2.0) [V].

### 2.11 TiDB

- HNSW vector index, which **requires a TiFlash (columnar) replica**. It cannot be composite or a primary key, and is not supported on TiFlash with encryption at rest [V]. Self-managed requires v8.4+ (8.5+ recommended) [V]. Maturity labels conflict across docs (experimental, beta, preview) [V-conflict], so GA is [U].
- **License:** Apache-2.0 [V].
- **AI SDK:** `pytidb` [V].

### 2.12 ClickHouse

- Vector similarity indexes require 25.8+. The only method is HNSW (defaults M = 32, ef_construction = 128), with quantization options f64…b1 and bf16 as default [V]. GA wording comes from a vendor blog (Aiven), not ClickHouse release notes [V-third-party].
- **License:** Apache-2.0 [V].
- **MCP:** `mcp-clickhouse` (Apache-2.0) [V].
- **Fit:** excellent for analytics over agent telemetry and audit logs. ClickHouse is a plausible *complement* to Persistora's audit log, not a memory-of-record [B].

### 2.13 SurrealDB

- **License:** the repository LICENSE is **Business Source License 1.1**. The Additional Use Grant forbids use "as a Database Service", the Change Date is 2030-01-01 and the Change License is Apache-2.0 [V]. Note: the LICENSE names "SurrealDB 3.0" as the Licensed Work while the latest release is v4.0.1 (2026-11-09) [V]. Whether 4.x carries a different change date is [U].
- **Vectors:** HNSW, with DiskANN added in 3.1 [V].
- **MCP:** a first-party MCP server ships in 3.1 (`surreal mcp`, stdio or HTTP `/mcp`) [V].
- **Positioning:** 3.0 was explicitly marketed as "the future of AI agent memory" [V]. It is the closest *positioning* competitor among databases: multi-model, graph + vector + documents in one engine.
- **Limitation:** BSL is not open source. The Database Service restriction blocks some hosted use cases.

### 2.14 DuckDB + vss

- HNSW indexes work on in-memory databases by default. Persistence needs an experimental flag, because **WAL recovery is not implemented for custom indexes** and a crash can corrupt the index or lose data. Each checkpoint reserializes the whole index. The docs say not to use it in production [V].
- **License:** MIT [V].
- **Fit:** prototyping and local analytics only.

### 2.15 Qdrant

- Rust, Apache-2.0, latest v1.20.3 (2026-12-01) [V].
- **Filterable HNSW:** adds extra graph edges between points sharing a value of an indexed payload field. Payload indexes must exist before the graph is built, or the HNSW index must be rebuilt [V]. Multitenancy uses an `is_tenant` keyword index (1.11+) to co-locate tenant data; `m: 0` with `payload_m > 0` builds per-tenant graphs only [V].
- **This is the strongest incumbent answer to filtered recall under tenant filters.** Persistora on pgvector **cannot** replicate filter-aware graph edges in v0.1. It can only partition.
- **MCP:** `mcp-server-qdrant` (Apache-2.0) [V].
- **Limitations for memory-of-record:** no SQL, no multi-record transactions, no built-in bitemporal history [B]. Auth is admin / read-only API keys plus JWT RBAC per collection (`r`/`rw`); TLS and audit logging are opt-in; an official Helm chart exists [V, §9.2].

### 2.16 Pinecone

- Proprietary serverless. Reads are metered in read units that **scale with namespace size** (the docs' example: a 10 GB namespace costs 10 RU per query), plus storage and write units [V]. Namespaces per index range from 100 (Starter) to 1,000,000 (Enterprise) [V]. Dedicated read nodes arrived in December 2025 [V].
- **Consequence:** per-tenant namespaces are the cost-efficient pattern, and cost grows with tenant size [V-docs].
- **MCP:** `pinecone-mcp` (Apache-2.0) [V].
- **Limitations:** closed source, so no self-hosting [B].

### 2.17 Milvus

- Apache-2.0, latest v3.0.7 (2026-11-30) [V].
- **2.6 (June 2025):** streaming node, Woodpecker WAL (no Kafka/Pulsar dependency), BM25 improvements, up to 100K collections per cluster [V].
- **3.0 (July 2026):** "lake-native" Storage V3 on object storage (opt-in, can block rollback), external collections over Lance, Iceberg, Parquet and Vortex, snapshots, and online schema change [V].
- Consistency levels are tunable [B].
- **MCP:** `mcp-server-milvus` (Apache-2.0) [V].
- **Fit:** large-scale vector workloads. Operationally heavy for a single-tenant agent [B].

### 2.18 Neon and serverless Postgres

- Neon's architecture is Postgres compute, safekeepers (a Paxos-replicated WAL service) and a pageserver. Copy-on-write branching falls out of the storage design [V]. License Apache-2.0 [V].
- Owned by Databricks since 2025. The free plan was retained, and compute prices dropped after the acquisition [V]. Free-plan storage changes in 2026 come from third-party trackers [U].
- **MCP:** `mcp-server-neon` (MIT) [V].
- Other serverless or tenant-oriented Postgres options (Supabase, Aurora Serverless v2, Nile, Xata) were not researched in depth [U].
- **Implication:** Persistora can run *on* Neon or Lakebase. Serverless Postgres is a deployment target, not a competitor, unless those vendors ship an agent-memory API themselves.

### 2.19 Mem0

- Apache-2.0 [V]. The 2025 pipeline had an LLM pick ADD/UPDATE/DELETE/NOOP [V-third-party]. **Superseded in 2026:** the current algorithm is single-pass, ADD-only, and old and new facts coexist; the hosted Platform adds a "Supersede" feature whose detection method is undocumented [V]. See §8.1. Storage is a vector store, an optional graph store and a **SQLite history log** of ADD/UPDATE/DELETE events, which the official API exposes as memory history [V].
- An independent review reports that the vector and graph stores are loosely coupled projections with no shared key, so the graph can drift on update or delete [V-third-party; not reproduced]. A GitHub issue reports `historyDbPath` being ignored in the Node SDK [V-issue].
- Publishes self-reported LoCoMo and LongMemEval scores [VC]. A reproduction write-up reports gaps [V-third-party]. No numbers are repeated here.
- **MCP:** OpenMemory MCP [V].
- **What Mem0 does that Persistora may not:** LLM-based memory extraction, and fuzzy merging of paraphrased duplicates on the Platform (§8.7). If Persistora only *stores and retrieves*, it is not comparable on extraction-quality benchmarks.

### 2.20 Zep and Graphiti

- **Zep Community Edition is discontinued** (announced 2025-04-02): no further updates, code moved to `legacy/`, users pointed to Zep Cloud or Graphiti [V]. Zep Cloud is proprietary [V]. Its governance features (RBAC, ABAC, audit logs) are in §9.2.
- Graphiti (Apache-2.0) is a **temporal knowledge graph**. Edges carry `valid_at`/`invalid_at` (event time) and `created_at`/`expired_at` (system time), i.e. **bi-temporal** [V]. On contradiction, the older edge is invalidated rather than deleted [V-third-party].
- Caveats: event-time values are **extracted by an LLM** [V], and point-in-time ("as of T") queries are not packaged; callers supply filters [V-third-party]. Backends are Neo4j and FalkorDB; Kuzu is deprecated [V]. An MCP server is released [V].
- **This is the most direct incumbent for "bitemporal agent memory".** Persistora's claim must be framed against Graphiti specifically, not against plain vector DBs.

### 2.21 Letta (formerly MemGPT)

- Apache-2.0 [V]. Memory blocks (always in context) plus archival memory (searchable, tool-accessed) [V].
- Self-hosted Letta uses **Postgres + pgvector**, Letta Cloud uses Turbopuffer and Letta Desktop uses SQLite [V].
- Active development has moved to `letta-ai/letta-code` (Apache-2.0); the `letta-ai/letta` README says so [V].
- **Relationship:** Letta is an agent runtime that *consumes* a memory store. Persistora could be a backend for Letta-like runtimes rather than a replacement.

### 2.22 LangGraph store and LangMem

- MIT [V]. `BaseStore` with `PostgresStore`/`InMemoryStore` supports semantic search when given an index config, organizes memories under hierarchical `namespace` tuples, and accepts a `filter` dict [V]. LangMem adds agent tools (`create_manage_memory_tool`, `create_search_memory_tool`) on top [V].
- Namespaces are **organizational, not an authorization boundary**: the application decides which namespace an agent may touch [B; analysis, not a doc statement].
- Version history and as-of queries are not provided [U; not found in docs].
- **Important honesty point:** "LangGraph + one Postgres" is already a **single-database** agent memory stack. Persistora does not reduce system count relative to it. It adds a service.

### 2.23 Other notable 2025–2026 systems

| System | What it is | Relevance | Evidence |
|---|---|---|---|
| AWS Bedrock AgentCore Memory | Managed short- and long-term memory with extraction strategies (summary, semantic, preferences, self-managed); AgentCore GA 2025-10-13 alongside AgentCore Identity | Managed incumbent bundling memory with agent identity | [V] |
| Vertex AI Agent Engine Memory Bank | Managed memory; **scope** dict (e.g. `user_id`, `session_id`) is the isolation unit; consolidation is scope-bound | Managed incumbent for scoped memory | [V] |
| XTDB v2 | Bitemporal SQL database (SQL:2011 temporal semantics) over Postgres wire protocol; MPL-2.0; stable since June 2025 | **Incumbent for bitemporality itself**; no vector/agent features | [V] |
| Cognee | Graph + vector memory/knowledge engine; Apache-2.0 | Memory-layer competitor | [V license]; capability claims [VC] |
| Supermemory | Memory API; MIT | Memory-layer competitor | [V license]; features [U] |
| MemOS | "Memory OS" for LLMs; Apache-2.0 | Research-oriented competitor | [V license]; features [U] |
| Microsoft Entra Agent ID | Agent identities in the IAM layer; MCP servers as OAuth protected resources (RFC 9728 metadata, RFC 8707 resource indicators) | Agent identity is being solved **above** the database | [V] for MCP + Entra docs; Agent ID details [U] |

---

## 3. Cross-cutting observations

1. **Vector search is commoditized.** Every system above except MySQL Community and DynamoDB has native ANN, and DynamoDB has two adjacent AWS paths. Adding vectors is not differentiation.
2. **Filtered ANN is the real technical battleground.** Each vendor answers it differently: Qdrant filter-aware graph edges, CockroachDB prefix columns, Oracle partition-local indexes, MongoDB pre-filter with exact fallback, pgvector iterative scans, Pinecone namespaces. Research (ACORN; the SIGMOD 2026 PostgreSQL study) shows no universal winner [V].
3. **Temporal memory is split across categories.** Databases offer system-time history (Snowflake Time Travel, CockroachDB `AS OF SYSTEM TIME`, Oracle Flashback [B]), application time (PostgreSQL 18 [V]) or full bitemporality (XTDB [V]). Memory layers offer an event log (Mem0 [V]) or LLM-populated bi-temporal edges (Graphiti [V]). We found **no** system that combines (a) bitemporal records, (b) hybrid retrieval and (c) **replayable retrieval results** in one documented API [U: absence of evidence, not evidence of absence].
4. **Authorization moved up the stack.** Databricks enforces Unity Catalog permissions on MCP calls [V]. Vertex Memory Bank isolates by scope [V]. AgentCore and Entra provide agent identities [V]. A database-layer identity model competes with, and must interoperate with, these.
5. **The licensing landscape favors permissive licenses.** Redis (RSAL/SSPL/AGPL), MongoDB (SSPL), CockroachDB (proprietary) and SurrealDB (BSL) all carry use restrictions [V]. Apache-2.0 is a real but **modest** differentiator: Qdrant, Milvus, Cassandra, TiDB, ClickHouse, Mem0, Graphiti and Letta are already Apache-2.0, and PostgreSQL/pgvector is permissive [V].
6. **MCP is table stakes.** Nearly every vendor now has an official or first-party MCP server [V]. MCP support is not a differentiator. MCP *security* (least privilege, injection resistance, audit) might be.

---

## 4. Measurable problems Persistora can target

Ground rules for this section:

- Each problem is stated as a **falsifiable hypothesis**, with a metric, a measurement method and an explicit **kill criterion**.
- "Persistora combines X, Y and Z" is **not** an advantage by itself. A combination counts only if it moves one of these metrics against the strongest realistic alternative, which is often "Postgres + pgvector + 200 lines of app code", not a strawman.
- Baselines must be configured per their own docs (pgvector iterative scans on, partitioning where recommended, Qdrant `is_tenant`, etc.).
- No results exist yet. Every number in a future report must come from `benchmarks/` with a reproducible harness.

### P1. Filtered-vector recall under tenant and agent filters

- **Hypothesis:** with tenant and agent filters at realistic skew (many small tenants, a few large ones), Persistora returns the true top-*k* more often than default pgvector, at bounded latency cost. It does this by choosing per query between the HNSW iterative scan, a per-tenant partition or partial index, and exact scan (based on estimated selectivity), and by *verifying* it returned *k* results.
- **Metrics:**
  - recall@k against brute-force exact ground truth, bucketed by filter selectivity (e.g. <0.1%, 0.1–1%, 1–10%, >10%);
  - **short-result rate**: the fraction of queries returning fewer than *k* rows when at least *k* matching rows exist;
  - p50/p95/p99 latency;
  - rows or tuples visited per query (from `EXPLAIN (ANALYZE, BUFFERS)`).
- **Method:** a synthetic multi-tenant corpus (Zipfian tenant sizes; open embedding datasets) plus a correlated-filter variant (filter correlated or anti-correlated with query vectors, per ACORN). Baselines:
  - (a) pgvector defaults;
  - (b) pgvector `relaxed_order` iterative scans;
  - (c) pgvector with list partitioning by tenant;
  - (d) Qdrant with `is_tenant` and `payload_m`;
  - (e) MongoDB `$vectorSearch` with pre-filter;
  - (f) CockroachDB prefix-column vector index (if feasible).
- **Kill criterion:** if Persistora does not beat baseline (c) on short-result rate or recall at equal p95 latency, drop the claim. The finding then becomes "we apply the pgvector README correctly by default", which is ergonomics, not a technical advantage.
- **Honest assessment:** Qdrant's filter-aware graph and CockroachDB's prefix columns address this at the index level. Persistora on pgvector **cannot** match a filter-aware index structurally in v0.1. The plausible win is *guaranteed completeness via exact fallback for small tenants*. For small tenants, exact search is cheap; it gets expensive only for large tenants.

### P2. Bitemporal correctness of agent memories ("what did agent A believe at T, as known at T′")

- **Hypothesis:** Persistora answers as-of queries on both valid time and transaction time correctly and consistently with retrieval, at acceptable storage and latency overhead. Incumbent memory layers either do not provide this (Mem0's event log, LangGraph store) or populate valid time via LLM extraction without a packaged as-of query (Graphiti).
- **Metrics:**
  - **as-of correctness rate**: the fraction of scripted as-of queries whose result set exactly equals ground truth;
  - **retroactive-correction correctness**: insert a fact with a past valid time and confirm that queries "as known before the correction" do not see it;
  - storage amplification (bytes per logical memory after N revisions);
  - as-of query p95 latency against current-state queries.
- **Method:** a deterministic workload generator emitting facts, contradictions, retroactive corrections and deletions with known ground truth, run against:
  - (a) Persistora;
  - (b) Graphiti (Neo4j);
  - (c) Mem0 history API;
  - (d) a hand-written Postgres bitemporal schema (two `tstzrange` columns plus a `WITHOUT OVERLAPS` key on PostgreSQL 18);
  - (e) XTDB v2 (non-vector part only).

  Valid times are supplied explicitly, not LLM-extracted, to isolate storage semantics from extraction quality.
- **Kill criterion:** if baseline (d) reaches the same correctness with comparable effort, the advantage is packaging and API ergonomics only. Say exactly that.
- **Honest assessment:** bitemporal modeling is a solved problem (XTDB, Oracle, SQL:2011). The *gap* is only that agent-memory products do not expose it rigorously. Graphiti is close, and it is open source.

### P3. Deterministic retrieval replay and explainability

- **Hypothesis:** for any past retrieval, Persistora can (i) reproduce the exact ranked result set as of the original transaction time and (ii) explain each result's rank from logged component scores. Incumbents generally do not log retrieval results or per-component scores, and ANN results can be nondeterministic across instances (Oracle documents per-RAC-instance HNSW graphs) or across index rebuilds.
- **Metrics:**
  - **replay fidelity**: the fraction of logged retrievals whose replayed top-*k* is rank-identical; also report Jaccard@k and Kendall τ for the rest;
  - **explanation completeness**: the fraction of returned items whose final score can be recomputed exactly from logged keyword score, vector distance, filter decision, fusion weights and index parameters;
  - cost of replay mode: latency and storage overhead of logging plus exact-search replay.
- **Method:**
  - log N retrievals under concurrent writes;
  - later, replay them against the bitemporal snapshot in (a) ANN mode and (b) exact mode;
  - recompute scores offline.

  Compare with the same workload on pgvector directly. There, replay fidelity is bounded by the absence of history.
- **Kill criterion:** if replay fidelity needs exact search and its cost is impractical (to be defined before measuring, e.g. more than 10× p95 for the median tenant), downgrade the claim to "explainable but not replayable".
- **Honest assessment:** this is the gap with the least incumbent coverage that we found [U: absence of evidence]. It is also the most likely to be a niche, compliance-driven need rather than mass demand. Validate demand before investing.

### P4. Per-agent authorization and audit at the data layer

- **Hypothesis:** an agent holding a Persistora credential cannot read or write another tenant's or agent's memories through any exposed path (REST, MCP tools, query parameters, filter injection, prompt-injected tool calls). Every read and write yields an attributable audit record that includes the *IDs of memories returned*, not just the query text.
- **Metrics:**
  - **leak count**: successful unauthorized reads or writes in an adversarial test suite (target 0; any non-zero result is a release blocker);
  - **audit completeness**: the fraction of operations with a record carrying agent ID, tenant, tool or endpoint, parameters hash, returned memory IDs and decision;
  - **tamper evidence**: whether audit records can be modified undetected by a DB superuser (expected yes unless the records are hash-chained or shipped off-host; measure and disclose);
  - authz plus audit latency overhead at p95.
- **Method:**
  - an adversarial suite modeled on known MCP failures (e.g. the stacked-query bypass of the archived Postgres MCP server), IDOR on memory IDs, cross-tenant filter tampering and rate-limit evasion;
  - the same suite against a reference "Postgres + RLS + pgaudit + LangGraph store" deployment built per docs, and against Mem0 OSS plus its MCP server.
- **Kill criterion:** if the RLS + pgaudit reference reaches zero leaks and equivalent audit completeness with comparable setup effort (measured as config lines and steps), the advantage is secure defaults only. Say exactly that.
- **Honest assessment:** Postgres RLS and pgaudit are mature [B]. Databricks enforces Unity Catalog permissions on MCP [V]. Vertex scopes and AgentCore Identity exist [V]. Persistora's realistic edge is **secure-by-default packaging plus result-level audit**, not a new security primitive. Persistora must also *integrate with* external agent identities (OAuth / MCP authorization, Entra Agent ID, AgentCore Identity) rather than invent a silo.

### P5. Cross-store consistency of a memory write

- **Hypothesis:** because vector, keyword index, metadata, version history and audit record are written in **one PostgreSQL transaction**, Persistora never shows divergence between them after crashes. Multi-store memory layers can: Mem0's vector, graph and SQLite stores; DynamoDB to OpenSearch via Streams; MongoDB `mongod` to `mongot`.
- **Metrics:**
  - **divergence count** after fault injection: memories present in one representation but not another, or a version without its audit record;
  - **read-your-write staleness**: the time from write acknowledgement until the memory is retrievable by vector search.
- **Method:** a Jepsen-style harness (kill -9, network partition between service and stores, disk-full) under a concurrent write/read workload; a post-recovery consistency checker; the same harness against Mem0 OSS (vector + graph + history) and a DynamoDB + OpenSearch zero-ETL setup.
- **Kill criterion:** none for the Postgres-transactional property itself, which holds by construction. The claim is only meaningful relative to multi-store alternatives. It is **not** an advantage over LangGraph `PostgresStore` or Letta-on-Postgres, which also keep data in one Postgres [B; their transactional boundaries are unverified].
- **Honest assessment:** this is a real but **inherited** property. Credit belongs to PostgreSQL. Claim it only as "single transactional store", never as Persistora innovation.

### P6. Number of systems in a self-hosted agent-memory stack

- **Hypothesis:** for a fixed requirement list, Persistora needs fewer separately operated stateful components than the common alternatives. The list: hybrid retrieval, metadata filters, bitemporal history, per-agent authz, result-level audit, rate limits, MCP, REST.
- **Metrics:** stateful components to deploy and back up; network hops per retrieval; distinct consistency or staleness windows; glue code and config lines; number of distinct license regimes.
- **Method:** build each stack from documentation only, in a clean environment, and count. Candidates:
  - (a) Persistora + Postgres;
  - (b) LangGraph store + Postgres + custom authz/audit;
  - (c) Mem0 OSS + Qdrant + Neo4j;
  - (d) Graphiti + Neo4j + custom authz;
  - (e) DynamoDB + OpenSearch + Lambda.

  Publish the build scripts.
- **Kill criterion:** if (b) meets the list with comparable component count and less than X lines of glue (set X before measuring), there is no structural advantage.
- **Honest assessment:** Persistora v0.1 is **two** components (service + Postgres). That beats multi-store stacks (c), (d) and (e), but **ties or loses** against (b), which is one database plus library code in the app. This metric is where "combining features" most easily turns into marketing. Report it only with the full requirement list attached.

---

## 5. Where Persistora has **no** advantage (and should not claim one)

| Area | Who is better today | Why |
|---|---|---|
| Raw ANN throughput / latency at scale | Qdrant, Milvus, Pinecone, specialized engines | Purpose-built indexes, quantization, filter-aware graphs. Persistora inherits pgvector [V/B]. |
| Filter-aware ANN index structure | Qdrant (filterable HNSW), CockroachDB (prefix columns) | pgvector post-filters [V]. Persistora can only partition, verify and fall back. |
| Horizontal scale, HA, multi-region | CockroachDB, TiDB, Cassandra, Milvus, Atlas, Spanner-class systems | v0.1 is single-node. HA = Postgres replication operated by the user. Raft is roadmap only. |
| Bitemporality as a database feature | XTDB, Oracle (Flashback + Temporal Validity) | They are databases built around it. Persistora implements it in a service schema. |
| Managed / serverless operations | Neon, Lakebase, Pinecone, Atlas, AgentCore, Vertex | No managed offering exists. |
| Memory *extraction* quality (LoCoMo, LongMemEval-style) | Mem0, Zep, AgentCore, Memory Bank, Cognee | They run LLM extraction and consolidation. If Persistora only stores and retrieves, it is not comparable. Do not cite their scores against ours. |
| Analytics over memory / telemetry | ClickHouse, Snowflake, Databricks, DuckDB | DataFusion is roadmap. |
| Ecosystem, integrations, trust | Postgres, MongoDB, Redis, LangChain, Mem0 | Years of production use. Persistora has none. |
| MCP availability | Nearly everyone | Table stakes [V]. |
| Agent identity (IdP) | Entra Agent ID, AgentCore Identity, OAuth providers | Identity belongs in IAM. Persistora should consume it, not compete. |
| Licensing | Apache-2.0 peers (Qdrant, Milvus, Mem0, Graphiti, Letta) and PostgreSQL itself | Apache-2.0 only beats the restricted licenses (SSPL, RSAL, BSL, CockroachDB, proprietary). |
| "Written in Rust" | n/a | Not a user-facing advantage. The planned Rust engine is a durability risk until proven. |

---

## 6. Strategic risks surfaced by this research

1. **Graphiti** is open source, bi-temporal and has an MCP server. If it gains packaged as-of queries and authz, P2 shrinks to a benchmark-only claim.
2. **Managed cloud memory** (AgentCore Memory with Identity; Vertex Memory Bank with scopes; Databricks with Unity Catalog-governed MCP) bundles memory, identity and governance for customers already on those clouds.
3. **"Just use Postgres"**: Letta and LangGraph already store memory in Postgres + pgvector. Persistora must show measured wins (P1, P3, P4) over a well-configured version of that, not over naive usage.
4. **Substrate coupling:** the pgvector filtering limitations [V] are Persistora's limitations until the storage engine changes. A future Rust engine would discard Postgres's durability track record.
5. **AGPL for BM25:** bundling ParadeDB `pg_search` (AGPL-3.0) for BM25-grade keyword ranking would complicate the Apache-2.0 story [V license]. Built-in Postgres full-text search is the conservative choice, with a ranking-quality cost to measure.

---

## 7. Claims that could not be verified (consolidated)

- MongoDB `mongot` index consistency lag relative to `mongod`.
- Redis vector sets status after 8.0 (beta at launch; current status unchecked).
- Valkey official MCP server (none found).
- DynamoDB-specific MCP server inside `awslabs/mcp`.
- Cassandra 5.0 restrictions on combining ANN with other predicates and paging.
- Oracle SQLcl MCP server.
- CockroachDB vector index GA version (preview in 25.2 confirmed; later status not confirmed).
- TiDB vector search GA status (docs labels conflict).
- ClickHouse filtering strategy with vector indexes; GA wording comes only from a vendor blog.
- SurrealDB licensing for 4.x (LICENSE names 3.0 as the Licensed Work).
- Pinecone write consistency semantics; current 2026 prices (deliberately not quoted).
- Databricks storage-optimized sync semantics (full vs partial rebuild: sources conflict); Lakebase GCP GA date (sources conflict).
- Neon free-plan storage changes in 2026 (third-party trackers only).
- Mem0 vector/graph drift (third-party review, not reproduced); Mem0 and other vendors' benchmark scores (vendor claims; reproduction gaps reported).
- Graphiti contradiction handling and lack of packaged as-of queries (third-party review).
- Letta MCP client support; LangGraph store version history (not found); LangGraph `PostgresStore` transactional boundaries.
- Supermemory and MemOS capability details (licenses verified only).
- Microsoft Entra Agent ID specifics beyond MCP/OAuth integration docs.
- Absence claims ("no system combines bitemporal + hybrid retrieval + replay"): absence of evidence only.
- All items labeled [B] are background knowledge not re-checked on 2026-12-02.

---

## 8. v0.3 memory intelligence: conflicts, supersession, relationships, context (2026-12-02)

Scope: how competitors handle the four v0.3 features ([MEMORY_INTELLIGENCE.md](MEMORY_INTELLIGENCE.md),
[MEMORY_GRAPH.md](MEMORY_GRAPH.md), [CONTEXT_ENGINE.md](CONTEXT_ENGINE.md)).
Web research on 2026-12-02, using the labels of §0.1 (`[V]` official source checked that day,
`[V-third-party]`, `[U]` unverified or inferred from absence). No competitor was run.
**Nothing in §8.8 has been measured.** These are hypotheses with kill criteria, under
AGENTS.md invariant 11. Quotes are shorter than 15 words. Absence claims are `[U]`; re-check
vendor changelogs before any public positioning.

### 8.0 Headline findings (read first)

1. **Mem0 changed direction in 2026.** The LLM-driven ADD/UPDATE/DELETE/NOOP reconciliation from the 2025 Mem0 paper is no longer the `add()` path.
   - The April 2026 algorithm is "Single-pass ADD-only (one LLM call, no UPDATE/DELETE)". Old and new facts coexist.
   - On the hosted Platform, a feature called **Dream / Supersede** marks contradicted facts as superseded and links them to the replacement. The docs do not say how a contradiction is detected.
   - Positioning against "Mem0 uses an LLM to UPDATE/DELETE" is **out of date**. Use the 2026 behaviour.
2. **Graphiti/Zep is the closest analogue to Persistora supersession.**
   - It is bi-temporal (`valid_at`/`invalid_at` plus `created_at`/`expired_at`).
   - Old facts are invalidated, not deleted.
   - **An LLM decides *whether* two facts contradict.** Deterministic code then sets the dates.
3. **None of the five competitors exposes a token-budget context compiler that reports omissions.** Zep's Context Block limits are item counts (`limit=N`, max 1000), not tokens.
4. **Namespaces are not auth boundaries by default** in Mem0 (entity ids), Graphiti (`group_id`) or the LangGraph Store. Each vendor's docs say, or imply, that the application must authorize them.
5. **Letta changed its architecture.**
   - The V1 API server is on an `archive` branch.
   - Memory now lives in "MemFS", a git-backed memory filesystem, so history comes from git.
   - Legacy memory blocks are character-limited and last-write-wins.

---

### 8.1 Mem0 (open source `mem0ai` and Mem0 Platform)

Current PyPI version is `mem0ai` **2.2.1**, released Sep 25, 2026 [V] https://pypi.org/project/mem0ai/

"v3" in the docs is the **API/algorithm generation**, not the package major version.

#### 8.1.1 How it decides ADD / UPDATE / DELETE / NOOP

| Claim | Label | Source |
|---|---|---|
| The 2025 design sent existing memories plus new facts to an LLM. The LLM returned ADD, UPDATE, DELETE or NOOP. | [V] (paper) | https://arxiv.org/abs/2504.19413 (Mem0 paper, Apr 2025). The ar5iv rendering appeared in search, but the full text was not re-read today, so treat the paper detail as [V-third-party]. |
| Current algorithm (README, "April 2026"): "Single-pass ADD-only extraction", "one LLM call, no UPDATE/DELETE". Also "Memories accumulate; nothing is overwritten." | [V] | https://github.com/mem0ai/mem0 |
| OSS v2 to v3 migration: the second LLM "decide actions" call was removed. `add()` returns only ADD events. On conflict, "the new fact is stored alongside the old one", and retrieval ranking is expected to surface current information. | [V] | https://docs.mem0.ai/migration/oss-v2-to-v3 |
| Platform v3: "nothing is overwritten or deleted". Add is **asynchronous**: it returns `event_id` with status `PENDING`, which you poll. | [V] | https://docs.mem0.ai/migration/platform-v2-to-v3 |
| Blog post (header date Apr 16, 2026; updated Sep 28, 2026): one LLM call for extraction. Three-signal retrieval: semantic, keyword and entity. No explicit retrieval-time contradiction resolution. "Temporal reasoning" is listed as a weak area. | [V] | https://mem0.ai/blog/mem0-the-token-efficient-memory-algorithm |
| UPDATE and DELETE still exist as **explicit API calls**. Update "overwrites the stored value and adjusts indexes". Immutable memories cannot be updated. | [V] | https://docs.mem0.ai/core-concepts/memory-operations/update |

#### 8.1.2 History of superseded facts and conflict detection

| Claim | Label | Source |
|---|---|---|
| The history endpoint returns per-memory entries with `event` (ADD/UPDATE/DELETE), `old_memory`, `new_memory`, `input` and timestamps. | [V] | https://docs.mem0.ai/api-reference/memory/history-memory |
| In OSS, history is stored in SQLite (Python SDK). | [V-third-party] | https://zby.github.io/commonplace/sources/mem0-memory-layer ; https://pypi.org/project/mem0-history-db-patch/ |
| **Platform "Dream" / Supersede** marks an older fact as outdated when "a newer one contradicts it". Superseded memories are "badged as superseded" and linked to the replacement. They are **returned by default**; `latest_only=true` excludes them. The docs say "Every change is recorded and reviewable". Supersede is always on (Free to Enterprise). Merge folds duplicates. Synthesis is opt-in on Pro and above. | [V] | https://docs.mem0.ai/platform/features/dream |
| **How Dream detects a contradiction (LLM, similarity or rules) is not documented.** No launch date is given. | [U] | same page |
| No standalone "check for conflicts" API was found, meaning a call that tests a candidate fact before writing it. | [U] | docs index https://docs.mem0.ai/llms.txt |
| In OSS v3, no supersession mechanism is documented. Old and new facts coexist. | [V] | https://docs.mem0.ai/migration/oss-v2-to-v3 |

#### 8.1.3 Graph memory (relations)

| Claim | Label | Source |
|---|---|---|
| Graph memory was **removed from OSS** in v3 and is now Platform-only. OSS graph-store config is ignored. | [V] | https://docs.mem0.ai/migration/oss-v2-to-v3 |
| Platform: the `relations` field "is no longer populated". `enable_graph` is ignored. Graph signals affect ranking only. | [V] | https://docs.mem0.ai/migration/platform-v2-to-v3 |
| Platform graph connections are **untyped**: "inferred from co-occurrence rather than declared". Graph memory affects ranking, not the response shape. The docs give no hop depth or traversal limit. | [V] | https://docs.mem0.ai/platform/features/graph-memory |

#### 8.1.4 Context assembly and token budget

| Claim | Label | Source |
|---|---|---|
| No context-compilation or token-budget feature was found. Search returns ranked memories (top-k / threshold; default threshold is 0.1 in v3). | [V] for threshold; [U] for absence | https://docs.mem0.ai/migration/platform-v2-to-v3 ; https://docs.mem0.ai/llms.txt |
| The blog reports average tokens per retrieval call. This is a measurement, not a configurable cap. | [V] | https://mem0.ai/blog/mem0-the-token-efficient-memory-algorithm |

#### 8.1.5 Authorization model

| Claim | Label | Source |
|---|---|---|
| `user_id`, `agent_id`, `run_id` and `app_id` are **caller-supplied scoping filters**. The docs say "Unmentioned entities are not constrained", and the page uses no access-control language. | [V] | https://docs.mem0.ai/platform/features/entity-scoped-memory |
| Platform access is per org/project. Each API key resolves to a project. Roles are READER and OWNER. No per-user_id or per-agent_id restriction inside a project is documented. | [V] | https://docs.mem0.ai/api-reference/organizations-projects |
| Conclusion: entity ids are a **partitioning convenience, not an auth boundary**. Any holder of a project key can query any entity id. | [V] (inferred directly from the two pages above) | |

---

### 8.2 Zep / Graphiti

Current `graphiti-core` is **0.32.1**, released Nov 24, 2026 [V] https://pypi.org/project/graphiti-core/. License Apache-2.0 [V] https://github.com/getzep/graphiti

#### 8.2.1 Edge invalidation on contradiction

| Claim | Label | Source |
|---|---|---|
| Paper (Jan 20, 2025): "employs an LLM to compare new edges against semantically related existing edges". Contradicted edges get `t_invalid` set to the new edge's `t_valid`. | [V] | https://arxiv.org/html/2501.13956v1 |
| Current code: the dedupe prompt returns `duplicate_facts` and `contradicted_facts` (index lists) from an LLM using structured output. The prompt says to mark a contradiction only on explicit evidence, not on recency. | [V] | https://raw.githubusercontent.com/getzep/graphiti/main/graphiti_core/prompts/dedupe_edges.py |
| **Candidate selection** is a hybrid (RRF) similarity search over existing edges in the same `group_id`, with no endpoint filter. **Date-setting is deterministic code**: overlapping windows set `invalid_at` to the new edge's `valid_at`, and `expired_at` becomes now. Non-overlapping windows are skipped. | [V] | https://raw.githubusercontent.com/getzep/graphiti/main/graphiti_core/utils/maintenance/edge_operations.py |
| README: "old facts are invalidated — not deleted". An LLM is required (OpenAI by default; others supported). Structured-output support is recommended or else "ingestion failures" may occur. | [V] | https://github.com/getzep/graphiti |

**Net:** the *decision* that a contradiction exists is LLM-judged and depends on the similarity-search recall. The *temporal bookkeeping* is deterministic.

#### 8.2.2 Bi-temporal fields

| Claim | Label | Source |
|---|---|---|
| There are four timestamps. `t'created` and `t'expired` are transaction time. `t_valid` and `t_invalid` are valid time. | [V] | https://arxiv.org/html/2501.13956v1 |

#### 8.2.3 Context assembly

| Claim | Label | Source |
|---|---|---|
| The paper's context string has a FACTS section (each fact with "Date range: from - to") and an ENTITIES section (name: summary). Experiments used top-20 edges and nodes; the DMR section says top-10. The paper is internally inconsistent here. | [V] | https://arxiv.org/html/2501.13956v1 |
| Zep Context Block: "Smart Context Assembly" auto-searches using recent thread messages. Facts appear with date ranges; current facts end in "present". | [V] | https://help.getzep.com/retrieving-context |
| Context templates: `%{edges limit=N}` and similar, with a **max of 1000** per variable. `observations` and `thread_summaries` are capped at 20. **No token-budget parameter is documented.** | [V] | https://help.getzep.com/context-templates |
| Whether Context Block assembly calls an LLM is not stated. | [U] | https://help.getzep.com/retrieving-context |

#### 8.2.4 Graph traversal limits

| Claim | Label | Source |
|---|---|---|
| Search combines cosine, BM25 and BFS "within n hops"; the paper does not give n. | [V] | https://arxiv.org/html/2501.13956v1 |
| `bfs_max_depth` defaults to `MAX_SEARCH_DEPTH = 3`. `DEFAULT_SEARCH_LIMIT = 10`. | [V] | https://raw.githubusercontent.com/getzep/graphiti/main/graphiti_core/search/search_config.py ; https://raw.githubusercontent.com/getzep/graphiti/main/graphiti_core/search/search_utils.py |
| No per-hop authorization was found. BFS is filtered only by `group_ids`. | [U] (absence) / [V-third-party] mirror of search.py: https://glama.ai/mcp/servers/@getzep/graphiti | |

#### 8.2.5 Multi-tenancy (`group_id`)

| Claim | Label | Source |
|---|---|---|
| `group_id` is a namespace that forms an isolated graph. The docs say "A namespace filter does not replace application authorization". The app must authorize `group_ids` and must not take them from untrusted requests. | [V] | https://help.getzep.com/graphiti/core-concepts/graph-namespacing |
| The README notes that the reference servers do not authenticate callers. | [V] | https://github.com/getzep/graphiti |
| Within one `group_id` there is no per-edge or per-node visibility model. | [U] (not found) | |

---

### 8.3 Letta

The README says development moved to `letta-ai/letta-code`; the **V1 API server is on an `archive` branch**. Apache-2.0. [V] https://github.com/letta-ai/letta

#### 8.3.1 Memory model

| Claim | Label | Source |
|---|---|---|
| **Current:** memory is "MemFS", a git-backed memory filesystem the agent inspects and edits. Per-repository size limits are 5 MiB (Free) and 50 MiB (Pro). | [V] | https://docs.letta.com/configuration/memory |
| "Every memory edit is committed to the MemFS git repository". Root files are loaded into the system prompt every turn. Directories with a `MEMORY.md` index stay out of context until needed. Memory subagents use git worktrees to update concurrently. **The docs do not describe how conflicts are resolved.** | [V] | https://docs.letta.com/letta-code/memfs |
| **Legacy/API memory blocks:** fields are `label`, `description`, `value` and `limit` (characters). Examples use 5000 and 4000, and the page states no default. Setting `value` "completely replaces the entire block content". Concurrent writers mean last write wins. Blocks can be shared across agents and can be `read_only`. | [V] | https://docs.letta.com/guides/agents/memory-blocks |
| An older default of 2000 characters per block is reported by secondary sources. | [V-third-party] | https://deepwiki.com/letta-ai/letta/3-memory-system |

#### 8.3.2 Context-window management

| Claim | Label | Source |
|---|---|---|
| **Compaction:** when history no longer fits, older messages are summarized by "a separate summarizer call" with a configurable model. There are four modes; the default is `sliding_window` with `sliding_window_percentage` 0.3 (about 30% summarized). | [V] | https://docs.letta.com/guides/core-concepts/messages/compaction |
| Default summarizer models per provider (e.g. claude-haiku-4-5, gpt-5-mini). | [V-third-party] (search snippet of Letta docs; not re-read) | same URL |
| **Dreaming** uses background LLM subagents that consolidate lessons into memory, triggered after N steps or on compaction. An optional second LLM pass reviews the updates. | [V] | https://docs.letta.com/guides/agents/architectures/sleeptime ; https://docs.letta.com/configuration/memory |

#### 8.3.3 Conflict handling

| Claim | Label | Source |
|---|---|---|
| No structured fact-conflict detection was found. Consolidation is LLM-driven (dreaming / memory doctor). History and audit come from git commits. | [V] for git and dreaming; [U] for absence of conflict detection | above |

---

### 8.4 LangGraph Store and LangMem

`langmem` is **0.0.30**, released Oct 27, 2025 [V] https://pypi.org/project/langmem/. Its last release is over a year old, which is worth noting when positioning.

| Claim | Label | Source |
|---|---|---|
| LangMem's memory manager prompts an LLM to "extract new memories, update or remove outdated memories". Collections must reconcile by deleting/invalidating or updating/consolidating. **No contradiction-detection mechanism is described.** | [V] | https://langchain-ai.github.io/langmem/concepts/conceptual_guide/ |
| `create_memory_manager` / `create_memory_store_manager` take `enable_inserts` (default True), `enable_updates` (True), `enable_deletes` (signature default False; one docstring says True, so the docs are inconsistent) and `query_limit` (5). | [V] | https://langchain-ai.github.io/langmem/reference/memory/ |
| The store manager docstring claims it "maintains a versioned history of all changes". **The mechanism and access path are not documented.** | [V] for claim; [U] for substance | same |
| Store namespaces are tuples, e.g. `(user_id, "memories")`. `put` is "Store or overwrite". Items carry `created_at`/`updated_at`. **No item version history.** Search is by namespace prefix with `limit=10` by default, and "There is no overflow signal" when results are truncated. Semantic search is available via an `index` config. | [V] | https://docs.langchain.com/oss/python/langgraph/stores |
| Auth: "By default, store namespaces are shared across all callers". Isolation requires an `@auth.on.store` handler that validates or prefixes the namespace (LangSmith Deployment). | [V] | https://docs.langchain.com/langsmith/store-auth |
| No context-budget compiler or typed relationship graph was found. | [U] (absence) | |

---

### 8.5 Vector stores (one line each)

- **Qdrant** [V]
  - Provides points with payloads, payload filtering, and multitenancy by payload partition (`is_tenant` index), user-defined sharding, or tiered shards (https://qdrant.tech/documentation/guides/multitenancy/).
  - Provides JWT RBAC at **collection** granularity (`r`/`rw`) (https://qdrant.tech/documentation/security/).
  - No fact-conflict detection or supersession is described. Tenant isolation inside a collection relies on the client-supplied filter. [U] for the absence claim.
- **pgvector** [V]
  - v0.8.7 per README. Provides `vector`/`halfvec`/`bit`/`sparsevec` types, distance operators, and HNSW/IVFFlat indexes.
  - Filtering is ordinary SQL `WHERE`, with iterative index scans since 0.8.0 (https://github.com/pgvector/pgvector).
  - No fact or conflict semantics; it is a similarity-search extension. Tenant isolation is whatever Postgres (RLS, roles) the application configures. [U] for the absence claim.

---

### 8.6 Comparison matrix (as of 2026-12-02)

| | Conflict decision | Supersession and history | Typed relations | Context assembly | Tenant/auth boundary |
|---|---|---|---|---|---|
| **Persistora v0.3** | Deterministic: structured entity/attribute/value match, no LLM | Transactional: `valid_to`, version row and `supersedes` edge in one transaction, authorization-checked | 6 typed edges, bounded traversal, per-hop authorization | `context/compile`: whole memories within a token budget, reports omissions and unresolved contradictions | Identity from API key; Postgres RLS plus explicit tenant filter |
| **Mem0 OSS (v3 algorithm)** | None at write time (ADD-only, 1 LLM call) | Old and new facts coexist; SQLite history of explicit updates and deletes | Removed from OSS | Ranked search (top-k/threshold) | Entity ids are filters, not auth |
| **Mem0 Platform** | "Supersede" (method undocumented) | Superseded facts kept, badged, linked; `latest_only` filter | Untyped co-occurrence, ranking only | Ranked search; no token budget found | Project API key; READER/OWNER roles; no per-entity auth |
| **Graphiti / Zep** | LLM judges contradiction among similarity candidates; code sets dates | Bi-temporal; invalidated, not deleted | Typed edges (LLM-extracted, custom types); BFS depth 3 by default | Context Block / templates; item-count limits (max 1000); no token budget documented | `group_id` is a namespace; app must authorize |
| **Letta** | None structured; LLM "dreaming" consolidation | Git commit history (MemFS); legacy blocks last-write-wins | No typed fact graph | Always-in-context files plus LLM summarization (compaction) | Per agent/project (not researched in depth) |
| **LangMem / LangGraph Store** | LLM memory manager (insert/update/delete) | Store overwrites; LangMem claims versioned history (undocumented) | None | `search` with limit; no overflow signal | Namespaces shared unless `@auth.on.store` is added |
| **Qdrant / pgvector** | None | None | None | None | Collection RBAC (Qdrant); Postgres roles and RLS (pgvector, app-configured) |

---

### 8.7 Where LLM-based competitors catch things Persistora cannot (be honest)

Persistora v0.3 only detects a conflict when **both memories carry structured facts with matching normalized entity and attribute**. It therefore misses the following, which Graphiti, Mem0 Platform Supersede and LangMem can in principle catch:

1. **Free-text contradictions with no structured fact.** Example: "I moved to Berlin last spring" against a memory "Lives in Paris". Graphiti's LLM compares fact text directly; Persistora sees nothing unless the client extracted `user/city`.
2. **Attribute paraphrase or synonymy.** Example: `location` vs `city` vs `home_town`, or `employer` vs `works_at`. Deterministic matching needs a client-side attribute vocabulary.
3. **Entity resolution.** Example: "Bob", "Robert Smith" and "@rsmith" are one person. Graphiti dedupes nodes using an LLM; Persistora treats the entity string literally unless normalized upstream.
4. **Implied or cross-attribute contradictions.** Example: "is vegan" vs "favourite food: steak", or "retired in 2024" vs "currently employed at X".
5. **Temporal language.** Example: "used to", "until last year". Graphiti extracts `valid_at`/`invalid_at` from text with an LLM; Persistora relies on explicit fields.
6. **Fuzzy duplicates.** Mem0 Platform Merge and Graphiti `duplicate_facts` fold paraphrased duplicates; Persistora's `duplicate_of` edge is set by callers.

Honest framing: Persistora is a **deterministic, auditable store for facts that are already structured**. Extraction or normalization quality is the client's responsibility, and possibly an LLM's. The fair comparison is "deterministic decision on structured input" against "LLM decision on free text", not "better conflict detection".

---

### 8.8 Three measurable advantages to test

All three need a reproducible harness committed to the repo, and results recorded in `docs/DEVELOPMENT_STATUS.md` (AGENTS.md invariant 11). No result below has been measured yet.

#### A1. Conflict detection is reproducible and costs zero model calls on structured input

**Hypothesis.** On a labelled corpus of structured (entity, attribute, value) fact pairs, Persistora's conflict decision:
- is byte-identical across repeated runs and restarts,
- uses 0 LLM calls and 0 model tokens,
- matches or exceeds Graphiti's contradiction precision and recall on *the same structured input*.

**Baseline (strongest realistic).** Graphiti `graphiti-core` 0.32.x with a structured-output LLM at temperature 0. Each fact is ingested as an episode whose text is the rendered triple, e.g. "Alice's city is Paris". Optionally add Mem0 Platform with `latest_only` as a black-box second baseline, since its method is undocumented.

**Corpus.** Generate it deterministically, about 1,000 pairs. Include:
- true conflicts (same entity and attribute, different value, overlapping validity),
- non-conflicts (different attribute; same value; non-overlapping validity windows; multi-valued attributes),
- labels written by rule *before* running either system.

**Metrics.**
1. LLM calls and tokens per write. Persistora is expected at 0; Graphiti from provider usage logs.
2. Run-to-run agreement: the fraction of pairs with an identical decision across 10 runs, including a server restart for Persistora.
3. Precision and recall against the labels.
4. p50 and p95 write latency, same machine, LLM latency included for the baseline.

**Kill criterion.** Drop the claim if either holds:
- Graphiti at temperature 0 reaches 100% run-to-run agreement **and** precision/recall within 1 point of Persistora, at a token cost the target users consider negligible. Determinism would then not differentiate on structured input.
- Persistora shows *any* run-to-run variance. That is a bug, not a claim.

**Required caveat in any write-up.** Also report a **free-text slice**: the same facts phrased naturally, with no structured fields given to Persistora. Persistora recall there is expected to be about 0 and Graphiti's non-zero. Publish both slices; do not present only the structured slice.

#### A2. Supersession is atomic and immediately consistent under concurrency and faults

**Hypothesis.** Under K concurrent writers superseding the same memory, plus injected connection kills mid-request, Persistora never leaves an inconsistent state.
- Inconsistent means any of: a memory with `valid_to` set but no successor version or `supersedes` edge; two simultaneously "current" memories for one (entity, attribute); an audit or version row missing for a committed change.
- A read issued after a successful write response reflects the supersession (read-after-write).

**Baselines.**
- (a) Graphiti on Neo4j: concurrent `add_episode` calls carrying conflicting facts for the same entity and attribute in one `group_id`.
- (b) Mem0 Platform v3: async add (`PENDING` then poll), then Supersede.
- (c) A naive pgvector or LangGraph-store implementation: read, then overwrite.

**Metrics.**
1. Count of invariant violations per 10,000 trials. Use K ∈ {2, 8, 32}, with fault injection at random points.
2. Read-after-write staleness: the share of reads within 0 ms, 100 ms and 1 s after a success response that still show the old fact as current.
3. Time-to-consistency distribution. This mainly matters for the async baselines.

**Measurement.** Run a checker query after each trial. Use the same hardware and the same Postgres or Neo4j sizing. Record the exact versions.

**Kill criterion.** Drop the differentiation claim if either holds:
- Graphiti shows 0 violations and 0 stale reads at all K. The claim then reduces to "also correct".
- Persistora shows ≥ 1 violation. Fix it before any positioning.

Do not claim ACID or "zero data loss" from this test alone (AGENTS.md invariant 11).

#### A3. Context compilation stays within a hard token budget, reports what it dropped, and never includes unreadable memories

**Hypothesis.** For a fixed query and budget B:
- `context/compile` output is ≤ B tokens in 100% of cases, measured with a named reference tokenizer.
- The output contains only whole memories.
- It lists every relevant item that was omitted, and every unresolved contradiction among included items.
- Under per-item visibility rules, the output and any graph traversal include 0 memories the caller cannot read, even when an edge or a shared node links to them.

**Baselines.**
- (a) Zep Context Block or a context template with `limit=N`. Tune N so the mean token size matches B, then measure the overflow distribution.
- (b) Mem0 search with top-k packed by the application.
- (c) A LangGraph Store `search` with a limit. Its docs say there is no overflow signal.

For the authorization part, use one Graphiti `group_id` holding mixed-visibility facts. Graphiti has no per-edge visibility, so the realistic integrator workaround is one graph per visibility scope. Measure what that costs: duplicated facts, lost cross-scope edges.

**Metrics.**
1. Budget overflow rate and maximum overflow, in tokens.
2. Omission-report recall: the share of dropped relevant items that are reported.
3. Leaked-item count in an adversarial suite: a private memory of agent B reachable through a `related_to` or `supports` edge from agent A's memory; and cross-tenant ids.
4. Downstream answer accuracy at equal token budget, on a fixed QA set with a fixed answering model. This is the guard metric.

**Kill criterion.**
- Drop the "better context" claim if downstream answer accuracy at equal budget is more than 3 points below the best baseline. Keep it scoped to "budget-safe and leak-free".
- Drop the "safer" claim if a reasonably configured baseline also achieves 0 overflow and 0 leaks with ≤ ~20 lines of application code. Count the lines in the comparison.
- Any Persistora leak is a security bug, not a benchmark result.

**Caveat.** Persistora token counts are only as good as its tokenizer or estimator. Report the estimator used, and its error against the target model's real tokenizer, before claiming "≤ B".

---

### 8.9 Gaps and things to re-check before publishing positioning

- **Mem0 Supersede/Dream:** detection method and launch date are undocumented. Ask the vendor, or test it as a black box. Also confirm the Mem0 paper's ADD/UPDATE/DELETE/NOOP description by reading the full arXiv text, not just the search snippets.
- **Zep Cloud:** whether Context Block assembly uses an LLM, and whether any token cap applies. Not documented in the pages read.
- **Letta:** the default block `limit` in the current API, and conflict handling for concurrent MemFS worktrees. Not documented in the pages read.
- **LangMem:** the "versioned history" claim is unsupported by any documented mechanism. The package has not been released since Oct 2025.
- **Absence claims** ("no conflict API", "no token budget") are marked [U]. Re-check vendor changelogs immediately before publishing.

---

## 9. Launch refresh for `v0.3.0-alpha.1` (2026-12-02)

Purpose: the one place the launch material takes competitor facts from
([business/COMPETITIVE_POSITIONING.md](business/COMPETITIVE_POSITIONING.md),
[business/PITCH_DECK.md](business/PITCH_DECK.md),
[business/LAUNCH_ANNOUNCEMENT.md](business/LAUNCH_ANNOUNCEMENT.md)).

Rules for this section:

- Every competitor claim names its official source. All sources were checked on **2026-12-02** (§9.8).
- Labels are those of §0.1. Competitor benchmark figures are **[VC]**: the vendor published them and we did not reproduce them.
- "Not found" means absence of evidence, so it is **[U]**. Re-check before citing it externally.
- Persistora facts come from this repository. Each is marked **main** (merged) or **in review** (draft PR, not merged, may change).

### 9.1 What changed since §§2 and 8

| Change | Effect on positioning | Label |
|---|---|---|
| Zep Community Edition was discontinued (announcement 2025-04-02). Zep is now Zep Cloud (proprietary) plus Graphiti (Apache-2.0). | "Self-hosted Zep" is not an option. Compare with Zep Cloud as a managed service, and with Graphiti as the open-source engine. | [V] |
| The Mem0 README says OSS Mem0 needs an LLM to work. `infer=False` stores raw text without extraction. | "Works without a model" is a real difference from Mem0 OSS's default pipeline. It is not a difference from Mem0 used with `infer=False`. | [V] |
| Mem0 OSS rejects temporal parameters with an error. The Platform accepts `timestamp` / `reference_date`. | Temporal features are Platform-only at Mem0. | [V] |
| Mem0 governance (orgs, projects, roles, audit logs) is documented for the Platform, not for OSS. | Governance at Mem0 is a hosted product feature. | [V] |
| Letta's V1 server is archived; development moved to `letta-ai/letta-code`. The self-hosted App Server uses a single token that has shell and filesystem access. | Letta's self-hosting docs describe one shared token, not per-agent data authorization. | [V] for the token; [U] for the absence |
| Cognee (Apache-2.0) documents dataset ACLs with users, tenants and roles in its open-source edition, behind `ENABLE_BACKEND_ACCESS_CONTROL`. | Persistora is **not** the only open-source memory layer with access control. Never say "only". | [V] |
| **Persistora, in review (PR #9):** adaptive vector retrieval. `vector_strategy` is `auto` (default), `exact` or `approximate`. `auto` runs exact search when the caller's readable candidates are ≤ 2,000 (configurable, `PERSISTORA_EXACT_SEARCH_MAX_ROWS`) and the HNSW index above that. Every search response carries a `retrieval` diagnostics object. Conflict detection is no longer limited to the newest 500 statements. | Addresses the recall gap in §9.6 row 4 for small and medium agent memories. Not merged, and measured only by a CI smoke run. | in review |
| **Persistora, in review (PR #10):** labelled synthetic evaluations (conflicts, temporal chains, access probes, context) and **retrieval-only** LoCoMo / LongMemEval runs. | No results yet. Even when results exist, they are retrieval metrics, not QA accuracy, so they are not comparable with §9.3. | in review |

### 9.2 Memory-layer comparison (as of 2026-12-02)

"LLM required" means "required to store memories with the default pipeline".

| System | License; how you run it | LLM required? | Time model | Contradictions | Access control and audit | Kubernetes packaging | Sources (§9.8) |
|---|---|---|---|---|---|---|---|
| **Persistora `v0.3.0-alpha.1`** (untagged alpha) | Apache-2.0. Self-hosted service on PostgreSQL ≥15 + pgvector. No managed offering. | **No.** Works with `embedding_provider=none` (AGENTS.md invariant 10). | Bitemporal per memory: valid time (`valid_from`/`valid_to`) and transaction time (versions); `as_of` reads and searches (main) | Deterministic rules on **writer-supplied** structured facts. Supersession runs in one transaction with a version row, a `supersedes` edge and an audit event (main). | Identity from the API key; roles admin/writer/reader; private/tenant visibility; FORCEd PostgreSQL RLS **plus** an explicit tenant filter; 404 for unreadable; audit events without content (main) | Helm chart (migration Job, restricted PSS, NetworkPolicy); Kind e2e in CI (main) | [README](../README.md), [MEMORY_INTELLIGENCE.md](MEMORY_INTELLIGENCE.md), [SECURITY_MODEL.md](SECURITY_MODEL.md) |
| **Mem0 OSS** | Apache-2.0. Python/TS library; server mode on PostgreSQL + pgvector; Docker Compose. | **Yes** (README). `infer=False` stores raw text. | Temporal parameters raise an error in OSS [V]. | April 2026 algorithm: single-pass, ADD-only extraction (one LLM call, no UPDATE/DELETE). Old and new facts coexist (§8.1). | Scoping by `user_id`/`agent_id`/`run_id`; no RBAC [V] | Docker Compose; no Helm chart found [U] | S1, S2, S3 |
| **Mem0 Platform** | Proprietary, managed. | Yes | `timestamp` / `reference_date` [V] | "Supersede" feature; detection method undocumented (§8.1.2) | Orgs, projects and roles. The docs say audit logs and workspace governance are on by default [V]. | Managed | S3, S4 |
| **Zep Cloud** | Proprietary, managed. Community Edition discontinued 2025-04-02. | Yes: the paper builds the graph with an LLM [V] | Temporal context graphs (bi-temporal, as in Graphiti) | LLM-judged (Graphiti engine, §8.2.1) | RBAC + ABAC, audit logs [V] | Managed | S5, S6, S7, S8 |
| **Graphiti** | Apache-2.0. Python library on Neo4j 5.26, FalkorDB or Neptune (+OpenSearch). | **Yes**, for extraction | **Bi-temporal**: `t_valid`/`t_invalid` plus `t'_created`/`t'_expired`. Invalidated facts are kept, not deleted. | An LLM compares a new edge with related edges. Temporally overlapping contradictions are invalidated, and the new edge wins. | `group_id` partitioning. The README says the servers have no authentication, authorization or tenant isolation [V]. | MCP reference server, described as not for production. No Helm chart, audit log or token budget found [U]. | S9 |
| **Letta** | Apache-2.0. Development in `letta-code`; V1 server archived. Self-host with Docker Compose, Railway or Fly. | Needs a model provider [V] | MemFS (git-backed memory) history. No validity intervals found [U]. | No conflict rules found [U]; LLM "Dreaming" consolidation | The self-hosted App Server uses a single token with shell and filesystem access [V] | No Helm chart (self-hosting docs) [V] | S10, S11 |
| **LangMem** | MIT. Library on the LangGraph `BaseStore`. | Yes (an LLM memory manager) | No validity intervals found [U] | `enable_updates` defaults to True (the LLM updates contradicted memories); `enable_deletes` defaults to False [V] | Namespaces; no permissions or audit found [U] | Library | S12 |
| **Cognee** | Apache-2.0. v1.6.1 (2026-09-24). Graph + vector. | **Not mandatory**: local extraction with GLiNER is an option [V] | `Timestamp` nodes in the graph [V] | Not researched [U] | **Dataset ACLs with users, tenants and roles** when `ENABLE_BACKEND_ACCESS_CONTROL` is set (open source) [V] | MCP server; Python/TS/Rust SDKs [V]. PostgreSQL as graph store is described as demo-grade [U: page not recorded]. | S13, S14, S15 |
| **Memori** | Apache-2.0 | Not verified [U] | Not verified [U] | Not verified [U] | Not verified [U] | Not verified [U] | S16 |
| **Qdrant** (vector DB, not a memory layer) | Apache-2.0; v1.20.3 | No | None | None | Admin and read-only API keys; JWT RBAC per collection (`r`/`rw`) with a `value_exists` claim; TLS and audit opt-in. Multitenancy via a payload `group_id` indexed with `is_tenant`. [V] | **Official Helm chart** [V] | S17, S18, S19 |
| **pgvector** (extension) | PostgreSQL License; 0.8.7 | No | None | None | Whatever PostgreSQL roles and RLS you configure | Any PostgreSQL distribution | S20 |

Not in the table: **token-budget context compilation.** No competitor above documents a
compiler that packs whole memories into a token budget. Zep caps items per template
variable (max 1000), not tokens [V]. That is an absence claim, so it is [U]. It is a useful
detail, not one of the three reasons in §9.5.

### 9.3 Published memory-benchmark claims (all [VC])

Each vendor below used its own answer model, judge, dataset variant and configuration.
**These figures are not comparable with one another**, and Persistora has no figure to put
next to them.

| Vendor | Claim (vendor's own) | Stated setup | Source |
|---|---|---|---|
| Mem0 (paper, 2025-04-28) | LoCoMo: 26% relative improvement over OpenAI's memory; 91% lower p95 latency; >90% token savings | LLM judge | S21 |
| Mem0 (README, 2026, **Platform**) | LoCoMo 92.5, LongMemEval 94.4, BEAM-1M 64.1, about 7K tokens | The README says these results use proprietary optimizations that are not in the open-source SDK | S1 |
| Letta (2025-08-12) | Disputes Mem0's LoCoMo numbers; reports LoCoMo 74.0% | gpt-4o-mini | S22 |
| Zep (paper, 2025-01-20) | DMR 94.8% vs MemGPT 93.4%; LongMemEval_s 60.2% → 71.2%; latency 28.9 s → 2.58 s; about 1.6K vs 115K tokens | gpt-4o; GPT-4o judge | S8 |
| Memori | LoCoMo 87%, about 721 tokens | Not verified [U] | S16 |
| Cognee | Publishes BEAM results with caveats (figures not repeated here) | — | S13 |
| **Persistora** | **None.** No LoCoMo, LongMemEval or BEAM QA score exists. | PR #10 (in review) adds retrieval-only runs: recall@k, hit@k, evidence coverage, no LLM. No results yet. | [PR #10](https://github.com/persistora-labs/persistora-db/pull/10) |

### 9.4 The public benchmarks and their licenses

| Benchmark | What it is | License and handling | Source |
|---|---|---|---|
| LongMemEval (ICLR 2025) | 500 questions covering 5 abilities: information extraction, multi-session reasoning, knowledge updates, temporal reasoning, abstention. `_S` is about 115K tokens over about 40 sessions; `_M` is about 500 sessions. Files total 3.03 GB. Scored by an LLM judge (GPT-4o). A successor, LongMemEval-V2, appeared in 2026-05. | Code MIT. The cleaned Hugging Face dataset (`xiaowu0162/longmemeval-cleaned`) is labelled `mit`. | S23, S24 |
| LoCoMo (ACL 2024) | The paper describes 50 conversations of about 300 turns and 9.2K tokens each; the released `data/locomo10.json` has 10. QA categories: single-hop, multi-hop, temporal, open-domain, adversarial. Original metric: partial-match F1, no LLM needed to score. | **CC BY-NC 4.0 (non-commercial).** Do not vendor it into this Apache-2.0 repository; download it at run time (PR #10 does this from a pinned commit with a sha256). | S25, S26 |
| MemoryAgentBench | Includes a conflict-resolution task. | Code MIT; data license not verified [U] | S27 |

### 9.5 Three defensible reasons to choose Persistora

Use exactly these three, each **with its caveats**. Each is something a reader can check in
this repository. None says "only", "first", "best" or "fastest".

#### R1. Contradictions are decided without a model and resolved in one audited transaction

**Claim.** When two memories carry structured facts about the same entity and attribute,
Persistora decides with explicit, deterministic rules and no LLM call. An authorized
supersession commits the version row, the `supersedes` edge and the audit event in
one PostgreSQL transaction.

**Evidence (main).** [MEMORY_INTELLIGENCE.md](MEMORY_INTELLIGENCE.md) §2; DB intelligence tests, including 8-way concurrent supersession with exactly one winner and 403 for non-owners. They pass in CI runs 46949372692 and 46981212908 ([DEVELOPMENT_STATUS.md](DEVELOPMENT_STATUS.md)).

**Contrast, with sources.**
- Unlike Graphiti, where an LLM judges whether two edges contradict (S9; §8.2.1).
- Unlike Mem0 OSS, whose April 2026 algorithm is ADD-only and keeps both facts (S1; §8.1).
- Mem0 Platform's Supersede does not document how it detects a contradiction (§8.1.2).

**Caveats (always state them).**
- The rules only see facts the **writer supplies**. Persistora misses free-text contradictions, paraphrased attributes and unresolved entity aliases, which LLM-based systems can catch (§8.7).
- No precision/recall evaluation has been run. PR #10 (in review) adds a labelled synthetic set; no results yet.
- On main, a conflict check reads at most the newest 500 candidates. PR #9 (in review) removes that limit.
- "Deterministic" describes the decision. It says nothing about the quality of the fact that went in.

#### R2. Bitemporal facts without a graph database or a mandatory LLM

**Claim.** Every memory has valid time and transaction time. "What was true at T" and
"what did we know at T" both stay answerable after corrections and supersessions. This
runs on PostgreSQL alone and works with no AI provider configured.

**Evidence (main).** `as_of` reads and searches, the version chain and the supersession tests ([TRANSACTION_MODEL.md](TRANSACTION_MODEL.md) §3, [MEMORY_INTELLIGENCE.md](MEMORY_INTELLIGENCE.md)); the offline demo in CI ([DEMO.md](DEMO.md)).

**Contrast, with sources.**
- Graphiti is the open-source memory layer with bitemporal edges that this research found. It needs Neo4j, FalkorDB or Neptune, plus an LLM for extraction (S9).
- Mem0 OSS rejects temporal parameters; they are Platform-only (S3).
- Cognee models time as `Timestamp` nodes (S15).

**Caveats.**
- Bitemporality is not new: XTDB and Oracle are built around it (§2.2, §2.23).
- "Graphiti is the only other open-source bitemporal memory layer" is absence of evidence [U]. Do not say it.
- Persistora does not extract valid times from text; the writer supplies them. Graphiti does extract them.
- `as_of` search over history is not indexed yet ([ROADMAP.md](ROADMAP.md)).
- No temporal-correctness evaluation has been published. PR #10 includes temporal chains, with no results yet.

#### R3. Self-hosted, database-enforced per-agent access control and audit, packaged for Kubernetes, in the open-source edition

**Claim.** In the Apache-2.0 edition you run yourself:
- each agent has its own key and role;
- every read path (search, context, graph traversal per hop, listings, statistics) is limited to what that agent may read, enforced by the server and by PostgreSQL row-level security;
- every change is audited without content;
- the Helm chart ships NetworkPolicy and restricted pod security.

**Evidence (main).** [SECURITY_MODEL.md](SECURITY_MODEL.md); negative DB tests in `tests/security/` (cross-tenant, role, 404-not-403, privilege checks); the Kind e2e with NetworkPolicy probes ([DEVELOPMENT_STATUS.md](DEVELOPMENT_STATUS.md)).

**Contrast, with sources.**
- Unlike Mem0 OSS, where `user_id`/`agent_id`/`run_id` are scoping filters with no RBAC, and governance is documented for the Platform (S3, S4).
- Unlike Graphiti, whose README says its servers do not authenticate or isolate tenants (S9).
- Unlike Letta self-hosting, with one token that has shell and filesystem access (S11).
- Unlike LangMem, where no permission or audit model was found [U] (S12).

**Caveats.**
- **Cognee's open-source edition has dataset ACLs** with users, tenants and roles (S14). Never claim Persistora is the only open-source option with access control.
- Zep Cloud (RBAC, ABAC, audit) and Mem0 Platform (roles, audit) offer governance as managed services (S4, S7).
- Qdrant has collection-level JWT RBAC, opt-in audit and an official Helm chart (S17, S19). That is vector-collection security, not memory semantics, but it is real.
- A careful team can build PostgreSQL RLS + pgaudit themselves (§4 P4).
- Persistora itself:
  - has had no external security audit;
  - its audit log is not tamper-evident against the owner role or a superuser ([SECURITY_MODEL.md](SECURITY_MODEL.md));
  - its rate limits are per replica;
  - it has no OIDC/SSO for operators yet.

### 9.6 Where competitors are stronger (be candid)

| # | Area | Stronger today | Evidence | What it means for Persistora |
|---|---|---|---|---|
| 1 | **Published end-to-end memory QA results** | Mem0, Zep, Letta, Memori | §9.3 [VC] | Persistora has **no** LoCoMo or LongMemEval QA score. PR #10's retrieval-only runs will not change that. Do not enter a score comparison without a run that includes an answer model, and publish it with its setup. |
| 2 | **Extraction from unstructured conversation** | Mem0 (LLM extraction), Graphiti (entities, edges, valid times), LangMem (LLM manager), Letta (Dreaming), Cognee (including local GLiNER) | S1, S9, S12, S10, S13 | Persistora extracts nothing. Facts come from the writer. [`llm_extract.py`](../examples/intelligent-agent-memory/llm_extract.py) shows a client-side proposal pattern (not run in CI). |
| 3 | **Free-text contradictions, paraphrase, entity resolution** | Graphiti; Mem0 Platform (Supersede, Merge) | §8.7 | Persistora is a deterministic store for facts that are already structured. That is a trade-off, not a superiority. |
| 4 | **Vector scale and filtered ANN** | Qdrant: filter-aware HNSW, `is_tenant`, per-query `hnsw_ef`, exact mode, official Helm chart | S17–S19; §2.15 | Persistora inherits pgvector post-filtering: at 10% selectivity, `ef_search` 40 yields about 4 rows (S20). PR #9 CI **smoke** run [47007386550](https://github.com/persistora-labs/persistora-db/actions/runs/47007386550) (shared runner, **not a benchmark**): on the worst-case `uniform` 10K-row 384-d set, HNSW recall@10 was **0.356** and exact search 1.0; on `clustered` data both were 1.0. No 100K or 1M runs, and no Qdrant or plain-pgvector baseline ([BENCHMARKS.md](BENCHMARKS.md) §3c). |
| 5 | **Managed service** | Mem0 Platform, Zep Cloud | S4, S7 | Persistora has none. A hosted cloud is an explicit non-goal for now ([ROADMAP.md](ROADMAP.md)). |
| 6 | **Knowledge-graph modelling from text** | Graphiti / Zep, Cognee | S9, S13 | Persistora has 6 typed relations between memories, asserted by callers. It does not build an entity graph. |
| 7 | **SDK breadth and distribution** | Zep (Py/TS/Go SDKs), Cognee (Py/TS/Rust), Mem0 (Py/TS + OpenMemory MCP) | S6, S13, S1 | Persistora has Python, TypeScript and Rust clients, a CLI and MCP, **none published to a package registry yet**. Its LangGraph and Ollama integrations are recipes, not CI-tested ([INTEGRATIONS.md](INTEGRATIONS.md)). |
| 8 | **Maturity** | Every system above has shipped tagged releases | — | Persistora is an **untagged alpha** with no external users, deployments or security audit to point to. |
| 9 | **Agent runtime** | Letta (MemFS, compaction, subagents) | S10 | Persistora is only a memory service. It is a backend that runtimes call, not a runtime. |

### 9.7 Wording rules for launch material

| Say | Do not say |
|---|---|
| "Open-source, governed memory infrastructure for autonomous AI agents." | "The only…", "the first…", "the best…", "AI-native database" |
| "Decides conflicts between structured facts with deterministic rules; no LLM call." | "Detects all contradictions", "more accurate than Mem0/Zep" |
| "Bitemporal history on PostgreSQL alone." | "The only bitemporal memory", "no graph database needed for anything" |
| "Per-agent access control enforced by PostgreSQL RLS and the server, tested with negative tests in CI." | "Unbreakable", "enterprise-grade", "compliant", "SOC 2" |
| "Unlike Graphiti, where an LLM decides whether facts contradict (source)…" | Any comparison without a source and date |
| "No published QA benchmark yet." | Any Persistora benchmark number other than CI smoke runs labelled as such |
| "Alpha. Not production-ready." | "Production-ready", "zero data loss", "ACID" beyond [TRANSACTION_MODEL.md](TRANSACTION_MODEL.md) |

### 9.8 Sources for §9 (all checked 2026-12-02)

| Id | Source |
|---|---|
| S1 | Mem0 repository and README (license, algorithm, defaults, 2026 benchmark claims): https://github.com/mem0ai/mem0 |
| S2 | Mem0, how it works (`infer=False`): https://docs.mem0.ai/core-concepts/how-it-works |
| S3 | Mem0, Platform vs OSS (temporal parameters): https://docs.mem0.ai/platform/platform-vs-oss |
| S4 | Mem0 Platform overview (orgs, projects, roles, audit logs): https://docs.mem0.ai/platform/overview |
| S5 | Zep, new open-source direction (Community Edition discontinued, 2025-04-02): https://getzep.com/blog/announcing-a-new-direction-for-zeps-open-source-strategy |
| S6 | Zep context templates (per-variable limit, max 1000): https://help.getzep.com/context-templates |
| S7 | Zep governance (RBAC, ABAC, audit logs): https://help.getzep.com/governance |
| S8 | Zep paper, arXiv 2501.13956 (2025-01-20): https://arxiv.org/abs/2501.13956 |
| S9 | Graphiti repository and README (license, bi-temporal model, backends, no auth in servers, MCP server): https://github.com/getzep/graphiti |
| S10 | Letta repository (development moved to letta-code): https://github.com/letta-ai/letta |
| S11 | Letta self-hosting docs: https://docs.letta.com/self-hosting |
| S12 | LangMem memory reference (`enable_updates`, `enable_deletes`): https://langchain-ai.github.io/langmem/reference/memory |
| S13 | Cognee repository (license, v1.6.1, SDKs, MCP, BEAM claims): https://github.com/topoteretes/cognee |
| S14 | Cognee permissions system (dataset ACLs): https://docs.cognee.ai/core-concepts/multi-user-mode/permissions-system/overview |
| S15 | Cognee time awareness (`Timestamp` nodes): https://docs.cognee.ai/guides/time-awareness |
| S16 | Memori repository (license, LoCoMo claim): https://github.com/MemoriLabs/Memori |
| S17 | Qdrant security (API keys, JWT RBAC, TLS, audit): https://qdrant.tech/documentation/security |
| S18 | Qdrant multitenancy (`group_id`, `is_tenant`): https://qdrant.tech/documentation/manage-data/multitenancy |
| S19 | Qdrant Helm chart: https://github.com/qdrant/qdrant-helm |
| S20 | pgvector README (0.8.7, iterative scans, filtering): https://github.com/pgvector/pgvector |
| S21 | Mem0 paper, arXiv 2504.19413 (2025-04-28): https://arxiv.org/abs/2504.19413 |
| S22 | Letta, benchmarking AI agent memory (2025-08-12): https://letta.com/blog/benchmarking-ai-agent-memory |
| S23 | LongMemEval repository: https://github.com/xiaowu0162/LongMemEval |
| S24 | LongMemEval paper, arXiv 2410.10813: https://arxiv.org/abs/2410.10813 |
| S25 | LoCoMo repository (CC BY-NC 4.0, `data/locomo10.json`): https://github.com/snap-research/locomo |
| S26 | LoCoMo paper, arXiv 2402.17753: https://arxiv.org/abs/2402.17753 |
| S27 | MemoryAgentBench repository: https://github.com/HUST-AI-HYZ/MemoryAgentBench |

## Sources

All accessed 2026-12-02.

**PostgreSQL / pgvector / extensions**
- pgvector README (version, index types, filtering, iterative scans, tenant guidance): https://github.com/pgvector/pgvector
- pgvector LICENSE (PostgreSQL License): https://raw.githubusercontent.com/pgvector/pgvector/master/LICENSE
- pgvector tags (v0.8.7 latest): https://api.github.com/repos/pgvector/pgvector/tags
- pgvector 0.8.0 release announcement: https://www.postgresql.org/about/news/pgvector-080-released-2952/
- AWS blog on pgvector 0.8.0 iterative scans: https://aws.amazon.com/blogs/database/supercharging-vector-search-performance-and-relevance-with-pgvector-0-8-0-on-amazon-aurora-postgresql
- Nile summary of pgvector 0.8.0 changes: https://www.thenile.dev/blog/pgvector-080
- PostgreSQL temporal constraints feature matrix: https://www.postgresql.org/about/featurematrix/detail/temporal-constraints
- PostgreSQL temporal tables docs: https://www.postgresql.org/docs/current/ddl-temporal-tables.html
- Lu et al., "An In-Depth Study of Filter-Agnostic Vector Search on a PostgreSQL Database System" (arXiv 2603.23710, SIGMOD 2026): https://arxiv.org/abs/2603.23710
- Patel et al., "ACORN" (arXiv 2403.04871): https://arxiv.org/abs/2403.04871
- Datadog Security Labs, SQL injection in the PostgreSQL MCP server: https://securitylabs.datadoghq.com/articles/mcp-vulnerability-case-study-SQL-injection-in-the-postgresql-mcp-server/
- Postgres MCP Pro: https://github.com/crystaldba/postgres-mcp
- ParadeDB (AGPL-3.0, via GitHub API): https://api.github.com/repos/paradedb/paradedb
- pgvectorscale (PostgreSQL license, via GitHub API): https://api.github.com/repos/timescale/pgvectorscale

**Oracle**
- Oracle announces Oracle AI Database 26ai: https://blogs.oracle.com/database/post/oracle-announces-oracle-ai-database-26ai
- oracle-base, 26ai released: https://oracle-base.com/blog/2025/10/15/oracle-ai-database-26ai-released/
- 26ai vector indexes (new features guide): https://docs.oracle.com/en/database/oracle/oracle-database/26/nfcoa/vector-indexes.html
- Oracle AI Vector Search features: https://www.oracle.com/database/ai-vector-search/features/
- Oracle AI Vector Search FAQ: https://www.oracle.com/database/ai-vector-search/faq/
- oracle/mcp repository (UPL-1.0): https://github.com/oracle/mcp

**MySQL**
- MySQL 9.5 vector functions (DISTANCE availability): https://docs.oracle.com/cd/E17952_01/mysql-9.5-en/vector-functions.html
- HeatWave automatic vector index creation: https://dev.mysql.com/doc/heatwave/en/mys-hw-genai-vector-index-creation.html
- MySQL bug #120425 (user-filed): https://bugs.mysql.com/bug.php?id=120425
- MySQL bug #120408 (user-filed): https://bugs.mysql.com/bug.php?id=120408
- Oracle MySQL blog, "Development as it Happens, Part 2: Vector Indexes": https://blogs.oracle.com/mysql-jp/mysql-development-as-it-happens-part-2-vector-indexes

**MongoDB**
- Search and Vector Search GA for Community Edition: https://www.mongodb.com/products/updates/now-ga-mongodb-search-and-vector-search-for-community-edition/
- Public preview announcement: https://www.mongodb.com/products/updates/public-preview-mongodb-community-edition-now-offers-native-full-text-and-vector-search/
- About mongot (self-managed): https://www.mongodb.com/docs/search/self-managed/current/
- Self-managed search release notes: https://www.mongodb.com/docs/search/self-managed/current/release-notes/
- `$vectorSearch` stage: https://www.mongodb.com/docs/search/query/operators-collectors/vectorSearch/
- Vector search index field types: https://mongodb.com/docs/atlas/atlas-vector-search/vector-search-type/
- Community server LICENSE (SSPL v1): https://raw.githubusercontent.com/mongodb/mongo/master/LICENSE-Community.txt
- mongodb-mcp-server: https://github.com/mongodb-js/mongodb-mcp-server

**Redis / Valkey**
- Redis AGPLv3 announcement: https://redis.io/blog/agplv3/
- Redis 8 GA: https://redis.io/blog/redis-8-ga/
- Redis licenses: https://redis.io/legal/licenses/
- Redis 8.0 what's new: https://redis.io/docs/latest/develop/whats-new/8-0/
- Redis repository LICENSE.txt: https://raw.githubusercontent.com/redis/redis/unstable/LICENSE.txt
- antirez on Redis returning to open source: https://antirez.com/news/151
- Redis release tags (8.12.0): https://api.github.com/repos/redis/redis/releases/latest
- mcp-redis: https://github.com/redis/mcp-redis
- Valkey 9.0 announcement (Linux Foundation): https://www.linuxfoundation.org/press/valkey-9.0-delivers-performance-and-resiliency-for-real-time-workloads
- Valkey 9.1 / Search 1.2 (Linux Foundation): https://www.linuxfoundation.org/press/valkey-enhances-efficiency-security-and-modular-performance-with-9.1-release-and-new-ecosystem-integrations
- AWS, Valkey 9.0 for ElastiCache: https://aws.amazon.com/blogs/database/announcing-valkey-9-0-for-amazon-elasticache/
- Valkey and valkey-search licenses (via GitHub API): https://api.github.com/repos/valkey-io/valkey , https://api.github.com/repos/valkey-io/valkey-search

**DynamoDB / AWS**
- DynamoDB zero-ETL to OpenSearch (developer guide): https://docs.aws.amazon.com/amazondynamodb/latest/developerguide/ddb-and-amazon-bedrock.html
- Vector search for DynamoDB with zero-ETL: https://aws.amazon.com/blogs/database/vector-search-for-amazon-dynamodb-with-zero-etl-for-amazon-opensearch-service
- Zero-ETL integration GA: https://aws.amazon.com/blogs/aws/amazon-dynamodb-zero-etl-integration-with-amazon-opensearch-service-is-now-generally-available
- S3 Vectors GA: https://aws.amazon.com/about-aws/whats-new/2025/12/amazon-s3-vectors-generally-available
- S3 Vectors metadata filtering: https://docs.aws.amazon.com/AmazonS3/latest/userguide/s3-vectors-metadata-filtering.html
- S3 Vectors limitations: https://docs.aws.amazon.com/AmazonS3/latest/userguide/s3-vectors-limitations.html
- S3 Vectors metadata pre-filtering: https://aws.amazon.com/blogs/aws/amazon-s3-vectors-now-supports-metadata-pre-filtering-for-higher-recall-on-filtered-searches
- awslabs/mcp: https://github.com/awslabs/mcp
- AgentCore GA: https://aws.amazon.com/about-aws/whats-new/2025/10/amazon-bedrock-agentcore-available
- AgentCore memory strategies: https://docs.aws.amazon.com/bedrock-agentcore/latest/devguide/memory-strategies.html

**Cassandra**
- Vector search concepts: https://cassandra.apache.org/doc/latest/cassandra/vector-search/concepts.html
- CEP-30: https://cwiki.apache.org/confluence/spaces/CASSANDRA/pages/255069753/CEP-30+Approximate+Nearest+Neighbor+ANN+Vector+Search+via+Storage-Attached+Indexes
- The Register on Cassandra 5.0 GA: https://www.theregister.com/2024/09/10/cassandra_5_point_zero/
- astra-db-mcp: https://github.com/datastax/astra-db-mcp

**Snowflake**
- VECTOR data type: https://docs.snowflake.com/en/sql-reference/data-types-vector
- Cortex Search overview: https://docs.snowflake.com/user-guide/snowflake-cortex/cortex-search/cortex-search-overview
- Snowflake-managed MCP server: https://docs.snowflake.com/en/user-guide/snowflake-cortex/cortex-agents-mcp
- MCP server preview release note (2025-10-02): https://docs.snowflake.com/release-notes/2025/other/2025-10-02-mcp-server
- Snowflake-Labs/mcp (archived): https://github.com/Snowflake-Labs/mcp

**Databricks / Neon**
- Mosaic AI Vector Search / AI Search: https://docs.databricks.com/aws/en/generative-ai/vector-search
- Create AI Search endpoints and indexes: https://learn.microsoft.com/en-us/azure/databricks/ai-search/create-ai-search
- Managed MCP servers: https://docs.databricks.com/aws/en/agents/mcp/managed-mcp
- Lakebase GA: https://databricks.com/blog/databricks-lakebase-generally-available
- Azure Databricks Lakebase GA: https://www.databricks.com/blog/azure-databricks-lakebase-generally-available
- Lakebase on Google Cloud GA: https://databricks.com/blog/lakebase-postgres-now-generally-available-google-cloud
- Lakebase release notes (GCP): https://docs.databricks.com/gcp/en/release-notes/lakebase/
- TechTarget, Databricks–Neon acquisition: https://www.techtarget.com/searchdatamanagement/news/366623864/Databricks-adds-Postgres-database-with-1B-Neon-acquisition
- SiliconANGLE, Lakebase launch: https://siliconangle.com/2025/06/11/following-neon-acquisition-databricks-launches-serverless-lakebase-database/
- TechTarget, Mooncake acquisition: https://www.techtarget.com/searchDataManagement/news/366631950/Mooncake-acquisition-boosts-Databricks-database-capabilities
- Neon repository (Apache-2.0): https://github.com/neondatabase/neon
- Neon launch post: https://neon.tech/blog/hello-world
- Neon Databricks FAQ: https://neon.tech/databricks-faq
- Neon compute price reduction: https://neon.com/blog/major-compute-price-reduction-on-neon
- Neon pricing: https://neon.com/pricing
- mcp-server-neon: https://github.com/neondatabase/mcp-server-neon

**CockroachDB / TiDB / ClickHouse**
- CockroachDB enterprise license update: https://www.cockroachlabs.com/enterprise-license-update/
- CockroachDB enterprise license announcement: https://www.cockroachlabs.com/blog/enterprise-license-announcement/
- CockroachDB repository LICENSE: https://raw.githubusercontent.com/cockroachdb/cockroach/master/LICENSE
- CockroachDB vector indexes (v25.2): https://www.cockroachlabs.com/docs/v25.2/vector-indexes.md
- C-SPANN blog: https://www.cockroachlabs.com/blog/cspann-real-time-indexing-billions-vectors/
- cockroachdb-mcp-server: https://github.com/cockroachdb/cockroachdb-mcp-server
- TiDB vector search index: https://docs.pingcap.com/tidb/dev/vector-search-index
- TiDB Cloud vector search index: https://docs.pingcap.com/tidbcloud/vector-search-index.md
- pytidb: https://github.com/pingcap/pytidb
- ClickHouse vector similarity indexes: https://clickhouse.com/docs/engines/table-engines/mergetree-family/annindexes
- Aiven, ClickHouse 25.8 LTS (vendor blog): https://aiven.io/blog/aiven-for-clickhouse-258-lts
- mcp-clickhouse: https://github.com/ClickHouse/mcp-clickhouse

**SurrealDB / DuckDB / XTDB**
- SurrealDB LICENSE (BSL 1.1): https://raw.githubusercontent.com/surrealdb/surrealdb/main/LICENSE
- Introducing SurrealDB 3.0: https://surrealdb.com/blog/introducing-surrealdb-3-0--the-future-of-ai-agent-memory
- SurrealDB 3.1 (DiskANN, release process): https://surrealdb.com/blog/surrealdb-3-1-stability-diskann-and-a-new-release-process
- SurrealDB 3.1.0 release notes: https://surrealdb.com/releases/3.1.0
- SurrealDB release tags (v4.0.1): https://api.github.com/repos/surrealdb/surrealdb/releases/latest
- surrealmcp (archived): https://github.com/surrealdb/surrealmcp
- DuckDB vss extension: https://duckdb.org/docs/current/core_extensions/vss
- mcp-server-motherduck: https://github.com/motherduckdb/mcp-server-motherduck
- Launching XTDB v2: https://www.xtdb.com/blog/launching-xtdb-v2
- XTDB repository: https://github.com/xtdb/xtdb

**Vector databases**
- Qdrant, vector search filtering: https://qdrant.tech/documentation/search-design/vector-search-filtering/
- Qdrant, configure multitenancy: https://qdrant.tech/documentation/manage-data/multitenancy/
- Qdrant, indexing concepts: https://qdrant.tech/documentation/concepts/indexing
- Qdrant repository and releases (v1.20.3, Apache-2.0): https://github.com/qdrant/qdrant
- mcp-server-qdrant: https://github.com/qdrant/mcp-server-qdrant
- Pinecone, understanding cost: https://docs.pinecone.io/guides/manage-cost/understanding-cost
- Pinecone pricing: https://www.pinecone.io/pricing/
- Pinecone rate limits: https://docs.pinecone.io/reference/api/database-limits/rate-limits.md
- Blocks & Files, Pinecone dedicated read nodes: https://www.blocksandfiles.com/ai-ml/2025/12/01/pinecone-rolls-out-dedicated-read-nodes-to-boost-vector-search-performance/1719050
- pinecone-mcp: https://github.com/pinecone-io/pinecone-mcp
- Milvus release notes: https://milvus.io/docs/release_notes.md
- Milvus 2.6 release notes: https://milvus.io/docs/v2.6.x/release_notes.md
- Introducing Milvus 2.6: https://milvus.io/blog/introduce-milvus-2-6-built-for-scale-designed-to-reduce-costs.md
- Announcing Milvus 3.0: https://milvus.io/blog/announcing-milvus-3-lake-native-vector-search-and-a-more-powerful-retrieval-engine.md
- Milvus repository (v3.0.7, Apache-2.0): https://github.com/milvus-io/milvus
- mcp-server-milvus: https://github.com/zilliztech/mcp-server-milvus

**Agent memory layers**
- Mem0 repository (Apache-2.0): https://github.com/mem0ai/mem0
- Mem0 memory history API: https://docs.mem0.ai/api-reference/memory/history-memory.md
- Mem0 historyDbPath issue: https://github.com/mem0ai/mem0/issues/3717
- DeepWiki, Mem0 history and audit trails (third-party): https://deepwiki.com/mem0ai/mem0/5.4-history-and-audit-trails
- Mem0 review (third-party): https://zby.github.io/commonplace/sources/mem0-memory-layer
- Mem0 LoCoMo blog (vendor claims): https://mem0.ai/blog/locomo-benchmark
- Reproduction write-up of memory benchmarks (third-party): https://dev.to/gaurav_dadhich/the-state-of-ai-memory-in-2026-claimed-vs-observed-1n94
- Memory systems comparison on LoCoMo and LongMemEval (arXiv 2604.01707): https://arxiv.org/abs/2604.01707
- Graphiti repository (Apache-2.0): https://github.com/getzep/graphiti
- graphiti-core on PyPI (Kuzu deprecation): https://pypi.org/project/graphiti-core/0.29.3/
- Graphiti temporal model (third-party docs mirror): https://mintlify.com/getzep/graphiti/concepts/temporal-model
- Graphiti review (third-party): https://zby.github.io/commonplace/agent-memory-systems/reviews/graphiti/
- Zep CE deprecation notice: https://help.getzep.com/ce-deprecation-notice
- Zep, new open-source direction: https://blog.getzep.com/announcing-a-new-direction-for-zeps-open-source-strategy/
- Letta README (code moved to letta-code): https://raw.githubusercontent.com/letta-ai/letta/main/README.md
- letta-code repository: https://github.com/letta-ai/letta-code
- Letta archival memory docs: https://docs.letta.com/guides/core-concepts/memory/archival-memory/index.md
- AWS, how Letta uses Aurora PostgreSQL: https://aws.amazon.com/blogs/database/how-letta-builds-production-ready-ai-agents-with-amazon-aurora-postgresql
- LangGraph stores docs: https://docs.langchain.com/oss/python/langgraph/stores
- LangChain, semantic search for LangGraph memory: https://blog.langchain.com/semantic-search-for-langgraph-memory
- LangMem: https://github.com/langchain-ai/langmem
- LangGraph repository (MIT): https://github.com/langchain-ai/langgraph
- Vertex AI Memory Bank overview: https://docs.cloud.google.com/agent-builder/agent-engine/memory-bank/overview
- Vertex AI Memory Bank, generate memories: https://cloud.google.com/vertex-ai/generative-ai/docs/agent-engine/memory-bank/generate-memories
- Cognee: https://github.com/topoteretes/cognee
- Supermemory: https://github.com/supermemoryai/supermemory
- MemOS: https://github.com/MemTensor/MemOS

**Identity / MCP authorization**
- Secure an MCP server with Microsoft Entra ID: https://docs.azure.cn/en-us/entra/agent-id/secure-mcp-server-with-entra-id
- Azure AI Foundry, MCP authentication: https://learn.microsoft.com/azure/foundry/agents/how-to/mcp-authentication
- agentgateway, Entra integration notes: https://agentgateway.dev/docs/standalone/1.6.x/integrations/auth/entra/

**License and metadata checks (all accessed 2026-12-02)**
- GitHub repository metadata for every repo above, via the GitHub REST API: `https://api.github.com/repos/<owner>/<repo>` and `https://api.github.com/repos/<owner>/<repo>/releases/latest`
