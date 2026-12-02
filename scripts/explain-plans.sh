#!/usr/bin/env bash
# Captures EXPLAIN (ANALYZE, BUFFERS) for representative Cognivex query shapes against a
# populated database (e.g. after benchmarks/run_bench.py). Read-only.
#
# Connects as a superuser only to pick a sample tenant/agent/embedding, then runs every
# EXPLAIN as the runtime role (SET ROLE cognivex) inside a tenant-scoped transaction,
# so row-level security is applied exactly as in production.
#
#   PGHOST=localhost PGUSER=postgres PGPASSWORD=... PGDATABASE=cognivex bash scripts/explain-plans.sh > explain.txt
set -euo pipefail
psql -X -v ON_ERROR_STOP=1 -q <<'SQL'
\pset pager off
SELECT version();
SELECT extversion AS pgvector FROM pg_extension WHERE extname = 'vector';
SELECT count(*) AS memories, count(*) FILTER (WHERE embedding_dim = 384) AS dim384 FROM memories;

SELECT tenant_id AS tenant, agent_id AS agent, embedding_model AS model,
       embedding::text AS qv
FROM memories WHERE embedding_dim = 384 AND deleted_at IS NULL
ORDER BY created_at DESC LIMIT 1 \gset

ANALYZE memories;
SET ROLE cognivex;
BEGIN;
SELECT set_config('cognivex.tenant_id', :'tenant', true) IS NOT NULL AS scoped;
SET LOCAL hnsw.ef_search = 100;   -- server default (COGNIVEX_HNSW_EF_SEARCH)
SET LOCAL hnsw.iterative_scan = relaxed_order;

\echo '=== V1 vector channel as implemented (ORDER BY distance, id) ==='
EXPLAIN (ANALYZE, BUFFERS)
SELECT m.id, (1 - ((m.embedding::vector(384)) <=> :'qv'::vector(384)))::float8 AS sim
FROM memories m
WHERE m.tenant_id = :'tenant'
  AND m.deleted_at IS NULL AND (m.expires_at IS NULL OR m.expires_at > now())
  AND (m.agent_id = :'agent' OR m.visibility = 'tenant')
  AND m.embedding_dim = 384 AND m.embedding_model = :'model'
ORDER BY (m.embedding::vector(384)) <=> :'qv'::vector(384), m.id
LIMIT 40;

\echo '=== V2 vector channel, distance-only ORDER BY (for comparison) ==='
EXPLAIN (ANALYZE, BUFFERS)
SELECT m.id
FROM memories m
WHERE m.tenant_id = :'tenant'
  AND m.deleted_at IS NULL AND (m.expires_at IS NULL OR m.expires_at > now())
  AND (m.agent_id = :'agent' OR m.visibility = 'tenant')
  AND m.embedding_dim = 384 AND m.embedding_model = :'model'
ORDER BY (m.embedding::vector(384)) <=> :'qv'::vector(384)
LIMIT 40;

\echo '=== K1 keyword channel (any-term full text) ==='
EXPLAIN (ANALYZE, BUFFERS)
SELECT m.id, ts_rank_cd(m.search_tsv, q.q)::float8 AS score
FROM memories m,
     CAST(replace(CAST(plainto_tsquery('english', 'alpha bravo charlie') AS text), ' & ', ' | ') AS tsquery) AS q(q)
WHERE m.tenant_id = :'tenant'
  AND m.deleted_at IS NULL AND (m.expires_at IS NULL OR m.expires_at > now())
  AND (m.agent_id = :'agent' OR m.visibility = 'tenant')
  AND m.search_tsv @@ q.q
ORDER BY score DESC, m.id LIMIT 40;

\echo '=== F1 filter channel (recent memories) ==='
EXPLAIN (ANALYZE, BUFFERS)
SELECT m.id FROM memories m
WHERE m.tenant_id = :'tenant'
  AND m.deleted_at IS NULL AND (m.expires_at IS NULL OR m.expires_at > now())
  AND (m.agent_id = :'agent' OR m.visibility = 'tenant')
ORDER BY m.created_at DESC, m.id LIMIT 40;

\echo '=== X1 expiry reaper candidate scan ==='
EXPLAIN (ANALYZE, BUFFERS)
SELECT m.id FROM memories m
WHERE m.tenant_id = :'tenant' AND m.deleted_at IS NULL
  AND m.expires_at IS NOT NULL AND m.expires_at <= now()
LIMIT 500;
COMMIT;
RESET ROLE;
SQL
