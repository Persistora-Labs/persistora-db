use crate::routes::{
    admin, agents, branches, events, health, insights, intelligence, lifecycle, memories, query,
    snapshots,
};
use persistora_core::api::*;
use persistora_core::ranking::{Fusion, RankWeights, ScoreBreakdown};
use persistora_core::segmentation::{SegmentationConfig, SegmentationStrategy};
use persistora_core::{
    Agent, ChangeKind, Fact, Memory, MemoryRelation, MemoryType, MemoryVersion, RelationType, Role,
    Visibility,
};
use utoipa::openapi::security::{HttpAuthScheme, HttpBuilder, SecurityScheme};
use utoipa::{Modify, OpenApi};

struct SecurityAddon;

impl Modify for SecurityAddon {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let components = openapi.components.get_or_insert_with(Default::default);
        components.add_security_scheme(
            "api_key",
            SecurityScheme::Http(
                HttpBuilder::new()
                    .scheme(HttpAuthScheme::Bearer)
                    .bearer_format("cvx_<64 hex>")
                    .description(Some(
                        "Agent API key. Tenant and agent identity are derived from it.",
                    ))
                    .build(),
            ),
        );
        components.add_security_scheme(
            "admin_token",
            SecurityScheme::Http(
                HttpBuilder::new()
                    .scheme(HttpAuthScheme::Bearer)
                    .description(Some("Operator token (PERSISTORA_ADMIN_TOKEN)."))
                    .build(),
            ),
        );
    }
}

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Persistora DB API",
        description = "AI-native agent memory database. All `/v1` memory and agent endpoints \
                       require an agent API key; tenant and agent identity are derived from it.",
        license(name = "Apache-2.0", identifier = "Apache-2.0")
    ),
    paths(
        health::health, health::ready, health::metrics,
        admin::create_tenant,
        agents::create_agent, agents::whoami, agents::list_agents, agents::get_agent,
        agents::update_agent, agents::list_keys, agents::rotate_key, agents::revoke_key,
        agents::create_identity, agents::list_identities, agents::revoke_identity,
        memories::create_memory, memories::create_memories_batch, memories::get_memory, memories::update_memory,
        memories::delete_memory, memories::search_memories, memories::list_versions,
        memories::list_segments,
        intelligence::detect_conflicts, intelligence::consolidation, intelligence::supersede, intelligence::create_relation,
        intelligence::relationships, intelligence::compile_context,
        insights::list_memories, insights::stats, insights::list_audit,
        query::run_query,
        events::list_events, events::stream_events,
        lifecycle::list_policies, lifecycle::create_policy, lifecycle::update_policy,
        lifecycle::delete_policy, lifecycle::preview, lifecycle::apply,
        snapshots::create_snapshot, snapshots::list_snapshots, snapshots::get_snapshot,
        snapshots::delete_snapshot, snapshots::list_snapshot_memories,
        snapshots::get_snapshot_memory, snapshots::search_snapshot, snapshots::snapshot_context,
        snapshots::snapshot_diff,
        branches::create_branch, branches::list_branches, branches::get_branch,
        branches::delete_branch, branches::list_branch_changes, branches::write_branch_change,
        branches::revert_branch_change, branches::list_branch_memories, branches::search_branch,
        branches::branch_context, branches::compare_branch, branches::merge_branch,
    ),
    components(schemas(
        Agent, Role, Memory, MemoryType, MemoryVersion, ChangeKind, Visibility,
        CreateTenantRequest, CreateTenantResponse, CreateAgentRequest, CreateAgentResponse,
        CreateMemoryRequest, CreateMemoryResponse, WriteStatus, BatchCreateMemoriesRequest,
        BatchCreateMemoriesResponse, BatchItemResult, BatchItemError, UpdateMemoryRequest,
        DeleteMemoryResponse, ListVersionsResponse, SearchRequest, SearchFilters, SearchHit,
        SearchResponse, Fusion, RankWeights, ScoreBreakdown, ErrorBody, ErrorDetail,
        HealthResponse, UpdateAgentRequest, ListAgentsResponse, ApiKeyInfo,
        CreateAgentIdentityRequest, AgentIdentity, ListAgentIdentitiesResponse,
        ListApiKeysResponse, RotateApiKeyRequest, RotateApiKeyResponse,
        Fact, RelationType, MemoryRelation, ProposedMemory, DetectConflictsRequest,
        DetectConflictsResponse, ConsolidationRequest, ConsolidationResponse, ConsolidationGroup,
        ConsolidationProposal, ConflictAssessment, ConflictType, Resolution,
        SupersedeRequest, SupersedeResponse, SupersedeStatus, CreateRelationRequest,
        CreateRelationResponse, RelationshipsResponse, GraphNode, CompileContextRequest,
        CompileContextResponse, ContextItem, OmittedItem, OmissionReason, ContextConflict,
        ListMemoriesResponse, StatsResponse, ReadScope, MemoryStats, MemoryTypeCounts,
        RelationCounts, AgentCounts, AuditCounts, AuditOutcome, AuditRecord, ListAuditResponse,
        VectorStrategy, VectorPath, RetrievalReason, RetrievalDiagnostics,
        ContextFormat, TokenEstimator, ContextMessage, Granularity, SegmentMatch,
        MemorySegment, ListSegmentsResponse, ContextExcerpt, SegmentationConfig,
        SegmentationStrategy, QueryRequest, QueryResponse, QueryColumn,
        persistora_core::query::ColType, persistora_core::query::Table,
        MemoryEvent, ListEventsResponse,
        LifecycleAction, LifecycleMatch, CreateLifecyclePolicyRequest,
        UpdateLifecyclePolicyRequest, LifecyclePolicy, ListLifecyclePoliciesResponse,
        LifecyclePreviewRequest, LifecycleChange, LifecycleRecommendation,
        LifecyclePreviewResponse, LifecycleApplyItem, LifecycleApplyRequest,
        LifecycleApplyResult, LifecycleApplyResponse,
        SnapshotFilters, CreateSnapshotRequest, Snapshot, ListSnapshotsResponse,
        SnapshotItemStatus, SnapshotMemory, ListSnapshotMemoriesResponse, SnapshotDiffKind,
        SnapshotDiffEntry, SnapshotDiffResponse,
        CreateBranchRequest, BranchChangeCounts, Branch, ListBranchesResponse,
        BranchChangeKind, BranchOverride, BranchChangeRequest, BranchApplied, BranchChange,
        ListBranchChangesResponse, BranchMemoryOrigin, BranchMemory, ListBranchMemoriesResponse,
        MergeAction, MergeState, FieldMergeStatus, FieldComparison, BranchComparisonEntry,
        BranchCompareResponse, MergeItem, MergeBranchRequest, MergeApplied, MergeBranchResponse,
    )),
    modifiers(&SecurityAddon),
    tags(
        (name = "memories", description = "Agent memory CRUD, search and history"),
        (name = "intelligence", description = "Conflict detection, supersession, relationships and context compilation"),
        (name = "agents", description = "Agent identities, permissions, budgets and API keys"),
        (name = "events", description = "Change feed: committed, content-free memory and relationship events (pages and Server-Sent Events)"),
        (name = "lifecycle", description = "Lifecycle policies, read-only preview and explicit, audited apply (dry run by default)"),
        (name = "snapshots", description = "Experimental: durable snapshots of memory (references to immutable versions), authorized per item at read time"),
        (name = "branches", description = "Experimental: writable copy-on-write branches of a snapshot, three-way comparison and explicit, token-checked merge"),
        (name = "admin", description = "Operator endpoints"),
        (name = "operations", description = "Health, readiness and metrics"),
        (name = "query", description = "Read-only SQL subset over authorized virtual tables"),
    )
)]
pub struct ApiDoc;

pub fn spec() -> utoipa::openapi::OpenApi {
    ApiDoc::openapi()
}

#[cfg(test)]
mod tests {
    /// Generated clients key operations by id: a duplicate silently merges two
    /// endpoints' types (it broke the TypeScript SDK once).
    #[test]
    fn operation_ids_are_unique() {
        let spec = serde_json::to_value(super::spec()).unwrap();
        let mut seen = std::collections::BTreeSet::new();
        for (path, item) in spec["paths"].as_object().unwrap() {
            for (method, op) in item.as_object().unwrap() {
                if let Some(id) = op.get("operationId").and_then(|v| v.as_str()) {
                    assert!(
                        seen.insert(id.to_owned()),
                        "duplicate operationId {id} at {method} {path}"
                    );
                }
            }
        }
        assert!(seen.contains("list_branch_memories"));
    }
}
