pub mod admin;
pub mod agents;
pub mod branches;
pub mod events;
pub mod health;
pub mod insights;
pub mod intelligence;
pub mod lifecycle;
pub mod memories;
pub mod query;
pub mod snapshots;

use crate::AppState;
use crate::middleware::{authenticate, observe};
use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::routing::{get, post};

pub fn router(state: AppState) -> Router {
    let agent_api = Router::new()
        .route(
            "/v1/agents",
            post(agents::create_agent).get(agents::list_agents),
        )
        .route("/v1/agents/me", get(agents::whoami))
        .route(
            "/v1/agents/{id}",
            get(agents::get_agent).patch(agents::update_agent),
        )
        .route(
            "/v1/agents/{id}/keys",
            get(agents::list_keys).post(agents::rotate_key),
        )
        .route(
            "/v1/agents/{id}/keys/{key_id}",
            axum::routing::delete(agents::revoke_key),
        )
        .route(
            "/v1/agents/{id}/identities",
            get(agents::list_identities).post(agents::create_identity),
        )
        .route(
            "/v1/agents/{id}/identities/{identity_id}",
            axum::routing::delete(agents::revoke_identity),
        )
        .route(
            "/v1/memories",
            post(memories::create_memory).get(insights::list_memories),
        )
        .route("/v1/memories/search", post(memories::search_memories))
        .route(
            "/v1/memories/batch",
            post(memories::create_memories_batch)
                .layer(DefaultBodyLimit::max(state.settings.max_batch_body_bytes)),
        )
        .route(
            "/v1/memories/{id}",
            get(memories::get_memory)
                .patch(memories::update_memory)
                .delete(memories::delete_memory),
        )
        .route("/v1/memories/{id}/versions", get(memories::list_versions))
        .route("/v1/memories/{id}/segments", get(memories::list_segments))
        .route(
            "/v1/memories/conflicts",
            post(intelligence::detect_conflicts),
        )
        .route(
            "/v1/memories/consolidation",
            post(intelligence::consolidation),
        )
        .route("/v1/memories/{id}/supersede", post(intelligence::supersede))
        .route(
            "/v1/memories/{id}/relationships",
            get(intelligence::relationships).post(intelligence::create_relation),
        )
        .route("/v1/context/compile", post(intelligence::compile_context))
        .route("/v1/stats", get(insights::stats))
        .route("/v1/audit", get(insights::list_audit))
        .route("/v1/query", post(query::run_query))
        .route("/v1/events", get(events::list_events))
        .route("/v1/events/stream", get(events::stream_events))
        .route(
            "/v1/lifecycle/policies",
            get(lifecycle::list_policies).post(lifecycle::create_policy),
        )
        .route(
            "/v1/lifecycle/policies/{id}",
            axum::routing::patch(lifecycle::update_policy).delete(lifecycle::delete_policy),
        )
        .route("/v1/lifecycle/preview", post(lifecycle::preview))
        .route("/v1/lifecycle/apply", post(lifecycle::apply))
        .route(
            "/v1/snapshots",
            get(snapshots::list_snapshots).post(snapshots::create_snapshot),
        )
        .route(
            "/v1/snapshots/{id}",
            get(snapshots::get_snapshot).delete(snapshots::delete_snapshot),
        )
        .route(
            "/v1/snapshots/{id}/memories",
            get(snapshots::list_snapshot_memories),
        )
        .route(
            "/v1/snapshots/{id}/memories/{memory_id}",
            get(snapshots::get_snapshot_memory),
        )
        .route(
            "/v1/snapshots/{id}/search",
            post(snapshots::search_snapshot),
        )
        .route(
            "/v1/snapshots/{id}/context",
            post(snapshots::snapshot_context),
        )
        .route("/v1/snapshots/{id}/diff", get(snapshots::snapshot_diff))
        .route(
            "/v1/branches",
            get(branches::list_branches).post(branches::create_branch),
        )
        .route(
            "/v1/branches/{id}",
            get(branches::get_branch).delete(branches::delete_branch),
        )
        .route(
            "/v1/branches/{id}/changes",
            get(branches::list_branch_changes).post(branches::write_branch_change),
        )
        .route(
            "/v1/branches/{id}/changes/{change_id}",
            axum::routing::delete(branches::revert_branch_change),
        )
        .route(
            "/v1/branches/{id}/memories",
            get(branches::list_branch_memories),
        )
        .route("/v1/branches/{id}/search", post(branches::search_branch))
        .route("/v1/branches/{id}/context", post(branches::branch_context))
        .route("/v1/branches/{id}/compare", get(branches::compare_branch))
        .route("/v1/branches/{id}/merge", post(branches::merge_branch))
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            authenticate,
        ));

    let mut public = Router::new()
        .route("/health", get(health::health))
        .route("/ready", get(health::ready))
        .route("/openapi.json", get(health::openapi))
        .route(
            "/.well-known/oauth-protected-resource",
            get(health::protected_resource_metadata),
        )
        .route(
            "/.well-known/oauth-protected-resource/{*path}",
            get(health::protected_resource_metadata),
        )
        .route("/v1/admin/tenants", post(admin::create_tenant));
    if state.settings.metrics_on_main_listener {
        public = public.route("/metrics", get(health::metrics));
    }

    Router::new()
        .merge(agent_api)
        .merge(public)
        .fallback(fallback)
        .layer(DefaultBodyLimit::max(state.settings.max_body_bytes))
        .layer(axum::middleware::from_fn_with_state(state.clone(), observe))
        .with_state(state)
}

/// Router for a dedicated metrics listener (`PERSISTORA_METRICS_BIND`): `/metrics` plus
/// liveness/readiness, nothing else.
pub fn metrics_router(state: AppState) -> Router {
    Router::new()
        .route("/metrics", get(health::metrics))
        .route("/health", get(health::health))
        .route("/ready", get(health::ready))
        .fallback(fallback)
        .with_state(state)
}

async fn fallback() -> crate::error::ApiError {
    crate::error::ApiError::not_found()
}
