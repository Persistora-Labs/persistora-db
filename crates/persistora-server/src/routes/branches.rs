//! Writable memory branches (experimental, ADR 0015 §5, docs/BRANCHES.md): a private
//! copy-on-write overlay on one snapshot. Branches store only their changes, re-check the
//! caller's rights on every read, never enter authoritative search, and change
//! authoritative memory only through an explicit, per-change, token-checked merge.

use crate::AppState;
use crate::error::ApiResult;
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::routes::agents::denied;
use crate::routes::intelligence::compile;
use crate::routes::memories::{embed_optional, run_search};
use axum::extract::State;
use axum::http::StatusCode;
use axum::{Extension, Json};
use persistora_core::api::{
    Branch, BranchChange, BranchChangeKind, BranchChangeRequest, BranchCompareResponse,
    CompileContextRequest, CompileContextResponse, CreateBranchRequest, ErrorBody,
    ListBranchChangesResponse, ListBranchMemoriesResponse, ListBranchesResponse,
    ListSnapshotMemoriesParams, MergeBranchRequest, MergeBranchResponse, SearchRequest,
    SearchResponse,
};
use persistora_core::validation::{
    snapshot_page_limit, validate_branch_change, validate_create_branch, validate_merge_branch,
    validate_snapshot_context, validate_snapshot_search,
};
use persistora_storage::Ctx;
use uuid::Uuid;

/// Create a branch of a snapshot the caller may open. Writers and admins. Nothing is
/// copied: the branch starts as the snapshot's references.
#[utoipa::path(post, path = "/v1/branches", tag = "branches",
    request_body = CreateBranchRequest,
    responses((status = 201, body = Branch),
        (status = 400, body = ErrorBody), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, description = "snapshot not found", body = ErrorBody),
        (status = 409, description = "branch_name_taken or branch_quota_exceeded", body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn create_branch(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiJson(req): ApiJson<CreateBranchRequest>,
) -> ApiResult<(StatusCode, Json<Branch>)> {
    validate_create_branch(&req)?;
    let b = st
        .store
        .create_branch(&ctx, &req, st.settings.branch_quotas)
        .await
        .map_err(|e| denied(&st, &ctx, "branch.create", e))?;
    st.metrics
        .memory_writes
        .with_label_values(&["branch_create", "ok"])
        .inc();
    Ok((StatusCode::CREATED, Json(b)))
}

/// The caller's branches (admins: the tenant's), newest first.
#[utoipa::path(get, path = "/v1/branches", tag = "branches",
    responses((status = 200, body = ListBranchesResponse), (status = 401, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn list_branches(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
) -> ApiResult<Json<ListBranchesResponse>> {
    let branches = st.store.list_branches(&ctx).await?;
    Ok(Json(ListBranchesResponse { branches }))
}

/// Inspect a branch (its creator or an admin; 404 otherwise or when its snapshot can no
/// longer be opened by the caller).
#[utoipa::path(get, path = "/v1/branches/{id}", tag = "branches",
    params(("id" = Uuid, Path, description = "Branch id")),
    responses((status = 200, body = Branch), (status = 401, body = ErrorBody),
        (status = 404, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn get_branch(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath(id): ApiPath<Uuid>,
) -> ApiResult<Json<Branch>> {
    Ok(Json(st.store.get_branch(&ctx, id).await?))
}

/// Delete a branch and its changes (creator or admin). Authoritative memories and the
/// snapshot are never touched.
#[utoipa::path(delete, path = "/v1/branches/{id}", tag = "branches",
    params(("id" = Uuid, Path, description = "Branch id")),
    responses((status = 204, description = "Deleted"), (status = 401, body = ErrorBody),
        (status = 404, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn delete_branch(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath(id): ApiPath<Uuid>,
) -> ApiResult<StatusCode> {
    st.store
        .delete_branch(&ctx, id)
        .await
        .map_err(|e| denied(&st, &ctx, "branch.delete", e))?;
    Ok(StatusCode::NO_CONTENT)
}

/// The branch's changes the caller may still see (overrides and hides of captured
/// memories it can no longer read are omitted), oldest first.
#[utoipa::path(get, path = "/v1/branches/{id}/changes", tag = "branches",
    params(("id" = Uuid, Path, description = "Branch id")),
    responses((status = 200, body = ListBranchChangesResponse), (status = 401, body = ErrorBody),
        (status = 404, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn list_branch_changes(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath(id): ApiPath<Uuid>,
) -> ApiResult<Json<ListBranchChangesResponse>> {
    let changes = st.store.branch_changes(&ctx, id).await?;
    Ok(Json(ListBranchChangesResponse {
        branch_id: id,
        changes,
    }))
}

/// Add a branch-local memory, or override or hide a captured one (the branch's creator;
/// writer or admin). A captured memory has at most one change: a new override or hide
/// replaces it. New content is embedded by the server provider unless an embedding is
/// given.
#[utoipa::path(post, path = "/v1/branches/{id}/changes", tag = "branches",
    params(("id" = Uuid, Path, description = "Branch id")),
    request_body = BranchChangeRequest,
    responses((status = 201, body = BranchChange),
        (status = 400, description = "invalid request or override_changes_nothing", body = ErrorBody),
        (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
        (status = 404, description = "branch, or captured memory readable by the caller, not found", body = ErrorBody),
        (status = 409, description = "branch_quota_exceeded or change_applied", body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn write_branch_change(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(mut req): ApiJson<BranchChangeRequest>,
) -> ApiResult<(StatusCode, Json<BranchChange>)> {
    validate_branch_change(&req, &st.settings.limits)?;
    if let Some(e) = &st.embedder {
        match req.kind {
            BranchChangeKind::Add => {
                if let Some(m) = req.memory.as_mut()
                    && m.embedding.is_none()
                    && let Some(v) = embed_optional(&st, e.as_ref(), &m.content).await?
                {
                    m.embedding = Some(v);
                    m.embedding_model = Some(e.model().to_string());
                    m.embedding_model_version = e.model_version().map(str::to_string);
                }
            }
            BranchChangeKind::Override => {
                if let Some(o) = req.changes.as_mut()
                    && o.embedding.is_none()
                    && let Some(content) = o.content.clone()
                    && let Some(v) = embed_optional(&st, e.as_ref(), &content).await?
                {
                    o.embedding = Some(v);
                    o.embedding_model = Some(e.model().to_string());
                    o.embedding_model_version = e.model_version().map(str::to_string);
                }
            }
            BranchChangeKind::Hide => {}
        }
    }
    let change = st
        .store
        .write_branch_change(&ctx, id, &req, st.settings.branch_quotas)
        .await
        .map_err(|e| denied(&st, &ctx, "branch.change", e))?;
    st.metrics
        .memory_writes
        .with_label_values(&["branch_change", "ok"])
        .inc();
    Ok((StatusCode::CREATED, Json(change)))
}

/// Remove a change that has not been merged (the branch's creator).
#[utoipa::path(delete, path = "/v1/branches/{id}/changes/{change_id}", tag = "branches",
    params(("id" = Uuid, Path, description = "Branch id"),
        ("change_id" = Uuid, Path, description = "Change id")),
    responses((status = 204, description = "Reverted"), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody),
        (status = 409, description = "change_applied", body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn revert_branch_change(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath((id, change_id)): ApiPath<(Uuid, Uuid)>,
) -> ApiResult<StatusCode> {
    st.store
        .revert_branch_change(&ctx, id, change_id)
        .await
        .map_err(|e| denied(&st, &ctx, "branch.revert", e))?;
    Ok(StatusCode::NO_CONTENT)
}

/// The branch's memories the caller may read now: captured ones with overrides applied
/// and hidden ones removed, plus branch-local ones. Keyset-paginated by memory id.
#[utoipa::path(get, path = "/v1/branches/{id}/memories", tag = "branches",
    params(("id" = Uuid, Path, description = "Branch id"), ListSnapshotMemoriesParams),
    responses((status = 200, body = ListBranchMemoriesResponse), (status = 400, body = ErrorBody),
        (status = 401, body = ErrorBody), (status = 404, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn list_branch_memories(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath(id): ApiPath<Uuid>,
    ApiQuery(q): ApiQuery<ListSnapshotMemoriesParams>,
) -> ApiResult<Json<ListBranchMemoriesResponse>> {
    let limit = snapshot_page_limit(&q)?;
    let (items, next_cursor) = st.store.branch_memories(&ctx, id, q.cursor, limit).await?;
    st.metrics
        .memory_reads
        .with_label_values(&["branch_list"])
        .inc();
    Ok(Json(ListBranchMemoriesResponse {
        branch_id: id,
        items,
        next_cursor,
    }))
}

/// Hybrid search over the branch's memories the caller may read now. `as_of` and
/// `granularity: segment` are rejected.
#[utoipa::path(post, path = "/v1/branches/{id}/search", tag = "branches",
    params(("id" = Uuid, Path, description = "Branch id")),
    request_body = SearchRequest,
    responses((status = 200, body = SearchResponse), (status = 400, body = ErrorBody),
        (status = 401, body = ErrorBody), (status = 404, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn search_branch(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(req): ApiJson<SearchRequest>,
) -> ApiResult<Json<SearchResponse>> {
    validate_snapshot_search(&req, &st.settings.limits)?;
    run_search(&st, &ctx, &req, None, Some(id)).await.map(Json)
}

/// Compile context from the branch's memories the caller may read now.
#[utoipa::path(post, path = "/v1/branches/{id}/context", tag = "branches",
    params(("id" = Uuid, Path, description = "Branch id")),
    request_body = CompileContextRequest,
    responses((status = 200, body = CompileContextResponse), (status = 400, body = ErrorBody),
        (status = 401, body = ErrorBody), (status = 404, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn branch_context(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(req): ApiJson<CompileContextRequest>,
) -> ApiResult<Json<CompileContextResponse>> {
    validate_snapshot_context(&req, &st.settings.limits)?;
    compile(&st, &ctx, &req, None, Some(id)).await.map(Json)
}

/// Three-way comparison (base snapshot version, branch, current authoritative memory) of
/// every change the caller may see, with a merge token for each approvable change.
/// Read-only.
#[utoipa::path(get, path = "/v1/branches/{id}/compare", tag = "branches",
    params(("id" = Uuid, Path, description = "Branch id")),
    responses((status = 200, body = BranchCompareResponse), (status = 401, body = ErrorBody),
        (status = 404, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn compare_branch(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath(id): ApiPath<Uuid>,
) -> ApiResult<Json<BranchCompareResponse>> {
    Ok(Json(st.store.compare_branch(&ctx, id).await?))
}

/// Approve selected changes: each is re-checked under row locks (state and token) and
/// applied through the versioned, audited write path, all in one transaction. Never
/// automatic, never bulk by default.
#[utoipa::path(post, path = "/v1/branches/{id}/merge", tag = "branches",
    params(("id" = Uuid, Path, description = "Branch id")),
    request_body = MergeBranchRequest,
    responses((status = 200, body = MergeBranchResponse), (status = 400, body = ErrorBody),
        (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, description = "merge_token_mismatch, merge_not_approvable, change_applied or superseded_validity", body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn merge_branch(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(req): ApiJson<MergeBranchRequest>,
) -> ApiResult<Json<MergeBranchResponse>> {
    validate_merge_branch(&req)?;
    let out = st
        .store
        .merge_branch(&ctx, id, &req)
        .await
        .map_err(|e| denied(&st, &ctx, "branch.merge", e))?;
    st.metrics
        .memory_writes
        .with_label_values(&["branch_merge", "ok"])
        .inc();
    Ok(Json(out))
}
