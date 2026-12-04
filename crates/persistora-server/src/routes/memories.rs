use crate::AppState;
use crate::embedding::{EmbedError, Embedder};
use crate::error::{ApiError, ApiResult};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::agents::denied;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::{Extension, Json};
use persistora_auth::RateDecision;
use persistora_core::Memory;
use persistora_core::api::{
    BatchCreateMemoriesRequest, BatchCreateMemoriesResponse, BatchItemError, BatchItemResult,
    CreateMemoryRequest, CreateMemoryResponse, DeleteMemoryParams, DeleteMemoryResponse, ErrorBody,
    ErrorDetail, GetMemoryParams, Granularity, ListSegmentsResponse, ListVersionsParams,
    ListVersionsResponse, SearchRequest, SearchResponse, UpdateMemoryRequest, WriteStatus,
};
use persistora_core::ranking::DEFAULT_HALF_LIFE_HOURS;
use persistora_core::segmentation::{SegmentationConfig, segment};
use persistora_core::validation::{
    request_hash, validate_batch_items, validate_batch_size, validate_create,
    validate_idempotency_key, validate_search, validate_update,
};
use persistora_storage::{BatchOutcome, Ctx, NewMemory, SearchSpec, SegmentEmbeddings, StoreError};
use std::time::Instant;
use uuid::Uuid;

pub const IDEMPOTENCY_HEADER: &str = "idempotency-key";

/// Embed `text` with the server provider. Text with no embeddable tokens (e.g. only
/// punctuation) yields `None`: the memory is stored without an embedding and stays
/// reachable through keyword and filter search. Provider failures are errors.
pub(crate) async fn embed_optional(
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

/// Upper bound on segments created by one batch request (sum over its items), so one
/// request cannot ask for an unbounded number of segment embeddings.
pub const MAX_BATCH_SEGMENTS: usize = 20_000;

/// Server-side embeddings of the segments of `content` cut with `cfg` (none without a
/// provider). Sequential: bounded by the per-memory segment limit and the request timeout.
async fn embed_segments(
    st: &AppState,
    content: &str,
    cfg: Option<&SegmentationConfig>,
) -> ApiResult<Option<SegmentEmbeddings>> {
    let (Some(cfg), Some(e)) = (cfg, &st.embedder) else {
        return Ok(None);
    };
    let mut vectors = Vec::new();
    for s in segment(content, cfg) {
        vectors.push(embed_optional(st, e.as_ref(), &s.text).await?);
    }
    Ok(Some(SegmentEmbeddings {
        model: e.model().to_string(),
        model_version: e.model_version().map(str::to_string),
        vectors,
    }))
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
    let segment_embeddings = embed_segments(&st, &req.content, req.segmentation.as_ref()).await?;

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
                segment_embeddings,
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

/// Create up to `max_batch_items` memories in one request and one transaction.
///
/// Each item has the semantics of `POST /v1/memories` (put `idempotency_key` in the item;
/// the `Idempotency-Key` header is rejected here). The agent's rate limit is charged one
/// token per item. `atomic` (default true): any failed item rejects the batch (HTTP 400
/// for validation errors, 409 for idempotency conflicts) with per-item results and
/// nothing written. `atomic: false`: valid items are written, failed items are reported
/// per item (HTTP 200, or 201 when every item was created). A database error fails the
/// whole batch in both modes.
#[utoipa::path(post, path = "/v1/memories/batch", tag = "memories",
    request_body = BatchCreateMemoriesRequest,
    responses(
        (status = 201, description = "Every item created", body = BatchCreateMemoriesResponse),
        (status = 200, description = "Written, with replays, duplicates or (non-atomic) failed items", body = BatchCreateMemoriesResponse),
        (status = 400, description = "Invalid batch, or atomic batch with invalid items (per-item results)", body = BatchCreateMemoriesResponse),
        (status = 409, description = "Atomic batch with an idempotency conflict (per-item results)", body = BatchCreateMemoriesResponse),
        (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
        (status = 413, body = ErrorBody), (status = 429, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn create_memories_batch(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    headers: HeaderMap,
    ApiJson(mut req): ApiJson<BatchCreateMemoriesRequest>,
) -> ApiResult<(StatusCode, Json<BatchCreateMemoriesResponse>)> {
    if headers.contains_key(IDEMPOTENCY_HEADER) {
        return Err(ApiError::bad_request(
            "Idempotency-Key header is not supported on batches; set idempotency_key per item",
        ));
    }
    validate_batch_size(req.memories.len(), st.settings.max_batch_items)?;
    if !ctx.principal.role.can_write() {
        return Err(denied(
            &st,
            &ctx,
            "memory.create",
            StoreError::Forbidden("the reader role cannot create memories".into()),
        ));
    }
    // The authentication middleware took one token; take the rest (one per item).
    let n = req.memories.len() as u32;
    if let RateDecision::Deny(wait) = st.limiter.take(
        ctx.principal.agent_id,
        ctx.principal.rate_limit_per_minute,
        n - 1,
    ) {
        st.metrics.rate_limited.inc();
        return Err(ApiError::rate_limited(wait));
    }
    let atomic = req.atomic.unwrap_or(true);
    let checks = validate_batch_items(&req.memories, &st.settings.limits);
    let segment_total: usize = req
        .memories
        .iter()
        .zip(&checks)
        .filter(|(_, c)| c.is_ok())
        .filter_map(|(m, _)| {
            m.segmentation
                .as_ref()
                .map(|cfg| segment(&m.content, cfg).len())
        })
        .sum();
    if segment_total > MAX_BATCH_SEGMENTS {
        return Err(ApiError::bad_request(format!(
            "the batch would create {segment_total} segments (at most {MAX_BATCH_SEGMENTS}); \
             split it into smaller batches"
        )));
    }
    let invalid = checks.iter().filter(|c| c.is_err()).count();

    // Server-side embeddings for valid items without one (sequential, bounded by the
    // batch size and the request timeout).
    let mut valid: Vec<(usize, NewMemory)> = Vec::with_capacity(req.memories.len());
    if !(atomic && invalid > 0) {
        for (i, (item, check)) in req.memories.drain(..).zip(&checks).enumerate() {
            if check.is_err() {
                continue;
            }
            let mut item = item;
            let hash = request_hash(&item);
            let segment_embeddings =
                embed_segments(&st, &item.content, item.segmentation.as_ref()).await?;
            if item.embedding.is_none()
                && let Some(e) = &st.embedder
                && let Some(v) = embed_optional(&st, e.as_ref(), &item.content).await?
            {
                item.embedding = Some(v);
                item.embedding_model = Some(e.model().to_string());
                item.embedding_model_version = e.model_version().map(str::to_string);
            }
            valid.push((
                i,
                NewMemory {
                    req: item,
                    request_hash: hash,
                    default_working_ttl_seconds: st.settings.working_memory_ttl_secs,
                    segment_embeddings,
                },
            ));
        }
    }

    let mut results: Vec<BatchItemResult> = checks
        .iter()
        .enumerate()
        .map(|(i, c)| BatchItemResult {
            index: i as u32,
            status: None,
            id: None,
            error: c.as_ref().err().map(|e| BatchItemError {
                code: "validation_error".into(),
                message: e.to_string(),
            }),
        })
        .collect();
    let not_written = || {
        Some(BatchItemError {
            code: "not_written".into(),
            message: "the atomic batch was rejected because of another item".into(),
        })
    };

    let mut committed = false;
    if atomic && invalid > 0 {
        for r in results.iter_mut().filter(|r| r.error.is_none()) {
            r.error = not_written();
        }
    } else {
        let items: Vec<NewMemory> = valid.iter().map(|(_, n)| n.clone()).collect();
        let write = st
            .store
            .create_memories_batch(&ctx, &items, atomic)
            .await
            .map_err(|e| denied(&st, &ctx, "memory.create", e))?;
        committed = write.committed;
        for ((i, _), outcome) in valid.iter().zip(write.outcomes) {
            let r = &mut results[*i];
            match outcome {
                BatchOutcome::Written { status, id } => {
                    r.status = Some(status);
                    r.id = Some(id);
                }
                BatchOutcome::Failed { code, message } => {
                    r.error = Some(BatchItemError {
                        code: code.into(),
                        message,
                    });
                }
                BatchOutcome::NotWritten => r.error = not_written(),
            }
        }
    }

    let count = |s: WriteStatus| results.iter().filter(|r| r.status == Some(s)).count() as u32;
    let created = if committed {
        count(WriteStatus::Created)
    } else {
        0
    };
    let replays = if committed {
        count(WriteStatus::IdempotentReplay)
    } else {
        0
    };
    let deduplicated = if committed {
        count(WriteStatus::Deduplicated)
    } else {
        0
    };
    let failed = results.iter().filter(|r| r.error.is_some()).count() as u32;
    if committed {
        for (label, k) in [
            ("created", created),
            ("idempotent_replay", replays),
            ("deduplicated", deduplicated),
        ] {
            st.metrics
                .memory_writes
                .with_label_values(&["batch_create", label])
                .inc_by(u64::from(k));
        }
    }
    let (code, error) = if !committed {
        let (code, kind, msg) = if invalid > 0 {
            (
                StatusCode::BAD_REQUEST,
                "batch_rejected",
                "atomic batch rejected: invalid items (see results)",
            )
        } else {
            (
                StatusCode::CONFLICT,
                "idempotency_conflict",
                "atomic batch rejected: idempotency conflict (see results)",
            )
        };
        let error = ErrorDetail {
            code: kind.into(),
            message: msg.into(),
            request_id: crate::error::current_request_id(),
        };
        (code, Some(error))
    } else if created == n {
        (StatusCode::CREATED, None)
    } else {
        (StatusCode::OK, None)
    };
    Ok((
        code,
        Json(BatchCreateMemoriesResponse {
            atomic,
            committed,
            created,
            idempotent_replays: replays,
            deduplicated,
            failed,
            results,
            error,
        }),
    ))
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
    // A segmented memory's segments are re-cut from the new content in the update's
    // transaction; embed them first (storage drops embeddings that do not match).
    let segment_embeddings = match (&patch.content, &st.embedder) {
        (Some(content), Some(_)) => {
            let cfg = st.store.segmentation_config(&ctx, id).await?;
            embed_segments(&st, content, cfg.as_ref()).await?
        }
        _ => None,
    };
    let m = st
        .store
        .update_memory_with_segments(&ctx, id, &patch, segment_embeddings.as_ref())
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
    validate_search(&req, &st.settings.limits)?;
    run_search(&st, &ctx, &req, None, None).await.map(Json)
}

/// The search pipeline shared by `/v1/memories/search` and snapshot search. `req` is
/// validated by the caller.
pub(crate) async fn run_search(
    st: &AppState,
    ctx: &Ctx,
    req: &SearchRequest,
    snapshot: Option<Uuid>,
    branch: Option<Uuid>,
) -> ApiResult<SearchResponse> {
    let started = Instant::now();
    let (embedding, embedding_model, embedding_model_version) = resolve_query_embedding(
        st,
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
        snapshot,
        branch,
    };
    let out = match req.granularity.unwrap_or_default() {
        Granularity::Memory => st.store.search(ctx, &spec).await?,
        Granularity::Segment => st.store.search_segments(ctx, &spec).await?,
    };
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
    Ok(SearchResponse {
        results: out.hits,
        keyword_candidates: out.keyword_candidates,
        vector_candidates: out.vector_candidates,
        filter_candidates: out.filter_candidates,
        as_of: spec.as_of,
        took_ms: started.elapsed().as_millis() as u64,
        retrieval: Some(out.retrieval),
    })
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

/// The current segments of a memory stored with `segmentation`, in order. Segments are
/// read under the memory's own access rules (404 if the memory is not readable).
#[utoipa::path(get, path = "/v1/memories/{id}/segments", tag = "memories",
    params(("id" = Uuid, Path, description = "Memory id")),
    responses((status = 200, body = ListSegmentsResponse), (status = 404, body = ErrorBody),
        (status = 401, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn list_segments(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath(id): ApiPath<Uuid>,
) -> ApiResult<Json<ListSegmentsResponse>> {
    let out = st.store.list_segments(&ctx, id).await?;
    st.metrics
        .memory_reads
        .with_label_values(&["segments"])
        .inc();
    Ok(Json(out))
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
