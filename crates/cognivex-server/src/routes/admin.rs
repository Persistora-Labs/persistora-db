use crate::AppState;
use crate::error::{ApiError, ApiResult, current_request_id};
use crate::extract::ApiJson;
use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use cognivex_auth::{ApiKey, constant_time_eq, hash_key};
use cognivex_core::api::{CreateTenantRequest, CreateTenantResponse};
use cognivex_core::validation::validate_create_tenant;

/// Operator endpoint: create a tenant and its initial admin agent.
/// Enabled only when `COGNIVEX_ADMIN_TOKEN` is configured.
#[utoipa::path(post, path = "/v1/admin/tenants", tag = "admin",
    request_body = CreateTenantRequest,
    responses(
        (status = 201, body = CreateTenantResponse),
        (status = 401, body = cognivex_core::api::ErrorBody),
        (status = 404, description = "admin API disabled", body = cognivex_core::api::ErrorBody),
        (status = 409, body = cognivex_core::api::ErrorBody)),
    security(("admin_token" = [])))]
pub async fn create_tenant(
    State(st): State<AppState>,
    headers: HeaderMap,
    ApiJson(req): ApiJson<CreateTenantRequest>,
) -> ApiResult<(StatusCode, Json<CreateTenantResponse>)> {
    let Some(expected) = &st.settings.admin_token_hash else {
        return Err(ApiError::not_found());
    };
    let given = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(hash_key)
        .unwrap_or_default();
    if !constant_time_eq(&given, expected) {
        st.metrics.auth_failures.with_label_values(&["admin"]).inc();
        return Err(ApiError::unauthorized());
    }
    validate_create_tenant(&req)?;
    let key = ApiKey::generate().map_err(|_| ApiError::internal())?;
    let admin_name = req.admin_agent_name.as_deref().unwrap_or("admin");
    let (tenant_id, agent) = st
        .store
        .create_tenant(&req.name, admin_name, &key, current_request_id())
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(CreateTenantResponse {
            tenant_id,
            tenant_name: req.name,
            admin_agent: agent,
            api_key: key.plaintext,
        }),
    ))
}
