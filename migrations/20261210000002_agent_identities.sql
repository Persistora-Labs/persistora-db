-- OIDC identity bindings (Phase 10; ADR 0016, docs/AUTHENTICATION.md).
--
-- A binding says: a JWT access token from `issuer` whose `sub` is `subject` acts as
-- this agent. It is the only way a token reaches an identity: tokens never select a
-- tenant or agent by claim. Tenant admins create and revoke bindings for their own
-- agents. One active binding per (issuer, subject) across all tenants, so a subject
-- can never be ambiguous.
--
-- Like api_keys, this table has no RLS: authentication resolves bindings before a
-- tenant is known. Every statement outside authentication filters by tenant_id
-- explicitly. The runtime role never deletes bindings (revocation is an UPDATE), so
-- the history of who was bound when stays available to audits.
--
-- Additive: older binaries never read this table and keep accepting API keys only.

CREATE TABLE agent_identities (
    id          UUID PRIMARY KEY,
    tenant_id   UUID NOT NULL,
    agent_id    UUID NOT NULL,
    issuer      TEXT NOT NULL CHECK (char_length(issuer) BETWEEN 1 AND 512),
    subject     TEXT NOT NULL CHECK (octet_length(subject) BETWEEN 1 AND 256),
    created_by  UUID NULL,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    revoked_at  TIMESTAMPTZ NULL,
    FOREIGN KEY (tenant_id, agent_id) REFERENCES agents (tenant_id, id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX agent_identities_active
    ON agent_identities (issuer, subject) WHERE revoked_at IS NULL;
CREATE INDEX agent_identities_agent ON agent_identities (tenant_id, agent_id, created_at);

DO $$
DECLARE
    g record;
BEGIN
    FOR g IN
        SELECT DISTINCT grantee
        FROM information_schema.role_table_grants
        WHERE table_schema = current_schema()
          AND table_name = 'agent_identities'
          AND grantee <> 'PUBLIC'
          AND grantee <> (SELECT tableowner FROM pg_tables
                          WHERE schemaname = current_schema() AND tablename = 'agent_identities')
    LOOP
        EXECUTE format('REVOKE DELETE, TRUNCATE ON agent_identities FROM %I', g.grantee);
    END LOOP;
END
$$;
