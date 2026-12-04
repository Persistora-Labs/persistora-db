-- Memory snapshots (v0.4, experimental): a durable, named set of references to
-- immutable memory_versions rows, captured in ONE statement (one MVCC snapshot).
-- No content is copied. Every read re-checks authorization per item
-- (Principal::can_read_version), so a snapshot never restores revoked access.
-- docs/SNAPSHOTS.md, ADR 0015.
--
-- Additive: older binaries never read or write these tables. Their purges (DELETE of
-- memories / memory_versions) cascade into snapshot items at the database level.

CREATE TABLE memory_snapshots (
    tenant_id       UUID NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    id              UUID NOT NULL,
    name            TEXT NOT NULL CHECK (char_length(name) BETWEEN 1 AND 128),
    description     TEXT NULL CHECK (description IS NULL OR char_length(description) BETWEEN 1 AND 1024),
    visibility      TEXT NOT NULL CHECK (visibility IN ('private', 'tenant')),
    created_by      UUID NOT NULL,
    -- statement_timestamp() of the capture statement: a label and the ranking reference
    -- time. Membership is defined by the capture statement's MVCC snapshot, not by this.
    created_at      TIMESTAMPTZ NOT NULL,
    -- Validated capture filters (cognivex-core SnapshotFilters); structured fields only.
    filters         JSONB NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(filters) = 'object'),
    -- Items at capture. Purge removes items (cascade); the difference is reported.
    captured_count  INTEGER NOT NULL CHECK (captured_count >= 0),
    PRIMARY KEY (tenant_id, id),
    UNIQUE (tenant_id, created_by, name),
    FOREIGN KEY (tenant_id, created_by) REFERENCES agents (tenant_id, id) ON DELETE CASCADE
);
CREATE INDEX memory_snapshots_created ON memory_snapshots (tenant_id, created_at DESC, id);

CREATE TABLE memory_snapshot_items (
    tenant_id    UUID NOT NULL,
    snapshot_id  UUID NOT NULL,
    memory_id    UUID NOT NULL,
    version      INTEGER NOT NULL CHECK (version >= 1),
    PRIMARY KEY (tenant_id, snapshot_id, memory_id),
    FOREIGN KEY (tenant_id, snapshot_id) REFERENCES memory_snapshots (tenant_id, id) ON DELETE CASCADE,
    -- Tenant closure: the memory must belong to the snapshot's tenant. Purge wins.
    FOREIGN KEY (tenant_id, memory_id) REFERENCES memories (tenant_id, id) ON DELETE CASCADE,
    -- The captured version exists and is immutable.
    FOREIGN KEY (memory_id, version) REFERENCES memory_versions (memory_id, version) ON DELETE CASCADE
);
-- Serves both FK cascades (purge of a memory or of its versions).
CREATE INDEX memory_snapshot_items_memory ON memory_snapshot_items (memory_id, version);

ALTER TABLE memory_snapshots ENABLE ROW LEVEL SECURITY;
ALTER TABLE memory_snapshots FORCE ROW LEVEL SECURITY;
CREATE POLICY memory_snapshots_tenant_isolation ON memory_snapshots
    USING (tenant_id = NULLIF(current_setting('cognivex.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('cognivex.tenant_id', true), '')::uuid);

ALTER TABLE memory_snapshot_items ENABLE ROW LEVEL SECURITY;
ALTER TABLE memory_snapshot_items FORCE ROW LEVEL SECURITY;
CREATE POLICY memory_snapshot_items_tenant_isolation ON memory_snapshot_items
    USING (tenant_id = NULLIF(current_setting('cognivex.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('cognivex.tenant_id', true), '')::uuid);

-- Least privilege for every grantee except the owner: snapshots are immutable (no
-- UPDATE) and items are append-only for the application (removed only by cascade,
-- which runs as the table owner).
DO $$
DECLARE
    spec record;
    g record;
BEGIN
    FOR spec IN
        SELECT * FROM (VALUES
            ('memory_snapshots',      'UPDATE, TRUNCATE'),
            ('memory_snapshot_items', 'UPDATE, DELETE, TRUNCATE')
        ) AS t(tbl, privs)
    LOOP
        FOR g IN
            SELECT DISTINCT grantee
            FROM information_schema.role_table_grants
            WHERE table_schema = current_schema()
              AND table_name = spec.tbl
              AND grantee <> 'PUBLIC'
              AND grantee <> (SELECT tableowner FROM pg_tables
                              WHERE schemaname = current_schema()
                                AND tablename = spec.tbl)
        LOOP
            EXECUTE format('REVOKE %s ON %I FROM %I', spec.privs, spec.tbl, g.grantee);
        END LOOP;
    END LOOP;
END
$$;
