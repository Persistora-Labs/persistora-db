//! Read-only listing, statistics and audit endpoints (operators and Persistora Studio).
//! Every result is limited to what the caller may read; see `persistora_storage::insights`.

use crate::AppState;
use crate::error::ApiResult;
use crate::extract::ApiQuery;
use axum::extract::State;
use axum::{Extension, Json};
use persistora_core::api::{
    ErrorBody, ListAuditParams, ListAuditResponse, ListMemoriesParams, ListMemoriesResponse,
    ReadScope, StatsResponse, encode_memory_cursor,
};
use persistora_core::validation::{parse_list_memories, validate_list_audit};
use persistora_storage::Ctx;

/// The caller's readable, live memories, newest first (`created_at`, then `id`,
/// descending), cursor-paginated. Embeddings are omitted.
#[utoipa::path(get, path = "/v1/memories", tag = "memories",
    params(ListMemoriesParams),
    responses(
        (status = 200, body = ListMemoriesResponse),
        (status = 400, body = ErrorBody), (status = 401, body = ErrorBody),
        (status = 429, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn list_memories(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiQuery(q): ApiQuery<ListMemoriesParams>,
) -> ApiResult<Json<ListMemoriesResponse>> {
    let q = parse_list_memories(&q)?;
    let (memories, next) = st.store.list_memories(&ctx, &q).await?;
    st.metrics.memory_reads.with_label_values(&["list"]).inc();
    Ok(Json(ListMemoriesResponse {
        memories,
        next_cursor: next.map(|(at, id)| encode_memory_cursor(at, id)),
    }))
}

/// Counts over what the caller may read, computed in one snapshot: memories by type,
/// visibility and state, readable versions, relationships with both endpoints readable,
/// agents (admin only) and audit outcomes of the last 24 hours.
#[utoipa::path(get, path = "/v1/stats", tag = "operations",
    responses(
        (status = 200, body = StatsResponse),
        (status = 401, body = ErrorBody), (status = 429, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn stats(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
) -> ApiResult<Json<StatsResponse>> {
    Ok(Json(st.store.stats(&ctx).await?))
}

/// Audit events, newest first: the tenant's for admins, the caller's own otherwise.
/// Events carry identifiers, counts and outcome codes only (never memory content).
#[utoipa::path(get, path = "/v1/audit", tag = "operations",
    params(ListAuditParams),
    responses(
        (status = 200, body = ListAuditResponse),
        (status = 400, body = ErrorBody), (status = 401, body = ErrorBody),
        (status = 429, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn list_audit(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiQuery(q): ApiQuery<ListAuditParams>,
) -> ApiResult<Json<ListAuditResponse>> {
    let limit = validate_list_audit(&q)?;
    let (events, next_before_id) = st.store.list_audit(&ctx, &q, limit).await?;
    Ok(Json(ListAuditResponse {
        scope: if ctx.principal.role.is_admin() {
            ReadScope::Tenant
        } else {
            ReadScope::OwnAgent
        },
        events,
        next_before_id,
    }))
}
