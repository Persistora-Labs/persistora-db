//! Row <-> domain mapping. Column lists are constants so every query selects the same shape.

use crate::{Result, StoreError};
use chrono::{DateTime, Utc};
use cognivex_core::{ChangeKind, Memory, MemoryVersion};
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;

/// Columns of `memories`, aliased by `m`.
pub const MEM_COLS: &str = "m.id, m.tenant_id, m.agent_id, m.user_id, m.memory_type, m.content, \
    m.metadata, m.embedding, m.embedding_dim, m.embedding_model, m.embedding_model_version, \
    m.source, m.provenance, m.confidence, m.importance, m.visibility, m.occurred_at, \
    m.valid_from, m.valid_to, m.expires_at, m.version, m.created_at, m.updated_at, m.deleted_at";

/// Columns of `memory_versions` (aliased `m`) shaped like `MEM_COLS` plus history fields.
pub const VER_COLS: &str = "m.memory_id AS id, m.tenant_id, m.agent_id, m.user_id, \
    m.memory_type, m.content, m.metadata, m.embedding, m.embedding_dim, m.embedding_model, \
    m.embedding_model_version, m.source, m.provenance, m.confidence, m.importance, \
    m.visibility, m.occurred_at, m.valid_from, m.valid_to, m.expires_at, m.version, \
    m.created_at, m.recorded_at AS updated_at, \
    CASE WHEN m.change_kind IN ('delete', 'expire') THEN m.recorded_at END AS deleted_at, \
    m.change_kind, m.changed_by, m.change_reason, m.recorded_at, m.superseded_at";

/// Copies the current `memories` row into `memory_versions`.
/// Binds: $1 change_kind, $2 changed_by, $3 change_reason, $4 recorded_at, $5 memory id.
pub const SNAPSHOT_SQL: &str = "INSERT INTO memory_versions (memory_id, version, tenant_id, \
    agent_id, change_kind, changed_by, change_reason, user_id, memory_type, content, metadata, \
    embedding, embedding_dim, embedding_model, embedding_model_version, source, provenance, \
    confidence, importance, visibility, occurred_at, valid_from, valid_to, expires_at, \
    created_at, recorded_at, superseded_at) \
    SELECT id, version, tenant_id, agent_id, $1, $2, $3, user_id, memory_type, content, \
    metadata, embedding, embedding_dim, embedding_model, embedding_model_version, source, \
    provenance, confidence, importance, visibility, occurred_at, valid_from, valid_to, \
    expires_at, created_at, $4, NULL FROM memories WHERE id = $5";

fn parse<T: std::str::FromStr<Err = String>>(s: &str) -> Result<T> {
    s.parse::<T>()
        .map_err(|e| StoreError::Database(sqlx::Error::Decode(e.into())))
}

pub fn memory_from_row(row: &PgRow) -> Result<Memory> {
    let embedding: Option<pgvector::Vector> = row.try_get("embedding")?;
    let memory_type: String = row.try_get("memory_type")?;
    let visibility: String = row.try_get("visibility")?;
    Ok(Memory {
        id: row.try_get("id")?,
        tenant_id: row.try_get("tenant_id")?,
        agent_id: row.try_get("agent_id")?,
        user_id: row.try_get("user_id")?,
        memory_type: parse(&memory_type)?,
        content: row.try_get("content")?,
        metadata: row.try_get("metadata")?,
        embedding: embedding.map(|v| v.to_vec()),
        embedding_dim: row.try_get("embedding_dim")?,
        embedding_model: row.try_get("embedding_model")?,
        embedding_model_version: row.try_get("embedding_model_version")?,
        source: row.try_get("source")?,
        provenance: row.try_get("provenance")?,
        confidence: row.try_get("confidence")?,
        importance: row.try_get("importance")?,
        visibility: parse(&visibility)?,
        occurred_at: row.try_get("occurred_at")?,
        valid_from: row.try_get("valid_from")?,
        valid_to: row.try_get("valid_to")?,
        expires_at: row.try_get("expires_at")?,
        version: row.try_get("version")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
        deleted_at: row.try_get("deleted_at")?,
    })
}

pub fn version_from_row(row: &PgRow) -> Result<MemoryVersion> {
    let memory = memory_from_row(row)?;
    let kind: String = row.try_get("change_kind")?;
    let change_kind: ChangeKind = parse(&kind)?;
    let recorded_at: DateTime<Utc> = row.try_get("recorded_at")?;
    let superseded_at: Option<DateTime<Utc>> = row.try_get("superseded_at")?;
    let changed_by: Option<Uuid> = row.try_get("changed_by")?;
    Ok(MemoryVersion {
        memory_id: memory.id,
        version: memory.version,
        change_kind,
        changed_by,
        change_reason: row.try_get("change_reason")?,
        recorded_at,
        superseded_at,
        memory,
    })
}

pub fn strip_embedding(mut m: Memory, include: bool) -> Memory {
    if !include {
        m.embedding = None;
    }
    m
}
