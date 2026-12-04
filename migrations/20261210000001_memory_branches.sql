-- Writable memory branches (v0.4, experimental; ADR 0015 §5, docs/BRANCHES.md).
--
-- A branch is a private copy-on-write overlay on ONE snapshot. It stores only its
-- changes: `add` (a branch-local memory), `override` (new values for selected fields of
-- a captured memory; NULL = inherited from the captured version) and `hide`. Captured
-- memories stay references to immutable memory_versions rows. Every read re-checks the
-- reader's rights; branch rows never enter authoritative search (which reads `memories`).
--
-- Tenant closure and purge are schema-enforced:
--   * override/hide rows reference memory_snapshot_items (tenant_id, snapshot_id,
--     memory_id) ON DELETE CASCADE, and those reference memories and memory_versions
--     with cascades: purging a memory removes every branch change derived from it, so
--     purged content cannot reappear through a branch;
--   * the branch's snapshot cannot be deleted while branches use it (NO ACTION);
--   * all keys are composite with tenant_id, so a cross-tenant reference cannot exist.
--
-- Additive: older binaries never read or write these tables. Their purges and snapshot
-- deletes are still constrained correctly at the database level.

CREATE TABLE memory_branches (
    tenant_id    UUID NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    id           UUID NOT NULL,
    snapshot_id  UUID NOT NULL,
    name         TEXT NOT NULL CHECK (char_length(name) BETWEEN 1 AND 128),
    description  TEXT NULL CHECK (description IS NULL OR char_length(description) BETWEEN 1 AND 1024),
    created_by   UUID NOT NULL,
    created_at   TIMESTAMPTZ NOT NULL,
    updated_at   TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (tenant_id, id),
    UNIQUE (tenant_id, created_by, name),
    -- Needed as the target of the change rows' composite key below.
    UNIQUE (tenant_id, id, snapshot_id),
    FOREIGN KEY (tenant_id, snapshot_id) REFERENCES memory_snapshots (tenant_id, id),
    FOREIGN KEY (tenant_id, created_by) REFERENCES agents (tenant_id, id) ON DELETE CASCADE
);
CREATE INDEX memory_branches_created ON memory_branches (tenant_id, created_at DESC, id);
CREATE INDEX memory_branches_snapshot ON memory_branches (tenant_id, snapshot_id);

CREATE TABLE memory_branch_changes (
    tenant_id                UUID NOT NULL,
    branch_id                UUID NOT NULL,
    snapshot_id              UUID NOT NULL,
    -- For `add`, also the branch-local memory id.
    id                       UUID NOT NULL,
    kind                     TEXT NOT NULL CHECK (kind IN ('add', 'override', 'hide')),
    -- The captured memory (override, hide) and the captured version it was made against.
    target_id                UUID NULL,
    base_version             INTEGER NULL CHECK (base_version IS NULL OR base_version >= 1),
    revision                 INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1),
    created_by               UUID NOT NULL,
    created_at               TIMESTAMPTZ NOT NULL,
    updated_at               TIMESTAMPTZ NOT NULL,
    -- Memory fields. `add`: the new memory. `override`: NULL = keep the captured value.
    -- `hide`: all NULL.
    memory_type              TEXT NULL,
    content                  TEXT NULL,
    metadata                 JSONB NULL,
    embedding                vector NULL,
    embedding_dim            INTEGER NULL,
    embedding_model          TEXT NULL,
    embedding_model_version  TEXT NULL,
    user_id                  TEXT NULL,
    source                   TEXT NULL,
    provenance               JSONB NULL,
    confidence               REAL NULL,
    importance               REAL NULL,
    visibility               TEXT NULL CHECK (visibility IS NULL OR visibility IN ('private', 'tenant')),
    occurred_at              TIMESTAMPTZ NULL,
    valid_from               TIMESTAMPTZ NULL,
    valid_to                 TIMESTAMPTZ NULL,
    fact_entity              TEXT NULL,
    fact_attribute           TEXT NULL,
    fact_value               TEXT NULL,
    -- Counted against the per-branch storage quota.
    stored_bytes             INTEGER NOT NULL DEFAULT 0 CHECK (stored_bytes >= 0),
    -- Set once, when the change is merged into authoritative memory.
    applied_at               TIMESTAMPTZ NULL,
    applied_by               UUID NULL,
    applied_memory_id        UUID NULL,
    applied_version          INTEGER NULL,
    PRIMARY KEY (tenant_id, branch_id, id),
    FOREIGN KEY (tenant_id, branch_id, snapshot_id)
        REFERENCES memory_branches (tenant_id, id, snapshot_id) ON DELETE CASCADE,
    -- Overrides and hides target a captured item of THIS branch's snapshot. Purge (or
    -- any removal of the item) removes the change. MATCH SIMPLE: `add` rows (NULL
    -- target) are not checked.
    FOREIGN KEY (tenant_id, snapshot_id, target_id)
        REFERENCES memory_snapshot_items (tenant_id, snapshot_id, memory_id) ON DELETE CASCADE,
    CHECK ((kind = 'add') = (target_id IS NULL)),
    CHECK ((kind = 'add') = (base_version IS NULL)),
    CHECK (kind <> 'add' OR (memory_type IS NOT NULL AND content IS NOT NULL
        AND metadata IS NOT NULL AND provenance IS NOT NULL AND confidence IS NOT NULL
        AND importance IS NOT NULL AND visibility IS NOT NULL AND valid_from IS NOT NULL)),
    CHECK (kind <> 'hide' OR (content IS NULL AND metadata IS NULL AND embedding IS NULL
        AND confidence IS NULL AND importance IS NULL AND fact_entity IS NULL)),
    CHECK ((embedding IS NULL) = (embedding_dim IS NULL)),
    CHECK (embedding IS NULL OR (embedding_model IS NOT NULL AND content IS NOT NULL)),
    CHECK ((fact_entity IS NULL) = (fact_attribute IS NULL)
        AND (fact_entity IS NULL) = (fact_value IS NULL)),
    CHECK ((applied_at IS NULL) = (applied_memory_id IS NULL)
        AND (applied_at IS NULL) = (applied_version IS NULL)
        AND (applied_at IS NULL) = (applied_by IS NULL))
);
-- At most one change per captured memory and branch.
CREATE UNIQUE INDEX memory_branch_changes_target
    ON memory_branch_changes (tenant_id, branch_id, target_id) WHERE target_id IS NOT NULL;
-- Serves the item cascade (purge, snapshot item removal).
CREATE INDEX memory_branch_changes_item
    ON memory_branch_changes (tenant_id, snapshot_id, target_id) WHERE target_id IS NOT NULL;

ALTER TABLE memory_branches ENABLE ROW LEVEL SECURITY;
ALTER TABLE memory_branches FORCE ROW LEVEL SECURITY;
CREATE POLICY memory_branches_tenant_isolation ON memory_branches
    USING (tenant_id = NULLIF(current_setting('cognivex.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('cognivex.tenant_id', true), '')::uuid);

ALTER TABLE memory_branch_changes ENABLE ROW LEVEL SECURITY;
ALTER TABLE memory_branch_changes FORCE ROW LEVEL SECURITY;
CREATE POLICY memory_branch_changes_tenant_isolation ON memory_branch_changes
    USING (tenant_id = NULLIF(current_setting('cognivex.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('cognivex.tenant_id', true), '')::uuid);

-- Least privilege for every grantee except the owner: no TRUNCATE anywhere. Branches and
-- their changes are a mutable workspace (edit, revert, delete, mark applied), so the
-- application keeps SELECT, INSERT, UPDATE and DELETE on them.
DO $$
DECLARE
    spec record;
    g record;
BEGIN
    FOR spec IN
        SELECT * FROM (VALUES
            ('memory_branches',       'TRUNCATE'),
            ('memory_branch_changes', 'TRUNCATE')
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
