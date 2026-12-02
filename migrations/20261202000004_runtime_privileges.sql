-- v0.2: narrow the runtime role's table privileges to what the application uses
-- (review finding, v0.2 audit).
--
-- deploy/sql/roles.sql grants SELECT/INSERT/UPDATE/DELETE on every owner-created table
-- to the runtime role via default privileges. The application never deletes or
-- updates tenants, never deletes agents or API keys (disable/revoke are UPDATEs), and
-- never writes the migration ledger. A compromised runtime role (e.g. through an
-- injection bug) could otherwise:
--   * DELETE FROM tenants          -> ON DELETE CASCADE wipes every tenant's data
--     (tenants/agents/api_keys have no RLS: authentication looks keys up across tenants)
--   * DELETE FROM agents/api_keys  -> lock tenants out
--   * write _sqlx_migrations       -> fake or hide schema state (readiness, upgrades)
--
-- Privileges are revoked from every grantee except the table owner, as in
-- 20261202000002 for audit_events, so this works whatever the runtime role is named.
-- Purge (hard delete of memories/memory_versions) keeps DELETE on those two tables.

DO $$
DECLARE
    spec record;
    g record;
BEGIN
    FOR spec IN
        SELECT * FROM (VALUES
            ('tenants',          'UPDATE, DELETE, TRUNCATE'),
            ('agents',           'DELETE, TRUNCATE'),
            ('api_keys',         'DELETE, TRUNCATE'),
            ('_sqlx_migrations', 'INSERT, UPDATE, DELETE, TRUNCATE')
        ) AS t(tbl, privs)
    LOOP
        FOR g IN
            SELECT DISTINCT grantee
            FROM information_schema.role_table_grants
            WHERE table_schema = current_schema()
              AND table_name = spec.tbl
              AND grantee <> 'PUBLIC'
              AND grantee <> (SELECT tableowner FROM pg_tables
                              WHERE schemaname = current_schema() AND tablename = spec.tbl)
        LOOP
            EXECUTE format('REVOKE %s ON %I FROM %I', spec.privs, spec.tbl, g.grantee);
        END LOOP;
    END LOOP;
END
$$;
