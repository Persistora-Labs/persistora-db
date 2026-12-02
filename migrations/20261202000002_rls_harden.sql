-- Harden row-level security (review finding P1).
--
-- 1. Remove the `cognivex.bypass_rls` escape hatch. Any session can set a custom GUC,
--    so a policy that trusts one lets the runtime role disable tenant isolation for
--    itself (e.g. after an injection bug). Maintenance jobs now run tenant by tenant
--    inside tenant-scoped transactions instead, so no role needs a bypass.
-- 2. Least privilege on the audit log: only the table owner (the migration role) keeps
--    UPDATE/DELETE/TRUNCATE; every other grantee is limited to INSERT/SELECT. The
--    append-only trigger stays as a second layer.
-- 3. Index for the per-tenant expiry scan.
--
-- Deployments should run migrations as an owner role and serve as a separate DML-only
-- runtime role (see deploy/sql/roles.sql and docs/SECURITY_MODEL.md).

DROP POLICY memories_tenant_isolation ON memories;
CREATE POLICY memories_tenant_isolation ON memories
    USING (tenant_id = NULLIF(current_setting('cognivex.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('cognivex.tenant_id', true), '')::uuid);

DROP POLICY memory_versions_tenant_isolation ON memory_versions;
CREATE POLICY memory_versions_tenant_isolation ON memory_versions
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
          AND table_name = 'audit_events'
          AND privilege_type IN ('UPDATE', 'DELETE', 'TRUNCATE')
          AND grantee <> 'PUBLIC'
          AND grantee <> (SELECT tableowner FROM pg_tables
                          WHERE schemaname = current_schema() AND tablename = 'audit_events')
    LOOP
        EXECUTE format('REVOKE UPDATE, DELETE, TRUNCATE ON audit_events FROM %I', g.grantee);
    END LOOP;
END
$$;

CREATE INDEX memories_tenant_expiry
    ON memories (tenant_id, expires_at) WHERE expires_at IS NOT NULL AND deleted_at IS NULL;
