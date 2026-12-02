pub mod admin;
pub mod agents;
pub mod health;
pub mod memories;

use crate::AppState;
use crate::middleware::{authenticate, observe};
use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::routing::{get, post};

pub fn router(state: AppState) -> Router {
    let agent_api = Router::new()
        .route("/v1/agents", post(agents::create_agent))
        .route("/v1/agents/me", get(agents::whoami))
        .route("/v1/memories", post(memories::create_memory))
        .route("/v1/memories/search", post(memories::search_memories))
        .route(
            "/v1/memories/{id}",
            get(memories::get_memory)
                .patch(memories::update_memory)
                .delete(memories::delete_memory),
        )
        .route("/v1/memories/{id}/versions", get(memories::list_versions))
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            authenticate,
        ));

    let public = Router::new()
        .route("/health", get(health::health))
        .route("/ready", get(health::ready))
        .route("/metrics", get(health::metrics))
        .route("/openapi.json", get(health::openapi))
        .route("/v1/admin/tenants", post(admin::create_tenant));

    Router::new()
        .merge(agent_api)
        .merge(public)
        .fallback(fallback)
        .layer(DefaultBodyLimit::max(state.settings.max_body_bytes))
        .layer(axum::middleware::from_fn_with_state(state.clone(), observe))
        .with_state(state)
}

async fn fallback() -> crate::error::ApiError {
    crate::error::ApiError::not_found()
}
