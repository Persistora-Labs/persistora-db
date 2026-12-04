-- v0.4: transactional change feed (`GET /v1/events`, `GET /v1/events/stream`).
--
-- Every memory change already writes a `memory_versions` row in the same transaction
-- (AGENTS.md invariant 4), and every relationship a `memory_relations` row. AFTER
-- INSERT triggers on those tables (and AFTER DELETE on `memories`, for admin purge)
-- append one content-free row to `memory_events` in the SAME transaction, so an event
-- exists if and only if its change committed. Because the triggers live in the
-- database, binaries that predate this migration (mixed-version rollout) also produce
-- events (AGENTS.md invariant 14).
--
-- Ordering. `seq` comes from an identity sequence, which is assigned at INSERT time,
-- not at commit: a transaction holding seq 10 can commit after one holding seq 11, so a
-- reader that paged by seq alone could skip seq 10 forever. Each row therefore also
-- records its transaction id (`txid`, xid8: 64-bit, no wraparound). Readers return
-- only rows whose transaction is older than their snapshot's xmin (every such
-- transaction has finished, so no further row can appear below that point) and order
-- by (txid, seq). A cursor (txid, seq) therefore never skips a row that commits later.
-- A long-running transaction anywhere in the cluster delays delivery (not correctness).
--
-- Events carry identifiers, a version number, the owner, visibility and the relation
-- type only: never content, facts, metadata or embeddings (AGENTS.md invariant 5).
--
-- Existing history is not backfilled: the feed starts when this migration runs.

CREATE TABLE memory_events (
    seq            BIGINT GENERATED ALWAYS AS IDENTITY,
    tenant_id      UUID NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    txid           xid8 NOT NULL DEFAULT pg_current_xact_id(),
    event_type     TEXT NOT NULL CHECK (octet_length(event_type) BETWEEN 1 AND 64),
    memory_id      UUID NOT NULL,
    version        INTEGER NULL,
    -- The memory's owner and visibility as recorded (authorization, see storage/events.rs).
    owner_id       UUID NULL,
    visibility     TEXT NULL,
    -- The agent that made the change (NULL for expiry and purge).
    actor_id       UUID NULL,
    -- relation.created only.
    related_id     UUID NULL,
    relation_type  TEXT NULL,
    relation_id    UUID NULL,
    occurred_at    TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (tenant_id, txid, seq)
);

CREATE INDEX memory_events_memory ON memory_events (tenant_id, memory_id);
CREATE INDEX memory_events_occurred ON memory_events (tenant_id, occurred_at);

ALTER TABLE memory_events ENABLE ROW LEVEL SECURITY;
ALTER TABLE memory_events FORCE ROW LEVEL SECURITY;
CREATE POLICY memory_events_tenant_isolation ON memory_events
    USING (tenant_id = NULLIF(current_setting('cognivex.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('cognivex.tenant_id', true), '')::uuid);

-- Retention: the highest (txid, seq) pruned per tenant. A cursor below it has missed
-- events and is answered with 410 `cursor_expired`.
CREATE TABLE memory_event_horizons (
    tenant_id  UUID PRIMARY KEY REFERENCES tenants(id) ON DELETE CASCADE,
    txid       xid8 NOT NULL,
    seq        BIGINT NOT NULL,
    pruned_at  TIMESTAMPTZ NOT NULL
);

ALTER TABLE memory_event_horizons ENABLE ROW LEVEL SECURITY;
ALTER TABLE memory_event_horizons FORCE ROW LEVEL SECURITY;
CREATE POLICY memory_event_horizons_tenant_isolation ON memory_event_horizons
    USING (tenant_id = NULLIF(current_setting('cognivex.tenant_id', true), '')::uuid)
    WITH CHECK (tenant_id = NULLIF(current_setting('cognivex.tenant_id', true), '')::uuid);

-- The triggers run as the invoking (runtime) role, under RLS, with the tenant already
-- set by the writer's tenant-scoped transaction.
CREATE FUNCTION cognivex_event_from_version() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO memory_events
        (tenant_id, event_type, memory_id, version, owner_id, visibility, actor_id, occurred_at)
    VALUES
        (NEW.tenant_id,
         CASE NEW.change_kind
             WHEN 'create' THEN 'memory.created'
             WHEN 'update' THEN 'memory.updated'
             WHEN 'delete' THEN 'memory.deleted'
             WHEN 'expire' THEN 'memory.expired'
             ELSE 'memory.' || NEW.change_kind
         END,
         NEW.memory_id, NEW.version, NEW.agent_id, NEW.visibility, NEW.changed_by,
         NEW.recorded_at);
    RETURN NULL;
END
$$;

CREATE TRIGGER memory_versions_emit_event
    AFTER INSERT ON memory_versions
    FOR EACH ROW EXECUTE FUNCTION cognivex_event_from_version();

CREATE FUNCTION cognivex_event_from_relation() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO memory_events
        (tenant_id, event_type, memory_id, actor_id, related_id, relation_type, relation_id,
         occurred_at)
    VALUES
        (NEW.tenant_id, 'relation.created', NEW.source_id, NEW.created_by, NEW.target_id,
         NEW.relation_type, NEW.id, NEW.created_at);
    RETURN NULL;
END
$$;

CREATE TRIGGER memory_relations_emit_event
    AFTER INSERT ON memory_relations
    FOR EACH ROW EXECUTE FUNCTION cognivex_event_from_relation();

-- Admin purge hard-deletes the memory row. Deleting a whole tenant cascades here too;
-- its events are removed by the same cascade, so none is written for it.
CREATE FUNCTION cognivex_event_from_purge() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF EXISTS (SELECT 1 FROM tenants WHERE id = OLD.tenant_id) THEN
        INSERT INTO memory_events
            (tenant_id, event_type, memory_id, version, owner_id, visibility, occurred_at)
        VALUES
            (OLD.tenant_id, 'memory.purged', OLD.id, OLD.version, OLD.agent_id,
             OLD.visibility, now());
    END IF;
    RETURN NULL;
END
$$;

CREATE TRIGGER memories_emit_purge_event
    AFTER DELETE ON memories
    FOR EACH ROW EXECUTE FUNCTION cognivex_event_from_purge();

-- Least privilege for every grantee except the owner (as in 20261202000004): events are
-- never updated; retention deletes them; horizons are only inserted and raised.
DO $$
DECLARE
    spec record;
    g record;
BEGIN
    FOR spec IN
        SELECT * FROM (VALUES
            ('memory_events',         'UPDATE, TRUNCATE'),
            ('memory_event_horizons', 'DELETE, TRUNCATE')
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
