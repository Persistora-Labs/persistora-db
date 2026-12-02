-- Cognivex DB v0.1 initial schema.
-- Requires PostgreSQL >= 15 and pgvector >= 0.7 (0.8+ recommended for iterative index scans).

CREATE EXTENSION IF NOT EXISTS vector;

-- ---------------------------------------------------------------- identities
CREATE TABLE tenants (
    id          UUID PRIMARY KEY,
    name        TEXT NOT NULL UNIQUE CHECK (char_length(name) BETWEEN 1 AND 128),
    created_at  TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp()
);

CREATE TABLE agents (
    id                     UUID PRIMARY KEY,
    tenant_id              UUID NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    name                   TEXT NOT NULL CHECK (char_length(name) BETWEEN 1 AND 128),
    role                   TEXT NOT NULL CHECK (role IN ('admin', 'writer', 'reader')),
    rate_limit_per_minute  INTEGER NOT NULL DEFAULT 600 CHECK (rate_limit_per_minute > 0),
    query_timeout_ms       INTEGER NOT NULL DEFAULT 5000 CHECK (query_timeout_ms BETWEEN 10 AND 60000),
    disabled               BOOLEAN NOT NULL DEFAULT FALSE,
    created_by             UUID NULL,
    created_at             TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    UNIQUE (tenant_id, name),
    UNIQUE (tenant_id, id)
);

CREATE TABLE api_keys (
    id          UUID PRIMARY KEY,
    tenant_id   UUID NOT NULL,
    agent_id    UUID NOT NULL,
    key_prefix  TEXT NOT NULL,
    key_hash    BYTEA NOT NULL UNIQUE CHECK (octet_length(key_hash) = 32),
    created_at  TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    revoked_at  TIMESTAMPTZ NULL,
    FOREIGN KEY (tenant_id, agent_id) REFERENCES agents(tenant_id, id) ON DELETE CASCADE
);

-- ---------------------------------------------------------------- memories (current state)
CREATE TABLE memories (
    id                       UUID PRIMARY KEY,
    tenant_id                UUID NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    agent_id                 UUID NOT NULL,
    user_id                  TEXT NULL,
    memory_type              TEXT NOT NULL CHECK (memory_type IN ('episodic', 'semantic', 'procedural', 'working')),
    content                  TEXT NOT NULL,
    metadata                 JSONB NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(metadata) = 'object'),
    embedding                vector NULL,
    embedding_dim            INTEGER NULL,
    embedding_model          TEXT NULL,
    embedding_model_version  TEXT NULL,
    source                   TEXT NULL,
    provenance               JSONB NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(provenance) = 'object'),
    confidence               REAL NOT NULL DEFAULT 1.0 CHECK (confidence >= 0 AND confidence <= 1),
    importance               REAL NOT NULL DEFAULT 0.5 CHECK (importance >= 0 AND importance <= 1),
    visibility               TEXT NOT NULL DEFAULT 'private' CHECK (visibility IN ('private', 'tenant')),
    occurred_at              TIMESTAMPTZ NULL,
    valid_from               TIMESTAMPTZ NOT NULL,
    valid_to                 TIMESTAMPTZ NULL,
    expires_at               TIMESTAMPTZ NULL,
    content_hash             BYTEA NOT NULL,
    idempotency_key          TEXT NULL,
    request_hash             BYTEA NULL,
    version                  INTEGER NOT NULL DEFAULT 1 CHECK (version >= 1),
    created_at               TIMESTAMPTZ NOT NULL,
    updated_at               TIMESTAMPTZ NOT NULL,
    deleted_at               TIMESTAMPTZ NULL,
    search_tsv               tsvector GENERATED ALWAYS AS (to_tsvector('english', content)) STORED,
    FOREIGN KEY (tenant_id, agent_id) REFERENCES agents(tenant_id, id) ON DELETE CASCADE,
    CHECK ((embedding IS NULL) = (embedding_dim IS NULL)),
    CHECK (embedding IS NULL OR embedding_model IS NOT NULL),
    CHECK (valid_to IS NULL OR valid_to > valid_from)
);

CREATE UNIQUE INDEX memories_idempotency_key
    ON memories (tenant_id, agent_id, idempotency_key) WHERE idempotency_key IS NOT NULL;
CREATE INDEX memories_tenant_agent_created
    ON memories (tenant_id, agent_id, created_at DESC) WHERE deleted_at IS NULL;
CREATE INDEX memories_tenant_created
    ON memories (tenant_id, created_at DESC) WHERE deleted_at IS NULL;
CREATE INDEX memories_dedup
    ON memories (tenant_id, agent_id, memory_type, content_hash) WHERE deleted_at IS NULL;
CREATE INDEX memories_search_tsv ON memories USING gin (search_tsv);
CREATE INDEX memories_metadata ON memories USING gin (metadata jsonb_path_ops);
CREATE INDEX memories_expiry
    ON memories (expires_at) WHERE expires_at IS NOT NULL AND deleted_at IS NULL;

-- Approximate-nearest-neighbour indexes for common embedding sizes. The column is an
-- untyped `vector` so one table can hold several models; each index covers one size.
-- Other sizes are searched exactly (sequential scan within the tenant's rows).
CREATE INDEX memories_hnsw_384 ON memories
    USING hnsw ((embedding::vector(384)) vector_cosine_ops) WHERE embedding_dim = 384;
CREATE INDEX memories_hnsw_768 ON memories
    USING hnsw ((embedding::vector(768)) vector_cosine_ops) WHERE embedding_dim = 768;
CREATE INDEX memories_hnsw_1024 ON memories
    USING hnsw ((embedding::vector(1024)) vector_cosine_ops) WHERE embedding_dim = 1024;
CREATE INDEX memories_hnsw_1536 ON memories
    USING hnsw ((embedding::vector(1536)) vector_cosine_ops) WHERE embedding_dim = 1536;

-- ---------------------------------------------------------------- version history
-- Append-only bitemporal history. Transaction time: [recorded_at, superseded_at).
-- Valid time: [valid_from, valid_to). Event time: occurred_at.
CREATE TABLE memory_versions (
    memory_id                UUID NOT NULL,
    version                  INTEGER NOT NULL CHECK (version >= 1),
    tenant_id                UUID NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    agent_id                 UUID NOT NULL,
    change_kind              TEXT NOT NULL CHECK (change_kind IN ('create', 'update', 'delete', 'expire')),
    changed_by               UUID NULL,
    change_reason            TEXT NULL,
    user_id                  TEXT NULL,
    memory_type              TEXT NOT NULL,
    content                  TEXT NOT NULL,
    metadata                 JSONB NOT NULL,
    embedding                vector NULL,
    embedding_dim            INTEGER NULL,
    embedding_model          TEXT NULL,
    embedding_model_version  TEXT NULL,
    source                   TEXT NULL,
    provenance               JSONB NOT NULL,
    confidence               REAL NOT NULL,
    importance               REAL NOT NULL,
    visibility               TEXT NOT NULL,
    occurred_at              TIMESTAMPTZ NULL,
    valid_from               TIMESTAMPTZ NOT NULL,
    valid_to                 TIMESTAMPTZ NULL,
    expires_at               TIMESTAMPTZ NULL,
    created_at               TIMESTAMPTZ NOT NULL,
    recorded_at              TIMESTAMPTZ NOT NULL,
    superseded_at            TIMESTAMPTZ NULL,
    PRIMARY KEY (memory_id, version),
    CHECK (superseded_at IS NULL OR superseded_at >= recorded_at)
);

-- At most one current (non-superseded) version per memory.
CREATE UNIQUE INDEX memory_versions_one_current
    ON memory_versions (memory_id) WHERE superseded_at IS NULL;
CREATE INDEX memory_versions_tenant_recorded
    ON memory_versions (tenant_id, recorded_at);

-- ---------------------------------------------------------------- audit log
CREATE TABLE audit_events (
    id             BIGSERIAL PRIMARY KEY,
    tenant_id      UUID NULL,
    agent_id       UUID NULL,
    action         TEXT NOT NULL,
    resource_type  TEXT NULL,
    resource_id    UUID NULL,
    outcome        TEXT NOT NULL CHECK (outcome IN ('success', 'denied', 'error')),
    request_id     TEXT NULL,
    details        JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp()
);
CREATE INDEX audit_events_tenant_time ON audit_events (tenant_id, created_at);

-- Audit rows are append-only for the application. (A table owner can still drop the
-- trigger; ship audit events to external storage for stronger tamper evidence.)
CREATE FUNCTION cognivex_audit_append_only() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'audit_events is append-only';
END;
$$;
CREATE TRIGGER audit_events_no_update_delete
    BEFORE UPDATE OR DELETE ON audit_events
    FOR EACH ROW EXECUTE FUNCTION cognivex_audit_append_only();

-- ---------------------------------------------------------------- row-level security
-- Defense in depth: every application query also filters by tenant_id explicitly.
-- RLS guarantees that a missing filter cannot leak another tenant's rows. The app sets
-- `cognivex.tenant_id` per transaction (SET LOCAL semantics). System jobs (expiry
-- reaper) set `cognivex.bypass_rls = on`. FORCE makes the policy apply to the table
-- owner too; PostgreSQL superusers always bypass RLS, so never run the app as one.
ALTER TABLE memories ENABLE ROW LEVEL SECURITY;
ALTER TABLE memories FORCE ROW LEVEL SECURITY;
CREATE POLICY memories_tenant_isolation ON memories
    USING (
        tenant_id = NULLIF(current_setting('cognivex.tenant_id', true), '')::uuid
        OR current_setting('cognivex.bypass_rls', true) = 'on'
    )
    WITH CHECK (
        tenant_id = NULLIF(current_setting('cognivex.tenant_id', true), '')::uuid
        OR current_setting('cognivex.bypass_rls', true) = 'on'
    );

ALTER TABLE memory_versions ENABLE ROW LEVEL SECURITY;
ALTER TABLE memory_versions FORCE ROW LEVEL SECURITY;
CREATE POLICY memory_versions_tenant_isolation ON memory_versions
    USING (
        tenant_id = NULLIF(current_setting('cognivex.tenant_id', true), '')::uuid
        OR current_setting('cognivex.bypass_rls', true) = 'on'
    )
    WITH CHECK (
        tenant_id = NULLIF(current_setting('cognivex.tenant_id', true), '')::uuid
        OR current_setting('cognivex.bypass_rls', true) = 'on'
    );
