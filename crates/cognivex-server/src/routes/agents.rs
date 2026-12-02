use crate::AppState;
use crate::error::{ApiError, ApiResult};
use crate::extract::ApiJson;
use axum::extract::State;
use axum::http::StatusCode;
use axum::{Extension, Json};
use cognivex_auth::ApiKey;
use cognivex_core::Agent;
use cognivex_core::api::{CreateAgentRequest, CreateAgentResponse, ErrorBody};
use cognivex_core::validation::validate_create_agent;
use cognivex_storage::{AuditEvent, Ctx, NewAgent, StoreError};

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

/// Record authorization denials in the audit log, then convert to an API error.
pub fn denied(st: &AppState, ctx: &Ctx, action: &'static str, e: StoreError) -> ApiError {
    if let StoreError::Forbidden(_) = &e {
        let store = st.store.clone();
        let resource = action.split('.').next().unwrap_or("unknown");
        let resource = match resource {
            "agent" => "agent",
            "memory" => "memory",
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
