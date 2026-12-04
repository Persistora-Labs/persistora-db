# Roadmap

Milestones are intentions, not commitments. Each milestone ships only with tests that
demonstrate its claims; performance claims require published benchmarks
([BENCHMARKS.md](BENCHMARKS.md)). Competitive rationale: [COMPETITIVE_ANALYSIS.md](COMPETITIVE_ANALYSIS.md).

## Now: v0.4.0-alpha.1, first public alpha (2026-12-05 target)

The repository is `Persistora-Labs/persistora-db`. The first public alpha is proposed as
`v0.4.0-alpha.1` from `main` (release path B, [REBRANDING.md §5](REBRANDING.md#5-release-path-v040-alpha1-path-b)),
awaiting the maintainer's tag: the version bump and post-transfer fixes are on `main` (PR #41, `2db1b0b`). It ships
the SQL query interface, event streams, lifecycle policies, snapshots, writable branches
and OIDC authentication as **experimental**. The launch sprint adds no features.

### Development priorities after the alpha (not started; not part of the launch sprint)

In order. Each lands as its own reviewed PR with tests and evidence; none is implemented
in the launch sprint.

1. **AI-assisted knowledge extraction.** Model-proposed facts and relations from raw
   memories, as untrusted proposals an agent accepts explicitly (invariants 18, 22).
2. **Retrieval quality.** Labelled evaluations first (`benchmarks/evaluations/`), then
   ranking changes that move them; no change ships without a measured gain.
3. **Concurrent read throughput.** Measured with the existing benchmark harness on
   documented hardware; today plain pgvector and Qdrant are faster on the same runner
   ([BENCHMARKS.md](BENCHMARKS.md) §5).
4. **Historical storage optimization.** Content and vector deduplication across
   `memory_versions` (ADR 0017, "deferred", exists only on `phase10/unmerged-local-commits`).
5. **Shared rate limiting** across replicas through PostgreSQL (invariant 16 today:
   per replica).
6. **Enterprise integrations.** OIDC leaves experimental status, audit export to SIEM
   systems, agent-framework adapters beyond MCP and the SDKs.
7. **Kubernetes operational improvements.** Audit retention automation, CNPG failover
   drills, HPA validated under load, an operator and Terraform modules.
8. **Native storage engine research** (v0.5 below): feasibility and gates only
   ([NATIVE_ENGINE_FEASIBILITY.md](NATIVE_ENGINE_FEASIBILITY.md)); PostgreSQL stays the
   storage layer for the foreseeable future.

Preserved, unmerged work: `phase10/unmerged-local-commits` (`4968658`) holds ADR 0017
(history vector deduplication deferred, `fdc590c`) and the flagship planner's
snapshot-branch what-if (`4968658`, pre-rebrand names). Port each in its own PR after
the release; do not merge it to meet a deadline.

Branch audit (2026-12-04, every remote branch compared with `main`): all feature, phase
and fix branches are fully merged (0 commits ahead) except two, both intentional:
`phase10/unmerged-local-commits` (above) and `perf/keyword-length-normalization`
(`bba0dff`, `fdee89d`), the keyword-rank change that cut LoCoMo retrieval recall@10 from
0.588 to 0.386 and was therefore not merged ([TEST_REPORT.md](TEST_REPORT.md) F4). No
work is lost.

## v0.1 — Agent memory on PostgreSQL (done, unreleased; merged in PR #1)

Implemented: memory CRUD, bitemporal versions and `as_of`, deterministic hybrid search,
multi-tenant auth with RLS, audit, metrics, REST/OpenAPI, Rust client, CLI, MCP stdio
server, Python SDK, Compose, CI. Status: [DEVELOPMENT_STATUS.md](DEVELOPMENT_STATUS.md).

## v0.2.0-alpha.1 — Kubernetes, security and performance hardening (current)

Done (see CHANGELOG and DEVELOPMENT_STATUS for evidence): consistent search snapshots,
embedding-space enforcement, agent/key governance API, pre-auth abuse limiter, narrowed
runtime privileges, metrics listener, graceful drain, hardened multi-arch image, Helm
chart with Kind e2e in CI, release workflow (GHCR, cosign, attestations, Helm OCI),
deployment/operations docs, 10K-record CI benchmark with EXPLAIN capture.

Remaining before a v0.2.0 stable:
- 100K/1M benchmarks on documented hardware, comparison with plain pgvector and Qdrant.
- Filtered-ANN recall measurement (single agent among many) and mitigation.
- Shared (cross-replica) rate limiting; HPA validated under load.
- Indexed or partitioned history for `as_of` search; audit retention automation.
- CNPG failover and backup/restore drills in CI; TLS serving tested end to end.
- Per-tenant text-search language; TypeScript SDK; MCP over Streamable HTTP.

## v0.3 — Memory intelligence (in progress, branch `feat/v0.3-memory-intelligence`)

Done (tests in CI; see DEVELOPMENT_STATUS §v0.3):
- Structured facts; deterministic conflict detection ([MEMORY_INTELLIGENCE.md](MEMORY_INTELLIGENCE.md)).
- Transactional, authorized, idempotent supersession with history.
- Typed relationship graph with bounded, per-hop authorized traversal ([MEMORY_GRAPH.md](MEMORY_GRAPH.md)).
- `POST /v1/context/compile`: token-budgeted, whole-memory context with omissions and
  conflicts ([CONTEXT_ENGINE.md](CONTEXT_ENGINE.md)).
- Rust client, CLI, MCP tools, Python SDK; offline two-agent demo in e2e.

Remaining:
- ~~Reviewable consolidation proposals~~ (PR #12, read-only; applied by an explicit
  `duplicate_of` link). Merging into a new `derived_from` memory is not planned yet.
- Freshness and confidence-decay *signals* kept separate from source confidence.
- ~~Evaluations: conflict precision/recall on a labeled set, temporal correctness,
  context token efficiency~~ (PR #10, synthetic fixtures; retrieval-only LoCoMo).
  Remaining: 100K runs; clustered-vs-uniform recall gap; a QA-level evaluation with
  an answer model.
- ~~v0.2 → v0.3 upgrade test on a populated database~~ (release drills, PR #5);
  ~~TypeScript SDK~~ (PR #6).
- Optional model-assisted extraction server-side (proposals only), learned re-ranking
  behind the deterministic ranker, natural-language → structured filters.

## Phase 4 — Studio and developer experience (PRs #6, #7; unreleased)

Done (CI evidence in DEVELOPMENT_STATUS): TypeScript SDK; Persistora Studio with
Playwright security/accessibility/demo tests against its container; optional Helm
component; five-minute Compose quickstart; Python SDK listing/stats/audit and packaging
checks; offline agent integration; positioning and demo script.

Next: publish the Studio image from `release.yml` (maintainer), Studio in the Kind e2e,
CI-tested Ollama and LangGraph integrations, typed Python models, Studio editing of
facts/validity in bulk, consolidation proposals reviewed in Studio.

## Phase 5 — Performance, intelligence and evaluations (PRs #8–#12; in review)

Adaptive retrieval with diagnostics; conflict candidates without the newest-500 limit;
context formats with content escaping; consolidation proposals; labelled evaluations
and a Qdrant comparison smoke; Studio in the release and the Kind e2e; competitive and
business docs. Evidence and open items: DEVELOPMENT_STATUS "Phase 5".

Next: freshness and decay *signals* (heuristic, labelled as such), lifecycle policies
with dry-run and audit, consolidation in Studio and MCP, benchmarks on documented
hardware.

## Phase 6 — Retrieval quality and public alpha launch (draft PRs #14–#20)

**Retrieval and context (opt-in):**
- BM25 keyword ranking over readable memories only;
- utility context selection;
- the compact context format.

On LoCoMo, retrieval only with no embedding provider (keyword + filters), recall@10 is 0.588 → 0.649 and context coverage 0.603 → 0.686. Defaults are unchanged.

**Evaluations and evidence:**
- A/B evaluations with dev and held-out splits;
- a 100K scale benchmark against plain pgvector and Qdrant;
- adversarial security tests.

**Launch:**
- release pre-flight and provenance;
- three use-case demos;
- a static website (deployed to GitHub Pages on 2026-12-04);
- a launch kit (nothing published).

Evidence: DEVELOPMENT_STATUS "Phase 6".

Next:
- evaluate the opt-in strategies with a real embedding model before changing defaults
  (workflow added in Phase 7);
- fix the filtered `auto` latency anomaly (done in Phase 7);
- reduce per-request overhead at scale.

## Phase 7 — Performance, ingestion, segmentation, MCP over HTTP (one combined PR)

Done:
- **Filtered `auto` latency fix:** custom plans for every search statement, with a DB
  regression test and a scale gate. The excess over `exact` fell from 53.5 ms to 1.0 ms
  p50 at 100K rows (cross-run).
- **Batch ingestion:** `POST /v1/memories/batch` with the same per-record guarantees.
  It reached 2.9×–7.3× the single-record API on a shared runner (smoke).
- **Memory segmentation:** sentence, paragraph and turn segments that inherit parent
  access and lifecycle; segment retrieval and excerpt context.
- **MCP Streamable HTTP:** `persistora-mcp --http`, with a per-request agent key.
- **Semantic evaluation workflow:** a local open-weights model next to the no-provider
  profile. LoCoMo recall@10 0.655 and context coverage 0.693 with the model (goal 0.75);
  LongMemEval-S context coverage above 0 with segments.
- **Snapshot reads:** set up in one round trip. Read-audit async commit is available
  as an opt-in.
- **Analyses:** storage efficiency; native-engine feasibility (stay on PostgreSQL).
- **Harness fix:** the scale baseline-vs-candidate comparison was measuring one binary
  twice.

Next:
- measure concurrent-read QPS on one runner, and find the per-request overhead if the
  +30–50% target is still unmet;
- lifecycle features (decay, archival proposals, retention policies) — lifecycle
  policies with preview/apply done in Phase 8;
- Studio views for segments and batch import;
- change retrieval defaults only on evidence from the semantic profile;
- OAuth/resource-server metadata for MCP over HTTP.

## Phase 8 — v0.4 query surface, change feed, lifecycle (one combined PR)

Done (experimental APIs; evidence in DEVELOPMENT_STATUS "Phase 8"):
- **SQL read interface** `POST /v1/query`: own parser and allowlist, rewritten to bound
  tenant-scoped SQL, REST read rules, read-only with limits (ADR 0012). Not
  wire-compatible.
- **Change feed** `GET /v1/events` + SSE: trigger outbox, commit-order-safe `xid8`
  cursors, per-event authorization, content-free, retention, no broker (ADR 0013).
- **Lifecycle** policies, deterministic preview, dry-run-first apply re-checked per item,
  no server-side auto-apply (ADR 0014).
- **Studio:** Phase 7 screens, SQL Playground, Event Monitor, Lifecycle.

Next:
- Snapshots/branches of agent memory that can never restore revoked access (design
  first).
- MCP tools for query, events and lifecycle; webhooks on top of the feed if asked for
  (the feed stays the source of truth).
- Measured performance work (concurrent reads, per-request overhead) on one runner.
- The flagship multi-agent example.

## Phase 9 (2026-12-03, one combined PR)

Built: read-only memory snapshots (ADR 0015, docs/SNAPSHOTS.md); MCP tools for batch,
segments, SQL subset, events, consolidation, lifecycle (dry run by default) and
snapshots; the flagship five-agent example; portable JSONL export (docs/IMPORT_EXPORT.md);
CLI snapshot commands; `scripts/test.sh`, dev container, docs/HANDOVER.md.

Next (in order): writable branches on snapshots with merge proposals (ADR 0015 §5);
OAuth protected-resource metadata + JWT validation for remote MCP (off by default, API
keys kept); Studio snapshot browser and diff; export of history and relations;
read-throughput and history-storage measurements; knowledge extraction.

## v0.4 — Query surface (remaining)

- Writable branches of agent memory (ADR 0015 §5); read-only snapshots are built.

## v0.5 — Storage engine evaluation

- Evaluate a Rust-native engine behind the `Store` interface (criteria in
  [STORAGE_ENGINE.md](STORAGE_ENGINE.md)); adopt only with a measured advantage.
- Tiering of cold history to object storage.

## v0.6 — Operations

- Kubernetes operator, Terraform examples (Helm chart shipped in v0.2).
- Backup/restore automation and drills, external audit sinks, OIDC for operators.

## v0.7+ — Distributed

- Sharded, consensus-replicated deployment ([DISTRIBUTED_DESIGN.md](DISTRIBUTED_DESIGN.md)),
  validated by deterministic simulation and fault-injection testing before release.

## Explicit non-goals (for now)

General-purpose OLTP/OLAP database, PostgreSQL wire-protocol compatibility, hosted
cloud service, and any feature that cannot be verified by tests in this repository.
