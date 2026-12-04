//! Memory lifecycle: admin-managed policies, a read-only deterministic preview and an
//! explicit apply that is a dry run unless `dry_run: false` is sent. Applying re-checks
//! each item under the caller's own rights and writes a version, an audit event and a
//! change-feed event per memory changed. Nothing runs on its own (AGENTS.md
//! invariant 22): an agent decides, the server explains and enforces.

use crate::AppState;
use crate::error::ApiResult;
use crate::extract::{ApiJson, ApiPath};
use crate::routes::agents::denied;
use axum::extract::State;
use axum::http::StatusCode;
use axum::{Extension, Json};
use persistora_core::api::{
    CreateLifecyclePolicyRequest, ErrorBody, LifecycleApplyRequest, LifecycleApplyResponse,
    LifecyclePolicy, LifecyclePreviewRequest, LifecyclePreviewResponse,
    ListLifecyclePoliciesResponse, UpdateLifecyclePolicyRequest,
};
use persistora_core::lifecycle::DEFAULT_PREVIEW_LIMIT;
use persistora_core::validation::{
    validate_lifecycle_apply, validate_lifecycle_policy, validate_lifecycle_preview,
};
use persistora_storage::Ctx;
use uuid::Uuid;

/// The tenant's lifecycle policies (any agent of the tenant may read them).
#[utoipa::path(get, path = "/v1/lifecycle/policies", tag = "lifecycle",
    responses((status = 200, body = ListLifecyclePoliciesResponse),
        (status = 401, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn list_policies(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
) -> ApiResult<Json<ListLifecyclePoliciesResponse>> {
    let policies = st.store.list_lifecycle_policies(&ctx).await?;
    Ok(Json(ListLifecyclePoliciesResponse { policies }))
}

/// Create a lifecycle policy (admin role). A policy only describes; it never acts.
#[utoipa::path(post, path = "/v1/lifecycle/policies", tag = "lifecycle",
    request_body = CreateLifecyclePolicyRequest,
    responses((status = 201, body = LifecyclePolicy), (status = 400, body = ErrorBody),
        (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
        (status = 409, description = "policy_name_taken or too_many_policies", body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn create_policy(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiJson(req): ApiJson<CreateLifecyclePolicyRequest>,
) -> ApiResult<(StatusCode, Json<LifecyclePolicy>)> {
    validate_lifecycle_policy(&req)?;
    let policy = st
        .store
        .create_lifecycle_policy(&ctx, &req)
        .await
        .map_err(|e| denied(&st, &ctx, "lifecycle.policy.create", e))?;
    Ok((StatusCode::CREATED, Json(policy)))
}

/// Enable or disable a lifecycle policy (admin role).
#[utoipa::path(patch, path = "/v1/lifecycle/policies/{id}", tag = "lifecycle",
    params(("id" = Uuid, Path, description = "Policy id")),
    request_body = UpdateLifecyclePolicyRequest,
    responses((status = 200, body = LifecyclePolicy), (status = 400, body = ErrorBody),
        (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn update_policy(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(req): ApiJson<UpdateLifecyclePolicyRequest>,
) -> ApiResult<Json<LifecyclePolicy>> {
    let policy = st
        .store
        .set_lifecycle_policy_enabled(&ctx, id, req.enabled)
        .await
        .map_err(|e| denied(&st, &ctx, "lifecycle.policy.update", e))?;
    Ok(Json(policy))
}

/// Delete a lifecycle policy (admin role). Memories it changed keep their history.
#[utoipa::path(delete, path = "/v1/lifecycle/policies/{id}", tag = "lifecycle",
    params(("id" = Uuid, Path, description = "Policy id")),
    responses((status = 204, description = "Deleted"), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn delete_policy(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath(id): ApiPath<Uuid>,
) -> ApiResult<StatusCode> {
    st.store
        .delete_lifecycle_policy(&ctx, id)
        .await
        .map_err(|e| denied(&st, &ctx, "lifecycle.policy.delete", e))?;
    Ok(StatusCode::NO_CONTENT)
}

/// Read-only, deterministic recommendations with reasons, over the caller's readable
/// memories at one reference time. Never changes anything.
#[utoipa::path(post, path = "/v1/lifecycle/preview", tag = "lifecycle",
    request_body = LifecyclePreviewRequest,
    responses((status = 200, body = LifecyclePreviewResponse), (status = 400, body = ErrorBody),
        (status = 401, body = ErrorBody), (status = 404, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn preview(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiJson(req): ApiJson<LifecyclePreviewRequest>,
) -> ApiResult<Json<LifecyclePreviewResponse>> {
    validate_lifecycle_preview(&req)?;
    let out = st
        .store
        .lifecycle_preview(
            &ctx,
            req.policy_ids.as_deref(),
            req.limit.unwrap_or(DEFAULT_PREVIEW_LIMIT),
        )
        .await?;
    st.metrics
        .memory_reads
        .with_label_values(&["lifecycle_preview"])
        .inc();
    Ok(Json(LifecyclePreviewResponse {
        recommendations: out.recommendations,
        policies: out.policies,
        examined: out.examined,
        truncated: out.truncated,
        reference_time: out.reference_time,
        applied: false,
    }))
}

/// Apply recommendations. **A dry run unless `dry_run` is `false`.** Each item is
/// re-evaluated at apply time in its own transaction and needs the caller's modify
/// right on the memory and its `expected_version`; item problems are per-item outcomes.
#[utoipa::path(post, path = "/v1/lifecycle/apply", tag = "lifecycle",
    request_body = LifecycleApplyRequest,
    responses((status = 200, body = LifecycleApplyResponse), (status = 400, body = ErrorBody),
        (status = 401, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn apply(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiJson(req): ApiJson<LifecycleApplyRequest>,
) -> ApiResult<Json<LifecycleApplyResponse>> {
    validate_lifecycle_apply(&req)?;
    let dry_run = req.dry_run != Some(false);
    let results = st.store.lifecycle_apply(&ctx, &req.items, dry_run).await?;
    let mut applied = 0;
    let mut would_apply = 0;
    for r in &results {
        let action = r.change.as_ref().map_or("unknown", |c| c.action.as_str());
        st.metrics
            .lifecycle_items
            .with_label_values(&[action, r.outcome.as_str()])
            .inc();
        match r.outcome.as_str() {
            "applied" => applied += 1,
            "would_apply" => would_apply += 1,
            _ => {}
        }
    }
    Ok(Json(LifecycleApplyResponse {
        dry_run,
        skipped: results.len() as u32 - applied - would_apply,
        applied,
        would_apply,
        results,
    }))
}
