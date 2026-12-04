// Friendly names for the wire types generated from docs/api/openapi.json.
import type { components } from "./generated/openapi.js";

type S = components["schemas"];

export type Agent = S["Agent"];
export type ApiKeyInfo = S["ApiKeyInfo"];
export type AgentIdentity = S["AgentIdentity"];
export type CreateAgentIdentityRequest = S["CreateAgentIdentityRequest"];
export type ListAgentIdentitiesResponse = S["ListAgentIdentitiesResponse"];
export type Role = S["Role"];
export type CreateTenantRequest = S["CreateTenantRequest"];
export type CreateTenantResponse = S["CreateTenantResponse"];
export type CreateAgentRequest = S["CreateAgentRequest"];
export type CreateAgentResponse = S["CreateAgentResponse"];
export type UpdateAgentRequest = S["UpdateAgentRequest"];
export type ListAgentsResponse = S["ListAgentsResponse"];
export type ListApiKeysResponse = S["ListApiKeysResponse"];
export type RotateApiKeyRequest = S["RotateApiKeyRequest"];
export type RotateApiKeyResponse = S["RotateApiKeyResponse"];

export type Memory = S["Memory"];
export type MemoryType = S["MemoryType"];
export type Visibility = S["Visibility"];
export type Fact = S["Fact"];
export type MemoryVersion = S["MemoryVersion"];
export type ChangeKind = S["ChangeKind"];
export type CreateMemoryRequest = S["CreateMemoryRequest"];
export type CreateMemoryResponse = S["CreateMemoryResponse"];
export type BatchCreateMemoriesRequest = S["BatchCreateMemoriesRequest"];
export type BatchCreateMemoriesResponse = S["BatchCreateMemoriesResponse"];
export type BatchItemResult = S["BatchItemResult"];
export type BatchItemError = S["BatchItemError"];
export type WriteStatus = S["WriteStatus"];
export type UpdateMemoryRequest = S["UpdateMemoryRequest"];
export type DeleteMemoryResponse = S["DeleteMemoryResponse"];
export type ListVersionsResponse = S["ListVersionsResponse"];
export type SegmentationConfig = S["SegmentationConfig"];
export type SegmentationStrategy = S["SegmentationStrategy"];
export type MemorySegment = S["MemorySegment"];
export type ListSegmentsResponse = S["ListSegmentsResponse"];
export type SegmentMatch = S["SegmentMatch"];
export type Granularity = S["Granularity"];
export type ContextExcerpt = S["ContextExcerpt"];

export type SearchRequest = S["SearchRequest"];
export type SearchFilters = S["SearchFilters"];
export type SearchResponse = S["SearchResponse"];
export type RetrievalDiagnostics = S["RetrievalDiagnostics"];
export type VectorStrategy = S["VectorStrategy"];
export type KeywordRanking = S["KeywordRanking"];
export type VectorPath = S["VectorPath"];
export type RetrievalReason = S["RetrievalReason"];
export type ContextFormat = S["ContextFormat"];
export type ContextSelection = S["ContextSelection"];
export type TokenEstimator = S["TokenEstimator"];
export type ContextMessage = S["ContextMessage"];
export type SearchHit = S["SearchHit"];
export type ScoreBreakdown = S["ScoreBreakdown"];

export type DetectConflictsRequest = S["DetectConflictsRequest"];
export type DetectConflictsResponse = S["DetectConflictsResponse"];
export type ConsolidationRequest = S["ConsolidationRequest"];
export type ConsolidationResponse = S["ConsolidationResponse"];
export type ConsolidationGroup = S["ConsolidationGroup"];
export type ConsolidationProposal = S["ConsolidationProposal"];
export type ConflictAssessment = S["ConflictAssessment"];
export type ConflictType = S["ConflictType"];
export type Resolution = S["Resolution"];
export type ProposedMemory = S["ProposedMemory"];
export type SupersedeRequest = S["SupersedeRequest"];
export type SupersedeResponse = S["SupersedeResponse"];
export type MemoryRelation = S["MemoryRelation"];
export type RelationType = S["RelationType"];
export type CreateRelationRequest = S["CreateRelationRequest"];
export type CreateRelationResponse = S["CreateRelationResponse"];
export type RelationshipsResponse = S["RelationshipsResponse"];
export type GraphNode = S["GraphNode"];

export type CompileContextRequest = S["CompileContextRequest"];
export type CompileContextResponse = S["CompileContextResponse"];
export type ContextItem = S["ContextItem"];
export type OmittedItem = S["OmittedItem"];
export type ContextConflict = S["ContextConflict"];

export type ListMemoriesResponse = S["ListMemoriesResponse"];
export type StatsResponse = S["StatsResponse"];
export type ReadScope = S["ReadScope"];
export type MemoryStats = S["MemoryStats"];
export type MemoryTypeCounts = S["MemoryTypeCounts"];
export type RelationCounts = S["RelationCounts"];
export type AgentCounts = S["AgentCounts"];
export type AuditCounts = S["AuditCounts"];
export type AuditOutcome = S["AuditOutcome"];
export type AuditRecord = S["AuditRecord"];
export type ListAuditResponse = S["ListAuditResponse"];
export type MemoryEvent = S["MemoryEvent"];
export type ListEventsResponse = S["ListEventsResponse"];

export type QueryRequest = S["QueryRequest"];
export type QueryResponse = S["QueryResponse"];
export type QueryColumn = S["QueryColumn"];
export type QueryColumnType = S["ColType"];
export type QueryTable = S["Table"];

export type LifecycleAction = S["LifecycleAction"];
export type LifecycleMatch = S["LifecycleMatch"];
export type CreateLifecyclePolicyRequest = S["CreateLifecyclePolicyRequest"];
export type UpdateLifecyclePolicyRequest = S["UpdateLifecyclePolicyRequest"];
export type LifecyclePolicy = S["LifecyclePolicy"];
export type ListLifecyclePoliciesResponse = S["ListLifecyclePoliciesResponse"];
export type LifecyclePreviewRequest = S["LifecyclePreviewRequest"];
export type LifecycleChange = S["LifecycleChange"];
export type LifecycleRecommendation = S["LifecycleRecommendation"];
export type LifecyclePreviewResponse = S["LifecyclePreviewResponse"];
export type LifecycleApplyItem = S["LifecycleApplyItem"];
export type LifecycleApplyRequest = S["LifecycleApplyRequest"];
export type LifecycleApplyResult = S["LifecycleApplyResult"];
export type LifecycleApplyResponse = S["LifecycleApplyResponse"];

// Snapshots (experimental, ADR 0015).
export type SnapshotFilters = S["SnapshotFilters"];
export type CreateSnapshotRequest = S["CreateSnapshotRequest"];
export type Snapshot = S["Snapshot"];
export type ListSnapshotsResponse = S["ListSnapshotsResponse"];
export type SnapshotItemStatus = S["SnapshotItemStatus"];
export type SnapshotMemory = S["SnapshotMemory"];
export type ListSnapshotMemoriesResponse = S["ListSnapshotMemoriesResponse"];
export type SnapshotDiffKind = S["SnapshotDiffKind"];
export type SnapshotDiffEntry = S["SnapshotDiffEntry"];
export type SnapshotDiffResponse = S["SnapshotDiffResponse"];

// Writable branches (experimental, ADR 0015 §5, docs/BRANCHES.md).
export type CreateBranchRequest = S["CreateBranchRequest"];
export type BranchChangeCounts = S["BranchChangeCounts"];
export type Branch = S["Branch"];
export type ListBranchesResponse = S["ListBranchesResponse"];
export type BranchChangeKind = S["BranchChangeKind"];
export type BranchOverride = S["BranchOverride"];
export type BranchChangeRequest = S["BranchChangeRequest"];
export type BranchApplied = S["BranchApplied"];
export type BranchChange = S["BranchChange"];
export type ListBranchChangesResponse = S["ListBranchChangesResponse"];
export type BranchMemoryOrigin = S["BranchMemoryOrigin"];
export type BranchMemory = S["BranchMemory"];
export type ListBranchMemoriesResponse = S["ListBranchMemoriesResponse"];
export type MergeAction = S["MergeAction"];
export type MergeState = S["MergeState"];
export type FieldMergeStatus = S["FieldMergeStatus"];
export type FieldComparison = S["FieldComparison"];
export type BranchComparisonEntry = S["BranchComparisonEntry"];
export type BranchCompareResponse = S["BranchCompareResponse"];
export type MergeItem = S["MergeItem"];
export type MergeBranchRequest = S["MergeBranchRequest"];
export type MergeApplied = S["MergeApplied"];
export type MergeBranchResponse = S["MergeBranchResponse"];

export type ErrorBody = S["ErrorBody"];
export type HealthResponse = S["HealthResponse"];

export type { components, paths, operations } from "./generated/openapi.js";
