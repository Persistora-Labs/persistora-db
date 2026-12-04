//! Memory intelligence endpoints: conflict detection, supersession, relationships and
//! context compilation. All decisions are deterministic and made under the caller's
//! own authorization; nothing here calls an external model.

use crate::AppState;
use crate::error::{ApiError, ApiResult};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::agents::denied;
use crate::routes::memories::resolve_query_embedding;
use axum::extract::State;
use axum::http::StatusCode;
use axum::{Extension, Json};
use chrono::Utc;
use persistora_core::api::{
    CompileContextRequest, CompileContextResponse, ConsolidationRequest, ConsolidationResponse,
    ContextExcerpt, CreateRelationRequest, CreateRelationResponse, DetectConflictsRequest,
    DetectConflictsResponse, ErrorBody, Granularity, RelationshipsParams, RelationshipsResponse,
    SearchFilters, SupersedeRequest, SupersedeResponse,
};
use persistora_core::intelligence::{
    CONSOLIDATION_RULE, PackCandidate, PackOptions, pack, segment_excerpts,
};
use persistora_core::ranking::DEFAULT_HALF_LIFE_HOURS;
use persistora_core::validation::{
    parse_relationships_params, validate_compile_context, validate_consolidation,
    validate_create_relation, validate_detect_conflicts, validate_supersede,
};
use persistora_storage::{ConflictSubject, Ctx, SearchSpec};
use std::time::Instant;
use uuid::Uuid;

/// Deterministic conflict detection on structured facts (entity, attribute, value).
#[utoipa::path(post, path = "/v1/memories/conflicts", tag = "intelligence",
    request_body = DetectConflictsRequest,
    responses((status = 200, body = DetectConflictsResponse), (status = 400, body = ErrorBody),
        (status = 401, body = ErrorBody), (status = 404, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn detect_conflicts(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiJson(req): ApiJson<DetectConflictsRequest>,
) -> ApiResult<Json<DetectConflictsResponse>> {
    validate_detect_conflicts(&req, &st.settings.limits)?;
    let subject = match (&req.proposed, req.memory_id) {
        (Some(p), _) => ConflictSubject::Proposed {
            // Presence checked by validation.
            fact: p
                .fact
                .clone()
                .ok_or_else(|| ApiError::bad_request("proposed.fact is required"))?,
            valid_from: p.valid_from,
            valid_to: p.valid_to,
            confidence: p.confidence.unwrap_or(1.0),
        },
        (None, Some(id)) => ConflictSubject::Existing(id),
        (None, None) => return Err(ApiError::bad_request("proposed or memory_id is required")),
    };
    let out = st
        .store
        .detect_conflicts(&ctx, &subject, req.limit.unwrap_or(20))
        .await?;
    st.metrics
        .memory_reads
        .with_label_values(&["conflicts"])
        .inc();
    Ok(Json(DetectConflictsResponse {
        conflicts: out.conflicts,
        compared: out.compared,
        proposed_fact: out.proposed_fact,
        candidates_truncated: out.candidates_truncated,
    }))
}

/// Read-only consolidation proposals: readable memories stating the same fact with
/// overlapping validity, grouped around a canonical memory. Never writes; apply a
/// proposal by creating the `duplicate_of` relationship it names.
#[utoipa::path(post, path = "/v1/memories/consolidation", tag = "intelligence",
    request_body = ConsolidationRequest,
    responses((status = 200, body = ConsolidationResponse), (status = 400, body = ErrorBody),
        (status = 401, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn consolidation(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiJson(req): ApiJson<ConsolidationRequest>,
) -> ApiResult<Json<ConsolidationResponse>> {
    validate_consolidation(&req)?;
    let out = st
        .store
        .consolidation_proposals(
            &ctx,
            req.entity.as_deref(),
            req.attribute.as_deref(),
            req.limit.unwrap_or(50),
        )
        .await?;
    st.metrics
        .memory_reads
        .with_label_values(&["consolidation"])
        .inc();
    Ok(Json(ConsolidationResponse {
        groups: out.groups,
        rule: CONSOLIDATION_RULE.to_owned(),
        applied: false,
        truncated: out.truncated,
        reference_time: out.reference_time,
    }))
}

/// Supersede the path memory by `superseded_by` (transactional; history preserved).
#[utoipa::path(post, path = "/v1/memories/{id}/supersede", tag = "intelligence",
    params(("id" = Uuid, Path, description = "The memory being superseded")),
    request_body = SupersedeRequest,
    responses((status = 200, body = SupersedeResponse), (status = 400, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody),
        (status = 409, description = "already_superseded, supersession_cycle, \
            invalid_supersession or version_conflict", body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn supersede(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(req): ApiJson<SupersedeRequest>,
) -> ApiResult<Json<SupersedeResponse>> {
    validate_supersede(&req)?;
    let out = st
        .store
        .supersede(
            &ctx,
            id,
            req.superseded_by,
            req.expected_version,
            req.reason.as_deref(),
        )
        .await
        .map_err(|e| denied(&st, &ctx, "memory.supersede", e))?;
    st.metrics
        .memory_writes
        .with_label_values(&["supersede", "ok"])
        .inc();
    Ok(Json(SupersedeResponse {
        status: out.status,
        superseded: out.superseded,
        superseded_by: req.superseded_by,
        relation: out.relation,
    }))
}

/// Assert a typed relationship from the path memory to `target_id`.
#[utoipa::path(post, path = "/v1/memories/{id}/relationships", tag = "intelligence",
    params(("id" = Uuid, Path, description = "Source memory")),
    request_body = CreateRelationRequest,
    responses((status = 201, body = CreateRelationResponse),
        (status = 200, description = "Already existed", body = CreateRelationResponse),
        (status = 400, body = ErrorBody), (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, description = "relation_cycle", body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn create_relation(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(req): ApiJson<CreateRelationRequest>,
) -> ApiResult<(StatusCode, Json<CreateRelationResponse>)> {
    validate_create_relation(&req)?;
    let (created, relation) = st
        .store
        .create_relation(
            &ctx,
            id,
            req.target_id,
            req.relation_type,
            req.reason.as_deref(),
            req.confidence,
        )
        .await
        .map_err(|e| denied(&st, &ctx, "memory.relate", e))?;
    st.metrics
        .memory_writes
        .with_label_values(&["relate", if created { "created" } else { "existing" }])
        .inc();
    let code = if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((code, Json(CreateRelationResponse { created, relation })))
}

/// Bounded traversal of relationships around a memory (authorized at every hop).
#[utoipa::path(get, path = "/v1/memories/{id}/relationships", tag = "intelligence",
    params(("id" = Uuid, Path, description = "Root memory"), RelationshipsParams),
    responses((status = 200, body = RelationshipsResponse), (status = 400, body = ErrorBody),
        (status = 404, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn relationships(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath(id): ApiPath<Uuid>,
    ApiQuery(q): ApiQuery<RelationshipsParams>,
) -> ApiResult<Json<RelationshipsResponse>> {
    let (depth, types, limit) = parse_relationships_params(&q)?;
    let out = st
        .store
        .relationships(&ctx, id, depth, types.as_deref(), limit)
        .await?;
    st.metrics
        .memory_reads
        .with_label_values(&["relationships"])
        .inc();
    Ok(Json(RelationshipsResponse {
        root: id,
        nodes: out.nodes,
        edges: out.edges,
        truncated: out.truncated,
    }))
}

/// Compile authorized, currently valid memories into a context block within a token
/// budget (approximate counts; whole memories only; omissions and conflicts reported).
#[utoipa::path(post, path = "/v1/context/compile", tag = "intelligence",
    request_body = CompileContextRequest,
    responses((status = 200, body = CompileContextResponse), (status = 400, body = ErrorBody),
        (status = 401, body = ErrorBody), (status = 429, body = ErrorBody),
        (status = 504, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn compile_context(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiJson(req): ApiJson<CompileContextRequest>,
) -> ApiResult<Json<CompileContextResponse>> {
    validate_compile_context(&req, &st.settings.limits)?;
    compile(&st, &ctx, &req, None, None).await.map(Json)
}

/// The context pipeline shared by `/v1/context/compile` and snapshot context. `req` is
/// validated by the caller. With a snapshot `(id, captured_at)`, candidates are the
/// snapshot's readable captured versions and `valid_at` defaults to the capture time.
pub(crate) async fn compile(
    st: &AppState,
    ctx: &Ctx,
    req: &CompileContextRequest,
    snapshot: Option<(Uuid, chrono::DateTime<Utc>)>,
    branch: Option<Uuid>,
) -> ApiResult<CompileContextResponse> {
    let started = Instant::now();
    let (embedding, embedding_model, embedding_model_version) = resolve_query_embedding(
        st,
        req.query.as_deref(),
        req.embedding.clone(),
        req.embedding_model.clone(),
        req.embedding_model_version.clone(),
    )
    .await;
    // Reference time for validity: explicit, or the request's arrival time.
    let valid_at = req
        .valid_at
        .or(snapshot.map(|(_, at)| at))
        .unwrap_or_else(Utc::now);
    let spec = SearchSpec {
        query: req.query.clone(),
        embedding,
        embedding_model,
        embedding_model_version,
        limit: req.candidate_limit.unwrap_or(50),
        filters: SearchFilters {
            memory_types: req.memory_types.clone(),
            metadata: req.metadata.clone(),
            min_confidence: req.min_confidence,
            entity: req.entity.clone(),
            valid_at: Some(valid_at),
            ..Default::default()
        },
        as_of: None,
        fusion: Default::default(),
        weights: Default::default(),
        half_life_hours: req
            .recency_half_life_hours
            .unwrap_or(DEFAULT_HALF_LIFE_HOURS),
        include_embedding: false,
        vector_strategy: Default::default(),
        ef_search: None,
        keyword_ranking: req.keyword_ranking.unwrap_or_default(),
        snapshot: snapshot.map(|(id, _)| id),
        branch,
    };
    let (candidates, excerpts): (Vec<PackCandidate>, Vec<Option<ContextExcerpt>>) =
        match req.granularity.unwrap_or_default() {
            Granularity::Memory => st
                .store
                .search(ctx, &spec)
                .await?
                .hits
                .into_iter()
                .map(|h| {
                    (
                        PackCandidate {
                            memory: h.memory,
                            relevance: h.score,
                            breakdown: h.breakdown,
                        },
                        None,
                    )
                })
                .unzip(),
            Granularity::Segment => {
                let out = st.store.search_segments(ctx, &spec).await?;
                segment_excerpts(&out.hits)
                    .into_iter()
                    .map(|(c, e)| (c, Some(e)))
                    .unzip()
            }
        };
    let mut packed = pack(
        &candidates,
        valid_at,
        PackOptions {
            max_tokens: req.max_tokens,
            deduplicate: req.deduplicate.unwrap_or(true),
            include_provenance: req.include_provenance.unwrap_or(false),
            format: req.format.unwrap_or_default(),
            estimator: req.token_estimator.unwrap_or_default(),
            selection: req.selection.unwrap_or_default(),
        },
    );
    // Items keep their candidate rank: attach each excerpt's span by rank.
    let excerpt = |rank: u32| excerpts.get(rank as usize - 1).cloned().flatten();
    for item in &mut packed.items {
        item.excerpt = excerpt(item.rank);
    }
    for item in &mut packed.omitted {
        item.excerpt = excerpt(item.rank);
    }
    st.metrics
        .memory_reads
        .with_label_values(&["context_compile"])
        .inc();
    Ok(CompileContextResponse {
        context: packed.context,
        format: req.format.unwrap_or_default(),
        messages: packed.messages,
        items: packed.items,
        omitted: packed.omitted,
        conflicts: packed.conflicts,
        estimated_tokens: packed.estimated_tokens,
        max_tokens: req.max_tokens,
        token_estimator: req.token_estimator.unwrap_or_default().name().to_string(),
        tokens_are_approximate: true,
        valid_at,
        candidates_considered: candidates.len() as u32,
        took_ms: started.elapsed().as_millis() as u64,
    })
}
