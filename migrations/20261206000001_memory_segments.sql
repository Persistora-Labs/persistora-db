-- v0.3: memory segmentation (additive only; older binaries keep working against it).
--
-- A segment is a contiguous span [start_char, end_char) of its parent memory's content
-- (Unicode scalar offsets), produced deterministically by
-- cognivex_core::segmentation::segment(content, strategy, max_tokens, overlap_tokens).
-- Segments hold no authorization state of their own: every read joins the parent and
-- applies the parent's tenant, owner, visibility, deletion, expiry and validity rules,
-- so segments inherit access and lifecycle by construction.
--
-- Staleness: `memories.content_sha256` is the SHA-256 of the exact content (UTF-8),
-- maintained by a trigger on every insert and every update that sets `content`, so it
-- stays correct whichever binary writes (older binaries do not know the column).
-- (`content_hash` cannot serve: it hashes whitespace-normalized content for
-- deduplication, and a whitespace-only edit would shift segment offsets.) A segment
-- records the digest of the content it was cut from, and readers only use segments
-- whose `parent_content_sha256` equals the parent's current `content_sha256`: content
-- changed by any binary never surfaces stale text. Newer binaries replace a memory's
-- segments in the same transaction as the content update. Purge cascades.
--
-- The new column is nullable with no default (no table rewrite); existing rows stay
-- NULL until their next content write, and have no segments.
--
-- The runtime role may SELECT, INSERT and DELETE segments (replace on update); segments
-- are never UPDATEd, so UPDATE and TRUNCATE are revoked from every non-owner grantee.

ALTER TABLE memories ADD COLUMN content_sha256 BYTEA NULL;

CREATE OR REPLACE FUNCTION cognivex_content_sha256() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    NEW.content_sha256 := sha256(convert_to(NEW.content, 'UTF8'));
    RETURN NEW;
END
$$;

CREATE TRIGGER memories_content_sha256
    BEFORE INSERT OR UPDATE OF content, content_sha256 ON memories
    FOR EACH ROW EXECUTE FUNCTION cognivex_content_sha256();

CREATE TABLE memory_segments (
    id                       UUID PRIMARY KEY,
    tenant_id                UUID NOT NULL,
    memory_id                UUID NOT NULL,
    parent_content_sha256    BYTEA NOT NULL CHECK (octet_length(parent_content_sha256) = 32),
    seq                      INTEGER NOT NULL CHECK (seq >= 0),
    start_char               INTEGER NOT NULL CHECK (start_char >= 0),
    end_char                 INTEGER NOT NULL CHECK (end_char > start_char),
    content                  TEXT NOT NULL CHECK (content <> ''),
    approx_tokens            INTEGER NOT NULL CHECK (approx_tokens >= 1),
    strategy                 TEXT NOT NULL CHECK (strategy IN ('sentence', 'paragraph', 'turn')),
    max_tokens               INTEGER NOT NULL CHECK (max_tokens BETWEEN 16 AND 2048),
    overlap_tokens           INTEGER NOT NULL
                               CHECK (overlap_tokens >= 0 AND overlap_tokens <= max_tokens / 2),
    embedding                vector NULL,
    embedding_dim            INTEGER NULL,
    embedding_model          TEXT NULL,
    embedding_model_version  TEXT NULL,
    search_tsv               tsvector GENERATED ALWAYS AS (to_tsvector('english', content)) STORED,
    created_at               TIMESTAMPTZ NOT NULL,
    CHECK ((embedding IS NULL) = (embedding_dim IS NULL)),
    CHECK ((embedding IS NULL) = (embedding_model IS NULL)),
    CHECK (embedding IS NULL OR vector_dims(embedding) = embedding_dim),
    UNIQUE (tenant_id, memory_id, parent_content_sha256, seq),
    FOREIGN KEY (tenant_id, memory_id) REFERENCES memories (tenant_id, id) ON DELETE CASCADE
);

CREATE INDEX memory_segments_search_tsv ON memory_segments USING gin (search_tsv);
CREATE INDEX memory_segments_hnsw_384 ON memory_segments
    USING hnsw ((embedding::vector(384)) vector_cosine_ops) WHERE embedding_dim = 384;
CREATE INDEX memory_segments_hnsw_768 ON memory_segments
    USING hnsw ((embedding::vector(768)) vector_cosine_ops) WHERE embedding_dim = 768;
CREATE INDEX memory_segments_hnsw_1024 ON memory_segments
    USING hnsw ((embedding::vector(1024)) vector_cosine_ops) WHERE embedding_dim = 1024;
CREATE INDEX memory_segments_hnsw_1536 ON memory_segments
    USING hnsw ((embedding::vector(1536)) vector_cosine_ops) WHERE embedding_dim = 1536;

ALTER TABLE memory_segments ENABLE ROW LEVEL SECURITY;
ALTER TABLE memory_segments FORCE ROW LEVEL SECURITY;
CREATE POLICY memory_segments_tenant_isolation ON memory_segments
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
          AND table_name = 'memory_segments'
          AND privilege_type IN ('UPDATE', 'TRUNCATE')
          AND grantee <> 'PUBLIC'
          AND grantee <> (SELECT tableowner FROM pg_tables
                          WHERE schemaname = current_schema() AND tablename = 'memory_segments')
    LOOP
        EXECUTE format('REVOKE UPDATE, TRUNCATE ON memory_segments FROM %I', g.grantee);
    END LOOP;
END
$$;
