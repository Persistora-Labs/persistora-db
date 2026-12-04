#!/usr/bin/env bash
# Captures EXPLAIN (ANALYZE, BUFFERS) for representative Persistora query shapes against a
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

-- Sample from the most recent 384-d dataset (the last benchmark run).
SELECT tenant_id AS tenant, agent_id AS agent, embedding_model AS model,
       embedding::text AS qv
FROM memories WHERE embedding_dim = 384 AND deleted_at IS NULL
ORDER BY created_at DESC LIMIT 1 \gset

-- A fact key for the conflict-candidate plans (any tenant's; defaults if none exist).
SELECT coalesce(min(fact_entity), 'customer:acme') AS fe,
       coalesce(min(fact_attribute), 'billing_preference') AS fa
FROM memories WHERE tenant_id = :'tenant' AND fact_entity IS NOT NULL \gset

ANALYZE memories;
SET ROLE cognivex;
BEGIN;
SELECT set_config('cognivex.tenant_id', :'tenant', true) IS NOT NULL AS scoped;
SET LOCAL hnsw.ef_search = 100;   -- server default (PERSISTORA_HNSW_EF_SEARCH)
SET LOCAL hnsw.iterative_scan = relaxed_order;

\echo '=== V1 vector channel as implemented (limit 10 => 50 candidates, exact re-sort) ==='
EXPLAIN (ANALYZE, BUFFERS)
WITH c AS MATERIALIZED (
  SELECT m.id AS id, ((m.embedding::vector(384)) <=> :'qv'::vector(384)) AS dist
  FROM memories m
  WHERE m.tenant_id = :'tenant'
    AND m.deleted_at IS NULL AND (m.expires_at IS NULL OR m.expires_at > now())
    AND (m.agent_id = :'agent' OR m.visibility = 'tenant')
    AND m.embedding_dim = 384 AND m.embedding_model = :'model'
  ORDER BY dist, id LIMIT 50)
SELECT id, (1 - dist)::float8 AS sim FROM c ORDER BY dist + 0, id;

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

\echo '=== V3 vector channel as a prepared statement, GENERIC plan (sqlx reuses statements) ==='
SET LOCAL plan_cache_mode = force_generic_plan;
PREPARE v3(vector, uuid, uuid, text, bigint) AS
WITH c AS MATERIALIZED (
  SELECT m.id AS id, ((m.embedding::vector(384)) <=> $1::vector(384)) AS dist
  FROM memories m
  WHERE m.tenant_id = $2
    AND m.deleted_at IS NULL AND (m.expires_at IS NULL OR m.expires_at > now())
    AND (m.agent_id = $3 OR m.visibility = 'tenant')
    AND m.embedding_dim = 384 AND m.embedding_model = $4
  ORDER BY dist, id LIMIT $5)
SELECT id, (1 - dist)::float8 AS sim FROM c ORDER BY dist + 0, id;
EXPLAIN (ANALYZE, BUFFERS) EXECUTE v3(:'qv', :'tenant', :'agent', :'model', 50);

\echo '=== V4 same prepared statement, CUSTOM plan (the server sets force_custom_plan) ==='
SET LOCAL plan_cache_mode = force_custom_plan;
EXPLAIN (ANALYZE, BUFFERS) EXECUTE v3(:'qv', :'tenant', :'agent', :'model', 50);
DEALLOCATE v3;

\echo '=== E1 exact vector channel (adaptive retrieval: bare column, no index expression) ==='
EXPLAIN (ANALYZE, BUFFERS)
WITH c AS MATERIALIZED (
  SELECT m.id AS id, (m.embedding <=> :'qv'::vector(384)) AS dist
  FROM memories m
  WHERE m.tenant_id = :'tenant'
    AND m.deleted_at IS NULL AND (m.expires_at IS NULL OR m.expires_at > now())
    AND (m.agent_id = :'agent' OR m.visibility = 'tenant')
    AND m.embedding_dim = 384 AND m.embedding_model = :'model'
  ORDER BY dist, id LIMIT 50)
SELECT id, (1 - dist)::float8 AS sim FROM c ORDER BY dist + 0, id;

\echo '=== E2 bounded candidate estimate (threshold 10000 => LIMIT 10001) ==='
EXPLAIN (ANALYZE, BUFFERS)
SELECT count(*) FROM (SELECT 1 FROM memories m
  WHERE m.tenant_id = :'tenant'
    AND m.deleted_at IS NULL AND (m.expires_at IS NULL OR m.expires_at > now())
    AND (m.agent_id = :'agent' OR m.visibility = 'tenant')
    AND m.embedding_dim = 384 AND m.embedding_model = :'model'
  LIMIT 10001) e;

\echo '=== C1 conflict candidates: overlapping validity (cap 1000 + 1) ==='
EXPLAIN (ANALYZE, BUFFERS)
SELECT m.id FROM memories m
WHERE m.tenant_id = :'tenant'
  AND m.deleted_at IS NULL AND (m.expires_at IS NULL OR m.expires_at > now())
  AND m.fact_entity IS NOT NULL AND lower(m.fact_entity) = lower(:'fe')
  AND lower(m.fact_attribute) = lower(:'fa')
  AND (m.agent_id = :'agent' OR m.visibility = 'tenant')
  AND (m.valid_to IS NULL OR m.valid_to > now())
ORDER BY m.valid_from DESC, m.id LIMIT 1001;

\echo '=== C2 conflict candidates: nearest earlier different values (25) ==='
EXPLAIN (ANALYZE, BUFFERS)
SELECT m.id FROM memories m
WHERE m.tenant_id = :'tenant'
  AND m.deleted_at IS NULL AND (m.expires_at IS NULL OR m.expires_at > now())
  AND m.fact_entity IS NOT NULL AND lower(m.fact_entity) = lower(:'fe')
  AND lower(m.fact_attribute) = lower(:'fa')
  AND (m.agent_id = :'agent' OR m.visibility = 'tenant')
  AND lower(m.fact_value) <> lower('annual')
  AND m.valid_to IS NOT NULL AND m.valid_to <= now()
ORDER BY m.valid_to DESC, m.valid_from DESC, m.id LIMIT 25;

\echo '=== N1 consolidation: fact keys stated more than once (cap 500 + 1) ==='
EXPLAIN (ANALYZE, BUFFERS)
SELECT lower(m.fact_entity), lower(m.fact_attribute), lower(m.fact_value), count(*)
FROM memories m
WHERE m.tenant_id = :'tenant'
  AND m.deleted_at IS NULL AND (m.expires_at IS NULL OR m.expires_at > now())
  AND m.fact_entity IS NOT NULL
  AND (m.agent_id = :'agent' OR m.visibility = 'tenant')
GROUP BY 1, 2, 3 HAVING count(*) > 1 ORDER BY 1, 2, 3 LIMIT 501;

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

-- ---------------------------------------------------------------------------------
-- Recall vs. ef_search, measured in SQL (no HTTP), per 384-d dataset with >= 1000 rows:
-- 50 queries per dataset (stored vectors with small seeded perturbations); exact top-10
-- by sequential scan vs. HNSW top-10 (50 candidates, exact re-sort, as the server does)
-- at several ef_search values. Runs as the connecting (superuser) role without RLS: it
-- measures the index, not authorization. ms_per_query is server-side SQL time only.
\echo '=== R1 HNSW recall@10 vs exact by ef_search (50 perturbed queries per dataset) ==='
SELECT setseed(0.42);
CREATE TEMP TABLE sweep_q AS
SELECT d.tenant_id, d.model, m.id AS src,
       (SELECT array_agg(x + (random() - 0.5) * 0.02 ORDER BY o)
          FROM unnest(m.embedding::real[]) WITH ORDINALITY AS u(x, o))::vector(384) AS qv
FROM (SELECT tenant_id, embedding_model AS model FROM memories
      WHERE embedding_dim = 384 AND deleted_at IS NULL
      GROUP BY 1, 2 HAVING count(*) >= 1000) d
CROSS JOIN LATERAL (
  SELECT id, embedding FROM memories
  WHERE tenant_id = d.tenant_id AND embedding_model = d.model AND embedding_dim = 384
  ORDER BY id LIMIT 50) m;

SET enable_indexscan = off;
SET enable_bitmapscan = off;
CREATE TEMP TABLE sweep_exact AS
SELECT q.src, ARRAY(
  SELECT m.id FROM memories m
  WHERE m.tenant_id = q.tenant_id AND m.embedding_model = q.model
    AND m.embedding_dim = 384 AND m.deleted_at IS NULL
  ORDER BY (m.embedding::vector(384)) <=> q.qv, m.id LIMIT 10) AS ids
FROM sweep_q q;
RESET enable_indexscan;
RESET enable_bitmapscan;

CREATE TEMP TABLE sweep_ann (model text, ef int, src uuid, ids uuid[]);
CREATE TEMP TABLE sweep_time (model text, ef int, ms_per_query float8);
DO $$
DECLARE
  r record;
  ef int;
  t0 timestamptz;
  n int;
BEGIN
  FOR r IN SELECT DISTINCT tenant_id, model FROM sweep_q ORDER BY model LOOP
    SELECT count(*) INTO n FROM sweep_q WHERE tenant_id = r.tenant_id AND model = r.model;
    FOREACH ef IN ARRAY ARRAY[40, 64, 100, 200, 400] LOOP
      PERFORM set_config('hnsw.ef_search', ef::text, true);
      PERFORM set_config('hnsw.iterative_scan', 'relaxed_order', true);
      t0 := clock_timestamp();
      EXECUTE
        'INSERT INTO sweep_ann
         SELECT $3, $4, q.src, ARRAY(
           SELECT c.id FROM (
             SELECT m.id, (m.embedding::vector(384)) <=> q.qv AS dist FROM memories m
             WHERE m.tenant_id = q.tenant_id AND m.embedding_model = q.model
               AND m.embedding_dim = 384 AND m.deleted_at IS NULL
             ORDER BY dist LIMIT 50) c
           ORDER BY c.dist + 0, c.id LIMIT 10)
         FROM sweep_q q WHERE q.tenant_id = $1 AND q.model = $2'
        USING r.tenant_id, r.model, r.model, ef;
      INSERT INTO sweep_time VALUES (r.model, ef,
        extract(epoch FROM clock_timestamp() - t0) * 1000 / n);
    END LOOP;
  END LOOP;
END $$;

SELECT a.model, a.ef AS ef_search,
       round(avg(cardinality(ARRAY(SELECT unnest(a.ids) INTERSECT SELECT unnest(e.ids)))) / 10.0, 3) AS recall_at_10_mean,
       round(min(cardinality(ARRAY(SELECT unnest(a.ids) INTERSECT SELECT unnest(e.ids)))) / 10.0, 3) AS recall_at_10_min,
       round(max(t.ms_per_query)::numeric, 3) AS ms_per_query
FROM sweep_ann a
JOIN sweep_exact e USING (src)
JOIN sweep_time t ON t.model = a.model AND t.ef = a.ef
GROUP BY a.model, a.ef ORDER BY a.model, a.ef;

\echo '=== R2 plan of one ANN probe as used in the sweep (must use an HNSW index) ==='
SET hnsw.ef_search = 100;
EXPLAIN (COSTS OFF)
SELECT c.id FROM sweep_q q, LATERAL (
  SELECT m.id, (m.embedding::vector(384)) <=> q.qv AS dist FROM memories m
  WHERE m.tenant_id = q.tenant_id AND m.embedding_model = q.model
    AND m.embedding_dim = 384 AND m.deleted_at IS NULL
  ORDER BY dist LIMIT 50) c;
SQL
