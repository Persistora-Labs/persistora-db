//! Validation of all untrusted input. Every API request passes through here before it
//! reaches storage. Limits are explicit so resource usage per request is bounded.

use crate::api::{
    BranchChangeKind, BranchChangeRequest, BranchOverride, CompileContextRequest,
    ConsolidationRequest, CreateAgentIdentityRequest, CreateAgentRequest, CreateBranchRequest,
    CreateLifecyclePolicyRequest, CreateMemoryRequest, CreateRelationRequest,
    CreateSnapshotRequest, CreateTenantRequest, DetectConflictsRequest, Granularity,
    KeywordRanking, LifecycleAction, LifecycleApplyRequest, LifecyclePreviewRequest,
    ListAuditParams, ListMemoriesParams, ListSnapshotMemoriesParams, MergeBranchRequest,
    RelationshipsParams, SearchFilters, SearchRequest, SnapshotDiffParams, SnapshotFilters,
    SupersedeRequest, UpdateAgentRequest, UpdateMemoryRequest, decode_memory_cursor,
};
use crate::error::ValidationError;
use crate::model::{Fact, MemoryType, RelationType};
use crate::segmentation::{
    MAX_SEGMENT_MAX_TOKENS, MAX_SEGMENTS_PER_MEMORY, MIN_SEGMENT_MAX_TOKENS, SegmentationConfig,
    segment,
};
use chrono::{DateTime, Utc};
use serde_json::Value;
use sha2::{Digest, Sha256};
use uuid::Uuid;

type VResult = Result<(), ValidationError>;

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub max_content_bytes: usize,
    pub max_metadata_bytes: usize,
    pub max_json_depth: usize,
    pub max_embedding_dim: usize,
    pub max_search_limit: u32,
    pub max_query_chars: usize,
    pub max_ttl_seconds: i64,
    pub max_filter_list_len: usize,
    /// Upper bound for `max_tokens` of context compilation.
    pub max_context_tokens: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_content_bytes: 64 * 1024,
            max_metadata_bytes: 16 * 1024,
            max_json_depth: 16,
            max_embedding_dim: 4096,
            max_search_limit: 100,
            max_query_chars: 1024,
            max_ttl_seconds: 10 * 366 * 24 * 3600,
            max_filter_list_len: 64,
            max_context_tokens: 32_000,
        }
    }
}

fn err(field: &'static str, reason: impl Into<String>) -> ValidationError {
    ValidationError::new(field, reason)
}

fn no_nul(field: &'static str, s: &str) -> VResult {
    // PostgreSQL TEXT/JSONB cannot store U+0000; reject early with a clear error.
    if s.contains('\0') {
        return Err(err(field, "must not contain NUL characters"));
    }
    Ok(())
}

/// Identifier-like names: 1..=128 chars of `[A-Za-z0-9_.-]`.
pub fn validate_name(field: &'static str, s: &str) -> VResult {
    if s.is_empty() || s.len() > 128 {
        return Err(err(field, "must be 1..=128 characters"));
    }
    if !s
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        return Err(err(
            field,
            "may contain only ASCII letters, digits, '_', '-', '.'",
        ));
    }
    Ok(())
}

fn opt_text(field: &'static str, s: Option<&str>, max: usize) -> VResult {
    if let Some(s) = s {
        if s.is_empty() || s.len() > max {
            return Err(err(field, format!("must be 1..={max} bytes")));
        }
        no_nul(field, s)?;
    }
    Ok(())
}

fn unit_interval(field: &'static str, v: Option<f32>) -> VResult {
    if let Some(v) = v
        && (!v.is_finite() || !(0.0..=1.0).contains(&v))
    {
        return Err(err(field, "must be a finite number in [0, 1]"));
    }
    Ok(())
}

pub fn validate_embedding(field: &'static str, v: &[f32], max_dim: usize) -> VResult {
    if v.is_empty() || v.len() > max_dim {
        return Err(err(field, format!("dimension must be 1..={max_dim}")));
    }
    if !v.iter().all(|x| x.is_finite()) {
        return Err(err(field, "must contain only finite numbers"));
    }
    if v.iter().all(|x| *x == 0.0) {
        return Err(err(field, "must not be the zero vector (cosine undefined)"));
    }
    Ok(())
}

fn json_depth_and_nul(field: &'static str, v: &Value, depth: usize, max_depth: usize) -> VResult {
    if depth > max_depth {
        return Err(err(field, format!("nesting depth exceeds {max_depth}")));
    }
    match v {
        Value::String(s) => no_nul(field, s),
        Value::Array(a) => a
            .iter()
            .try_for_each(|x| json_depth_and_nul(field, x, depth + 1, max_depth)),
        Value::Object(o) => o.iter().try_for_each(|(k, x)| {
            no_nul(field, k)?;
            json_depth_and_nul(field, x, depth + 1, max_depth)
        }),
        _ => Ok(()),
    }
}

/// A JSON object (not array/scalar) within size and depth limits.
pub fn validate_json_object(field: &'static str, v: &Value, limits: &Limits) -> VResult {
    if !v.is_object() {
        return Err(err(field, "must be a JSON object"));
    }
    let size = serde_json::to_vec(v).map(|b| b.len()).unwrap_or(usize::MAX);
    if size > limits.max_metadata_bytes {
        return Err(err(
            field,
            format!(
                "serialized size exceeds {} bytes",
                limits.max_metadata_bytes
            ),
        ));
    }
    json_depth_and_nul(field, v, 0, limits.max_json_depth)
}

pub fn validate_content(content: &str, limits: &Limits) -> VResult {
    if content.trim().is_empty() {
        return Err(err("content", "must not be empty"));
    }
    if content.len() > limits.max_content_bytes {
        return Err(err(
            "content",
            format!("exceeds {} bytes", limits.max_content_bytes),
        ));
    }
    no_nul("content", content)
}

pub fn validate_idempotency_key(k: &str) -> VResult {
    if k.is_empty() || k.len() > 128 || !k.chars().all(|c| c.is_ascii_graphic()) {
        return Err(err(
            "idempotency_key",
            "must be 1..=128 printable ASCII characters",
        ));
    }
    Ok(())
}

/// A structured fact: every part non-empty after trimming, bounded, no NUL.
pub fn validate_fact(field: &'static str, f: &Fact) -> VResult {
    for (part, max) in [(&f.entity, 256), (&f.attribute, 256), (&f.value, 1024)] {
        if part.trim().is_empty() || part.len() > max {
            return Err(err(
                field,
                "entity and attribute must be 1..=256 bytes, value 1..=1024 bytes",
            ));
        }
        no_nul(field, part)?;
    }
    Ok(())
}

fn validity(from: Option<DateTime<Utc>>, to: Option<DateTime<Utc>>) -> VResult {
    if let (Some(f), Some(t)) = (from, to)
        && t <= f
    {
        return Err(err("valid_to", "must be after valid_from"));
    }
    Ok(())
}

pub fn validate_create_tenant(r: &CreateTenantRequest) -> VResult {
    validate_name("name", &r.name)?;
    if let Some(a) = &r.admin_agent_name {
        validate_name("admin_agent_name", a)?;
    }
    Ok(())
}

/// Issuer: an absolute `https://` URL (or `http://` for local tests), at most 512 bytes,
/// no whitespace or control characters. Subject: 1..=256 bytes, no control characters.
/// Whether the server trusts the issuer is checked separately against its configuration.
pub fn validate_create_agent_identity(r: &CreateAgentIdentityRequest) -> VResult {
    let iss = &r.issuer;
    if iss.is_empty() || iss.len() > 512 {
        return Err(err("issuer", "must be 1..=512 bytes"));
    }
    if !(iss.starts_with("https://") || iss.starts_with("http://"))
        || iss.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(err("issuer", "must be an absolute https URL"));
    }
    if r.subject.is_empty() || r.subject.len() > 256 {
        return Err(err("subject", "must be 1..=256 bytes"));
    }
    if r.subject.chars().any(char::is_control) {
        return Err(err("subject", "must not contain control characters"));
    }
    Ok(())
}

pub fn validate_create_agent(r: &CreateAgentRequest) -> VResult {
    validate_name("name", &r.name)?;
    if let Some(rl) = r.rate_limit_per_minute
        && !(1..=1_000_000).contains(&rl)
    {
        return Err(err("rate_limit_per_minute", "must be 1..=1000000"));
    }
    if let Some(t) = r.query_timeout_ms
        && !(10..=60_000).contains(&t)
    {
        return Err(err("query_timeout_ms", "must be 10..=60000"));
    }
    Ok(())
}

pub fn validate_update_agent(r: &UpdateAgentRequest) -> VResult {
    if r.role.is_none()
        && r.rate_limit_per_minute.is_none()
        && r.query_timeout_ms.is_none()
        && r.disabled.is_none()
    {
        return Err(err("body", "at least one field must be set"));
    }
    if let Some(rl) = r.rate_limit_per_minute
        && !(1..=1_000_000).contains(&rl)
    {
        return Err(err("rate_limit_per_minute", "must be 1..=1000000"));
    }
    if let Some(t) = r.query_timeout_ms
        && !(10..=60_000).contains(&t)
    {
        return Err(err("query_timeout_ms", "must be 10..=60000"));
    }
    Ok(())
}

pub fn validate_create(r: &CreateMemoryRequest, limits: &Limits) -> VResult {
    validate_content(&r.content, limits)?;
    if let Some(m) = &r.metadata {
        validate_json_object("metadata", m, limits)?;
    }
    if let Some(p) = &r.provenance {
        validate_json_object("provenance", p, limits)?;
    }
    if let Some(e) = &r.embedding {
        validate_embedding("embedding", e, limits.max_embedding_dim)?;
        if r.embedding_model.is_none() {
            return Err(err(
                "embedding_model",
                "is required when an embedding is supplied",
            ));
        }
    }
    opt_text("embedding_model", r.embedding_model.as_deref(), 256)?;
    opt_text(
        "embedding_model_version",
        r.embedding_model_version.as_deref(),
        128,
    )?;
    opt_text("user_id", r.user_id.as_deref(), 256)?;
    opt_text("source", r.source.as_deref(), 512)?;
    unit_interval("confidence", r.confidence)?;
    unit_interval("importance", r.importance)?;
    validity(r.valid_from, r.valid_to)?;
    if let Some(f) = &r.fact {
        validate_fact("fact", f)?;
    }
    if r.expires_at.is_some() && r.ttl_seconds.is_some() {
        return Err(err("ttl_seconds", "cannot be combined with expires_at"));
    }
    if let Some(ttl) = r.ttl_seconds
        && (ttl <= 0 || ttl > limits.max_ttl_seconds)
    {
        return Err(err(
            "ttl_seconds",
            format!("must be 1..={}", limits.max_ttl_seconds),
        ));
    }
    if let Some(k) = &r.idempotency_key {
        validate_idempotency_key(k)?;
    }
    if let Some(cfg) = &r.segmentation {
        validate_segmentation(cfg, &r.content)?;
    }
    Ok(())
}

/// `segmentation` on create: bounds of `max_tokens` and `overlap_tokens`, and at most
/// [`MAX_SEGMENTS_PER_MEMORY`] segments for this content.
pub fn validate_segmentation(cfg: &SegmentationConfig, content: &str) -> VResult {
    let max = cfg.max();
    if !(MIN_SEGMENT_MAX_TOKENS..=MAX_SEGMENT_MAX_TOKENS).contains(&max) {
        return Err(err(
            "segmentation.max_tokens",
            format!("must be {MIN_SEGMENT_MAX_TOKENS}..={MAX_SEGMENT_MAX_TOKENS}"),
        ));
    }
    if cfg.overlap() > max / 2 {
        return Err(err(
            "segmentation.overlap_tokens",
            format!("must be 0..={} (half of max_tokens)", max / 2),
        ));
    }
    if segment(content, cfg).len() > MAX_SEGMENTS_PER_MEMORY {
        return Err(err(
            "segmentation",
            format!("would produce more than {MAX_SEGMENTS_PER_MEMORY} segments; raise max_tokens"),
        ));
    }
    Ok(())
}

/// Rules that only apply to `granularity: segment` retrieval.
fn validate_granularity(
    granularity: Option<Granularity>,
    as_of: bool,
    keyword_ranking: Option<KeywordRanking>,
    has_query: bool,
) -> VResult {
    if granularity != Some(Granularity::Segment) {
        return Ok(());
    }
    if as_of {
        return Err(err(
            "as_of",
            "is not supported with granularity=segment (segments have no history)",
        ));
    }
    if keyword_ranking == Some(KeywordRanking::Bm25) {
        return Err(err(
            "keyword_ranking",
            "bm25 is not supported with granularity=segment (use cover_density)",
        ));
    }
    if !has_query {
        return Err(err(
            "query",
            "granularity=segment needs a query or an embedding",
        ));
    }
    Ok(())
}

/// Hard upper bound for the `max_batch_items` setting: a batch is inserted with one
/// multi-row statement of 26 bound parameters per row, and PostgreSQL accepts at most
/// 65,535 parameters per statement.
pub const MAX_BATCH_ITEMS_LIMIT: usize = 1000;

/// Shape of a batch create: 1..=`max_items` items (`max_items` is clamped to
/// [`MAX_BATCH_ITEMS_LIMIT`]).
pub fn validate_batch_size(items: usize, max_items: usize) -> VResult {
    let max = max_items.clamp(1, MAX_BATCH_ITEMS_LIMIT);
    if items == 0 || items > max {
        return Err(err("memories", format!("must contain 1..={max} items")));
    }
    Ok(())
}

/// Per-item validation of a batch create, in request order: [`validate_create`] for
/// each item, and an `idempotency_key` may appear only once per batch (later
/// occurrences fail; the first is validated normally).
pub fn validate_batch_items(items: &[CreateMemoryRequest], limits: &Limits) -> Vec<VResult> {
    let mut seen: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    items
        .iter()
        .enumerate()
        .map(|(i, r)| {
            validate_create(r, limits)?;
            if let Some(k) = r.idempotency_key.as_deref() {
                if let Some(first) = seen.get(k) {
                    return Err(err(
                        "idempotency_key",
                        format!("repeats the key of item {first} in this batch"),
                    ));
                }
                seen.insert(k, i);
            }
            Ok(())
        })
        .collect()
}

pub fn validate_update(r: &UpdateMemoryRequest, limits: &Limits) -> VResult {
    if r.is_noop() {
        return Err(err("body", "at least one field must be updated"));
    }
    if let Some(c) = &r.content {
        validate_content(c, limits)?;
    }
    if let Some(m) = &r.metadata {
        validate_json_object("metadata", m, limits)?;
    }
    if let Some(p) = &r.provenance {
        validate_json_object("provenance", p, limits)?;
    }
    if let Some(Some(e)) = &r.embedding {
        validate_embedding("embedding", e, limits.max_embedding_dim)?;
        if r.embedding_model.is_none() {
            return Err(err(
                "embedding_model",
                "is required when an embedding is supplied",
            ));
        }
    }
    if r.embedding_model.is_some() && !matches!(r.embedding, Some(Some(_))) {
        return Err(err(
            "embedding_model",
            "may only be set together with a new embedding",
        ));
    }
    opt_text("embedding_model", r.embedding_model.as_deref(), 256)?;
    opt_text(
        "embedding_model_version",
        r.embedding_model_version.as_deref(),
        128,
    )?;
    if let Some(Some(s)) = &r.source {
        opt_text("source", Some(s), 512)?;
    }
    opt_text("change_reason", r.change_reason.as_deref(), 1024)?;
    unit_interval("confidence", r.confidence)?;
    unit_interval("importance", r.importance)?;
    if let Some(v) = r.expected_version
        && v < 1
    {
        return Err(err("expected_version", "must be >= 1"));
    }
    validity(r.valid_from, r.valid_to.flatten())?;
    if let Some(Some(f)) = &r.fact {
        validate_fact("fact", f)?;
    }
    Ok(())
}

pub fn validate_search(r: &SearchRequest, limits: &Limits) -> VResult {
    if let Some(q) = &r.query {
        if q.trim().is_empty() || q.chars().count() > limits.max_query_chars {
            return Err(err(
                "query",
                format!("must be 1..={} characters", limits.max_query_chars),
            ));
        }
        no_nul("query", q)?;
    }
    if let Some(e) = &r.embedding {
        validate_embedding("embedding", e, limits.max_embedding_dim)?;
        // Without a model the embedding space is unknown, and comparing against
        // vectors from another model would return meaningless similarities.
        if r.embedding_model.is_none() {
            return Err(err(
                "embedding_model",
                "is required when an embedding is supplied",
            ));
        }
    }
    opt_text("embedding_model", r.embedding_model.as_deref(), 256)?;
    opt_text(
        "embedding_model_version",
        r.embedding_model_version.as_deref(),
        128,
    )?;
    if r.embedding_model_version.is_some() && r.embedding_model.is_none() {
        return Err(err("embedding_model_version", "requires embedding_model"));
    }
    if let Some(l) = r.limit
        && (l == 0 || l > limits.max_search_limit)
    {
        return Err(err(
            "limit",
            format!("must be 1..={}", limits.max_search_limit),
        ));
    }
    if let Some(ef) = r.ef_search
        && !(1..=1000).contains(&ef)
    {
        return Err(err("ef_search", "must be 1..=1000"));
    }
    if let Some(w) = &r.weights
        && !w
            .all()
            .iter()
            .all(|x| x.is_finite() && (0.0..=100.0).contains(x))
    {
        return Err(err(
            "weights",
            "each weight must be a finite number in [0, 100]",
        ));
    }
    if let Some(h) = r.recency_half_life_hours
        && (!h.is_finite() || h <= 0.0 || h > 1_000_000.0)
    {
        return Err(err("recency_half_life_hours", "must be in (0, 1000000]"));
    }
    if let Some(f) = &r.filters {
        validate_filters(f, limits)?;
    }
    validate_granularity(
        r.granularity,
        r.as_of.is_some(),
        r.keyword_ranking,
        r.query.is_some() || r.embedding.is_some(),
    )
}

fn validate_filters(f: &SearchFilters, limits: &Limits) -> VResult {
    {
        if let Some(ts) = &f.memory_types
            && (ts.is_empty() || ts.len() > MemoryType::ALL.len())
        {
            return Err(err("filters.memory_types", "must list 1..=4 types"));
        }
        if let Some(a) = &f.agent_ids
            && (a.is_empty() || a.len() > limits.max_filter_list_len)
        {
            return Err(err(
                "filters.agent_ids",
                format!("must list 1..={} ids", limits.max_filter_list_len),
            ));
        }
        opt_text("filters.user_id", f.user_id.as_deref(), 256)?;
        opt_text("filters.source", f.source.as_deref(), 512)?;
        if let Some(m) = &f.metadata {
            validate_json_object("filters.metadata", m, limits)?;
        }
        unit_interval("filters.min_importance", f.min_importance)?;
        unit_interval("filters.min_confidence", f.min_confidence)?;
        opt_text("filters.entity", f.entity.as_deref(), 256)?;
        opt_text("filters.attribute", f.attribute.as_deref(), 256)?;
    }
    Ok(())
}

pub fn validate_detect_conflicts(r: &DetectConflictsRequest, limits: &Limits) -> VResult {
    match (&r.proposed, r.memory_id) {
        (Some(p), None) => {
            let f = p
                .fact
                .as_ref()
                .ok_or_else(|| err("proposed.fact", "is required"))?;
            validate_fact("proposed.fact", f)?;
            if let Some(c) = &p.content {
                validate_content(c, limits)?;
            }
            opt_text("proposed.source", p.source.as_deref(), 512)?;
            unit_interval("proposed.confidence", p.confidence)?;
            validity(p.valid_from, p.valid_to)?;
        }
        (None, Some(_)) => {}
        _ => {
            return Err(err(
                "body",
                "exactly one of `proposed` and `memory_id` must be set",
            ));
        }
    }
    if let Some(l) = r.limit
        && !(1..=100).contains(&l)
    {
        return Err(err("limit", "must be 1..=100"));
    }
    Ok(())
}

pub fn validate_supersede(r: &SupersedeRequest) -> VResult {
    opt_text("reason", r.reason.as_deref(), 1024)?;
    if let Some(v) = r.expected_version
        && v < 1
    {
        return Err(err("expected_version", "must be >= 1"));
    }
    Ok(())
}

pub fn validate_create_relation(r: &CreateRelationRequest) -> VResult {
    if r.relation_type == RelationType::Supersedes {
        return Err(err(
            "relation_type",
            "use POST /v1/memories/{id}/supersede to create `supersedes` (it also ends the \
             superseded memory's validity)",
        ));
    }
    opt_text("reason", r.reason.as_deref(), 1024)?;
    unit_interval("confidence", r.confidence)
}

/// Parsed relationship traversal parameters: (depth, types, limit).
pub fn parse_relationships_params(
    q: &RelationshipsParams,
) -> Result<(u32, Option<Vec<RelationType>>, u32), ValidationError> {
    let depth = q.depth.unwrap_or(1);
    if !(1..=3).contains(&depth) {
        return Err(err("depth", "must be 1..=3"));
    }
    let limit = q.limit.unwrap_or(50);
    if !(1..=200).contains(&limit) {
        return Err(err("limit", "must be 1..=200"));
    }
    let types = match &q.types {
        None => None,
        Some(s) => {
            let mut v = Vec::new();
            for t in s.split(',').map(str::trim).filter(|t| !t.is_empty()) {
                let rt: RelationType = t.parse().map_err(|e: String| err("types", e))?;
                if !v.contains(&rt) {
                    v.push(rt);
                }
            }
            if v.is_empty() {
                return Err(err("types", "must list at least one relation type"));
            }
            Some(v)
        }
    };
    Ok((depth, types, limit))
}

/// Parsed `GET /v1/memories` parameters.
#[derive(Debug, Clone, PartialEq)]
pub struct MemoryListQuery {
    pub limit: u32,
    pub after: Option<(DateTime<Utc>, Uuid)>,
    pub memory_type: Option<MemoryType>,
    pub owner: Option<Uuid>,
    pub has_fact: Option<bool>,
    pub fact_entity: Option<String>,
    pub fact_attribute: Option<String>,
}

fn page_limit(limit: Option<u32>) -> Result<u32, ValidationError> {
    let limit = limit.unwrap_or(50);
    if !(1..=100).contains(&limit) {
        return Err(err("limit", "must be 1..=100"));
    }
    Ok(limit)
}

pub fn parse_list_memories(q: &ListMemoriesParams) -> Result<MemoryListQuery, ValidationError> {
    let limit = page_limit(q.limit)?;
    let after = match q.cursor.as_deref() {
        None => None,
        Some(c) => Some(decode_memory_cursor(c).ok_or_else(|| err("cursor", "is not valid"))?),
    };
    opt_text("fact_entity", q.fact_entity.as_deref(), 256)?;
    opt_text("fact_attribute", q.fact_attribute.as_deref(), 256)?;
    if q.has_fact == Some(false) && (q.fact_entity.is_some() || q.fact_attribute.is_some()) {
        return Err(err(
            "has_fact",
            "has_fact=false cannot be combined with fact filters",
        ));
    }
    Ok(MemoryListQuery {
        limit,
        after,
        memory_type: q.memory_type,
        owner: q.owner,
        has_fact: q.has_fact,
        fact_entity: q.fact_entity.clone(),
        fact_attribute: q.fact_attribute.clone(),
    })
}

/// Validates `GET /v1/audit` parameters; returns the page size.
pub fn validate_list_audit(q: &ListAuditParams) -> Result<u32, ValidationError> {
    let limit = page_limit(q.limit)?;
    if let Some(b) = q.before_id
        && b < 1
    {
        return Err(err("before_id", "must be positive"));
    }
    if let Some(a) = q.action.as_deref() {
        if a.is_empty() || a.len() > 64 {
            return Err(err("action", "must be 1..=64 characters"));
        }
        if !a
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '.'))
        {
            return Err(err(
                "action",
                "may contain only lowercase ASCII letters, digits, '_', '.'",
            ));
        }
    }
    Ok(limit)
}

pub fn validate_consolidation(r: &ConsolidationRequest) -> VResult {
    opt_text("entity", r.entity.as_deref(), 256)?;
    opt_text("attribute", r.attribute.as_deref(), 256)?;
    if let Some(l) = r.limit
        && !(1..=200).contains(&l)
    {
        return Err(err("limit", "must be 1..=200"));
    }
    Ok(())
}

pub fn validate_compile_context(r: &CompileContextRequest, limits: &Limits) -> VResult {
    if r.format == Some(crate::api::ContextFormat::Messages) && r.max_tokens < 128 {
        return Err(err(
            "max_tokens",
            "must be at least 128 for format=messages (the notice and message overhead are counted)",
        ));
    }
    if !(16..=limits.max_context_tokens).contains(&r.max_tokens) {
        return Err(err(
            "max_tokens",
            format!("must be 16..={}", limits.max_context_tokens),
        ));
    }
    if let Some(c) = r.candidate_limit
        && !(1..=limits.max_search_limit).contains(&c)
    {
        return Err(err(
            "candidate_limit",
            format!("must be 1..={}", limits.max_search_limit),
        ));
    }
    // Compile without a query and embedding is allowed for whole memories only (the
    // server may also embed the query, so only the client's inputs are checked here).
    validate_granularity(
        r.granularity,
        false,
        r.keyword_ranking,
        r.query.is_some() || r.embedding.is_some(),
    )?;
    // Reuse the search rules for the retrieval part.
    validate_search(
        &SearchRequest {
            query: r.query.clone(),
            embedding: r.embedding.clone(),
            embedding_model: r.embedding_model.clone(),
            embedding_model_version: r.embedding_model_version.clone(),
            recency_half_life_hours: r.recency_half_life_hours,
            filters: Some(SearchFilters {
                memory_types: r.memory_types.clone(),
                metadata: r.metadata.clone(),
                min_confidence: r.min_confidence,
                entity: r.entity.clone(),
                ..Default::default()
            }),
            ..Default::default()
        },
        limits,
    )
}

/// Normalize content for deduplication: trim and collapse internal whitespace.
pub fn normalize_content(content: &str) -> String {
    content.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Hash identifying "the same memory" for deduplication (scoped per tenant+agent in SQL).
pub fn content_hash(memory_type: MemoryType, content: &str) -> Vec<u8> {
    let mut h = Sha256::new();
    h.update(memory_type.as_str().as_bytes());
    h.update([0u8]);
    h.update(normalize_content(content).as_bytes());
    h.finalize().to_vec()
}

/// Hash of a full create request, used to detect idempotency-key reuse with a different body.
pub fn request_hash(r: &CreateMemoryRequest) -> Vec<u8> {
    let mut canonical = r.clone();
    canonical.idempotency_key = None;
    // serde_json::Map is a BTreeMap (no `preserve_order`), so key order is canonical.
    let bytes = serde_json::to_vec(&canonical).unwrap_or_default();
    Sha256::digest(&bytes).to_vec()
}

/// A lifecycle policy: identifier-like name, bounded criteria, and exactly the
/// parameters its action needs.
pub fn validate_lifecycle_policy(r: &CreateLifecyclePolicyRequest) -> VResult {
    use crate::lifecycle::{MAX_EXPIRE_AFTER_HOURS, MAX_UNCHANGED_HOURS};
    validate_name("name", &r.name)?;
    let m = &r.matcher;
    if m.unchanged_for_hours > MAX_UNCHANGED_HOURS {
        return Err(err(
            "match.unchanged_for_hours",
            format!("must be 0..={MAX_UNCHANGED_HOURS}"),
        ));
    }
    if let Some(types) = &m.memory_types {
        if types.is_empty() {
            return Err(err("match.memory_types", "must not be empty when given"));
        }
        let mut seen = std::collections::HashSet::new();
        if !types.iter().all(|t| seen.insert(*t)) {
            return Err(err("match.memory_types", "must not repeat a type"));
        }
    }
    unit_interval("match.max_importance", m.max_importance)?;
    unit_interval("match.max_confidence", m.max_confidence)?;
    match r.action {
        LifecycleAction::Expire => {
            match r.expire_after_hours {
                Some(h) if h <= MAX_EXPIRE_AFTER_HOURS => {}
                Some(_) => {
                    return Err(err(
                        "expire_after_hours",
                        format!("must be 0..={MAX_EXPIRE_AFTER_HOURS}"),
                    ));
                }
                None => return Err(err("expire_after_hours", "is required for action expire")),
            }
            if r.importance_factor.is_some() {
                return Err(err(
                    "importance_factor",
                    "is only for action lower_importance",
                ));
            }
        }
        LifecycleAction::LowerImportance => {
            match r.importance_factor {
                Some(f) if f.is_finite() && f > 0.0 && f < 1.0 => {}
                Some(_) => return Err(err("importance_factor", "must be in (0, 1)")),
                None => {
                    return Err(err(
                        "importance_factor",
                        "is required for action lower_importance",
                    ));
                }
            }
            if r.expire_after_hours.is_some() {
                return Err(err("expire_after_hours", "is only for action expire"));
            }
        }
        LifecycleAction::Delete => {
            if r.expire_after_hours.is_some() {
                return Err(err("expire_after_hours", "is only for action expire"));
            }
            if r.importance_factor.is_some() {
                return Err(err(
                    "importance_factor",
                    "is only for action lower_importance",
                ));
            }
        }
    }
    Ok(())
}

pub fn validate_lifecycle_preview(r: &LifecyclePreviewRequest) -> VResult {
    use crate::lifecycle::{MAX_POLICIES, MAX_PREVIEW_LIMIT};
    if let Some(l) = r.limit
        && !(1..=MAX_PREVIEW_LIMIT).contains(&l)
    {
        return Err(err("limit", format!("must be 1..={MAX_PREVIEW_LIMIT}")));
    }
    if let Some(ids) = &r.policy_ids {
        if ids.is_empty() || ids.len() as i64 > MAX_POLICIES {
            return Err(err(
                "policy_ids",
                format!("must list 1..={MAX_POLICIES} ids"),
            ));
        }
        let mut seen = std::collections::HashSet::new();
        if !ids.iter().all(|i| seen.insert(*i)) {
            return Err(err("policy_ids", "must not repeat an id"));
        }
    }
    Ok(())
}

pub fn validate_lifecycle_apply(r: &LifecycleApplyRequest) -> VResult {
    use crate::lifecycle::MAX_APPLY_ITEMS;
    if r.items.is_empty() || r.items.len() > MAX_APPLY_ITEMS {
        return Err(err(
            "items",
            format!("must contain 1..={MAX_APPLY_ITEMS} items"),
        ));
    }
    let mut seen = std::collections::HashSet::new();
    for it in &r.items {
        if it.expected_version < 1 {
            return Err(err("items.expected_version", "must be >= 1"));
        }
        if !seen.insert((it.policy_id, it.memory_id)) {
            return Err(err(
                "items",
                "must not repeat a (policy_id, memory_id) pair",
            ));
        }
    }
    Ok(())
}

/// Snapshot creation: name, description and capture filters (structured fields only).
pub fn validate_create_snapshot(r: &CreateSnapshotRequest, limits: &Limits) -> VResult {
    validate_name("name", &r.name)?;
    opt_text("description", r.description.as_deref(), 1024)?;
    if let Some(f) = &r.filters {
        validate_snapshot_filters(f, limits)?;
    }
    Ok(())
}

fn validate_snapshot_filters(f: &SnapshotFilters, limits: &Limits) -> VResult {
    if let Some(ts) = &f.memory_types
        && (ts.is_empty() || ts.len() > MemoryType::ALL.len())
    {
        return Err(err("filters.memory_types", "must list 1..=4 types"));
    }
    if let Some(a) = &f.agent_ids
        && (a.is_empty() || a.len() > limits.max_filter_list_len)
    {
        return Err(err(
            "filters.agent_ids",
            format!("must list 1..={} ids", limits.max_filter_list_len),
        ));
    }
    opt_text("filters.user_id", f.user_id.as_deref(), 256)?;
    if let Some(m) = &f.metadata {
        validate_json_object("filters.metadata", m, limits)?;
    }
    opt_text("filters.entity", f.entity.as_deref(), 256)?;
    Ok(())
}

/// Page size of snapshot item listing: 1..=200, default 50.
pub fn snapshot_page_limit(q: &ListSnapshotMemoriesParams) -> Result<u32, ValidationError> {
    match q.limit {
        None => Ok(50),
        Some(n) if (1..=200).contains(&n) => Ok(n),
        Some(_) => Err(err("limit", "must be 1..=200")),
    }
}

/// Snapshot diff size: 1..=1000, default 200.
pub fn snapshot_diff_limit(q: &SnapshotDiffParams) -> Result<u32, ValidationError> {
    match q.limit {
        None => Ok(200),
        Some(n) if (1..=1000).contains(&n) => Ok(n),
        Some(_) => Err(err("limit", "must be 1..=1000")),
    }
}

/// Search inside a snapshot: the normal search rules, plus no `as_of` (a snapshot is
/// already a point in history) and memory granularity only (segments index live
/// memories).
pub fn validate_snapshot_search(r: &SearchRequest, limits: &Limits) -> VResult {
    if r.as_of.is_some() {
        return Err(err("as_of", "is not supported inside a snapshot"));
    }
    if r.granularity == Some(Granularity::Segment) {
        return Err(err(
            "granularity",
            "segment granularity is not supported inside a snapshot",
        ));
    }
    validate_search(r, limits)
}

/// Context compilation inside a snapshot (memory granularity only).
pub fn validate_snapshot_context(r: &CompileContextRequest, limits: &Limits) -> VResult {
    if r.granularity == Some(Granularity::Segment) {
        return Err(err(
            "granularity",
            "segment granularity is not supported inside a snapshot",
        ));
    }
    validate_compile_context(r, limits)
}

/// Most changes approved by one merge call.
pub const MAX_MERGE_ITEMS: usize = 100;

pub fn validate_create_branch(r: &CreateBranchRequest) -> VResult {
    validate_name("name", &r.name)?;
    opt_text("description", r.description.as_deref(), 1024)
}

/// Fields of an override: the update rules for each given field, at least one field,
/// and an embedding only together with new content.
pub fn validate_branch_override(o: &BranchOverride, limits: &Limits) -> VResult {
    if o.is_empty() {
        return Err(err("changes", "must set at least one field"));
    }
    if let Some(c) = &o.content {
        validate_content(c, limits)?;
    }
    if let Some(m) = &o.metadata {
        validate_json_object("changes.metadata", m, limits)?;
    }
    if let Some(f) = &o.fact {
        validate_fact("changes.fact", f)?;
    }
    unit_interval("changes.confidence", o.confidence)?;
    unit_interval("changes.importance", o.importance)?;
    validity(o.valid_from, o.valid_to)?;
    match (&o.embedding, &o.content) {
        (Some(_), None) => {
            return Err(err("changes.embedding", "may only be set with new content"));
        }
        (Some(e), Some(_)) => {
            validate_embedding("changes.embedding", e, limits.max_embedding_dim)?;
            if o.embedding_model.is_none() {
                return Err(err(
                    "changes.embedding_model",
                    "is required when an embedding is supplied",
                ));
            }
        }
        (None, _) => {
            if o.embedding_model.is_some() || o.embedding_model_version.is_some() {
                return Err(err(
                    "changes.embedding_model",
                    "may only be set together with an embedding",
                ));
            }
        }
    }
    opt_text("changes.embedding_model", o.embedding_model.as_deref(), 256)?;
    opt_text(
        "changes.embedding_model_version",
        o.embedding_model_version.as_deref(),
        128,
    )
}

/// A branch change: the right fields for its kind, each validated as on create/update.
/// Branch-local memories take no idempotency key, deduplication, segmentation or expiry.
pub fn validate_branch_change(r: &BranchChangeRequest, limits: &Limits) -> VResult {
    match r.kind {
        BranchChangeKind::Add => {
            if r.memory_id.is_some() || r.changes.is_some() {
                return Err(err("kind", "`add` takes `memory` only"));
            }
            let m = r
                .memory
                .as_ref()
                .ok_or_else(|| err("memory", "is required for `add`"))?;
            if m.idempotency_key.is_some()
                || m.deduplicate.is_some()
                || m.segmentation.is_some()
                || m.expires_at.is_some()
                || m.ttl_seconds.is_some()
            {
                return Err(err(
                    "memory",
                    "idempotency_key, deduplicate, segmentation, expires_at and ttl_seconds                      are not supported in a branch",
                ));
            }
            validate_create(m, limits)
        }
        BranchChangeKind::Override => {
            if r.memory.is_some() || r.memory_id.is_none() {
                return Err(err("kind", "`override` takes `memory_id` and `changes`"));
            }
            let o = r
                .changes
                .as_ref()
                .ok_or_else(|| err("changes", "is required for `override`"))?;
            validate_branch_override(o, limits)
        }
        BranchChangeKind::Hide => {
            if r.memory.is_some() || r.changes.is_some() || r.memory_id.is_none() {
                return Err(err("kind", "`hide` takes `memory_id` only"));
            }
            Ok(())
        }
    }
}

pub fn validate_merge_branch(r: &MergeBranchRequest) -> VResult {
    if r.items.is_empty() || r.items.len() > MAX_MERGE_ITEMS {
        return Err(err(
            "items",
            format!("must list 1..={MAX_MERGE_ITEMS} changes"),
        ));
    }
    let mut seen = std::collections::BTreeSet::new();
    for i in &r.items {
        if !seen.insert(i.change_id) {
            return Err(err("items", "lists a change more than once"));
        }
        if i.token.len() != 32 || !i.token.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(err(
                "items.token",
                "must be the 32-character token from compare",
            ));
        }
    }
    opt_text("change_reason", r.change_reason.as_deref(), 1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_rules() {
        use crate::api::{BranchChangeKind as K, MergeItem};
        let l = Limits::default();
        let mem = |c: &str| CreateMemoryRequest {
            memory_type: MemoryType::Semantic,
            content: c.into(),
            metadata: None,
            embedding: None,
            embedding_model: None,
            embedding_model_version: None,
            user_id: None,
            source: None,
            provenance: None,
            confidence: None,
            importance: None,
            visibility: None,
            occurred_at: None,
            valid_from: None,
            valid_to: None,
            fact: None,
            expires_at: None,
            ttl_seconds: None,
            idempotency_key: None,
            deduplicate: None,
            segmentation: None,
        };
        let req =
            |kind, id: Option<Uuid>, m: Option<CreateMemoryRequest>, c: Option<BranchOverride>| {
                BranchChangeRequest {
                    kind,
                    memory_id: id,
                    memory: m,
                    changes: c,
                }
            };
        let id = Some(Uuid::nil());
        let o = || {
            Some(BranchOverride {
                importance: Some(0.9),
                ..Default::default()
            })
        };
        assert!(validate_branch_change(&req(K::Add, None, Some(mem("x")), None), &l).is_ok());
        assert!(validate_branch_change(&req(K::Add, id, Some(mem("x")), None), &l).is_err());
        assert!(validate_branch_change(&req(K::Add, None, None, None), &l).is_err());
        let mut keyed = mem("x");
        keyed.idempotency_key = Some("k".into());
        assert!(validate_branch_change(&req(K::Add, None, Some(keyed), None), &l).is_err());
        assert!(validate_branch_change(&req(K::Override, id, None, o()), &l).is_ok());
        assert!(validate_branch_change(&req(K::Override, None, None, o()), &l).is_err());
        let empty = Some(BranchOverride::default());
        assert!(validate_branch_change(&req(K::Override, id, None, empty), &l).is_err());
        let bad = Some(BranchOverride {
            importance: Some(2.0),
            ..Default::default()
        });
        assert!(validate_branch_change(&req(K::Override, id, None, bad), &l).is_err());
        let emb_only = Some(BranchOverride {
            importance: Some(0.1),
            embedding: Some(vec![0.1; 4]),
            embedding_model: Some("m".into()),
            ..Default::default()
        });
        assert!(validate_branch_change(&req(K::Override, id, None, emb_only), &l).is_err());
        assert!(validate_branch_change(&req(K::Hide, id, None, None), &l).is_ok());
        assert!(validate_branch_change(&req(K::Hide, id, None, o()), &l).is_err());

        let item = |t: &str| MergeItem {
            change_id: Uuid::nil(),
            token: t.into(),
        };
        let ok = "0123456789abcdef0123456789abcdef";
        let merge = |items| MergeBranchRequest {
            items,
            change_reason: None,
        };
        assert!(validate_merge_branch(&merge(vec![item(ok)])).is_ok());
        assert!(validate_merge_branch(&merge(vec![])).is_err());
        assert!(validate_merge_branch(&merge(vec![item(ok), item(ok)])).is_err());
        assert!(validate_merge_branch(&merge(vec![item("zz")])).is_err());
        assert!(
            validate_create_branch(&CreateBranchRequest {
                snapshot_id: Uuid::nil(),
                name: "bad name!".into(),
                description: None,
            })
            .is_err()
        );
    }

    #[test]
    fn snapshot_rules() {
        let l = Limits::default();
        let ok = CreateSnapshotRequest {
            name: "before-migration".into(),
            description: Some("baseline".into()),
            visibility: None,
            filters: Some(SnapshotFilters {
                memory_types: Some(vec![MemoryType::Semantic]),
                entity: Some("customer:acme".into()),
                ..Default::default()
            }),
        };
        assert!(validate_create_snapshot(&ok, &l).is_ok());
        let bad_name = CreateSnapshotRequest {
            name: "has space".into(),
            ..ok.clone()
        };
        assert!(validate_create_snapshot(&bad_name, &l).is_err());
        let empty_desc = CreateSnapshotRequest {
            description: Some(String::new()),
            ..ok.clone()
        };
        assert!(validate_create_snapshot(&empty_desc, &l).is_err());
        let empty_types = CreateSnapshotRequest {
            filters: Some(SnapshotFilters {
                memory_types: Some(vec![]),
                ..Default::default()
            }),
            ..ok.clone()
        };
        assert!(validate_create_snapshot(&empty_types, &l).is_err());
        let array_md = CreateSnapshotRequest {
            filters: Some(SnapshotFilters {
                metadata: Some(serde_json::json!([1])),
                ..Default::default()
            }),
            ..ok
        };
        assert!(validate_create_snapshot(&array_md, &l).is_err());

        let s = SearchRequest {
            query: Some("billing".into()),
            ..Default::default()
        };
        assert!(validate_snapshot_search(&s, &l).is_ok());
        let as_of = SearchRequest {
            as_of: Some(Utc::now()),
            ..s.clone()
        };
        assert!(validate_snapshot_search(&as_of, &l).is_err());
        let seg = SearchRequest {
            granularity: Some(Granularity::Segment),
            ..s
        };
        assert!(validate_snapshot_search(&seg, &l).is_err());

        assert_eq!(snapshot_page_limit(&Default::default()).unwrap(), 50);
        assert!(
            snapshot_page_limit(&ListSnapshotMemoriesParams {
                limit: Some(0),
                cursor: None
            })
            .is_err()
        );
        assert!(snapshot_diff_limit(&SnapshotDiffParams { limit: Some(1001) }).is_err());
    }

    #[test]
    fn lifecycle_policy_rules() {
        use crate::api::{LifecycleApplyItem, LifecycleMatch};
        let base = |action, exp, fac| CreateLifecyclePolicyRequest {
            name: "stale-working".into(),
            action,
            matcher: LifecycleMatch {
                unchanged_for_hours: 72,
                ..Default::default()
            },
            expire_after_hours: exp,
            importance_factor: fac,
            enabled: None,
        };
        assert!(validate_lifecycle_policy(&base(LifecycleAction::Delete, None, None)).is_ok());
        assert!(validate_lifecycle_policy(&base(LifecycleAction::Expire, Some(24), None)).is_ok());
        assert!(validate_lifecycle_policy(&base(LifecycleAction::Expire, None, None)).is_err());
        assert!(
            validate_lifecycle_policy(&base(LifecycleAction::Expire, Some(9000), None)).is_err()
        );
        assert!(
            validate_lifecycle_policy(&base(LifecycleAction::LowerImportance, None, Some(0.5)))
                .is_ok()
        );
        for f in [0.0, 1.0, f32::NAN, -0.1] {
            assert!(
                validate_lifecycle_policy(&base(LifecycleAction::LowerImportance, None, Some(f)))
                    .is_err()
            );
        }
        assert!(validate_lifecycle_policy(&base(LifecycleAction::Delete, Some(1), None)).is_err());
        assert!(
            validate_lifecycle_policy(&base(LifecycleAction::Delete, None, Some(0.5))).is_err()
        );
        let mut r = base(LifecycleAction::Delete, None, None);
        r.name = "has space".into();
        assert!(validate_lifecycle_policy(&r).is_err());
        let mut r = base(LifecycleAction::Delete, None, None);
        r.matcher.memory_types = Some(vec![MemoryType::Working, MemoryType::Working]);
        assert!(validate_lifecycle_policy(&r).is_err());
        let mut r = base(LifecycleAction::Delete, None, None);
        r.matcher.max_importance = Some(1.5);
        assert!(validate_lifecycle_policy(&r).is_err());
        let mut r = base(LifecycleAction::Delete, None, None);
        r.matcher.unchanged_for_hours = 87_601;
        assert!(validate_lifecycle_policy(&r).is_err());

        let item = |v| LifecycleApplyItem {
            policy_id: Uuid::nil(),
            memory_id: Uuid::nil(),
            expected_version: v,
        };
        let apply = |items| LifecycleApplyRequest {
            items,
            dry_run: None,
        };
        assert!(validate_lifecycle_apply(&apply(vec![item(1)])).is_ok());
        assert!(validate_lifecycle_apply(&apply(vec![])).is_err());
        assert!(validate_lifecycle_apply(&apply(vec![item(0)])).is_err());
        assert!(validate_lifecycle_apply(&apply(vec![item(1), item(2)])).is_err());
        assert!(
            validate_lifecycle_preview(&LifecyclePreviewRequest {
                policy_ids: None,
                limit: Some(0)
            })
            .is_err()
        );
        assert!(
            validate_lifecycle_preview(&LifecyclePreviewRequest {
                policy_ids: Some(vec![Uuid::nil(), Uuid::nil()]),
                limit: None
            })
            .is_err()
        );
    }

    #[test]
    fn lifecycle_requests_reject_unknown_fields() {
        let r: Result<LifecycleApplyRequest, _> =
            serde_json::from_str(r#"{"items":[],"agent_id":"x"}"#);
        assert!(r.is_err());
        let r: Result<CreateLifecyclePolicyRequest, _> = serde_json::from_str(
            r#"{"name":"a","action":"delete","match":{"unchanged_for_hours":1,"content":"x"}}"#,
        );
        assert!(r.is_err(), "criteria never look at content");
    }

    #[test]
    fn segmentation_bounds() {
        use crate::segmentation::SegmentationStrategy::Sentence;
        let cfg = |max, overlap| SegmentationConfig {
            strategy: Sentence,
            max_tokens: max,
            overlap_tokens: overlap,
        };
        assert!(validate_segmentation(&cfg(None, None), "Hello.").is_ok());
        assert!(validate_segmentation(&cfg(Some(16), Some(8)), "Hello.").is_ok());
        assert!(validate_segmentation(&cfg(Some(15), None), "Hello.").is_err());
        assert!(validate_segmentation(&cfg(Some(2049), None), "Hello.").is_err());
        assert!(validate_segmentation(&cfg(Some(16), Some(9)), "Hello.").is_err());
        // 2,049 hard-cut segments of 64 characters.
        let long = "x".repeat(64 * 2049);
        assert!(validate_segmentation(&cfg(Some(16), None), &long).is_err());
        assert!(validate_segmentation(&cfg(Some(32), None), &long).is_ok());
        let req = CreateMemoryRequest {
            content: "Hello.".into(),
            segmentation: Some(cfg(Some(4), None)),
            ..Default::default()
        };
        assert!(validate_create(&req, &Limits::default()).is_err());
    }

    #[test]
    fn segment_granularity_rules() {
        let l = Limits::default();
        let seg = |r: SearchRequest| SearchRequest {
            granularity: Some(Granularity::Segment),
            ..r
        };
        let q = || SearchRequest {
            query: Some("cats".into()),
            ..Default::default()
        };
        assert!(validate_search(&seg(q()), &l).is_ok());
        assert!(validate_search(&seg(SearchRequest::default()), &l).is_err());
        assert!(
            validate_search(
                &seg(SearchRequest {
                    as_of: Some(Utc::now()),
                    ..q()
                }),
                &l
            )
            .is_err()
        );
        assert!(
            validate_search(
                &seg(SearchRequest {
                    keyword_ranking: Some(KeywordRanking::Bm25),
                    ..q()
                }),
                &l
            )
            .is_err()
        );
        // Whole-memory search is unchanged.
        assert!(validate_search(&SearchRequest::default(), &l).is_ok());
        let ctx = CompileContextRequest {
            max_tokens: 500,
            granularity: Some(Granularity::Segment),
            ..Default::default()
        };
        assert!(validate_compile_context(&ctx, &l).is_err());
        let ctx = CompileContextRequest {
            query: Some("cats".into()),
            ..ctx
        };
        assert!(validate_compile_context(&ctx, &l).is_ok());
    }
    use crate::api::SearchFilters;
    use proptest::prelude::*;
    use serde_json::json;

    fn base() -> CreateMemoryRequest {
        CreateMemoryRequest {
            memory_type: MemoryType::Semantic,
            content: "fact".into(),
            ..Default::default()
        }
    }

    #[test]
    fn batch_size_bounds() {
        assert!(validate_batch_size(0, 500).is_err());
        assert!(validate_batch_size(1, 500).is_ok());
        assert!(validate_batch_size(500, 500).is_ok());
        assert!(validate_batch_size(501, 500).is_err());
        // The setting is clamped to the hard limit.
        assert!(validate_batch_size(MAX_BATCH_ITEMS_LIMIT, 100_000).is_ok());
        assert!(validate_batch_size(MAX_BATCH_ITEMS_LIMIT + 1, 100_000).is_err());
    }

    #[test]
    fn batch_items_validate_each_item_and_reject_repeated_keys() {
        let keyed = |k: &str| CreateMemoryRequest {
            idempotency_key: Some(k.into()),
            ..base()
        };
        let empty = CreateMemoryRequest {
            content: String::new(),
            ..base()
        };
        let items = vec![keyed("a"), empty, keyed("b"), keyed("a"), base(), base()];
        let r = validate_batch_items(&items, &Limits::default());
        assert_eq!(r.len(), 6);
        assert!(r[0].is_ok());
        assert!(r[1].is_err(), "empty content");
        assert!(r[2].is_ok());
        let e = r[3].as_ref().unwrap_err();
        assert_eq!(e.field, "idempotency_key");
        assert!(e.reason.contains("item 0"));
        // Items without a key may repeat (deduplication decides).
        assert!(r[4].is_ok() && r[5].is_ok());
    }

    #[test]
    fn memory_cursor_round_trips_and_rejects_garbage() {
        let at = DateTime::<Utc>::from_timestamp_micros(1_764_700_000_123_456).unwrap();
        let id = Uuid::from_u128(0x0123_4567_89ab_cdef_0123_4567_89ab_cdef);
        let c = crate::api::encode_memory_cursor(at, id);
        assert_eq!(decode_memory_cursor(&c), Some((at, id)));
        let parsed = parse_list_memories(&ListMemoriesParams {
            cursor: Some(c),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(parsed.after, Some((at, id)));
        assert_eq!(parsed.limit, 50);
        for bad in [
            "",
            ".",
            "x.y",
            "1.not-a-uuid",
            "99999999999999999999999.0123456789abcdef0123456789abcdef",
            "1;DROP TABLE memories.0123456789abcdef0123456789abcdef",
        ] {
            let r = parse_list_memories(&ListMemoriesParams {
                cursor: Some(bad.into()),
                ..Default::default()
            });
            assert!(r.is_err(), "cursor {bad:?} must be rejected");
        }
    }

    #[test]
    fn list_and_audit_params_are_bounded() {
        for limit in [0, 101] {
            assert!(
                parse_list_memories(&ListMemoriesParams {
                    limit: Some(limit),
                    ..Default::default()
                })
                .is_err()
            );
            assert!(
                validate_list_audit(&ListAuditParams {
                    limit: Some(limit),
                    ..Default::default()
                })
                .is_err()
            );
        }
        assert!(
            parse_list_memories(&ListMemoriesParams {
                has_fact: Some(false),
                fact_entity: Some("user:1".into()),
                ..Default::default()
            })
            .is_err()
        );
        assert!(
            parse_list_memories(&ListMemoriesParams {
                fact_entity: Some("x".repeat(257)),
                ..Default::default()
            })
            .is_err()
        );
        for bad in [
            "",
            "Memory.Create",
            "memory create",
            "a';--",
            &"a".repeat(65),
        ] {
            assert!(
                validate_list_audit(&ListAuditParams {
                    action: Some(bad.to_string()),
                    ..Default::default()
                })
                .is_err(),
                "action {bad:?} must be rejected"
            );
        }
        assert!(
            validate_list_audit(&ListAuditParams {
                before_id: Some(0),
                ..Default::default()
            })
            .is_err()
        );
        assert_eq!(
            validate_list_audit(&ListAuditParams {
                action: Some("memory.create".into()),
                ..Default::default()
            }),
            Ok(50)
        );
    }

    #[test]
    fn rejects_bad_embeddings() {
        let l = Limits::default();
        let mut r = base();
        r.embedding = Some(vec![0.1, f32::NAN]);
        r.embedding_model = Some("m".into());
        assert!(validate_create(&r, &l).is_err());
        r.embedding = Some(vec![0.0; 8]);
        assert!(validate_create(&r, &l).is_err());
        r.embedding = Some(vec![0.1; 4097]);
        assert!(validate_create(&r, &l).is_err());
        r.embedding = Some(vec![0.1; 8]);
        assert!(validate_create(&r, &l).is_ok());
        r.embedding_model = None;
        assert!(
            validate_create(&r, &l).is_err(),
            "model required with embedding"
        );
    }

    #[test]
    fn rejects_nul_and_oversize() {
        let l = Limits::default();
        let mut r = base();
        r.content = "a\0b".into();
        assert!(validate_create(&r, &l).is_err());
        r.content = "x".repeat(l.max_content_bytes + 1);
        assert!(validate_create(&r, &l).is_err());
        r.content = "ok".into();
        r.metadata = Some(json!({"k": "v\u{0000}"}));
        assert!(validate_create(&r, &l).is_err());
        r.metadata = Some(json!(["not", "object"]));
        assert!(validate_create(&r, &l).is_err());
    }

    #[test]
    fn rejects_deep_json() {
        let l = Limits::default();
        let mut v = json!(1);
        for _ in 0..40 {
            v = json!({ "a": v });
        }
        assert!(validate_json_object("metadata", &v, &l).is_err());
    }

    #[test]
    fn validity_and_ttl_rules() {
        let l = Limits::default();
        let mut r = base();
        let now = Utc::now();
        r.valid_from = Some(now);
        r.valid_to = Some(now);
        assert!(validate_create(&r, &l).is_err());
        r.valid_to = None;
        r.ttl_seconds = Some(0);
        assert!(validate_create(&r, &l).is_err());
        r.ttl_seconds = Some(60);
        r.expires_at = Some(now);
        assert!(validate_create(&r, &l).is_err());
    }

    #[test]
    fn search_limits() {
        let l = Limits::default();
        let r = SearchRequest {
            limit: Some(0),
            ..Default::default()
        };
        assert!(validate_search(&r, &l).is_err());
        let r = SearchRequest {
            filters: Some(SearchFilters {
                memory_types: Some(vec![]),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert!(validate_search(&r, &l).is_err());
    }

    #[test]
    fn names() {
        assert!(validate_name("name", "agent-1.prod_x").is_ok());
        assert!(validate_name("name", "").is_err());
        assert!(validate_name("name", "a b").is_err());
        assert!(validate_name("name", "a'; DROP TABLE memories;--").is_err());
    }

    #[test]
    fn content_hash_normalizes_whitespace_only() {
        let a = content_hash(MemoryType::Semantic, "  The sky   is blue\n");
        let b = content_hash(MemoryType::Semantic, "The sky is blue");
        let c = content_hash(MemoryType::Episodic, "The sky is blue");
        let d = content_hash(MemoryType::Semantic, "the sky is blue");
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_ne!(a, d, "case is significant");
    }

    #[test]
    fn request_hash_ignores_idempotency_key() {
        let mut a = base();
        a.idempotency_key = Some("k1".into());
        let mut b = base();
        b.idempotency_key = Some("k2".into());
        assert_eq!(request_hash(&a), request_hash(&b));
        b.importance = Some(0.9);
        assert_ne!(request_hash(&a), request_hash(&b));
    }

    proptest! {
        // Fuzz-style: validation never panics on arbitrary JSON request bodies.
        #[test]
        fn create_validation_never_panics(body in "\\PC{0,400}") {
            if let Ok(r) = serde_json::from_str::<CreateMemoryRequest>(&body) {
                let _ = validate_create(&r, &Limits::default());
            }
            if let Ok(r) = serde_json::from_str::<SearchRequest>(&body) {
                let _ = validate_search(&r, &Limits::default());
            }
            if let Ok(r) = serde_json::from_str::<UpdateMemoryRequest>(&body) {
                let _ = validate_update(&r, &Limits::default());
            }
        }

        #[test]
        fn valid_names_roundtrip(s in "[A-Za-z0-9_.-]{1,128}") {
            prop_assert!(validate_name("name", &s).is_ok());
        }

        #[test]
        fn arbitrary_content_validation_is_total(s in "\\PC{0,300}") {
            let _ = validate_content(&s, &Limits::default());
        }
    }

    #[test]
    fn search_embedding_requires_its_model() {
        let l = Limits::default();
        let mut r = SearchRequest {
            embedding: Some(vec![0.1; 8]),
            ..Default::default()
        };
        assert!(validate_search(&r, &l).is_err(), "embedding without model");
        r.embedding_model = Some("m".into());
        assert!(validate_search(&r, &l).is_ok());
        r.embedding_model_version = Some("v1".into());
        assert!(validate_search(&r, &l).is_ok());
        let only_version = SearchRequest {
            query: Some("q".into()),
            embedding_model_version: Some("v1".into()),
            ..Default::default()
        };
        assert!(validate_search(&only_version, &l).is_err());
    }

    #[test]
    fn agent_updates_are_validated() {
        assert!(validate_update_agent(&UpdateAgentRequest::default()).is_err());
        let ok = UpdateAgentRequest {
            disabled: Some(true),
            ..Default::default()
        };
        assert!(validate_update_agent(&ok).is_ok());
        for bad in [
            UpdateAgentRequest {
                rate_limit_per_minute: Some(0),
                ..Default::default()
            },
            UpdateAgentRequest {
                query_timeout_ms: Some(60_001),
                ..Default::default()
            },
        ] {
            assert!(validate_update_agent(&bad).is_err());
        }
    }

    #[test]
    fn consolidation_request_bounds() {
        let ok = ConsolidationRequest {
            entity: Some("customer:acme".into()),
            attribute: None,
            limit: Some(200),
        };
        assert!(validate_consolidation(&ok).is_ok());
        for bad in [
            ConsolidationRequest {
                limit: Some(0),
                ..Default::default()
            },
            ConsolidationRequest {
                limit: Some(201),
                ..Default::default()
            },
            ConsolidationRequest {
                entity: Some(String::new()),
                ..Default::default()
            },
            ConsolidationRequest {
                attribute: Some("x".repeat(257)),
                ..Default::default()
            },
            ConsolidationRequest {
                entity: Some("a\0b".into()),
                ..Default::default()
            },
        ] {
            assert!(validate_consolidation(&bad).is_err(), "{bad:?}");
        }
    }
}
