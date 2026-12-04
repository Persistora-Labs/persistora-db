use crate::AppState;
use crate::error::{ApiError, ApiResult};
use crate::extract::ApiJson;
use crate::extract::{ApiPath, ApiQuery};
use axum::extract::State;
use axum::http::StatusCode;
use axum::{Extension, Json};
use persistora_auth::ApiKey;
use persistora_core::Agent;
use persistora_core::api::{
    AgentIdentity, ApiKeyInfo, CreateAgentIdentityRequest, CreateAgentRequest, CreateAgentResponse,
    ErrorBody, ListAgentIdentitiesResponse, ListAgentsParams, ListAgentsResponse,
    ListApiKeysResponse, RotateApiKeyRequest, RotateApiKeyResponse, UpdateAgentRequest,
};
use persistora_core::validation::{
    validate_create_agent, validate_create_agent_identity, validate_update_agent,
};
use persistora_storage::{AuditEvent, Ctx, NewAgent, StoreError};
use uuid::Uuid;

/// Create an agent identity in the caller's tenant (admin role). Returns its API key once.
#[utoipa::path(post, path = "/v1/agents", tag = "agents",
    request_body = CreateAgentRequest,
    responses(
        (status = 201, body = CreateAgentResponse),
        (status = 400, body = ErrorBody), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 409, body = ErrorBody),
        (status = 429, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn create_agent(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiJson(req): ApiJson<CreateAgentRequest>,
) -> ApiResult<(StatusCode, Json<CreateAgentResponse>)> {
    validate_create_agent(&req)?;
    let key = ApiKey::generate().map_err(|_| ApiError::internal())?;
    let agent = st
        .store
        .create_agent(
            &ctx,
            &NewAgent {
                name: req.name,
                role: req.role,
                rate_limit_per_minute: req.rate_limit_per_minute,
                query_timeout_ms: req.query_timeout_ms,
            },
            &key,
        )
        .await
        .map_err(|e| denied(&st, &ctx, "agent.create", e))?;
    Ok((
        StatusCode::CREATED,
        Json(CreateAgentResponse {
            agent,
            api_key: key.plaintext,
        }),
    ))
}

/// The authenticated agent's own identity.
#[utoipa::path(get, path = "/v1/agents/me", tag = "agents",
    responses((status = 200, body = Agent), (status = 401, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn whoami(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
) -> ApiResult<Json<Agent>> {
    Ok(Json(st.store.get_agent(&ctx.principal).await?))
}

/// List the tenant's agents (admin role), ordered by id.
#[utoipa::path(get, path = "/v1/agents", tag = "agents",
    params(ListAgentsParams),
    responses(
        (status = 200, body = ListAgentsResponse),
        (status = 400, body = ErrorBody), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 429, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn list_agents(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiQuery(q): ApiQuery<ListAgentsParams>,
) -> ApiResult<Json<ListAgentsResponse>> {
    let limit = q.limit.unwrap_or(50);
    if !(1..=100).contains(&limit) {
        return Err(ApiError::bad_request("limit must be 1..=100"));
    }
    let (agents, next_after) = st
        .store
        .list_agents(&ctx, limit, q.after)
        .await
        .map_err(|e| denied(&st, &ctx, "agent.list", e))?;
    Ok(Json(ListAgentsResponse { agents, next_after }))
}

/// One agent of the caller's tenant. Admins may read any agent; others only themselves.
#[utoipa::path(get, path = "/v1/agents/{id}", tag = "agents",
    params(("id" = Uuid, Path, description = "Agent id")),
    responses((status = 200, body = Agent), (status = 401, body = ErrorBody),
        (status = 404, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn get_agent(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath(id): ApiPath<Uuid>,
) -> ApiResult<Json<Agent>> {
    Ok(Json(st.store.get_agent_by_id(&ctx, id).await?))
}

/// Change an agent's role, rate limit, query budget or enabled state (admin role).
/// Disabling takes effect on the next request on every replica.
#[utoipa::path(patch, path = "/v1/agents/{id}", tag = "agents",
    params(("id" = Uuid, Path, description = "Agent id")),
    request_body = UpdateAgentRequest,
    responses((status = 200, body = Agent), (status = 400, body = ErrorBody),
        (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, description = "self_lockout", body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn update_agent(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(req): ApiJson<UpdateAgentRequest>,
) -> ApiResult<Json<Agent>> {
    validate_update_agent(&req)?;
    let agent = st
        .store
        .update_agent(&ctx, id, &req)
        .await
        .map_err(|e| denied(&st, &ctx, "agent.update", e))?;
    Ok(Json(agent))
}

/// API key metadata for an agent (admin role). Key material is never returned.
#[utoipa::path(get, path = "/v1/agents/{id}/keys", tag = "agents",
    params(("id" = Uuid, Path, description = "Agent id")),
    responses((status = 200, body = ListApiKeysResponse), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn list_keys(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath(id): ApiPath<Uuid>,
) -> ApiResult<Json<ListApiKeysResponse>> {
    let keys = st
        .store
        .list_api_keys(&ctx, id)
        .await
        .map_err(|e| denied(&st, &ctx, "agent.key.list", e))?;
    Ok(Json(ListApiKeysResponse { keys }))
}

/// Issue a new API key for an agent (admin role); by default revokes its other keys.
/// The new key is returned exactly once.
#[utoipa::path(post, path = "/v1/agents/{id}/keys", tag = "agents",
    params(("id" = Uuid, Path, description = "Agent id")),
    request_body = RotateApiKeyRequest,
    responses((status = 201, body = RotateApiKeyResponse), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody),
        (status = 409, description = "too_many_keys", body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn rotate_key(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(req): ApiJson<RotateApiKeyRequest>,
) -> ApiResult<(StatusCode, Json<RotateApiKeyResponse>)> {
    let key = ApiKey::generate().map_err(|_| ApiError::internal())?;
    let (info, revoked_keys) = st
        .store
        .rotate_api_key(&ctx, id, &key, req.revoke_existing.unwrap_or(true))
        .await
        .map_err(|e| denied(&st, &ctx, "agent.key.rotate", e))?;
    Ok((
        StatusCode::CREATED,
        Json(RotateApiKeyResponse {
            key: info,
            api_key: key.plaintext,
            revoked_keys,
        }),
    ))
}

/// Revoke one API key (admin role). Idempotent; effective on the next request.
#[utoipa::path(delete, path = "/v1/agents/{id}/keys/{key_id}", tag = "agents",
    params(("id" = Uuid, Path, description = "Agent id"),
        ("key_id" = Uuid, Path, description = "API key id")),
    responses((status = 200, body = ApiKeyInfo), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody),
        (status = 409, description = "self_lockout", body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn revoke_key(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath((id, key_id)): ApiPath<(Uuid, Uuid)>,
) -> ApiResult<Json<ApiKeyInfo>> {
    let info = st
        .store
        .revoke_api_key(&ctx, id, key_id)
        .await
        .map_err(|e| denied(&st, &ctx, "agent.key.revoke", e))?;
    Ok(Json(info))
}

/// Bind an OIDC identity to an agent (admin role). JWT access tokens from `issuer`
/// with this `sub` then authenticate as the agent; tokens never pick a tenant or agent
/// themselves. The issuer must be configured on the server (`PERSISTORA_OIDC_CONFIG`).
#[utoipa::path(post, path = "/v1/agents/{id}/identities", tag = "agents",
    params(("id" = Uuid, Path, description = "Agent id")),
    request_body = CreateAgentIdentityRequest,
    responses((status = 201, body = AgentIdentity),
        (status = 400, body = ErrorBody, description = "Invalid, or `issuer_not_trusted`"),
        (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody, description = "`identity_taken`")),
    security(("api_key" = [])))]
pub async fn create_identity(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(req): ApiJson<CreateAgentIdentityRequest>,
) -> ApiResult<(StatusCode, Json<AgentIdentity>)> {
    validate_create_agent_identity(&req)?;
    if !st
        .settings
        .oidc
        .as_ref()
        .is_some_and(|o| o.trusts(&req.issuer))
    {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "issuer_not_trusted",
            "this server does not accept tokens from that issuer (PERSISTORA_OIDC_CONFIG)",
        ));
    }
    let identity = st
        .store
        .create_agent_identity(&ctx, id, &req.issuer, &req.subject)
        .await
        .map_err(|e| denied(&st, &ctx, "agent.identity.create", e))?;
    Ok((StatusCode::CREATED, Json(identity)))
}

/// An agent's OIDC identity bindings, active and revoked (admin role).
#[utoipa::path(get, path = "/v1/agents/{id}/identities", tag = "agents",
    params(("id" = Uuid, Path, description = "Agent id")),
    responses((status = 200, body = ListAgentIdentitiesResponse), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn list_identities(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath(id): ApiPath<Uuid>,
) -> ApiResult<Json<ListAgentIdentitiesResponse>> {
    let identities = st
        .store
        .list_agent_identities(&ctx, id)
        .await
        .map_err(|e| denied(&st, &ctx, "agent.identity.list", e))?;
    Ok(Json(ListAgentIdentitiesResponse { identities }))
}

/// Revoke an identity binding (admin role, idempotent). Its tokens stop working at once.
#[utoipa::path(delete, path = "/v1/agents/{id}/identities/{identity_id}", tag = "agents",
    params(("id" = Uuid, Path, description = "Agent id"),
        ("identity_id" = Uuid, Path, description = "Identity binding id")),
    responses((status = 200, body = AgentIdentity), (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn revoke_identity(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiPath((id, identity_id)): ApiPath<(Uuid, Uuid)>,
) -> ApiResult<Json<AgentIdentity>> {
    let identity = st
        .store
        .revoke_agent_identity(&ctx, id, identity_id)
        .await
        .map_err(|e| denied(&st, &ctx, "agent.identity.revoke", e))?;
    Ok(Json(identity))
}

/// Record authorization denials in the audit log, then convert to an API error.
pub fn denied(st: &AppState, ctx: &Ctx, action: &'static str, e: StoreError) -> ApiError {
    if let StoreError::Forbidden(_) = &e {
        let store = st.store.clone();
        let resource = action.split('.').next().unwrap_or("unknown");
        let resource = match resource {
            "agent" => "agent",
            "memory" => "memory",
            "lifecycle" => "lifecycle_policy",
            "snapshot" => "snapshot",
            "branch" => "branch",
            _ => "unknown",
        };
        let mut ev = AuditEvent::success(ctx, action, None).resource(resource);
        ev.outcome = "denied";
        tokio::spawn(async move {
            if let Err(err) = store.audit(&ev).await {
                tracing::warn!(error = %err, "failed to write denial audit event");
            }
        });
    }
    e.into()
}
