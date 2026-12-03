-- v0.3: indexes for the audit read API (GET /v1/audit), additive only.
--
-- The endpoint pages newest-first by id within a tenant (`WHERE tenant_id = $1 ...
-- ORDER BY id DESC LIMIT n`), optionally for one agent, one action or one resource.
-- Without a matching index PostgreSQL either walks the primary key across every
-- tenant's events or reads and sorts all of the tenant's events, so a filter that
-- matches nothing (e.g. an unknown resource_id) costs a full scan per request.
--
-- * audit_events_tenant_id:          tenant feed (admins) and keyset paging (before_id)
-- * audit_events_tenant_agent_id:    non-admin callers (always their own events) and
--                                    the admin `actor` filter
-- * audit_events_tenant_resource_id: `resource_id` filter (partial: most events of a
--                                    tenant name a resource, pre-auth rows do not)
-- * audit_events_tenant_action_id:   `action` filter
--
-- sqlx runs each migration in a transaction, so these are plain (non-CONCURRENT)
-- CREATE INDEX statements that block writes to audit_events while they build.
-- Operators with a large audit_events table can pre-create them with
-- CREATE INDEX CONCURRENTLY (same names) before upgrading; IF NOT EXISTS then makes
-- this migration a no-op. Binaries that predate this migration keep working (additive).

CREATE INDEX IF NOT EXISTS audit_events_tenant_id
    ON audit_events (tenant_id, id DESC);
CREATE INDEX IF NOT EXISTS audit_events_tenant_agent_id
    ON audit_events (tenant_id, agent_id, id DESC);
CREATE INDEX IF NOT EXISTS audit_events_tenant_resource_id
    ON audit_events (tenant_id, resource_id, id DESC) WHERE resource_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS audit_events_tenant_action_id
    ON audit_events (tenant_id, action, id DESC);
