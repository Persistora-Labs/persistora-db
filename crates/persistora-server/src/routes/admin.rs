use crate::AppState;
use crate::error::{ApiError, ApiResult, current_request_id};
use crate::extract::ApiJson;
use axum::Json;
use axum::extract::FromRequest;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use persistora_auth::{ApiKey, constant_time_eq, hash_key};
use persistora_core::api::{CreateTenantRequest, CreateTenantResponse};
use persistora_core::validation::validate_create_tenant;

/// Operator endpoint: create a tenant and its initial admin agent.
/// Enabled only when `PERSISTORA_ADMIN_TOKEN` is configured.
#[utoipa::path(post, path = "/v1/admin/tenants", tag = "admin",
    request_body = CreateTenantRequest,
    responses(
        (status = 201, body = CreateTenantResponse),
        (status = 401, body = persistora_core::api::ErrorBody),
        (status = 404, description = "admin API disabled", body = persistora_core::api::ErrorBody),
        (status = 409, body = persistora_core::api::ErrorBody)),
    security(("admin_token" = [])))]
pub async fn create_tenant(
    State(st): State<AppState>,
    request: Request,
) -> ApiResult<(StatusCode, Json<CreateTenantResponse>)> {
    let Some(expected) = &st.settings.admin_token_hash else {
        return Err(ApiError::not_found());
    };
    let permit = match crate::middleware::client_ip(&st, &request).map(|ip| st.preauth.acquire(ip))
    {
        Some(Err(wait)) => {
            st.metrics.preauth_rejected.inc();
            return Err(ApiError::rate_limited(wait));
        }
        Some(Ok(p)) => Some(p),
        None => None,
    };
    let (parts, body) = request.into_parts();
    let headers: HeaderMap = parts.headers.clone();
    let given = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(hash_key)
        .unwrap_or_default();
    if !constant_time_eq(&given, expected) {
        st.metrics.auth_failures.with_label_values(&["admin"]).inc();
        if let Some(p) = permit {
            p.failed();
        }
        return Err(ApiError::unauthorized());
    }
    drop(permit);
    let ApiJson(req): ApiJson<CreateTenantRequest> =
        ApiJson::from_request(Request::from_parts(parts, body), &st).await?;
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
