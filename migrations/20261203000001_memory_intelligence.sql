-- v0.3: memory intelligence (additive only; v0.2 binaries keep working against it).
--
-- 1. Optional structured facts on memories (entity, attribute, value) for deterministic
--    conflict detection, also recorded in the version history. All three or none.
--    New nullable columns without defaults: no table rewrite.
-- 2. memory_relations: typed, directed relationships between memories of ONE tenant
--    (supersedes, contradicts, supports, derived_from, related_to, duplicate_of).
--    Composite foreign keys on (tenant_id, id) make cross-tenant edges impossible at
--    the database level, in addition to RLS and the application's tenant filters.
--    Purging a memory removes its edges (ON DELETE CASCADE).
-- 3. At most one `supersedes` edge may target a memory (one successor), enforced by a
--    unique index; cycles are rejected by the application inside the same transaction.
-- 4. The runtime role may only SELECT/INSERT relationships (edges are append-only for
--    the application; purge removes them through the cascade, run as the table owner).
--
-- Index builds are plain (sqlx wraps each migration in a transaction). On a large
-- `memories` table, pre-create `memories_fact_key` and `memories_tenant_id_key` with
-- CREATE INDEX CONCURRENTLY (same names) before upgrading; IF NOT EXISTS then skips them.

ALTER TABLE memories
    ADD COLUMN fact_entity TEXT NULL
        CHECK (fact_entity IS NULL OR octet_length(fact_entity) BETWEEN 1 AND 256),
    ADD COLUMN fact_attribute TEXT NULL
        CHECK (fact_attribute IS NULL OR octet_length(fact_attribute) BETWEEN 1 AND 256),
    ADD COLUMN fact_value TEXT NULL
        CHECK (fact_value IS NULL OR octet_length(fact_value) BETWEEN 1 AND 1024),
    ADD CONSTRAINT memories_fact_complete CHECK (
        (fact_entity IS NULL) = (fact_attribute IS NULL)
        AND (fact_entity IS NULL) = (fact_value IS NULL)
    );

ALTER TABLE memory_versions
    ADD COLUMN fact_entity TEXT NULL,
    ADD COLUMN fact_attribute TEXT NULL,
    ADD COLUMN fact_value TEXT NULL;

CREATE INDEX IF NOT EXISTS memories_fact_key
    ON memories (tenant_id, lower(fact_entity), lower(fact_attribute))
    WHERE fact_entity IS NOT NULL AND deleted_at IS NULL;

CREATE UNIQUE INDEX IF NOT EXISTS memories_tenant_id_key ON memories (tenant_id, id);
ALTER TABLE memories
    ADD CONSTRAINT memories_tenant_id_unique UNIQUE USING INDEX memories_tenant_id_key;

CREATE TABLE memory_relations (
    id             UUID PRIMARY KEY,
    tenant_id      UUID NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    source_id      UUID NOT NULL,
    target_id      UUID NOT NULL,
    relation_type  TEXT NOT NULL CHECK (relation_type IN
                     ('supersedes', 'contradicts', 'supports', 'derived_from',
                      'related_to', 'duplicate_of')),
    created_by     UUID NULL,
    reason         TEXT NULL CHECK (reason IS NULL OR octet_length(reason) BETWEEN 1 AND 1024),
    confidence     REAL NULL CHECK (confidence IS NULL OR (confidence >= 0 AND confidence <= 1)),
    created_at     TIMESTAMPTZ NOT NULL,
    CHECK (source_id <> target_id),
    UNIQUE (tenant_id, source_id, target_id, relation_type),
    FOREIGN KEY (tenant_id, source_id) REFERENCES memories (tenant_id, id) ON DELETE CASCADE,
    FOREIGN KEY (tenant_id, target_id) REFERENCES memories (tenant_id, id) ON DELETE CASCADE
);

CREATE INDEX memory_relations_target ON memory_relations (tenant_id, target_id);
CREATE UNIQUE INDEX memory_relations_one_successor
    ON memory_relations (tenant_id, target_id) WHERE relation_type = 'supersedes';

ALTER TABLE memory_relations ENABLE ROW LEVEL SECURITY;
ALTER TABLE memory_relations FORCE ROW LEVEL SECURITY;
CREATE POLICY memory_relations_tenant_isolation ON memory_relations
    USING (tenant_id = NULLIF(current_setting('cognivex.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('cognivex.tenant_id', true), '')::uuid);

DO $$
DECLARE
    g record;
BEGIN
    FOR g IN
        SELECT DISTINCT grantee
        FROM information_schema.role_table_grants
        WHERE table_schema = current_schema()
          AND table_name = 'memory_relations'
          AND privilege_type IN ('UPDATE', 'DELETE', 'TRUNCATE')
          AND grantee <> 'PUBLIC'
          AND grantee <> (SELECT tableowner FROM pg_tables
                          WHERE schemaname = current_schema() AND tablename = 'memory_relations')
    LOOP
        EXECUTE format('REVOKE UPDATE, DELETE, TRUNCATE ON memory_relations FROM %I', g.grantee);
    END LOOP;
END
$$;
