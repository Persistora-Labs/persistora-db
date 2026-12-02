//! Wire types for the versioned REST API (`/v1`). Shared by server, client, CLI and MCP.

use crate::model::{Agent, Memory, MemoryType, MemoryVersion, Role, Visibility};
use crate::ranking::{Fusion, RankWeights, ScoreBreakdown};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Deserializer, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

/// Distinguishes "field absent" (`None`) from "field explicitly null" (`Some(None)`) in PATCH bodies.
fn double_option<'de, T, D>(de: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Option::<T>::deserialize(de).map(Some)
}

// ---------- admin / agents ----------

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateTenantRequest {
    pub name: String,
    /// Name of the initial admin agent (default `admin`).
    #[serde(default)]
    pub admin_agent_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CreateTenantResponse {
    pub tenant_id: Uuid,
    pub tenant_name: String,
    pub admin_agent: Agent,
    /// Shown exactly once. Store it securely; only a SHA-256 hash is persisted.
    pub api_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateAgentRequest {
    pub name: String,
    pub role: Role,
    #[serde(default)]
    pub rate_limit_per_minute: Option<u32>,
    #[serde(default)]
    pub query_timeout_ms: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CreateAgentResponse {
    pub agent: Agent,
    /// Shown exactly once. Store it securely; only a SHA-256 hash is persisted.
    pub api_key: String,
}

/// Admin: change an agent's role, limits or enabled state. Absent fields are unchanged.
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateAgentRequest {
    #[serde(default)]
    pub role: Option<Role>,
    /// Per-agent request budget (token bucket, enforced per server replica).
    #[serde(default)]
    pub rate_limit_per_minute: Option<u32>,
    /// Per-agent query budget: PostgreSQL `statement_timeout` for its queries.
    #[serde(default)]
    pub query_timeout_ms: Option<u32>,
    /// Disabled agents cannot authenticate with any key (takes effect immediately on
    /// every replica: credentials are checked against the database on each request).
    #[serde(default)]
    pub disabled: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
pub struct ListAgentsParams {
    /// 1..=100, default 50.
    #[serde(default)]
    pub limit: Option<u32>,
    /// Cursor: return agents with an id greater than this one.
    #[serde(default)]
    pub after: Option<Uuid>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ListAgentsResponse {
    pub agents: Vec<Agent>,
    /// Pass as `after` to fetch the next page; absent on the last page.
    pub next_after: Option<Uuid>,
}

/// API key metadata. The key itself is never returned after creation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct ApiKeyInfo {
    pub id: Uuid,
    pub agent_id: Uuid,
    /// First 12 characters of the key (`cvx_` + 8 hex), for identification only.
    pub key_prefix: String,
    pub created_at: DateTime<Utc>,
    pub revoked_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ListApiKeysResponse {
    pub keys: Vec<ApiKeyInfo>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RotateApiKeyRequest {
    /// Revoke every other active key of the agent in the same transaction
    /// (default true). Set false for a zero-downtime rollover, then revoke the old
    /// key explicitly once clients have switched.
    #[serde(default)]
    pub revoke_existing: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RotateApiKeyResponse {
    pub key: ApiKeyInfo,
    /// Shown exactly once. Store it securely; only a SHA-256 hash is persisted.
    pub api_key: String,
    /// Number of previously active keys revoked by this rotation.
    pub revoked_keys: u32,
}

// ---------- memories ----------

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateMemoryRequest {
    pub memory_type: MemoryType,
    pub content: String,
    #[serde(default)]
    #[schema(value_type = Option<Object>)]
    pub metadata: Option<serde_json::Value>,
    /// Client-supplied embedding. If omitted and the server has an embedding provider
    /// configured, the server embeds `content`.
    #[serde(default)]
    pub embedding: Option<Vec<f32>>,
    /// Required when `embedding` is supplied.
    #[serde(default)]
    pub embedding_model: Option<String>,
    #[serde(default)]
    pub embedding_model_version: Option<String>,
    #[serde(default)]
    pub user_id: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    #[schema(value_type = Option<Object>)]
    pub provenance: Option<serde_json::Value>,
    /// 0.0..=1.0, default 1.0.
    #[serde(default)]
    pub confidence: Option<f32>,
    /// 0.0..=1.0, default 0.5.
    #[serde(default)]
    pub importance: Option<f32>,
    #[serde(default)]
    pub visibility: Option<Visibility>,
    #[serde(default)]
    pub occurred_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub valid_from: Option<DateTime<Utc>>,
    #[serde(default)]
    pub valid_to: Option<DateTime<Utc>>,
    /// Absolute expiry. Mutually exclusive with `ttl_seconds`.
    #[serde(default)]
    pub expires_at: Option<DateTime<Utc>>,
    /// Relative expiry. Mutually exclusive with `expires_at`.
    #[serde(default)]
    pub ttl_seconds: Option<i64>,
    /// Exactly-once creation key, unique per agent. May also be sent as the
    /// `Idempotency-Key` header.
    #[serde(default)]
    pub idempotency_key: Option<String>,
    /// If true (default), an identical live memory (same agent, type and content)
    /// is returned instead of creating a duplicate.
    #[serde(default)]
    pub deduplicate: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum WriteStatus {
    Created,
    /// Same idempotency key and identical request: original result returned.
    IdempotentReplay,
    /// Identical live memory already existed: it is returned unchanged.
    Deduplicated,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CreateMemoryResponse {
    pub status: WriteStatus,
    pub memory: Memory,
}

/// PATCH body. Absent fields are unchanged; `null` clears nullable fields.
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateMemoryRequest {
    /// Optimistic concurrency: fail with 409 if the current version differs.
    #[serde(default)]
    pub expected_version: Option<i32>,
    /// Free-text reason recorded in the version history (e.g. "user corrected").
    #[serde(default)]
    pub change_reason: Option<String>,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    #[schema(value_type = Option<Object>)]
    pub metadata: Option<serde_json::Value>,
    /// Replaces the embedding. If `content` changes without a new embedding, the old
    /// embedding is cleared (or recomputed when a server embedding provider is set).
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(value_type = Option<Vec<f32>>)]
    pub embedding: Option<Option<Vec<f32>>>,
    #[serde(default)]
    pub embedding_model: Option<String>,
    #[serde(default)]
    pub embedding_model_version: Option<String>,
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(value_type = Option<String>)]
    pub source: Option<Option<String>>,
    #[serde(default)]
    #[schema(value_type = Option<Object>)]
    pub provenance: Option<serde_json::Value>,
    #[serde(default)]
    pub confidence: Option<f32>,
    #[serde(default)]
    pub importance: Option<f32>,
    #[serde(default)]
    pub visibility: Option<Visibility>,
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(value_type = Option<DateTime<Utc>>)]
    pub occurred_at: Option<Option<DateTime<Utc>>>,
    #[serde(default)]
    pub valid_from: Option<DateTime<Utc>>,
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(value_type = Option<DateTime<Utc>>)]
    pub valid_to: Option<Option<DateTime<Utc>>>,
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(value_type = Option<DateTime<Utc>>)]
    pub expires_at: Option<Option<DateTime<Utc>>>,
}

impl UpdateMemoryRequest {
    pub fn is_noop(&self) -> bool {
        self.content.is_none()
            && self.metadata.is_none()
            && self.embedding.is_none()
            && self.embedding_model.is_none()
            && self.embedding_model_version.is_none()
            && self.source.is_none()
            && self.provenance.is_none()
            && self.confidence.is_none()
            && self.importance.is_none()
            && self.visibility.is_none()
            && self.occurred_at.is_none()
            && self.valid_from.is_none()
            && self.valid_to.is_none()
            && self.expires_at.is_none()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct GetMemoryParams {
    /// Transaction-time point: return the memory as it was recorded at this instant.
    #[serde(default)]
    pub as_of: Option<DateTime<Utc>>,
    #[serde(default)]
    pub include_embedding: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct DeleteMemoryParams {
    /// Hard-delete the memory and its entire version history. Admin role only.
    #[serde(default)]
    pub purge: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DeleteMemoryResponse {
    pub id: Uuid,
    pub purged: bool,
    /// Version number of the tombstone (soft delete only).
    pub version: Option<i32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ListVersionsParams {
    /// Page size, 1..=100 (default 50).
    #[serde(default)]
    pub limit: Option<u32>,
    /// Cursor: return versions strictly greater than this version number.
    #[serde(default)]
    pub after_version: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ListVersionsResponse {
    pub versions: Vec<MemoryVersion>,
    /// Pass as `after_version` to fetch the next page; `None` when exhausted.
    pub next_after_version: Option<i32>,
}

// ---------- search ----------

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchFilters {
    #[serde(default)]
    pub memory_types: Option<Vec<MemoryType>>,
    /// Restrict to memories owned by these agents (still subject to visibility rules).
    #[serde(default)]
    pub agent_ids: Option<Vec<Uuid>>,
    #[serde(default)]
    pub user_id: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
    /// JSON containment filter (`metadata @> filter`).
    #[serde(default)]
    #[schema(value_type = Option<Object>)]
    pub metadata: Option<serde_json::Value>,
    #[serde(default)]
    pub min_importance: Option<f32>,
    #[serde(default)]
    pub min_confidence: Option<f32>,
    #[serde(default)]
    pub created_after: Option<DateTime<Utc>>,
    #[serde(default)]
    pub created_before: Option<DateTime<Utc>>,
    #[serde(default)]
    pub occurred_after: Option<DateTime<Utc>>,
    #[serde(default)]
    pub occurred_before: Option<DateTime<Utc>>,
    /// Valid-time point: only memories whose validity period contains this instant.
    #[serde(default)]
    pub valid_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchRequest {
    /// Natural-language query. Keyword channel: English full-text match on ANY query
    /// term, ranked by `ts_rank_cd` (no operator syntax). Also embedded server-side for
    /// the vector channel when an embedding provider is configured.
    #[serde(default)]
    pub query: Option<String>,
    /// Query embedding for vector similarity.
    #[serde(default)]
    pub embedding: Option<Vec<f32>>,
    /// Embedding model of `embedding` (required with `embedding`). Vector search only
    /// compares against memories embedded with the same model and dimension; vectors
    /// from different embedding spaces are never compared. Without `embedding`, the
    /// server embeds `query` only if this matches its configured model.
    #[serde(default)]
    pub embedding_model: Option<String>,
    /// If set, vector search also requires this exact model version. Set automatically
    /// when the server embeds the query.
    #[serde(default)]
    pub embedding_model_version: Option<String>,
    /// 1..=100, default 10.
    #[serde(default)]
    pub limit: Option<u32>,
    #[serde(default)]
    pub filters: Option<SearchFilters>,
    /// Transaction-time point-in-time search over version history.
    #[serde(default)]
    pub as_of: Option<DateTime<Utc>>,
    #[serde(default)]
    pub fusion: Option<Fusion>,
    #[serde(default)]
    pub weights: Option<RankWeights>,
    /// Recency half-life in hours (default 168 = 1 week).
    #[serde(default)]
    pub recency_half_life_hours: Option<f64>,
    #[serde(default)]
    pub include_embedding: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SearchHit {
    pub memory: Memory,
    pub score: f64,
    pub breakdown: ScoreBreakdown,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SearchResponse {
    pub results: Vec<SearchHit>,
    pub keyword_candidates: u32,
    pub vector_candidates: u32,
    pub filter_candidates: u32,
    pub as_of: Option<DateTime<Utc>>,
    pub took_ms: u64,
}

// ---------- misc ----------

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ErrorDetail {
    pub code: String,
    pub message: String,
    pub request_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ErrorBody {
    pub error: ErrorDetail,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct HealthResponse {
    pub status: String,
    pub version: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patch_distinguishes_absent_and_null() {
        let absent: UpdateMemoryRequest = serde_json::from_str("{}").expect("parse");
        assert!(absent.expires_at.is_none());
        assert!(absent.is_noop());
        let null: UpdateMemoryRequest =
            serde_json::from_str(r#"{"expires_at": null}"#).expect("parse");
        assert_eq!(null.expires_at, Some(None));
        assert!(!null.is_noop());
    }

    #[test]
    fn unknown_fields_rejected() {
        let r: Result<CreateMemoryRequest, _> = serde_json::from_str(
            r#"{"memory_type":"semantic","content":"x","tenant_id":"00000000-0000-0000-0000-000000000000"}"#,
        );
        assert!(
            r.is_err(),
            "tenant_id must not be accepted from request bodies"
        );
    }
}
