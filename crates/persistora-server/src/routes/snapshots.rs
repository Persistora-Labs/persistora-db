//! Memory snapshots (experimental, ADR 0015): durable, named sets of references to
//! immutable memory versions. Capture is one statement (one MVCC snapshot); every read
//! is authorized per item at read time, so a snapshot never restores revoked access;
//! purge always wins. Snapshots never change memories.

use crate::AppState;
use crate::error::ApiResult;
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::agents::denied;
use crate::routes::intelligence::compile;
use crate::routes::memories::run_search;
use axum::extract::State;
use axum::http::StatusCode;
use axum::{Extension, Json};
use persistora_core::api::{
    CompileContextRequest, CompileContextResponse, CreateSnapshotRequest, ErrorBody,
    ListSnapshotMemoriesParams, ListSnapshotMemoriesResponse, ListSnapshotsResponse, SearchRequest,
    SearchResponse, Snapshot, SnapshotDiffParams, SnapshotDiffResponse, SnapshotMemory,
};
use persistora_core::validation::{
    snapshot_diff_limit, snapshot_page_limit, validate_create_snapshot, validate_snapshot_context,
    validate_snapshot_search,
};
use persistora_storage::Ctx;
use uuid::Uuid;

/// Capture the caller's readable live memories (optionally filtered) as a snapshot.
/// Writers and admins. Experimental.
#[utoipa::path(post, path = "/v1/snapshots", tag = "snapshots",
    request_body = CreateSnapshotRequest,
    responses((status = 201, body = Snapshot),
        (status = 400, description = "invalid request or snapshot_too_large", body = ErrorBody),
        (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
        (status = 409, description = "snapshot_name_taken or snapshot_quota_exceeded", body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn create_snapshot(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiJson(req): ApiJson<CreateSnapshotRequest>,
) -> ApiResult<(StatusCode, Json<Snapshot>)> {
    validate_create_snapshot(&req, &st.settings.limits)?;
    let snap = st
        .store
        .create_snapshot(&ctx, &req, st.settings.snapshot_quotas)
        .await
        .map_err(|e| denied(&st, &ctx, "snapshot.create", e))?;
    st.metrics
        .memory_writes
        .with_label_values(&["snapshot_create", "ok"])
        .inc();
    Ok((StatusCode::CREATED, Json(snap)))
}

/// Snapshots the caller may open (own, tenant-visible; admins: all), newest first.
#[utoipa::path(get, path = "/v1/snapshots", tag = "snapshots",
    responses((status = 200, body = ListSnapshotsResponse), (status = 401, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn list_snapshots(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
) -> ApiResult<Json<ListSnapshotsResponse>> {
    let snapshots = st.store.list_snapshots(&ctx).await?;
    Ok(Json(ListSnapshotsResponse { snapshots }))
}

/// Inspect a snapshot, including how many captured items the caller may read now.
#[utoipa::path(get, path = "/v1/snapshots/{id}", tag = "snapshots",
    params(("id" = Uuid, Path, description = "Snapshot id")),
    responses((status = 200, body = Snapshot), (status = 401, body = ErrorBody),
        (status = 404, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn get_snapshot(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath(id): ApiPath<Uuid>,
) -> ApiResult<Json<Snapshot>> {
    Ok(Json(st.store.get_snapshot(&ctx, id).await?))
}

/// Delete a snapshot (creator or admin). Memories are never touched.
#[utoipa::path(delete, path = "/v1/snapshots/{id}", tag = "snapshots",
    params(("id" = Uuid, Path, description = "Snapshot id")),
    responses((status = 204, description = "Deleted"), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn delete_snapshot(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath(id): ApiPath<Uuid>,
) -> ApiResult<StatusCode> {
    st.store
        .delete_snapshot(&ctx, id)
        .await
        .map_err(|e| denied(&st, &ctx, "snapshot.delete", e))?;
    Ok(StatusCode::NO_CONTENT)
}

/// Captured memories the caller may read now, as captured, with their current status.
#[utoipa::path(get, path = "/v1/snapshots/{id}/memories", tag = "snapshots",
    params(("id" = Uuid, Path, description = "Snapshot id"), ListSnapshotMemoriesParams),
    responses((status = 200, body = ListSnapshotMemoriesResponse), (status = 400, body = ErrorBody),
        (status = 401, body = ErrorBody), (status = 404, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn list_snapshot_memories(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath(id): ApiPath<Uuid>,
    ApiQuery(q): ApiQuery<ListSnapshotMemoriesParams>,
) -> ApiResult<Json<ListSnapshotMemoriesResponse>> {
    let limit = snapshot_page_limit(&q)?;
    let (items, next_cursor) = st
        .store
        .snapshot_memories(&ctx, id, q.cursor, limit)
        .await?;
    st.metrics
        .memory_reads
        .with_label_values(&["snapshot_list"])
        .inc();
    Ok(Json(ListSnapshotMemoriesResponse {
        snapshot_id: id,
        items,
        next_cursor,
    }))
}

/// One memory as captured by the snapshot (404 if not captured or not readable now).
#[utoipa::path(get, path = "/v1/snapshots/{id}/memories/{memory_id}", tag = "snapshots",
    params(("id" = Uuid, Path, description = "Snapshot id"),
        ("memory_id" = Uuid, Path, description = "Memory id")),
    responses((status = 200, body = SnapshotMemory), (status = 401, body = ErrorBody),
        (status = 404, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn get_snapshot_memory(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath((id, memory_id)): ApiPath<(Uuid, Uuid)>,
) -> ApiResult<Json<SnapshotMemory>> {
    let item = st.store.snapshot_memory(&ctx, id, memory_id).await?;
    st.metrics
        .memory_reads
        .with_label_values(&["snapshot_get"])
        .inc();
    Ok(Json(item))
}

/// Hybrid search over the snapshot's captured versions the caller may read now. The
/// capture time is the ranking reference time. `as_of` and `granularity: segment` are
/// rejected.
#[utoipa::path(post, path = "/v1/snapshots/{id}/search", tag = "snapshots",
    params(("id" = Uuid, Path, description = "Snapshot id")),
    request_body = SearchRequest,
    responses((status = 200, body = SearchResponse), (status = 400, body = ErrorBody),
        (status = 401, body = ErrorBody), (status = 404, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn search_snapshot(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(req): ApiJson<SearchRequest>,
) -> ApiResult<Json<SearchResponse>> {
    validate_snapshot_search(&req, &st.settings.limits)?;
    run_search(&st, &ctx, &req, Some(id), None).await.map(Json)
}

/// Compile context from the snapshot's captured versions the caller may read now.
/// `valid_at` defaults to the capture time.
#[utoipa::path(post, path = "/v1/snapshots/{id}/context", tag = "snapshots",
    params(("id" = Uuid, Path, description = "Snapshot id")),
    request_body = CompileContextRequest,
    responses((status = 200, body = CompileContextResponse), (status = 400, body = ErrorBody),
        (status = 401, body = ErrorBody), (status = 404, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn snapshot_context(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(req): ApiJson<CompileContextRequest>,
) -> ApiResult<Json<CompileContextResponse>> {
    validate_snapshot_context(&req, &st.settings.limits)?;
    let captured_at = st.store.snapshot_captured_at(&ctx, id).await?;
    compile(&st, &ctx, &req, Some((id, captured_at)), None)
        .await
        .map(Json)
}

/// How authoritative memory differs from the snapshot, for what the caller may read:
/// removed and changed captured memories, then readable live memories matching the
/// capture filters that the snapshot does not contain. Content-free.
#[utoipa::path(get, path = "/v1/snapshots/{id}/diff", tag = "snapshots",
    params(("id" = Uuid, Path, description = "Snapshot id"), SnapshotDiffParams),
    responses((status = 200, body = SnapshotDiffResponse), (status = 400, body = ErrorBody),
        (status = 401, body = ErrorBody), (status = 404, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn snapshot_diff(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath(id): ApiPath<Uuid>,
    ApiQuery(q): ApiQuery<SnapshotDiffParams>,
) -> ApiResult<Json<SnapshotDiffResponse>> {
    let limit = snapshot_diff_limit(&q)?;
    let (captured_at, reference_time, entries, truncated) =
        st.store.snapshot_diff(&ctx, id, limit).await?;
    Ok(Json(SnapshotDiffResponse {
        snapshot_id: id,
        captured_at,
        reference_time,
        entries,
        truncated,
    }))
}
