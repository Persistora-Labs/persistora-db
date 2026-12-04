//! `POST /v1/query`: the read-only SQL interface. The query is compiled by
//! `persistora_core::query` (parser, allowlist, types) and executed by
//! `persistora_storage` with the caller's authorization predicates; see docs/SQL.md.

use crate::AppState;
use crate::error::{ApiError, ApiResult};
use crate::extract::ApiJson;
use axum::extract::State;
use axum::http::StatusCode;
use axum::{Extension, Json};
use persistora_core::api::{ErrorBody, QueryColumn, QueryRequest, QueryResponse};
use persistora_core::query::{QueryError, compile};
use persistora_storage::Ctx;
use std::time::Instant;

impl From<QueryError> for ApiError {
    fn from(e: QueryError) -> Self {
        ApiError::new(StatusCode::BAD_REQUEST, e.code, e.to_string())
    }
}

/// Run one read-only `SELECT` over the authorized virtual tables. Errors: 400
/// `invalid_query` / `unsupported_query` / `query_too_complex` / `query_too_broad`
/// (with a byte position where there is one), 504 `query_timeout` (the agent's time
/// budget).
#[utoipa::path(post, path = "/v1/query", tag = "query",
    request_body = QueryRequest,
    responses((status = 200, body = QueryResponse), (status = 400, body = ErrorBody),
        (status = 401, body = ErrorBody), (status = 429, body = ErrorBody),
        (status = 504, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn run_query(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiJson(req): ApiJson<QueryRequest>,
) -> ApiResult<Json<QueryResponse>> {
    let started = Instant::now();
    let plan = compile(&req.sql, &req.params)?;
    let out = st.store.run_query(&ctx, &plan).await?;
    let row_count = u32::try_from(out.rows.len()).unwrap_or(u32::MAX);
    Ok(Json(QueryResponse {
        table: plan.table,
        columns: plan
            .columns
            .iter()
            .map(|c| QueryColumn {
                name: c.name.clone(),
                ty: c.ty,
            })
            .collect(),
        rows: out.rows,
        row_count,
        has_more: out.has_more,
        next_offset: out.has_more.then(|| plan.offset + row_count),
        snapshot_time: out.snapshot_time,
        took_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
    }))
}
