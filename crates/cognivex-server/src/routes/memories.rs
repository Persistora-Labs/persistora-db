use crate::AppState;
use crate::embedding::{EmbedError, Embedder};
use crate::error::{ApiError, ApiResult};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::agents::denied;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::{Extension, Json};
use cognivex_core::Memory;
use cognivex_core::api::{
    CreateMemoryRequest, CreateMemoryResponse, DeleteMemoryParams, DeleteMemoryResponse, ErrorBody,
    GetMemoryParams, ListVersionsParams, ListVersionsResponse, SearchRequest, SearchResponse,
    UpdateMemoryRequest, WriteStatus,
};
use cognivex_core::ranking::DEFAULT_HALF_LIFE_HOURS;
use cognivex_core::validation::{
    request_hash, validate_create, validate_idempotency_key, validate_search, validate_update,
};
use cognivex_storage::{Ctx, NewMemory, SearchSpec};
use std::time::Instant;
use uuid::Uuid;

pub const IDEMPOTENCY_HEADER: &str = "idempotency-key";

/// Embed `text` with the server provider. Text with no embeddable tokens (e.g. only
/// punctuation) yields `None`: the memory is stored without an embedding and stays
/// reachable through keyword and filter search. Provider failures are errors.
async fn embed_optional(
    st: &AppState,
    e: &dyn Embedder,
    text: &str,
) -> ApiResult<Option<Vec<f32>>> {
    let started = Instant::now();
    let out = e.embed(text).await;
    st.metrics
        .embedding_duration
        .observe(started.elapsed().as_secs_f64());
    match out {
        Ok(v) => Ok(Some(v)),
        Err(EmbedError::NoTokens) => Ok(None),
        Err(EmbedError::Provider(m)) => {
            tracing::warn!(error = %m, "embedding provider failed");
            st.metrics.embedding_failures.inc();
            Err(ApiError::new(
                StatusCode::BAD_GATEWAY,
                "embedding_provider_error",
                "the configured embedding provider failed",
            ))
        }
    }
}

/// Create a memory. Idempotent with `Idempotency-Key`; deduplicates identical live content.
#[utoipa::path(post, path = "/v1/memories", tag = "memories",
    request_body = CreateMemoryRequest,
    params(("Idempotency-Key" = Option<String>, Header, description = "Exactly-once key (per agent)")),
    responses(
        (status = 201, description = "Created", body = CreateMemoryResponse),
        (status = 200, description = "Idempotent replay or deduplicated", body = CreateMemoryResponse),
        (status = 400, body = ErrorBody), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 409, body = ErrorBody),
        (status = 413, body = ErrorBody), (status = 429, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn create_memory(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    headers: HeaderMap,
    ApiJson(mut req): ApiJson<CreateMemoryRequest>,
) -> ApiResult<(StatusCode, Json<CreateMemoryResponse>)> {
    if let Some(h) = headers.get(IDEMPOTENCY_HEADER) {
        let h = h
            .to_str()
            .map_err(|_| ApiError::bad_request("invalid Idempotency-Key header"))?;
        validate_idempotency_key(h)?;
        match &req.idempotency_key {
            Some(b) if b != h => {
                return Err(ApiError::bad_request(
                    "Idempotency-Key header and body idempotency_key differ",
                ));
            }
            _ => req.idempotency_key = Some(h.to_string()),
        }
    }
    validate_create(&req, &st.settings.limits)?;
    let hash = request_hash(&req);

    if req.embedding.is_none()
        && let Some(e) = &st.embedder
        && let Some(v) = embed_optional(&st, e.as_ref(), &req.content).await?
    {
        req.embedding = Some(v);
        req.embedding_model = Some(e.model().to_string());
        req.embedding_model_version = e.model_version().map(str::to_string);
    }

    let (status, memory) = st
        .store
        .create_memory(
            &ctx,
            NewMemory {
                req,
                request_hash: hash,
                default_working_ttl_seconds: st.settings.working_memory_ttl_secs,
            },
        )
        .await
        .map_err(|e| denied(&st, &ctx, "memory.create", e))?;
    let label = match status {
        WriteStatus::Created => "created",
        WriteStatus::IdempotentReplay => "idempotent_replay",
        WriteStatus::Deduplicated => "deduplicated",
    };
    st.metrics
        .memory_writes
        .with_label_values(&["create", label])
        .inc();
    let code = if status == WriteStatus::Created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((code, Json(CreateMemoryResponse { status, memory })))
}

/// Get a memory's current state, or its state as recorded at `as_of`.
#[utoipa::path(get, path = "/v1/memories/{id}", tag = "memories",
    params(("id" = Uuid, Path, description = "Memory id"), GetMemoryParams),
    responses((status = 200, body = Memory), (status = 404, body = ErrorBody),
        (status = 401, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn get_memory(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath(id): ApiPath<Uuid>,
    ApiQuery(q): ApiQuery<GetMemoryParams>,
) -> ApiResult<Json<Memory>> {
    let m = st
        .store
        .get_memory(&ctx, id, q.as_of, q.include_embedding.unwrap_or(false))
        .await?;
    st.metrics
        .memory_reads
        .with_label_values(&[if q.as_of.is_some() {
            "get_as_of"
        } else {
            "get"
        }])
        .inc();
    Ok(Json(m))
}

/// Partially update a memory. Every change creates a new immutable version.
#[utoipa::path(patch, path = "/v1/memories/{id}", tag = "memories",
    params(("id" = Uuid, Path, description = "Memory id")),
    request_body = UpdateMemoryRequest,
    responses((status = 200, body = Memory), (status = 400, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody),
        (status = 409, description = "version_conflict, or superseded_validity (a superseded memory's validity cannot be extended past its successor's valid_from)", body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn update_memory(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(mut patch): ApiJson<UpdateMemoryRequest>,
) -> ApiResult<Json<Memory>> {
    validate_update(&patch, &st.settings.limits)?;
    if let (Some(content), None) = (&patch.content, &patch.embedding)
        && let Some(e) = &st.embedder
        // No tokens: leave `embedding` unset; storage drops the now-stale embedding.
        && let Some(v) = embed_optional(&st, e.as_ref(), content).await?
    {
        patch.embedding = Some(Some(v));
        patch.embedding_model = Some(e.model().to_string());
        patch.embedding_model_version = e.model_version().map(str::to_string);
    }
    let m = st
        .store
        .update_memory(&ctx, id, &patch)
        .await
        .map_err(|e| denied(&st, &ctx, "memory.update", e))?;
    st.metrics
        .memory_writes
        .with_label_values(&["update", "ok"])
        .inc();
    Ok(Json(m))
}

/// Soft-delete (tombstone, history kept) or, with `purge=true` (admin), hard-delete
/// the memory and its entire history.
#[utoipa::path(delete, path = "/v1/memories/{id}", tag = "memories",
    params(("id" = Uuid, Path, description = "Memory id"), DeleteMemoryParams),
    responses((status = 200, body = DeleteMemoryResponse), (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn delete_memory(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath(id): ApiPath<Uuid>,
    ApiQuery(q): ApiQuery<DeleteMemoryParams>,
) -> ApiResult<Json<DeleteMemoryResponse>> {
    let purge = q.purge.unwrap_or(false);
    let r = st.store.delete_memory(&ctx, id, purge).await.map_err(|e| {
        denied(
            &st,
            &ctx,
            if purge {
                "memory.purge"
            } else {
                "memory.delete"
            },
            e,
        )
    })?;
    st.metrics
        .memory_writes
        .with_label_values(&[if purge { "purge" } else { "delete" }, "ok"])
        .inc();
    Ok(Json(r))
}

/// Hybrid search: keyword + vector + metadata filters, fused deterministically.
#[utoipa::path(post, path = "/v1/memories/search", tag = "memories",
    request_body = SearchRequest,
    responses((status = 200, body = SearchResponse), (status = 400, body = ErrorBody),
        (status = 401, body = ErrorBody), (status = 429, body = ErrorBody),
        (status = 504, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn search_memories(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiJson(req): ApiJson<SearchRequest>,
) -> ApiResult<Json<SearchResponse>> {
    let started = Instant::now();
    validate_search(&req, &st.settings.limits)?;
    let (embedding, embedding_model, embedding_model_version) = resolve_query_embedding(
        &st,
        req.query.as_deref(),
        req.embedding.clone(),
        req.embedding_model.clone(),
        req.embedding_model_version.clone(),
    )
    .await;
    let spec = SearchSpec {
        query: req.query.clone(),
        embedding,
        embedding_model,
        embedding_model_version,
        limit: req.limit.unwrap_or(10),
        filters: req.filters.clone().unwrap_or_default(),
        as_of: req.as_of,
        fusion: req.fusion.unwrap_or_default(),
        weights: req.weights.unwrap_or_default(),
        half_life_hours: req
            .recency_half_life_hours
            .unwrap_or(DEFAULT_HALF_LIFE_HOURS),
        include_embedding: req.include_embedding.unwrap_or(false),
        vector_strategy: req.vector_strategy.unwrap_or_default(),
        ef_search: req.ef_search,
        keyword_ranking: req.keyword_ranking.unwrap_or_default(),
    };
    let out = st.store.search(&ctx, &spec).await?;
    let mode = match (spec.query.is_some(), spec.embedding.is_some()) {
        (true, true) => "hybrid",
        (true, false) => "keyword",
        (false, true) => "vector",
        (false, false) => "filter",
    };
    let m = &st.metrics;
    m.search_results
        .with_label_values(&[mode])
        .observe(out.hits.len() as f64);
    m.search_duration
        .with_label_values(&[mode])
        .observe(started.elapsed().as_secs_f64());
    for (channel, n) in [
        ("keyword", out.keyword_candidates),
        ("vector", out.vector_candidates),
        ("filter", out.filter_candidates),
    ] {
        m.search_candidates
            .with_label_values(&[channel])
            .observe(f64::from(n));
    }
    m.memory_reads.with_label_values(&["search"]).inc();
    if let (Ok(path), Ok(reason)) = (
        serde_json::to_value(out.retrieval.vector_path),
        serde_json::to_value(out.retrieval.reason),
    ) {
        m.search_vector_path
            .with_label_values(&[
                path.as_str().unwrap_or("unknown"),
                reason.as_str().unwrap_or("unknown"),
            ])
            .inc();
    }
    Ok(Json(SearchResponse {
        results: out.hits,
        keyword_candidates: out.keyword_candidates,
        vector_candidates: out.vector_candidates,
        filter_candidates: out.filter_candidates,
        as_of: spec.as_of,
        took_ms: started.elapsed().as_millis() as u64,
        retrieval: Some(out.retrieval),
    }))
}

/// Query embedding for vector retrieval: the client's, or the server provider's when
/// the requested embedding space (if any) IS the server's (a server vector must never
/// be compared with another model's). Provider failures degrade to non-vector
/// channels and are counted; lexically empty queries skip the vector channel.
pub(crate) async fn resolve_query_embedding(
    st: &AppState,
    query: Option<&str>,
    mut embedding: Option<Vec<f32>>,
    mut embedding_model: Option<String>,
    mut embedding_model_version: Option<String>,
) -> (Option<Vec<f32>>, Option<String>, Option<String>) {
    if embedding.is_none()
        && let (Some(q), Some(e)) = (query, &st.embedder)
        && embedding_model.as_deref().is_none_or(|m| m == e.model())
        && (embedding_model_version.is_none()
            || embedding_model_version.as_deref() == e.model_version())
    {
        let embed_started = Instant::now();
        let embedded = e.embed(q).await;
        st.metrics
            .embedding_duration
            .observe(embed_started.elapsed().as_secs_f64());
        match embedded {
            Ok(v) => {
                embedding = Some(v);
                embedding_model = Some(e.model().to_string());
                embedding_model_version = e.model_version().map(str::to_string);
            }
            Err(EmbedError::NoTokens) => {}
            Err(EmbedError::Provider(m)) => {
                tracing::warn!(error = %m, "embedding provider failed; vector channel skipped");
                st.metrics.embedding_failures.inc();
            }
        }
    }
    (embedding, embedding_model, embedding_model_version)
}

/// Version history (bitemporal), ascending, cursor-paginated.
#[utoipa::path(get, path = "/v1/memories/{id}/versions", tag = "memories",
    params(("id" = Uuid, Path, description = "Memory id"), ListVersionsParams),
    responses((status = 200, body = ListVersionsResponse), (status = 404, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn list_versions(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath(id): ApiPath<Uuid>,
    ApiQuery(q): ApiQuery<ListVersionsParams>,
) -> ApiResult<Json<ListVersionsResponse>> {
    let limit = q.limit.unwrap_or(50);
    if !(1..=100).contains(&limit) {
        return Err(ApiError::bad_request("limit must be 1..=100"));
    }
    let (versions, next) = st
        .store
        .list_versions(&ctx, id, limit, q.after_version)
        .await?;
    st.metrics
        .memory_reads
        .with_label_values(&["versions"])
        .inc();
    Ok(Json(ListVersionsResponse {
        versions,
        next_after_version: next,
    }))
}
