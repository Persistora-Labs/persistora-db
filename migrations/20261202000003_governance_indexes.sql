-- v0.2: indexes for agent governance and audit retention (additive only).
--
-- * api_keys_tenant_agent: key listing / rotation / revocation per agent
--   (GET/POST /v1/agents/{id}/keys) without scanning every key of the tenant.
-- * audit_events_created: time-bounded retention pruning (`cognivex-server prune-audit`)
--   and time-range export across tenants.
--
-- sqlx runs each migration in a transaction, so these are plain (non-CONCURRENT)
-- CREATE INDEX statements: they block writes to the table while they build. Both
-- tables are small in v0.1 installations; operators with a large audit_events table
-- can pre-create the index with CREATE INDEX CONCURRENTLY (same name) before
-- upgrading, and IF NOT EXISTS makes this migration a no-op for it.

CREATE INDEX IF NOT EXISTS api_keys_tenant_agent ON api_keys (tenant_id, agent_id);
CREATE INDEX IF NOT EXISTS audit_events_created ON audit_events (created_at);
