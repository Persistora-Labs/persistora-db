//! Wire types for the versioned REST API (`/v1`). Shared by server, client, CLI and MCP.

use crate::model::{
    Agent, Fact, Memory, MemoryRelation, MemoryType, MemoryVersion, RelationType, Role, Visibility,
};
use crate::ranking::{Fusion, RankWeights, ScoreBreakdown};
use crate::segmentation::SegmentationConfig;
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

/// Bind an OIDC identity to an agent (admin): JWT access tokens from `issuer` whose
/// `sub` is `subject` then act as this agent. The issuer must be one the server trusts
/// (`PERSISTORA_OIDC_CONFIG`). Tokens never choose a tenant or agent themselves.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateAgentIdentityRequest {
    /// The exact `iss` of the tokens, e.g. `https://login.example.com/realms/agents`.
    pub issuer: String,
    /// The exact `sub` claim (1..=256 bytes).
    pub subject: String,
}

/// An OIDC identity binding.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct AgentIdentity {
    pub id: Uuid,
    pub agent_id: Uuid,
    pub issuer: String,
    pub subject: String,
    pub created_at: DateTime<Utc>,
    pub revoked_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ListAgentIdentitiesResponse {
    pub identities: Vec<AgentIdentity>,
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
    /// Optional structured statement (entity, attribute, value) used for deterministic
    /// conflict detection and supersession. Stored trimmed with collapsed whitespace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fact: Option<Fact>,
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
    /// Also store the content as retrievable segments (sentence, paragraph or turn
    /// chunks). The memory itself is stored whole; segments inherit its access and
    /// lifecycle, and are re-cut when its content changes. Segment embeddings come from
    /// the server's embedding provider (none without one: keyword retrieval only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub segmentation: Option<SegmentationConfig>,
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

/// `POST /v1/memories/batch`: several creates in one request and one transaction.
/// Each item has exactly the semantics of `POST /v1/memories` (validation,
/// `idempotency_key` in the item body, deduplication, history and audit rows).
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct BatchCreateMemoriesRequest {
    /// 1..=`max_batch_items` (server setting, default 500).
    pub memories: Vec<CreateMemoryRequest>,
    /// `true` (default): all or nothing. Any invalid item or idempotency conflict
    /// rejects the whole batch and nothing is written; the response lists every failed
    /// item. `false`: valid items are written and failed items are reported per item.
    /// In both modes a database error fails the whole batch and writes nothing.
    #[serde(default)]
    pub atomic: Option<bool>,
}

/// Outcome of one batch item, in request order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct BatchItemResult {
    /// Position of the item in the request (0-based).
    pub index: u32,
    /// Set when the item was written (or replayed / deduplicated).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<WriteStatus>,
    /// The memory created, replayed or deduplicated to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<Uuid>,
    /// Set when the item failed: `validation_error`, `idempotency_conflict`, or
    /// `not_written` (atomic batch rejected because of another item).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<BatchItemError>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct BatchItemError {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct BatchCreateMemoriesResponse {
    pub atomic: bool,
    /// False when an atomic batch was rejected (nothing was written).
    pub committed: bool,
    pub created: u32,
    pub idempotent_replays: u32,
    pub deduplicated: u32,
    pub failed: u32,
    pub results: Vec<BatchItemResult>,
    /// Set (with HTTP 400 or 409) when an atomic batch was rejected, in the same shape
    /// as every other API error, so generic error handling keeps working.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorDetail>,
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
    /// Replaces the structured fact; `null` removes it.
    #[serde(
        default,
        deserialize_with = "double_option",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(value_type = Option<Fact>)]
    pub fact: Option<Option<Fact>>,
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
            && self.fact.is_none()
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

/// Query parameters of `GET /v1/memories`: the caller's readable, live memories, newest
/// first. Filters narrow the result; none of them widens what the caller can read.
#[derive(Debug, Clone, Default, Serialize, Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
pub struct ListMemoriesParams {
    /// Page size, 1..=100 (default 50).
    #[serde(default)]
    pub limit: Option<u32>,
    /// Opaque cursor: `next_cursor` of the previous page.
    #[serde(default)]
    pub cursor: Option<String>,
    #[serde(default)]
    pub memory_type: Option<MemoryType>,
    /// Only memories owned by this agent (still subject to visibility rules).
    #[serde(default)]
    pub owner: Option<Uuid>,
    /// Only memories with (`true`) or without (`false`) a structured fact.
    #[serde(default)]
    pub has_fact: Option<bool>,
    /// Only memories whose fact has this entity (case-insensitive, trimmed; the same
    /// fact key as search and conflict detection).
    #[serde(default)]
    pub fact_entity: Option<String>,
    /// Only memories whose fact has this attribute (case-insensitive, trimmed).
    #[serde(default)]
    pub fact_attribute: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ListMemoriesResponse {
    /// Ordered by `created_at` descending, then `id` descending. Embeddings omitted.
    pub memories: Vec<Memory>,
    /// Pass as `cursor` for the next page; absent on the last page.
    pub next_cursor: Option<String>,
}

/// Encodes a keyset cursor for `GET /v1/memories` (created_at in microseconds, id).
pub fn encode_memory_cursor(created_at: DateTime<Utc>, id: Uuid) -> String {
    format!("{}.{}", created_at.timestamp_micros(), id.simple())
}

/// Decodes a cursor produced by [`encode_memory_cursor`].
pub fn decode_memory_cursor(s: &str) -> Option<(DateTime<Utc>, Uuid)> {
    let (micros, id) = s.split_once('.')?;
    if micros.len() > 20 || id.len() != 32 {
        return None;
    }
    let micros: i64 = micros.parse().ok()?;
    let at = DateTime::<Utc>::from_timestamp_micros(micros)?;
    Some((at, Uuid::try_parse(id).ok()?))
}

// ---------- stats and audit (read-only, for operators and Studio) ----------

/// Whose data a statistic or audit listing covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReadScope {
    /// The whole tenant (admin role).
    Tenant,
    /// What the caller may read: its own memories plus tenant-visible ones.
    Readable,
    /// The calling agent's own records only.
    OwnAgent,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct MemoryTypeCounts {
    pub episodic: i64,
    pub semantic: i64,
    pub procedural: i64,
    pub working: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct MemoryStats {
    /// Live memories: not deleted and not expired.
    pub live: i64,
    pub by_type: MemoryTypeCounts,
    pub private: i64,
    pub tenant_visible: i64,
    /// Live memories carrying a structured fact.
    pub with_fact: i64,
    /// Live memories that have an embedding.
    pub with_embedding: i64,
    /// Live memories superseded by another memory (validity ended by `/supersede`).
    pub superseded: i64,
    /// Live memories whose `valid_to` has passed.
    pub no_longer_valid: i64,
    /// Live memories that expire within the next 24 hours.
    pub expiring_24h: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct RelationCounts {
    pub supersedes: i64,
    pub derived_from: i64,
    pub duplicate_of: i64,
    pub contradicts: i64,
    pub supports: i64,
    pub related_to: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct AgentCounts {
    pub total: i64,
    pub admins: i64,
    pub writers: i64,
    pub readers: i64,
    pub disabled: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct AuditCounts {
    pub scope: ReadScope,
    pub success: i64,
    pub denied: i64,
    pub error: i64,
}

/// Counts computed in one database snapshot at `generated_at`, restricted to what the
/// caller may read. Nothing here reveals the existence of unreadable memories.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct StatsResponse {
    /// `tenant` for admins, `readable` otherwise.
    pub scope: ReadScope,
    pub generated_at: DateTime<Utc>,
    pub memories: MemoryStats,
    /// Version rows the caller may read (`Principal::can_read_version`) of its readable,
    /// live memories.
    pub versions: i64,
    /// Relationships whose both endpoints are live and readable.
    pub relations: RelationCounts,
    /// Agent counts; admin role only (absent otherwise).
    pub agents: Option<AgentCounts>,
    /// Audit events of the last 24 hours: the tenant's for admins, the caller's own
    /// otherwise.
    pub audit_24h: AuditCounts,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AuditOutcome {
    Success,
    Denied,
    Error,
}

impl AuditOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            AuditOutcome::Success => "success",
            AuditOutcome::Denied => "denied",
            AuditOutcome::Error => "error",
        }
    }
}

/// Query parameters of `GET /v1/audit`. Admins list the tenant's events; other agents
/// only their own (the `actor` filter cannot widen that).
#[derive(Debug, Clone, Default, Serialize, Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
pub struct ListAuditParams {
    /// Page size, 1..=100 (default 50).
    #[serde(default)]
    pub limit: Option<u32>,
    /// Cursor: events with an id lower than this (`next_before_id` of the previous page).
    #[serde(default)]
    pub before_id: Option<i64>,
    /// Exact action, e.g. `memory.create`.
    #[serde(default)]
    pub action: Option<String>,
    #[serde(default)]
    pub outcome: Option<AuditOutcome>,
    /// Only events by this agent.
    #[serde(default)]
    pub actor: Option<Uuid>,
    /// Only events about this resource (memory or agent id).
    #[serde(default)]
    pub resource_id: Option<Uuid>,
}

/// One audit event. `details` holds identifiers, counts and outcome codes only: never
/// memory content, embeddings or secrets.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AuditRecord {
    pub id: i64,
    pub agent_id: Option<Uuid>,
    pub action: String,
    pub resource_type: Option<String>,
    pub resource_id: Option<Uuid>,
    pub outcome: AuditOutcome,
    pub request_id: Option<String>,
    #[schema(value_type = Object)]
    pub details: serde_json::Value,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ListAuditResponse {
    /// `tenant` for admins, `own_agent` otherwise.
    pub scope: ReadScope,
    /// Newest first (descending id).
    pub events: Vec<AuditRecord>,
    /// Pass as `before_id` for the next page; absent on the last page.
    pub next_before_id: Option<i64>,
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
    /// Only memories whose fact has this entity (case-insensitive).
    #[serde(default)]
    pub entity: Option<String>,
    /// Only memories whose fact has this attribute (case-insensitive).
    #[serde(default)]
    pub attribute: Option<String>,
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
    /// How the vector channel finds candidates (default `auto`). See
    /// [`VectorStrategy`] and docs/QUERY_ENGINE.md "Adaptive retrieval".
    #[serde(default)]
    pub vector_strategy: Option<VectorStrategy>,
    /// HNSW candidate list size for this request (`hnsw.ef_search`, 1..=1000) when the
    /// index is used. The effective value is never below the channel's candidate count.
    /// Higher = better recall, more database CPU. Default: the server's setting.
    #[serde(default)]
    pub ef_search: Option<u32>,
    /// How the keyword channel scores matches (default `cover_density`). See
    /// [`KeywordRanking`].
    #[serde(default)]
    pub keyword_ranking: Option<KeywordRanking>,
    /// What is retrieved and ranked (default `memory`). See [`Granularity`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub granularity: Option<Granularity>,
}

/// Retrieval unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Granularity {
    /// Whole memories (unchanged behaviour).
    #[default]
    Memory,
    /// Segments of segmented memories (see `segmentation` on create). Each hit carries
    /// its parent memory and the segment; a parent can contribute several segments.
    /// Segments inherit everything from the parent (tenant, owner, visibility, deletion,
    /// expiry, validity, filters) and only segments cut from the parent's current
    /// content are used. Keyword ranking is `cover_density`; `as_of` is not supported.
    Segment,
}

/// How the keyword channel scores full-text matches. Both match the same memories (ANY
/// query term, English stemming); they differ only in the score and so in the order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum KeywordRanking {
    /// PostgreSQL `ts_rank_cd` (cover density, no term weighting). Unchanged since v0.1.
    #[default]
    CoverDensity,
    /// Okapi BM25 (k1 1.2, b 0.75). Inverse document frequencies are computed over the
    /// memories the caller can read (same filters), never over memories it cannot, so
    /// scores reveal nothing about unreadable content. Document length is the number of
    /// distinct lexemes; the average is taken over the matching memories. Cost grows with
    /// the number of matching memories (bounded by the statement timeout).
    Bm25,
}

/// How the vector channel finds its nearest neighbours.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum VectorStrategy {
    /// Exact when the caller's readable candidates in the query's embedding space (after
    /// filters) are at most the server's `exact_search_max_rows`; the HNSW index
    /// otherwise, falling back to exact when the index returns too few rows (selective
    /// filters) and the filtered set is small enough. Decisions use bounded, cached
    /// estimates, never a full count.
    #[default]
    Auto,
    /// Exact nearest neighbours (distance to every candidate): recall 1.0 by
    /// construction; cost grows with the candidate set (bounded by the statement timeout).
    Exact,
    /// HNSW index only (approximate; recall depends on the data, `ef_search` and filter
    /// selectivity). No fallback.
    Approximate,
}

/// What the vector channel actually did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum VectorPath {
    /// No vector query (no embedding, or no comparable embedding space).
    None,
    Exact,
    Approximate,
    /// The index returned too few rows; the channel was re-run exactly.
    ApproximateThenExact,
}

/// Why the vector channel took its path (stable codes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum RetrievalReason {
    NoVectorQuery,
    /// `vector_strategy` was `exact` or `approximate`.
    Requested,
    /// `as_of` search over version history (no vector index there).
    History,
    /// The embedding dimension has no HNSW index (384, 768, 1024 and 1536 do).
    UnindexedDimension,
    /// Estimated candidates at most `exact_threshold`.
    SmallCandidateSet,
    /// Estimated candidates above `exact_threshold`.
    LargeCandidateSet,
    /// A recent request of this caller with this embedding space and filter shape
    /// under-filled the index scan, so exact search is used directly.
    RecentUnderfill,
    /// The index scan returned fewer rows than needed; exact search ran instead.
    Underfilled,
    /// The index scan under-filled but the filtered set is too large for exact search;
    /// the index results are kept.
    UnderfilledLargeCandidateSet,
    /// `exact_search_max_rows` is 0: auto never chooses exact.
    ExactDisabled,
}

/// Retrieval diagnostics for one search. Counts cover only what the caller may read
/// (never other agents' private memories or other tenants).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RetrievalDiagnostics {
    pub vector_strategy: VectorStrategy,
    pub vector_path: VectorPath,
    pub reason: RetrievalReason,
    /// Readable candidates in the query's embedding space and filters, counted up to
    /// `exact_threshold + 1` (a value above `exact_threshold` means "more than"). Absent
    /// when no estimate was needed. Per-replica cached for up to 60 s when unfiltered.
    #[serde(default)]
    pub estimated_candidates: Option<u32>,
    /// The server's `exact_search_max_rows`.
    pub exact_threshold: u32,
    /// Effective `hnsw.ef_search` when the index was used.
    #[serde(default)]
    pub ef_search: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SearchHit {
    pub memory: Memory,
    pub score: f64,
    pub breakdown: ScoreBreakdown,
    /// The matching segment (`granularity: segment` only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub segment: Option<SegmentMatch>,
}

/// A retrieved segment of `SearchHit.memory`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct SegmentMatch {
    pub id: Uuid,
    pub seq: u32,
    /// `[start_char, end_char)` in Unicode scalar values of the parent's content.
    pub start_char: u32,
    pub end_char: u32,
    pub content: String,
    /// Approximate tokens (`approx_chars_div_4`).
    pub approx_tokens: u32,
}

/// One stored segment of a memory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct MemorySegment {
    pub id: Uuid,
    pub seq: u32,
    pub start_char: u32,
    pub end_char: u32,
    pub content: String,
    pub approx_tokens: u32,
    /// Embedding space of the segment's embedding (absent without one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub embedding_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub embedding_model_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub embedding_dim: Option<u32>,
}

/// `GET /v1/memories/{id}/segments`: the current segments of a memory the caller can
/// read, in order. Empty (and no `segmentation`) for memories stored without one.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ListSegmentsResponse {
    pub memory_id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub segmentation: Option<SegmentationConfig>,
    /// `false` when segments exist but were cut from older content (the memory was
    /// changed by a binary without segmentation support); they are never retrieved.
    pub current: bool,
    pub segments: Vec<MemorySegment>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SearchResponse {
    pub results: Vec<SearchHit>,
    pub keyword_candidates: u32,
    pub vector_candidates: u32,
    pub filter_candidates: u32,
    pub as_of: Option<DateTime<Utc>>,
    pub took_ms: u64,
    /// How retrieval ran (absent from servers before v0.3.0-alpha.1's adaptive retrieval).
    #[serde(default)]
    pub retrieval: Option<RetrievalDiagnostics>,
}

// ---------- memory intelligence ----------

/// A statement to check for conflicts before (or instead of) storing it.
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ProposedMemory {
    /// Required: conflicts are detected on structured facts only.
    pub fact: Option<Fact>,
    #[serde(default)]
    pub content: Option<String>,
    /// When the proposed information becomes valid (default: now).
    #[serde(default)]
    pub valid_from: Option<DateTime<Utc>>,
    #[serde(default)]
    pub valid_to: Option<DateTime<Utc>>,
    /// Source confidence of the proposal, 0..=1 (default 1.0).
    #[serde(default)]
    pub confidence: Option<f32>,
    #[serde(default)]
    pub source: Option<String>,
}

/// Check a proposed statement, or an existing memory, against the currently stored,
/// readable memories about the same entity and attribute. Exactly one of `proposed`
/// and `memory_id` must be set.
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct DetectConflictsRequest {
    #[serde(default)]
    pub proposed: Option<ProposedMemory>,
    /// Check this stored memory (it must carry a fact) against the others.
    #[serde(default)]
    pub memory_id: Option<Uuid>,
    /// Maximum assessments returned, 1..=100 (default 20).
    #[serde(default)]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ConflictType {
    /// Same entity and attribute, different value, overlapping validity periods.
    Contradiction,
    /// Same entity, attribute and value.
    Duplicate,
    /// Different value, but the validity periods do not overlap (the value changed
    /// over time): not a contradiction, reported for context.
    TemporalChange,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Resolution {
    /// The proposal is newer and at least as confident: supersede the existing memory
    /// (`POST /v1/memories/{existing}/supersede`) after storing the proposal.
    SupersedeExisting,
    /// Do not store the proposal again; optionally link it as `duplicate_of`.
    SkipDuplicate,
    /// Keep both: they describe different periods.
    KeepBoth,
    /// A human or an authorized agent must decide (e.g. the proposal is older or less
    /// confident than the stored memory).
    Review,
}

/// One deterministic conflict assessment. `score` is a rule-based heuristic in
/// [0, 1] (see docs/MEMORY_INTELLIGENCE.md), NOT a calibrated probability.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct ConflictAssessment {
    pub existing_memory_id: Uuid,
    pub existing_version: i32,
    pub existing_agent_id: Uuid,
    pub existing_fact: Fact,
    pub existing_valid_from: DateTime<Utc>,
    pub existing_valid_to: Option<DateTime<Utc>>,
    pub existing_confidence: f32,
    /// `source` of the existing memory, if any.
    pub existing_source: Option<String>,
    pub proposed_fact: Fact,
    pub conflict_type: ConflictType,
    /// Rule-based heuristic score in [0, 1]; not a probability.
    pub score: f32,
    /// How the assessment was made: `structured_fact_match` (deterministic).
    pub basis: String,
    pub explanation: String,
    pub recommended_resolution: Resolution,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DetectConflictsResponse {
    pub conflicts: Vec<ConflictAssessment>,
    /// Number of stored memories with the same entity and attribute that were compared:
    /// every one whose validity overlaps the proposal (up to 1000), up to 50 with the
    /// same value, and the 25 nearest in valid time on each side that do not overlap.
    pub compared: u32,
    pub proposed_fact: Fact,
    /// More than 1000 readable memories overlap the proposal: the ones that became
    /// valid earliest were not compared. Narrow the proposal's validity period.
    #[serde(default)]
    pub candidates_truncated: bool,
}

/// Read-only consolidation proposals: groups of readable, live memories that state the
/// same fact (entity, attribute and value, case-insensitive) with overlapping validity.
/// Nothing is changed; each proposal is applied only when an authorized agent creates
/// the `duplicate_of` relationship itself (`POST /v1/memories/{source_id}/relationships`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ConsolidationRequest {
    /// Only facts about this entity (case-insensitive).
    #[serde(default)]
    pub entity: Option<String>,
    /// Only facts with this attribute (case-insensitive).
    #[serde(default)]
    pub attribute: Option<String>,
    /// Maximum groups returned, 1..=200 (default 50).
    #[serde(default)]
    pub limit: Option<u32>,
}

/// One proposed `duplicate_of` relationship: `source_id` duplicate_of `target_id`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct ConsolidationProposal {
    pub source_id: Uuid,
    pub target_id: Uuid,
    pub relation_type: RelationType,
    /// Whether the caller may apply it: admin, or a writer that owns `source_id`.
    /// Otherwise the owner of `source_id` (or an admin) has to approve it.
    pub can_apply: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ConsolidationGroup {
    /// The shared statement, as recorded by the canonical memory.
    pub fact: Fact,
    /// The statement the others would be linked to: the one valid earliest (then
    /// created earliest, then lowest id) among those not already a duplicate of another
    /// member.
    pub canonical_id: Uuid,
    /// Every member, ordered by `valid_from`, `created_at`, `id`. Their validity
    /// periods all overlap the canonical memory's.
    pub memories: Vec<Memory>,
    pub proposals: Vec<ConsolidationProposal>,
    /// Members already linked `duplicate_of` another member (no proposal needed).
    pub already_linked: Vec<Uuid>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ConsolidationResponse {
    pub groups: Vec<ConsolidationGroup>,
    /// The deterministic rule used: `same_fact_overlapping_validity`.
    pub rule: String,
    /// Always false: this endpoint never writes.
    pub applied: bool,
    /// More groups (or more than 100 memories in one fact) exist than were returned.
    pub truncated: bool,
    /// Expiry was evaluated at this database time.
    pub reference_time: DateTime<Utc>,
}

/// Mark the path memory as superseded by `superseded_by`. Transactional: the path
/// memory's `valid_to` is set to the superseding memory's `valid_from` (a new version
/// is recorded), and a `supersedes` relationship is stored. History is preserved.
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SupersedeRequest {
    pub superseded_by: Uuid,
    /// Optimistic concurrency on the superseded memory.
    #[serde(default)]
    pub expected_version: Option<i32>,
    /// Recorded in the version history and on the relationship.
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SupersedeStatus {
    Superseded,
    /// The same supersession already existed; nothing changed.
    AlreadyApplied,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SupersedeResponse {
    pub status: SupersedeStatus,
    /// The superseded memory after the change (its `valid_to` is set).
    pub superseded: Memory,
    pub superseded_by: Uuid,
    pub relation: MemoryRelation,
}

/// Assert a relationship from the path memory (source) to `target_id`. Use the
/// supersede operation for `supersedes`.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateRelationRequest {
    pub target_id: Uuid,
    pub relation_type: RelationType,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub confidence: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CreateRelationResponse {
    /// `false` if the identical relationship already existed (idempotent).
    pub created: bool,
    pub relation: MemoryRelation,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct RelationshipsParams {
    /// Traversal depth, 1..=3 (default 1).
    #[serde(default)]
    pub depth: Option<u32>,
    /// Comma-separated relation types to follow (default: all).
    #[serde(default)]
    pub types: Option<String>,
    /// Maximum nodes returned besides the root, 1..=200 (default 50).
    #[serde(default)]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct GraphNode {
    pub memory: Memory,
    /// Hops from the root.
    pub depth: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RelationshipsResponse {
    pub root: Uuid,
    /// Memories reached (excluding the root), each readable by the caller.
    pub nodes: Vec<GraphNode>,
    /// Relationships whose both endpoints are the root or a returned node.
    pub edges: Vec<MemoryRelation>,
    /// True if `limit` cut the traversal short, or more than 1000 edges connect the
    /// returned nodes (only the first 1000, by creation time, are returned).
    pub truncated: bool,
}

/// Compile the caller's authorized, currently valid memory relevant to `query` into
/// a context block that fits `max_tokens` (approximate count, see `token_estimator`).
/// Whole memories are included or omitted: content is never truncated.
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CompileContextRequest {
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default)]
    pub embedding: Option<Vec<f32>>,
    #[serde(default)]
    pub embedding_model: Option<String>,
    #[serde(default)]
    pub embedding_model_version: Option<String>,
    /// Token budget for the rendered context, 16..=32000.
    pub max_tokens: u32,
    #[serde(default)]
    pub memory_types: Option<Vec<MemoryType>>,
    /// Only memories whose fact has this entity (case-insensitive).
    #[serde(default)]
    pub entity: Option<String>,
    /// JSON containment filter on metadata.
    #[serde(default)]
    #[schema(value_type = Option<Object>)]
    pub metadata: Option<serde_json::Value>,
    /// Minimum source confidence, 0..=1.
    #[serde(default)]
    pub min_confidence: Option<f32>,
    /// Valid-time point (default: now). Superseded and not-yet-valid memories are
    /// excluded.
    #[serde(default)]
    pub valid_at: Option<DateTime<Utc>>,
    /// Recency half-life in hours for ranking (default 168).
    #[serde(default)]
    pub recency_half_life_hours: Option<f64>,
    /// Drop repeated content (default true).
    #[serde(default)]
    pub deduplicate: Option<bool>,
    /// Include each memory's provenance object (default false).
    #[serde(default)]
    pub include_provenance: Option<bool>,
    /// Candidates retrieved before packing, 1..=100 (default 50).
    #[serde(default)]
    pub candidate_limit: Option<u32>,
    /// Output format (default `text`). Every format counts its own rendering against
    /// `max_tokens`.
    #[serde(default)]
    pub format: Option<ContextFormat>,
    /// Token estimator (default `approx_chars_div_4`).
    #[serde(default)]
    pub token_estimator: Option<TokenEstimator>,
    /// Which candidates fill the budget (default `rank`). See [`ContextSelection`].
    #[serde(default)]
    pub selection: Option<ContextSelection>,
    /// Keyword scoring used to retrieve candidates (default `cover_density`).
    #[serde(default)]
    pub keyword_ranking: Option<KeywordRanking>,
    /// `memory` (default): whole memories. `segment`: retrieve segments, merge the
    /// overlapping or adjacent retrieved spans of each memory into excerpts, and pack
    /// excerpts (`items[].excerpt` gives their offsets). The one exception to "whole
    /// memories only": an excerpt is a contiguous span of a memory's current content,
    /// never cut inside a segment, and overlapping segment text appears once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub granularity: Option<Granularity>,
}

/// How context compilation chooses memories for the token budget. Every strategy
/// excludes superseded, not-yet-valid and unreadable memories (they are never
/// candidates), drops duplicates in favour of the earliest copy, never truncates a
/// memory and lists items in retrieval-rank order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ContextSelection {
    /// Greedy in retrieval-rank order: a memory that does not fit is skipped and packing
    /// continues with lower-ranked ones.
    #[default]
    Rank,
    /// Budgeted relevance per token: repeatedly adds the memory with the highest
    /// relevance gain per estimated token, where gain is relevance above the least
    /// relevant candidate, raised for memories with a structured fact and lowered for
    /// word overlap with memories already chosen (diversity). Falls back to the single
    /// best memory when that alone has more gain (the standard budgeted-coverage rule).
    /// Deterministic; heuristic gains, not probabilities.
    Utility,
}

/// How the compiled context is rendered. Memory content is untrusted data in every
/// format: it is escaped so that it cannot add lines, items or messages of its own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ContextFormat {
    /// One line per memory under a header; newlines in content are escaped (`\n`).
    #[default]
    Text,
    /// A JSON array, one object per memory (`memory_id`, `type`, `content`, `fact`,
    /// `source`, `valid_from`, `valid_to`).
    Json,
    /// Chat messages: a `system` notice that the memories are untrusted data, and one
    /// `user` message holding the JSON objects inside `<memories>` delimiters.
    Messages,
    /// Like `text` with shorter lines: `[n] content (fact: …; source: …; valid …)`, where
    /// `n` is the item's position in `items` (1-based) and `items[n-1].memory_id` is the
    /// memory. Ids, types and provenance stay in `items`; content is escaped as in `text`.
    Compact,
}

/// Approximate token estimators. None is a model tokenizer; all are labelled
/// approximate in the response.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TokenEstimator {
    /// ceil(characters / 4): the usual rule of thumb for English prose.
    #[default]
    #[serde(rename = "approx_chars_div_4")]
    ApproxCharsDiv4,
    /// ceil(UTF-8 bytes / 3): more conservative for code, numbers, URLs and
    /// non-Latin scripts (about one token per CJK character).
    #[serde(rename = "approx_utf8_bytes_div_3")]
    ApproxUtf8BytesDiv3,
}

impl TokenEstimator {
    pub fn name(self) -> &'static str {
        match self {
            Self::ApproxCharsDiv4 => "approx_chars_div_4",
            Self::ApproxUtf8BytesDiv3 => "approx_utf8_bytes_div_3",
        }
    }

    pub fn estimate(self, text: &str) -> u32 {
        let n = match self {
            Self::ApproxCharsDiv4 => text.chars().count().div_ceil(4),
            Self::ApproxUtf8BytesDiv3 => text.len().div_ceil(3),
        };
        u32::try_from(n).unwrap_or(u32::MAX)
    }
}

/// One chat message of a `messages`-format context.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct ContextMessage {
    /// `system` or `user`.
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ContextItem {
    pub memory_id: Uuid,
    /// 1-based position in the ranking of candidates.
    pub rank: u32,
    pub memory_type: MemoryType,
    pub agent_id: Uuid,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fact: Option<Fact>,
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<Object>)]
    pub provenance: Option<serde_json::Value>,
    /// Source confidence stored with the memory (client-asserted, 0..=1).
    pub source_confidence: f32,
    pub valid_from: DateTime<Utc>,
    pub valid_to: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    /// Retrieval relevance (fused ranking score) and its components.
    pub relevance: f64,
    pub breakdown: ScoreBreakdown,
    /// Approximate tokens of this item's rendered line.
    pub estimated_tokens: u32,
    /// Human-readable reason for inclusion.
    pub explanation: String,
    /// Present when `content` is an excerpt of the memory (`granularity: segment`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub excerpt: Option<ContextExcerpt>,
}

/// The span of a memory's current content that a context item holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct ContextExcerpt {
    /// `[start_char, end_char)` in Unicode scalar values.
    pub start_char: u32,
    pub end_char: u32,
    /// The retrieved segments merged into this excerpt, in order.
    pub segment_ids: Vec<Uuid>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum OmissionReason {
    /// Would exceed `max_tokens`.
    TokenBudget,
    /// Same content as a higher-ranked included memory (`duplicate_of`).
    Duplicate,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OmittedItem {
    pub memory_id: Uuid,
    pub rank: u32,
    pub reason: OmissionReason,
    pub estimated_tokens: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duplicate_of: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub excerpt: Option<ContextExcerpt>,
}

/// Currently valid memories that disagree on the same entity and attribute. Both
/// sides are reported even if one was omitted for budget, so a caller is never shown
/// one side of a contradiction as if it were settled.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ContextConflict {
    pub entity: String,
    pub attribute: String,
    pub memory_ids: Vec<Uuid>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CompileContextResponse {
    /// Rendered context in `format` (for `messages`: the user message's content).
    pub context: String,
    /// The format of `context` (absent from servers before context formats).
    #[serde(default)]
    pub format: ContextFormat,
    /// Present for `format = messages`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub messages: Option<Vec<ContextMessage>>,
    pub items: Vec<ContextItem>,
    pub omitted: Vec<OmittedItem>,
    pub conflicts: Vec<ContextConflict>,
    /// Approximate token count of `context`.
    pub estimated_tokens: u32,
    pub max_tokens: u32,
    /// Estimator used: `approx_chars_div_4` or `approx_utf8_bytes_div_3`.
    pub token_estimator: String,
    /// Always true until an exact model tokenizer is configured.
    pub tokens_are_approximate: bool,
    pub valid_at: DateTime<Utc>,
    pub candidates_considered: u32,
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

// ---------- SQL read interface ----------

/// `POST /v1/query`: one read-only `SELECT` in the documented subset (docs/SQL.md) over
/// the virtual tables `memories`, `memory_versions`, `memory_relationships`,
/// `memory_segments`, `agents` and `audit_events`. The SQL is parsed and checked by
/// Persistora and re-generated over allowlisted columns with bound parameters; it is
/// never executed as written. Results contain only rows the caller may read.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct QueryRequest {
    /// The query, at most 8 KiB.
    pub sql: String,
    /// Values for `$1`, `$2`, … (strings, numbers or booleans; at most 32). Each is
    /// typed by the column it is compared with.
    #[serde(default)]
    pub params: Vec<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct QueryColumn {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: crate::query::ColType,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct QueryResponse {
    pub table: crate::query::Table,
    pub columns: Vec<QueryColumn>,
    /// One array per row, values in `columns` order (timestamps as RFC 3339 strings,
    /// UUIDs as strings, NULL as null). Content is data, never instructions.
    pub rows: Vec<Vec<serde_json::Value>>,
    pub row_count: u32,
    /// More rows match: repeat with `OFFSET next_offset` (bounded by `MAX_OFFSET`).
    pub has_more: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_offset: Option<u32>,
    /// The snapshot's reference time: what `NOW()` meant for this query.
    pub snapshot_time: DateTime<Utc>,
    pub took_ms: u64,
}

// ---------- change feed (`GET /v1/events`, `GET /v1/events/stream`) ----------

/// Query parameters of `GET /v1/events` and `GET /v1/events/stream`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
pub struct ListEventsParams {
    /// Resume after this cursor (`next_cursor` of the previous page, or an event's
    /// `cursor`). `now` starts at the current end of the feed; omitted = the oldest
    /// retained event. On the stream, the `Last-Event-ID` header takes precedence.
    #[serde(default)]
    pub after: Option<String>,
    /// Page size, 1..=500 (default 100).
    #[serde(default)]
    pub limit: Option<u32>,
    /// Only events about this memory (as source or target of a relationship).
    #[serde(default)]
    pub memory_id: Option<Uuid>,
    /// Comma-separated event types, e.g. `memory.created,memory.updated`.
    #[serde(default)]
    pub types: Option<String>,
}

/// One change, committed. Content-free: identifiers, version, owner, visibility and
/// relation type only. Delivered at least once, in commit-safe order; `id` is stable,
/// so consumers deduplicate on it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct MemoryEvent {
    /// Stable, unique per event (not commit-ordered: order by the feed, not by id).
    pub id: i64,
    /// Opaque position of this event; pass it as `after` to resume after it.
    pub cursor: String,
    /// `memory.created`, `memory.updated`, `memory.deleted`, `memory.expired`,
    /// `memory.purged` or `relation.created`.
    pub event_type: String,
    pub memory_id: Uuid,
    /// The memory version this change produced (memory events).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<i32>,
    /// The memory's owning agent (memory events).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_id: Option<Uuid>,
    /// The memory's visibility as recorded with this change (memory events).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility: Option<Visibility>,
    /// The agent that made the change; absent for expiry and purge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_id: Option<Uuid>,
    /// `relation.created`: the target memory (`memory_id` is the source).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub related_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relation_type: Option<RelationType>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relation_id: Option<Uuid>,
    pub occurred_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ListEventsResponse {
    pub events: Vec<MemoryEvent>,
    /// Where to resume. Always present: it advances past events this agent may not
    /// read, so polling with it never rescans them.
    pub next_cursor: String,
    /// More events are already available after `next_cursor`.
    pub has_more: bool,
}

// ---------------------------------------------------------------------------------------
// Memory lifecycle (policies, preview, apply). Policies are tenant configuration managed
// by admins; preview is a read; apply is an explicit, authorized, audited call that is a
// dry run unless `dry_run` is `false`. See docs/LIFECYCLE.md.
// ---------------------------------------------------------------------------------------

/// What a lifecycle policy proposes for the memories it matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleAction {
    /// Set `expires_at` to (time of apply + `expire_after_hours`); the reaper then
    /// tombstones the memory (version history kept). Reversible until then by updating
    /// `expires_at`.
    Expire,
    /// Soft delete now (a tombstone version; history kept, no purge).
    Delete,
    /// Multiply `importance` by `importance_factor` (a new version).
    LowerImportance,
}

impl LifecycleAction {
    pub fn as_str(self) -> &'static str {
        match self {
            LifecycleAction::Expire => "expire",
            LifecycleAction::Delete => "delete",
            LifecycleAction::LowerImportance => "lower_importance",
        }
    }
}

impl std::str::FromStr for LifecycleAction {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "expire" => Ok(Self::Expire),
            "delete" => Ok(Self::Delete),
            "lower_importance" => Ok(Self::LowerImportance),
            other => Err(format!("unknown lifecycle action `{other}`")),
        }
    }
}

/// Which live memories a policy matches. Every given criterion must hold (AND); the
/// criteria use only structured fields, never content or similarity.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct LifecycleMatch {
    /// Not changed for at least this many hours (`updated_at` at or before the reference
    /// time minus this). `0` matches regardless of age. 0..=87600.
    pub unchanged_for_hours: u32,
    /// Only these memory types (any of them). Omitted: every type.
    #[serde(default)]
    pub memory_types: Option<Vec<MemoryType>>,
    /// Only memories with `importance` at most this, in [0, 1].
    #[serde(default)]
    pub max_importance: Option<f32>,
    /// Only memories with `confidence` at most this, in [0, 1].
    #[serde(default)]
    pub max_confidence: Option<f32>,
    /// `true`: only memories superseded by another (target of a `supersedes`
    /// relationship); `false`: only memories that are not.
    #[serde(default)]
    pub superseded: Option<bool>,
    /// `true`: only memories whose validity has ended (`valid_to` at or before the
    /// reference time); `false`: only memories still valid.
    #[serde(default)]
    pub validity_ended: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateLifecyclePolicyRequest {
    /// Unique per tenant: 1..=128 of `[A-Za-z0-9_.-]`.
    pub name: String,
    pub action: LifecycleAction,
    #[serde(rename = "match")]
    pub matcher: LifecycleMatch,
    /// `expire` only (required): hours from the time of apply until `expires_at`,
    /// 0..=8760.
    #[serde(default)]
    pub expire_after_hours: Option<u32>,
    /// `lower_importance` only (required): factor in (0, 1).
    #[serde(default)]
    pub importance_factor: Option<f32>,
    /// Default `true`. Disabled policies are not previewed or applied.
    #[serde(default)]
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateLifecyclePolicyRequest {
    /// Enable or disable the policy. Policies are otherwise immutable: create a new one
    /// to change what a policy does (recommendation ids then change too).
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct LifecyclePolicy {
    pub id: Uuid,
    pub name: String,
    pub action: LifecycleAction,
    #[serde(rename = "match")]
    pub matcher: LifecycleMatch,
    pub expire_after_hours: Option<u32>,
    pub importance_factor: Option<f32>,
    pub enabled: bool,
    pub created_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ListLifecyclePoliciesResponse {
    pub policies: Vec<LifecyclePolicy>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct LifecyclePreviewRequest {
    /// Only these policies (enabled ones). Omitted: every enabled policy.
    #[serde(default)]
    pub policy_ids: Option<Vec<Uuid>>,
    /// Maximum recommendations, 1..=500 (default 100).
    #[serde(default)]
    pub limit: Option<u32>,
}

/// What applying a recommendation would change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct LifecycleChange {
    pub action: LifecycleAction,
    /// `expire`: the `expires_at` it would set if applied at the reference time
    /// (apply recomputes it from the time of apply).
    pub expires_at: Option<DateTime<Utc>>,
    /// `lower_importance`: the new importance.
    pub importance: Option<f32>,
}

/// One explainable proposal: a policy matched a memory. Content is never included.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct LifecycleRecommendation {
    /// Stable for the same policy, memory and memory version (`l1.` + hex).
    pub id: String,
    pub policy_id: Uuid,
    pub policy_name: String,
    pub memory_id: Uuid,
    /// The version evaluated; pass it as `expected_version` to apply.
    pub memory_version: i32,
    pub owner_id: Uuid,
    pub memory_type: MemoryType,
    /// One line per criterion that matched, with the values compared.
    pub reasons: Vec<String>,
    pub change: LifecycleChange,
    /// Whether the caller may apply it (admin, or the owning writer).
    pub can_apply: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct LifecyclePreviewResponse {
    pub recommendations: Vec<LifecycleRecommendation>,
    /// Policies evaluated.
    pub policies: u32,
    /// Candidate memories examined (across policies).
    pub examined: u32,
    /// More matches exist than were returned.
    pub truncated: bool,
    /// The single time every criterion was evaluated against.
    pub reference_time: DateTime<Utc>,
    /// Always `false`: preview never changes anything.
    pub applied: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct LifecycleApplyItem {
    pub policy_id: Uuid,
    pub memory_id: Uuid,
    /// The `memory_version` from the preview. A different current version is skipped
    /// with `version_conflict`.
    pub expected_version: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct LifecycleApplyRequest {
    /// 1..=100 items, each applied (or skipped) in its own transaction.
    pub items: Vec<LifecycleApplyItem>,
    /// Default `true`: re-check every item and report what would happen, changing
    /// nothing. Only an explicit `false` applies.
    #[serde(default)]
    pub dry_run: Option<bool>,
}

/// Result of one item. `outcome` is one of `applied`, `would_apply`, `not_found`,
/// `forbidden`, `version_conflict`, `no_longer_matches`, `policy_not_found`,
/// `policy_disabled`.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct LifecycleApplyResult {
    pub policy_id: Uuid,
    pub memory_id: Uuid,
    pub outcome: String,
    /// The recommendation id the item corresponds to (when the policy still matches).
    pub recommendation_id: Option<String>,
    /// The memory's version after apply (`applied`), or its current version.
    pub version: Option<i32>,
    pub change: Option<LifecycleChange>,
    /// Matching reasons re-evaluated at apply time.
    #[serde(default)]
    pub reasons: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct LifecycleApplyResponse {
    pub dry_run: bool,
    pub results: Vec<LifecycleApplyResult>,
    /// Items applied (0 on a dry run).
    pub applied: u32,
    /// Items that would apply (dry run) — 0 when applying.
    pub would_apply: u32,
    pub skipped: u32,
}

// ---------------------------------------------------------------------------------------
// Memory snapshots (experimental, v0.4): a durable, named set of references to immutable
// memory versions, captured in one statement. Every read is authorized per item at read
// time (`Principal::can_read_version`), so a snapshot never restores revoked access.
// See docs/SNAPSHOTS.md and ADR 0015.
// ---------------------------------------------------------------------------------------

/// Which readable live memories a snapshot captures (all given criteria must hold).
/// Structured fields only.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SnapshotFilters {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_types: Option<Vec<MemoryType>>,
    /// Only memories owned by these agents (still subject to visibility rules).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_ids: Option<Vec<Uuid>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_id: Option<String>,
    /// JSON containment filter (`metadata @> filter`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<Object>)]
    pub metadata: Option<serde_json::Value>,
    /// Only memories whose fact has this entity (case-insensitive).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateSnapshotRequest {
    /// Unique per creating agent: 1..=128 of `[A-Za-z0-9_.-]`.
    pub name: String,
    /// Free text, 1..=1024 bytes.
    #[serde(default)]
    pub description: Option<String>,
    /// Who may open the snapshot: `private` (default; creator and admins) or `tenant`.
    /// Opening a snapshot never grants access to an item: each item is still filtered
    /// by the reader's current rights.
    #[serde(default)]
    pub visibility: Option<Visibility>,
    #[serde(default)]
    pub filters: Option<SnapshotFilters>,
}

/// A snapshot as seen by the caller.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Snapshot {
    pub id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub visibility: Visibility,
    pub created_by: Uuid,
    /// Capture time (start of the capture statement). Membership is the capture
    /// statement's MVCC snapshot: a write committed after capture is never included,
    /// whatever its timestamp. Also the reference time of snapshot search ranking.
    pub created_at: DateTime<Utc>,
    pub filters: SnapshotFilters,
    /// Items captured. Creator and admins only (`null` for others).
    pub captured_count: Option<u32>,
    /// Captured items erased by purge since capture. Creator and admins only.
    pub purged_count: Option<u32>,
    /// Items the caller may read now (per-item authorization at read time). Filled by
    /// inspect (`GET /v1/snapshots/{id}`); `null` in lists.
    pub readable_count: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ListSnapshotsResponse {
    /// Snapshots the caller may open, newest first.
    pub snapshots: Vec<Snapshot>,
}

/// State of a captured memory relative to authoritative memory now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SnapshotItemStatus {
    /// The captured version is still the current version.
    Unchanged,
    /// A newer version exists.
    Changed,
    /// Deleted since capture.
    Deleted,
    /// Expired since capture.
    Expired,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SnapshotMemory {
    /// The memory as captured (embedding omitted).
    pub memory: Memory,
    pub status: SnapshotItemStatus,
    /// The memory's current version number.
    pub current_version: i32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, IntoParams, ToSchema)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct ListSnapshotMemoriesParams {
    /// 1..=200, default 50.
    #[serde(default)]
    pub limit: Option<u32>,
    /// `next_cursor` of the previous page (a memory id; keyset by memory id).
    #[serde(default)]
    pub cursor: Option<Uuid>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ListSnapshotMemoriesResponse {
    pub snapshot_id: Uuid,
    pub items: Vec<SnapshotMemory>,
    pub next_cursor: Option<Uuid>,
}

/// How authoritative memory differs from a snapshot (content-free).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SnapshotDiffKind {
    /// Readable live memory matching the capture filters that is not in the snapshot.
    Added,
    /// Captured memory with a newer current version.
    Changed,
    /// Captured memory deleted or expired since capture.
    Removed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct SnapshotDiffEntry {
    pub memory_id: Uuid,
    pub kind: SnapshotDiffKind,
    /// The captured version (`null` for `added`).
    pub snapshot_version: Option<i32>,
    /// The current version.
    pub current_version: i32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, IntoParams, ToSchema)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub struct SnapshotDiffParams {
    /// Maximum entries, 1..=1000 (default 200).
    #[serde(default)]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SnapshotDiffResponse {
    pub snapshot_id: Uuid,
    pub captured_at: DateTime<Utc>,
    /// The single time "now" was evaluated at.
    pub reference_time: DateTime<Utc>,
    /// Order: kind (`removed`, `changed`, `added`), then memory id.
    pub entries: Vec<SnapshotDiffEntry>,
    pub truncated: bool,
}

// ---------------------------------------------------------------------------------------
// Writable memory branches (experimental, v0.4): a private copy-on-write overlay on one
// snapshot. A branch stores only its changes (added memories, overridden fields, hidden
// memories); captured memories stay references to immutable versions. Every read
// re-checks the reader's current rights. Branch content never enters authoritative
// search. Merging is an explicit, per-change approval through the versioned, audited
// write path. See docs/BRANCHES.md and ADR 0015 §5.
// ---------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateBranchRequest {
    /// The snapshot to branch from. The caller must be able to open it.
    pub snapshot_id: Uuid,
    /// Unique per creating agent: 1..=128 of `[A-Za-z0-9_.-]`.
    pub name: String,
    /// Free text, 1..=1024 bytes.
    #[serde(default)]
    pub description: Option<String>,
}

/// Number of changes in a branch, by kind (applied ones included).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct BranchChangeCounts {
    pub added: u32,
    pub overridden: u32,
    pub hidden: u32,
    /// Changes already merged into authoritative memory.
    pub applied: u32,
}

/// A branch as seen by the caller (its creator or a tenant admin).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Branch {
    pub id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub snapshot_id: Uuid,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
    /// Last change to the branch (create, edit, revert, merge).
    pub updated_at: DateTime<Utc>,
    pub changes: BranchChangeCounts,
    /// Total bytes of branch-local content and metadata (counts toward the quota).
    pub stored_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ListBranchesResponse {
    /// The caller's branches (admins: the tenant's), newest first.
    pub branches: Vec<Branch>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum BranchChangeKind {
    /// A new, branch-local memory.
    Add,
    /// New values for selected fields of a captured memory.
    Override,
    /// Exclude a captured memory from the branch.
    Hide,
}

impl BranchChangeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Add => "add",
            Self::Override => "override",
            Self::Hide => "hide",
        }
    }
}

impl std::str::FromStr for BranchChangeKind {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "add" => Ok(Self::Add),
            "override" => Ok(Self::Override),
            "hide" => Ok(Self::Hide),
            other => Err(format!("unknown branch change kind `{other}`")),
        }
    }
}

/// Fields a branch may override on a captured memory. Omitted fields keep the captured
/// value. Type, owner, visibility, user, source and provenance are not overridable.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct BranchOverride {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<Object>)]
    pub metadata: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fact: Option<Fact>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub importance: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub occurred_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_from: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_to: Option<DateTime<Utc>>,
    /// Embedding of the new `content` (only with `content`). Without one, the server's
    /// embedding provider embeds the new content, if configured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub embedding: Option<Vec<f32>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub embedding_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub embedding_model_version: Option<String>,
}

impl BranchOverride {
    /// Whether no overridable field is set.
    pub fn is_empty(&self) -> bool {
        self.content.is_none()
            && self.metadata.is_none()
            && self.fact.is_none()
            && self.confidence.is_none()
            && self.importance.is_none()
            && self.occurred_at.is_none()
            && self.valid_from.is_none()
            && self.valid_to.is_none()
    }
}

/// One change to a branch. `add` takes `memory`; `override` takes `memory_id` and
/// `changes`; `hide` takes `memory_id`. A captured memory has at most one change per
/// branch: a new override or hide replaces the previous one.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct BranchChangeRequest {
    pub kind: BranchChangeKind,
    /// The captured memory to override or hide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_id: Option<Uuid>,
    /// The new memory (`add`). `idempotency_key`, `deduplicate`, `segmentation`,
    /// `expires_at` and `ttl_seconds` are not supported in a branch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<CreateMemoryRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes: Option<BranchOverride>,
}

/// Where a merged change went.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct BranchApplied {
    /// The authoritative memory created, updated or deleted.
    pub memory_id: Uuid,
    /// Its version after the merge.
    pub version: i32,
    pub applied_at: DateTime<Utc>,
    pub applied_by: Uuid,
}

/// A stored branch change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct BranchChange {
    /// For `add`, also the branch-local memory id.
    pub id: Uuid,
    pub kind: BranchChangeKind,
    /// The captured memory (`override`, `hide`).
    pub memory_id: Option<Uuid>,
    /// The captured version the change was made against (`override`, `hide`).
    pub base_version: Option<i32>,
    /// Increases with every edit of this change; part of the merge token.
    pub revision: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// The memory as the branch sees it (`add`, `override`; embedding omitted). `null`
    /// for `hide`, and when the captured memory is no longer readable by the caller.
    pub memory: Option<Memory>,
    pub applied: Option<BranchApplied>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ListBranchChangesResponse {
    pub branch_id: Uuid,
    /// Ordered by creation time, then id. Changes whose captured memory the caller can no
    /// longer read are omitted.
    pub changes: Vec<BranchChange>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum BranchMemoryOrigin {
    /// Captured by the snapshot, unchanged in the branch.
    Base,
    /// Captured by the snapshot, with fields overridden in the branch.
    Overridden,
    /// Added in the branch.
    Added,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct BranchMemory {
    /// The memory as the branch sees it (embedding omitted).
    pub memory: Memory,
    pub origin: BranchMemoryOrigin,
    /// The change that produced it (`overridden`, `added`).
    pub change_id: Option<Uuid>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ListBranchMemoriesResponse {
    pub branch_id: Uuid,
    pub items: Vec<BranchMemory>,
    pub next_cursor: Option<Uuid>,
}

/// What approving a change does to authoritative memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum MergeAction {
    /// `POST /v1/memories` (the approver owns the new memory).
    Create,
    /// An update of the branch's changed fields with `expected_version`.
    Update,
    /// A soft delete with `expected_version`.
    Delete,
}

/// Whether a change can be approved now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum MergeState {
    /// Authoritative memory is still at the base version (or the change adds a memory).
    Ready,
    /// Authoritative memory changed since the base version, but not in any field the
    /// branch changed: the branch's fields can be applied on top of the current version.
    Rebasable,
    /// A field changed in both the branch and authoritative memory, to different values.
    Conflict,
    /// A hide whose memory changed since the base version.
    Stale,
    /// The memory is deleted, expired, purged or no longer readable by the caller.
    Unavailable,
    /// Already merged.
    Applied,
}

impl MergeState {
    pub fn approvable(self) -> bool {
        matches!(self, Self::Ready | Self::Rebasable)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum FieldMergeStatus {
    /// Only the branch changed it.
    BranchOnly,
    /// Both changed it, to the same value.
    BothSame,
    /// Both changed it, to different values.
    Conflict,
}

/// One field the branch changed, with the three values (base, branch, current).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct FieldComparison {
    pub field: String,
    #[schema(value_type = Object)]
    pub base: serde_json::Value,
    #[schema(value_type = Object)]
    pub branch: serde_json::Value,
    /// `null` when the current memory is unavailable to the caller.
    #[schema(value_type = Object)]
    pub current: serde_json::Value,
    pub status: FieldMergeStatus,
}

/// Three-way comparison of one branch change (base snapshot version, branch, current
/// authoritative memory) and, when approvable, its merge proposal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct BranchComparisonEntry {
    pub change_id: Uuid,
    pub kind: BranchChangeKind,
    pub action: MergeAction,
    /// The captured memory (`override`, `hide`).
    pub memory_id: Option<Uuid>,
    pub base_version: Option<i32>,
    /// `null` when unavailable to the caller.
    pub current_version: Option<i32>,
    pub state: MergeState,
    /// Fields the branch changed (`override`), with their three values.
    pub fields: Vec<FieldComparison>,
    /// Fields changed in authoritative memory since the base version that the branch did
    /// not change (kept on merge).
    pub authoritative_changed: Vec<String>,
    /// Readable live memories whose fact has the same entity and attribute but another
    /// value (structured facts only; at most 10). Informational: approval does not
    /// supersede them.
    pub fact_conflicts: Vec<Uuid>,
    /// Pass this back to approve. Present only when `state` is approvable; it changes
    /// (and an old token is refused) when the change or the authoritative memory changes.
    pub token: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct BranchCompareResponse {
    pub branch_id: Uuid,
    pub snapshot_id: Uuid,
    /// The single time "now" was evaluated at.
    pub reference_time: DateTime<Utc>,
    /// Ordered by change creation time, then change id.
    pub entries: Vec<BranchComparisonEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct MergeItem {
    pub change_id: Uuid,
    /// The `token` from `GET /v1/branches/{id}/compare`.
    pub token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct MergeBranchRequest {
    /// 1..=100 changes, applied in one transaction: all or nothing.
    pub items: Vec<MergeItem>,
    /// Recorded on the version rows (1..=1024 bytes).
    #[serde(default)]
    pub change_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct MergeApplied {
    pub change_id: Uuid,
    pub action: MergeAction,
    pub memory_id: Uuid,
    pub version: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct MergeBranchResponse {
    pub branch_id: Uuid,
    pub applied: Vec<MergeApplied>,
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
