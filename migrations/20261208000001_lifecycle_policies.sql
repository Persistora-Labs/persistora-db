-- Memory lifecycle policies (v0.4): tenant configuration managed by admins. A policy is
-- structured criteria plus one action; it never acts by itself. Preview evaluates
-- policies read-only; apply is an explicit, authorized agent call that changes each
-- memory through the normal versioned write path (memory_versions + audit_events +
-- change-feed event in the same transaction). docs/LIFECYCLE.md, ADR 0014.
--
-- Additive: older binaries never read or write this table.

CREATE TABLE lifecycle_policies (
    tenant_id          UUID NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    id                 UUID NOT NULL,
    name               TEXT NOT NULL CHECK (char_length(name) BETWEEN 1 AND 128),
    action             TEXT NOT NULL CHECK (action IN ('expire', 'delete', 'lower_importance')),
    -- Validated criteria (cognivex-core LifecycleMatch); structured fields only.
    criteria           JSONB NOT NULL CHECK (jsonb_typeof(criteria) = 'object'),
    expire_after_hours INTEGER NULL CHECK (expire_after_hours BETWEEN 0 AND 8760),
    importance_factor  REAL NULL CHECK (importance_factor > 0 AND importance_factor < 1),
    enabled            BOOLEAN NOT NULL DEFAULT true,
    created_by         UUID NULL,
    created_at         TIMESTAMPTZ NOT NULL,
    updated_at         TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (tenant_id, id),
    UNIQUE (tenant_id, name),
    CHECK ((action = 'expire') = (expire_after_hours IS NOT NULL)),
    CHECK ((action = 'lower_importance') = (importance_factor IS NOT NULL))
);

ALTER TABLE lifecycle_policies ENABLE ROW LEVEL SECURITY;
ALTER TABLE lifecycle_policies FORCE ROW LEVEL SECURITY;
CREATE POLICY lifecycle_policies_tenant_isolation ON lifecycle_policies
    USING (tenant_id = NULLIF(current_setting('cognivex.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('cognivex.tenant_id', true), '')::uuid);

-- Supersession checks use the existing memory_relations_one_successor index.

-- Least privilege for every grantee except the owner: policies are never truncated.
DO $$
DECLARE
    g record;
BEGIN
    FOR g IN
        SELECT DISTINCT grantee
        FROM information_schema.role_table_grants
        WHERE table_schema = current_schema()
          AND table_name = 'lifecycle_policies'
          AND grantee <> 'PUBLIC'
          AND grantee <> (SELECT tableowner FROM pg_tables
                          WHERE schemaname = current_schema()
                            AND tablename = 'lifecycle_policies')
    LOOP
        EXECUTE format('REVOKE TRUNCATE ON lifecycle_policies FROM %I', g.grantee);
    END LOOP;
END
$$;
