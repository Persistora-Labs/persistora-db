//! The virtual tables and columns the SQL interface exposes. This is the allowlist: a
//! name that is not here does not exist for a query, whatever PostgreSQL holds. Each
//! column maps to a compile-time constant SQL expression over a fixed table alias; the
//! storage layer adds the authorization predicates for the table.
//!
//! Never exposed: `tenant_id`, embeddings, content hashes, idempotency keys, request
//! hashes, API keys or key hashes, metadata/provenance JSON, audit `details`.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// Value type of a column (and of a result column).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ColType {
    Uuid,
    Text,
    Integer,
    Float,
    Boolean,
    Timestamp,
}

#[derive(Debug, PartialEq)]
pub struct ColumnDef {
    pub name: &'static str,
    /// SQL expression over the table's fixed alias (compile-time constant).
    pub sql: &'static str,
    pub ty: ColType,
    /// For text columns with a closed set of values (checked before execution).
    pub values: Option<&'static [&'static str]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Table {
    Memories,
    MemoryVersions,
    MemoryRelationships,
    MemorySegments,
    Agents,
    AuditEvents,
}

pub const TABLES: &[Table] = &[
    Table::Memories,
    Table::MemoryVersions,
    Table::MemoryRelationships,
    Table::MemorySegments,
    Table::Agents,
    Table::AuditEvents,
];

const MEMORY_TYPES: &[&str] = &["episodic", "semantic", "procedural", "working"];
const VISIBILITIES: &[&str] = &["private", "tenant"];
const CHANGE_KINDS: &[&str] = &["create", "update", "delete", "expire"];
const RELATION_TYPES: &[&str] = &[
    "supersedes",
    "contradicts",
    "supports",
    "derived_from",
    "related_to",
    "duplicate_of",
];
const ROLES: &[&str] = &["admin", "writer", "reader"];
const OUTCOMES: &[&str] = &["success", "denied", "error"];
const STRATEGIES: &[&str] = &["sentence", "paragraph", "turn"];

const fn col(name: &'static str, sql: &'static str, ty: ColType) -> ColumnDef {
    ColumnDef {
        name,
        sql,
        ty,
        values: None,
    }
}

const fn enum_col(
    name: &'static str,
    sql: &'static str,
    values: &'static [&'static str],
) -> ColumnDef {
    ColumnDef {
        name,
        sql,
        ty: ColType::Text,
        values: Some(values),
    }
}

use ColType::*;

const MEMORY_COLUMNS: &[ColumnDef] = &[
    col("id", "m.id", Uuid),
    col("agent_id", "m.agent_id", Uuid),
    col("user_id", "m.user_id", Text),
    enum_col("memory_type", "m.memory_type", MEMORY_TYPES),
    col("content", "m.content", Text),
    col("entity", "m.fact_entity", Text),
    col("attribute", "m.fact_attribute", Text),
    col("value", "m.fact_value", Text),
    col("source", "m.source", Text),
    col("confidence", "m.confidence", Float),
    col("importance", "m.importance", Float),
    enum_col("visibility", "m.visibility", VISIBILITIES),
    col("occurred_at", "m.occurred_at", Timestamp),
    col("valid_from", "m.valid_from", Timestamp),
    col("valid_to", "m.valid_to", Timestamp),
    col("expires_at", "m.expires_at", Timestamp),
    col("version", "m.version", Integer),
    col("embedding_model", "m.embedding_model", Text),
    col("embedding_dim", "m.embedding_dim", Integer),
    col("created_at", "m.created_at", Timestamp),
    col("updated_at", "m.updated_at", Timestamp),
];

const VERSION_COLUMNS: &[ColumnDef] = &[
    col("memory_id", "v.memory_id", Uuid),
    col("version", "v.version", Integer),
    enum_col("change_kind", "v.change_kind", CHANGE_KINDS),
    col("changed_by", "v.changed_by", Uuid),
    col("change_reason", "v.change_reason", Text),
    col("agent_id", "v.agent_id", Uuid),
    col("user_id", "v.user_id", Text),
    enum_col("memory_type", "v.memory_type", MEMORY_TYPES),
    col("content", "v.content", Text),
    col("entity", "v.fact_entity", Text),
    col("attribute", "v.fact_attribute", Text),
    col("value", "v.fact_value", Text),
    col("source", "v.source", Text),
    col("confidence", "v.confidence", Float),
    col("importance", "v.importance", Float),
    enum_col("visibility", "v.visibility", VISIBILITIES),
    col("occurred_at", "v.occurred_at", Timestamp),
    col("valid_from", "v.valid_from", Timestamp),
    col("valid_to", "v.valid_to", Timestamp),
    col("expires_at", "v.expires_at", Timestamp),
    col("created_at", "v.created_at", Timestamp),
    col("recorded_at", "v.recorded_at", Timestamp),
    col("superseded_at", "v.superseded_at", Timestamp),
];

const RELATION_COLUMNS: &[ColumnDef] = &[
    col("id", "r.id", Uuid),
    col("source_id", "r.source_id", Uuid),
    col("target_id", "r.target_id", Uuid),
    enum_col("relation_type", "r.relation_type", RELATION_TYPES),
    col("created_by", "r.created_by", Uuid),
    col("reason", "r.reason", Text),
    col("confidence", "r.confidence", Float),
    col("created_at", "r.created_at", Timestamp),
];

const SEGMENT_COLUMNS: &[ColumnDef] = &[
    col("id", "g.id", Uuid),
    col("memory_id", "g.memory_id", Uuid),
    col("seq", "g.seq", Integer),
    col("start_char", "g.start_char", Integer),
    col("end_char", "g.end_char", Integer),
    col("content", "g.content", Text),
    col("approx_tokens", "g.approx_tokens", Integer),
    enum_col("strategy", "g.strategy", STRATEGIES),
    col("embedding_model", "g.embedding_model", Text),
    col("created_at", "g.created_at", Timestamp),
];

const AGENT_COLUMNS: &[ColumnDef] = &[
    col("id", "a.id", Uuid),
    col("name", "a.name", Text),
    enum_col("role", "a.role", ROLES),
    col("disabled", "a.disabled", Boolean),
    col("rate_limit_per_minute", "a.rate_limit_per_minute", Integer),
    col("query_timeout_ms", "a.query_timeout_ms", Integer),
    col("created_by", "a.created_by", Uuid),
    col("created_at", "a.created_at", Timestamp),
];

const AUDIT_COLUMNS: &[ColumnDef] = &[
    col("id", "e.id", Integer),
    col("agent_id", "e.agent_id", Uuid),
    col("action", "e.action", Text),
    col("resource_type", "e.resource_type", Text),
    col("resource_id", "e.resource_id", Uuid),
    enum_col("outcome", "e.outcome", OUTCOMES),
    col("request_id", "e.request_id", Text),
    col("created_at", "e.created_at", Timestamp),
];

impl Table {
    pub fn name(self) -> &'static str {
        match self {
            Self::Memories => "memories",
            Self::MemoryVersions => "memory_versions",
            Self::MemoryRelationships => "memory_relationships",
            Self::MemorySegments => "memory_segments",
            Self::Agents => "agents",
            Self::AuditEvents => "audit_events",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        TABLES.iter().copied().find(|t| t.name() == name)
    }

    pub fn columns(self) -> &'static [ColumnDef] {
        match self {
            Self::Memories => MEMORY_COLUMNS,
            Self::MemoryVersions => VERSION_COLUMNS,
            Self::MemoryRelationships => RELATION_COLUMNS,
            Self::MemorySegments => SEGMENT_COLUMNS,
            Self::Agents => AGENT_COLUMNS,
            Self::AuditEvents => AUDIT_COLUMNS,
        }
    }

    pub fn column(self, name: &str) -> Option<&'static ColumnDef> {
        self.columns().iter().find(|c| c.name == name)
    }

    /// Unique key, appended to every ORDER BY so the result order is total
    /// (deterministic pagination).
    pub fn key(self) -> &'static [&'static str] {
        match self {
            Self::MemoryVersions => &["memory_id", "version"],
            _ => &["id"],
        }
    }

    /// Columns returned by `SELECT *` (content columns included; all are allowlisted).
    pub fn star(self) -> &'static [ColumnDef] {
        self.columns()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique_and_keys_exist() {
        for t in TABLES {
            let cols = t.columns();
            for (i, c) in cols.iter().enumerate() {
                assert!(
                    cols[i + 1..].iter().all(|d| d.name != c.name),
                    "{}.{}",
                    t.name(),
                    c.name
                );
                // Every SQL fragment is a qualified column reference: alias, dot, name.
                assert!(
                    c.sql.len() > 2
                        && c.sql.as_bytes()[1] == b'.'
                        && c.sql
                            .bytes()
                            .all(|b| b.is_ascii_lowercase() || b == b'.' || b == b'_'),
                    "{}",
                    c.sql
                );
            }
            for k in t.key() {
                assert!(t.column(k).is_some(), "{}.{k}", t.name());
            }
            assert_eq!(Table::from_name(t.name()), Some(*t));
        }
    }

    #[test]
    fn secrets_and_internals_are_not_columns() {
        for t in TABLES {
            for c in t.columns() {
                for banned in [
                    "tenant",
                    "embedding)",
                    "hash",
                    "sha256",
                    "idempotency",
                    "key",
                    "metadata",
                    "provenance",
                    "details",
                    "search_tsv",
                ] {
                    assert!(
                        !c.sql.contains(banned),
                        "{}.{} -> {}",
                        t.name(),
                        c.name,
                        c.sql
                    );
                }
            }
        }
    }
}
