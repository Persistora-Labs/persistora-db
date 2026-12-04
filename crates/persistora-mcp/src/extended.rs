//! MCP tools for capabilities added after v0.3: batch ingestion, segments, the read-only
//! SQL subset, the change feed, consolidation proposals, lifecycle policies (preview and
//! a dry-run-by-default apply), memory snapshots and writable branches (merge only when
//! the operator allows it).
//!
//! Every tool calls the public `/v1` API with the agent's own key, so the server applies
//! that agent's permissions, limits and audit identity. Content-bearing results are
//! wrapped as untrusted data.

use crate::{StoreArgs, Tool, client_err, wrap_untrusted};
use persistora_client::Client;
use persistora_core::api::{
    BatchCreateMemoriesRequest, BranchChangeKind, BranchChangeRequest, BranchOverride,
    CompileContextRequest, ConsolidationRequest, CreateBranchRequest, CreateSnapshotRequest,
    LifecycleApplyItem, LifecycleApplyRequest, LifecyclePreviewRequest, ListEventsParams,
    MergeBranchRequest, MergeItem, SearchFilters, SearchRequest, SnapshotDiffParams,
    SnapshotFilters,
};
use persistora_core::{Fact, MemoryType, Visibility};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

/// Most memories in one `memory_store_batch` call (the server may allow more).
pub const MAX_MCP_BATCH: usize = 100;

/// What the operator allows beyond the default (read and non-destructive write) tools.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Permissions {
    /// Expose `memory_delete` (soft delete). `PERSISTORA_MCP_ALLOW_DELETE`.
    pub allow_delete: bool,
    /// Let `lifecycle_apply` run with `dry_run: false`.
    /// `PERSISTORA_MCP_ALLOW_LIFECYCLE_APPLY`.
    pub allow_lifecycle_apply: bool,
    /// Let `branch_merge` write approved branch changes into authoritative memory.
    /// `PERSISTORA_MCP_ALLOW_BRANCH_MERGE`.
    pub allow_branch_merge: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BatchArgs {
    pub memories: Vec<StoreArgs>,
    /// Default true: all or nothing.
    #[serde(default)]
    pub atomic: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueryArgs {
    pub sql: String,
    #[serde(default)]
    pub params: Option<Vec<Value>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventsArgs {
    #[serde(default)]
    pub after: Option<String>,
    #[serde(default)]
    pub limit: Option<u32>,
    #[serde(default)]
    pub memory_id: Option<Uuid>,
    #[serde(default)]
    pub types: Option<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConsolidationArgs {
    #[serde(default)]
    pub entity: Option<String>,
    #[serde(default)]
    pub attribute: Option<String>,
    #[serde(default)]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LifecyclePreviewArgs {
    #[serde(default)]
    pub policy_ids: Option<Vec<Uuid>>,
    #[serde(default)]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LifecycleApplyArgs {
    pub items: Vec<LifecycleApplyItem>,
    /// Default true. `false` applies, and only when the operator allowed it.
    #[serde(default)]
    pub dry_run: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotCreateArgs {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    /// Let every agent of the tenant open it (items stay filtered by their own rights).
    #[serde(default)]
    pub shared: Option<bool>,
    #[serde(default)]
    pub memory_types: Option<Vec<MemoryType>>,
    #[serde(default)]
    pub entity: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotIdArgs {
    pub id: Uuid,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotSearchArgs {
    pub id: Uuid,
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default)]
    pub limit: Option<u32>,
    #[serde(default)]
    pub memory_types: Option<Vec<MemoryType>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotContextArgs {
    pub id: Uuid,
    pub max_tokens: u32,
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default)]
    pub entity: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotDiffArgs {
    pub id: Uuid,
    #[serde(default)]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BranchCreateArgs {
    pub snapshot_id: Uuid,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BranchAddArgs {
    pub id: Uuid,
    pub memory_type: MemoryType,
    pub content: String,
    #[serde(default)]
    pub metadata: Option<Value>,
    #[serde(default)]
    pub importance: Option<f32>,
    #[serde(default)]
    pub confidence: Option<f32>,
    #[serde(default)]
    pub shared: Option<bool>,
    #[serde(default)]
    pub fact: Option<Fact>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BranchOverrideArgs {
    pub id: Uuid,
    pub memory_id: Uuid,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub metadata: Option<Value>,
    #[serde(default)]
    pub importance: Option<f32>,
    #[serde(default)]
    pub confidence: Option<f32>,
    #[serde(default)]
    pub fact: Option<Fact>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BranchMemoryArgs {
    pub id: Uuid,
    pub memory_id: Uuid,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BranchRevertArgs {
    pub id: Uuid,
    pub change_id: Uuid,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BranchMergeArgs {
    pub id: Uuid,
    pub items: Vec<MergeItem>,
    #[serde(default)]
    pub change_reason: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct NoArgs {}

/// The tools defined here, as listed by `tools/list`.
pub(crate) fn definitions(types: &Value, store_item: &Value, perms: Permissions) -> Vec<Value> {
    let uuid = json!({"type": "string", "format": "uuid"});
    let merge_note = if perms.allow_branch_merge {
        "Writes the approved changes into authoritative memory in one transaction (all or \
         nothing; versioned and audited)."
    } else {
        "This server does not allow merges (the operator has not set \
         PERSISTORA_MCP_ALLOW_BRANCH_MERGE); use branch_compare and ask a person to merge."
    };
    let fact = json!({
        "type": "object",
        "properties": {
            "entity": {"type": "string"},
            "attribute": {"type": "string"},
            "value": {"type": "string"}
        },
        "required": ["entity", "attribute", "value"],
        "additionalProperties": false
    });
    let unit = json!({"type": "number", "minimum": 0, "maximum": 1});
    let apply_note = if perms.allow_lifecycle_apply {
        "Pass dry_run: false to apply (each item is re-checked under the row lock; the \
         change is versioned and audited)."
    } else {
        "This server only allows dry runs (the operator has not set \
         PERSISTORA_MCP_ALLOW_LIFECYCLE_APPLY)."
    };
    vec![
        json!({
            "name": "memory_store_batch",
            "title": "Store memories (batch)",
            "description": format!("Store up to {MAX_MCP_BATCH} memories in one transaction. \
                atomic (default true): all or nothing; false: per-item results. Each item takes \
                the memory_store fields."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "memories": {"type": "array", "items": store_item, "minItems": 1, "maxItems": MAX_MCP_BATCH},
                    "atomic": {"type": "boolean"}
                },
                "required": ["memories"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "memory_segments",
            "title": "Memory segments",
            "description": "The retrievable segments (character spans) of a memory stored with segmentation.",
            "inputSchema": {
                "type": "object",
                "properties": {"id": uuid},
                "required": ["id"],
                "additionalProperties": false
            },
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "memory_query",
            "title": "Query memories with SQL",
            "description": "Read-only SQL subset: ONE SELECT over the virtual tables memories, \
                memory_versions, relationships and segments (WHERE, ORDER BY, LIMIT, aggregates). \
                Bind values as $1..$n in params. Results contain only what this agent may read. \
                Persistora parses and rewrites the SQL; it is never sent to the database as \
                written. Not PostgreSQL wire-compatible.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "sql": {"type": "string", "description": "e.g. SELECT content, version FROM memories WHERE entity = $1 ORDER BY created_at DESC LIMIT 5"},
                    "params": {"type": "array", "items": {"type": ["string", "number", "boolean", "null"]}}
                },
                "required": ["sql"],
                "additionalProperties": false
            },
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "memory_events",
            "title": "Poll memory changes",
            "description": "One page of the change feed: committed, content-free events (memory \
                created, updated, deleted, expired or purged; relationship created) that this \
                agent may read, in commit-safe order. Start with after=\"now\", then pass \
                next_cursor as after. Delivery is at least once: deduplicate on event id.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "after": {"type": "string", "description": "A cursor, or \"now\"."},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 1000},
                    "memory_id": uuid,
                    "types": {"type": "array", "items": {"type": "string"}}
                },
                "additionalProperties": false
            },
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "memory_consolidation",
            "title": "Consolidation proposals",
            "description": "Read-only proposals: readable memories stating the same fact with \
                overlapping validity, grouped around a canonical memory. Nothing is merged. Apply \
                a proposal yourself (for example with memory_supersede) if appropriate.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "entity": {"type": "string"},
                    "attribute": {"type": "string"},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 200}
                },
                "additionalProperties": false
            },
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "lifecycle_policies",
            "title": "Lifecycle policies",
            "description": "The tenant's lifecycle policies: criteria plus one action (expire, \
                delete or lower_importance). Policies never act by themselves.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "lifecycle_preview",
            "title": "Preview lifecycle actions",
            "description": "Read-only, deterministic recommendations with one reason per matching \
                criterion, and can_apply. Changes nothing.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "policy_ids": {"type": "array", "items": uuid},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 500}
                },
                "additionalProperties": false
            },
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "lifecycle_apply",
            "title": "Apply lifecycle recommendations",
            "description": format!("Re-check recommendations from lifecycle_preview (policy_id, \
                memory_id, expected_version = memory_version). A DRY RUN unless dry_run is false. \
                {apply_note}"),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "items": {
                        "type": "array", "minItems": 1, "maxItems": 100,
                        "items": {
                            "type": "object",
                            "properties": {
                                "policy_id": uuid, "memory_id": uuid,
                                "expected_version": {"type": "integer", "minimum": 1}
                            },
                            "required": ["policy_id", "memory_id", "expected_version"],
                            "additionalProperties": false
                        }
                    },
                    "dry_run": {"type": "boolean", "default": true}
                },
                "required": ["items"],
                "additionalProperties": false
            },
            "annotations": {"destructiveHint": perms.allow_lifecycle_apply}
        }),
        json!({
            "name": "snapshot_create",
            "title": "Create memory snapshot",
            "description": "Capture the memories this agent can read now as a durable, named \
                snapshot of their current versions, optionally limited to some types or one \
                fact entity. Experimental. Never changes memory.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": {"type": "string", "description": "1-128 of [A-Za-z0-9_.-], unique per agent."},
                    "description": {"type": "string"},
                    "shared": {"type": "boolean", "description": "Let the tenant open it (items stay filtered by each reader's rights)."},
                    "memory_types": {"type": "array", "items": types},
                    "entity": {"type": "string"}
                },
                "required": ["name"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "snapshot_list",
            "title": "List snapshots",
            "description": "Snapshots this agent may open, newest first. Experimental.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "snapshot_get",
            "title": "Inspect snapshot",
            "description": "A snapshot's metadata, and how many of its memories this agent may read now.",
            "inputSchema": {
                "type": "object",
                "properties": {"id": uuid},
                "required": ["id"],
                "additionalProperties": false
            },
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "snapshot_search",
            "title": "Search a snapshot",
            "description": "Search memories as a snapshot captured them, limited to those this \
                agent may read now. Use it to answer \"what did we know then?\".",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": uuid,
                    "query": {"type": "string"},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 100},
                    "memory_types": {"type": "array", "items": types}
                },
                "required": ["id"],
                "additionalProperties": false
            },
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "snapshot_context",
            "title": "Compile snapshot context",
            "description": "Context compiled from a snapshot, valid at its capture time, within \
                about max_tokens.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": uuid,
                    "max_tokens": {"type": "integer", "minimum": 16},
                    "query": {"type": "string"},
                    "entity": {"type": "string"}
                },
                "required": ["id", "max_tokens"],
                "additionalProperties": false
            },
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "snapshot_diff",
            "title": "Compare snapshot with now",
            "description": "Content-free differences between a snapshot and current memory: \
                removed, changed and added memory ids with their versions.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": uuid,
                    "limit": {"type": "integer", "minimum": 1, "maximum": 1000}
                },
                "required": ["id"],
                "additionalProperties": false
            },
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "branch_create",
            "title": "Branch a snapshot",
            "description": "Create a private, writable branch of a snapshot: a copy-on-write \
                workspace to try changes without touching authoritative memory. Experimental.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "snapshot_id": uuid,
                    "name": {"type": "string", "description": "1-128 of [A-Za-z0-9_.-], unique per agent."},
                    "description": {"type": "string"}
                },
                "required": ["snapshot_id", "name"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "branch_list",
            "title": "List branches",
            "description": "This agent's branches, newest first, with change counts.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "branch_changes",
            "title": "Branch changes",
            "description": "The changes made in a branch (add, override, hide) and whether each \
                was merged.",
            "inputSchema": {
                "type": "object",
                "properties": {"id": uuid},
                "required": ["id"],
                "additionalProperties": false
            },
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "branch_add",
            "title": "Add memory in a branch",
            "description": "Add a memory that exists only in the branch until merged.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": uuid,
                    "memory_type": types,
                    "content": {"type": "string"},
                    "metadata": {"type": "object"},
                    "importance": unit,
                    "confidence": unit,
                    "shared": {"type": "boolean"},
                    "fact": fact
                },
                "required": ["id", "memory_type", "content"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "branch_override",
            "title": "Override memory in a branch",
            "description": "Change fields of a captured memory inside the branch only. Writing \
                again replaces the earlier override.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": uuid,
                    "memory_id": uuid,
                    "content": {"type": "string"},
                    "metadata": {"type": "object"},
                    "importance": unit,
                    "confidence": unit,
                    "fact": fact
                },
                "required": ["id", "memory_id"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "branch_hide",
            "title": "Hide memory in a branch",
            "description": "Hide a captured memory inside the branch only (a merge would delete it).",
            "inputSchema": {
                "type": "object",
                "properties": {"id": uuid, "memory_id": uuid},
                "required": ["id", "memory_id"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "branch_revert",
            "title": "Revert a branch change",
            "description": "Drop one unmerged change from the branch.",
            "inputSchema": {
                "type": "object",
                "properties": {"id": uuid, "change_id": uuid},
                "required": ["id", "change_id"],
                "additionalProperties": false
            }
        }),
        json!({
            "name": "branch_search",
            "title": "Search a branch",
            "description": "Search the branch view (captured memories with the branch's changes \
                applied), limited to what this agent may read now.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": uuid,
                    "query": {"type": "string"},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 100},
                    "memory_types": {"type": "array", "items": types}
                },
                "required": ["id"],
                "additionalProperties": false
            },
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "branch_context",
            "title": "Compile branch context",
            "description": "Context compiled from the branch view within about max_tokens.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": uuid,
                    "max_tokens": {"type": "integer", "minimum": 16},
                    "query": {"type": "string"},
                    "entity": {"type": "string"}
                },
                "required": ["id", "max_tokens"],
                "additionalProperties": false
            },
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "branch_compare",
            "title": "Compare branch with memory",
            "description": "Three-way comparison of every change: snapshot base, branch and \
                current memory, per field, with a state (ready, rebasable, conflict, stale, \
                unavailable, applied) and a merge token for approvable changes. Changes nothing.",
            "inputSchema": {
                "type": "object",
                "properties": {"id": uuid},
                "required": ["id"],
                "additionalProperties": false
            },
            "annotations": {"readOnlyHint": true}
        }),
        json!({
            "name": "branch_merge",
            "title": "Merge approved branch changes",
            "description": format!("Merge the changes approved from branch_compare, each with \
                its token; if memory moved since, nothing is written and you must compare \
                again. {merge_note}"),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": uuid,
                    "items": {
                        "type": "array", "minItems": 1, "maxItems": 100,
                        "items": {
                            "type": "object",
                            "properties": {"change_id": uuid, "token": {"type": "string"}},
                            "required": ["change_id", "token"],
                            "additionalProperties": false
                        }
                    },
                    "change_reason": {"type": "string"}
                },
                "required": ["id", "items"],
                "additionalProperties": false
            },
            "annotations": {"destructiveHint": true}
        }),
    ]
}

fn p<T: serde::de::DeserializeOwned>(v: Value) -> Result<T, String> {
    serde_json::from_value(v).map_err(|e| format!("invalid arguments: {e}"))
}

/// Parses a tool defined here; `None` if `name` is not one of them.
pub(crate) fn parse(name: &str, args: Value, perms: Permissions) -> Option<Result<Tool, String>> {
    let parsed = || -> Result<Tool, String> {
        Ok(match name {
            "memory_store_batch" => {
                let a: BatchArgs = p(args)?;
                if a.memories.is_empty() || a.memories.len() > MAX_MCP_BATCH {
                    return Err(format!(
                        "invalid arguments: memories must contain 1..={MAX_MCP_BATCH} items"
                    ));
                }
                Tool::StoreBatch(a)
            }
            "memory_segments" => Tool::Segments(p(args)?),
            "memory_query" => Tool::Query(p(args)?),
            "memory_events" => Tool::Events(p(args)?),
            "memory_consolidation" => Tool::Consolidation(p(args)?),
            "lifecycle_policies" => {
                let _: NoArgs = p(args)?;
                Tool::LifecyclePolicies
            }
            "lifecycle_preview" => Tool::LifecyclePreview(p(args)?),
            "lifecycle_apply" => {
                let a: LifecycleApplyArgs = p(args)?;
                if a.dry_run == Some(false) && !perms.allow_lifecycle_apply {
                    return Err(
                        "invalid arguments: this server allows lifecycle_apply only as \
                                a dry run (operator setting PERSISTORA_MCP_ALLOW_LIFECYCLE_APPLY)"
                            .into(),
                    );
                }
                Tool::LifecycleApply(a)
            }
            "snapshot_create" => Tool::SnapshotCreate(p(args)?),
            "snapshot_list" => {
                let _: NoArgs = p(args)?;
                Tool::SnapshotList
            }
            "snapshot_get" => Tool::SnapshotGet(p(args)?),
            "snapshot_search" => Tool::SnapshotSearch(p(args)?),
            "snapshot_context" => Tool::SnapshotContext(p(args)?),
            "snapshot_diff" => Tool::SnapshotDiff(p(args)?),
            "branch_create" => Tool::BranchCreate(p(args)?),
            "branch_list" => {
                let _: NoArgs = p(args)?;
                Tool::BranchList
            }
            "branch_changes" => Tool::BranchChanges(p(args)?),
            "branch_add" => Tool::BranchAdd(p(args)?),
            "branch_override" => Tool::BranchOverride(p(args)?),
            "branch_hide" => Tool::BranchHide(p(args)?),
            "branch_revert" => Tool::BranchRevert(p(args)?),
            "branch_search" => Tool::BranchSearch(p(args)?),
            "branch_context" => Tool::BranchContext(p(args)?),
            "branch_compare" => Tool::BranchCompare(p(args)?),
            "branch_merge" => {
                let a: BranchMergeArgs = p(args)?;
                if !perms.allow_branch_merge {
                    return Err(
                        "invalid arguments: this server does not allow branch_merge \
                                (operator setting PERSISTORA_MCP_ALLOW_BRANCH_MERGE)"
                            .into(),
                    );
                }
                Tool::BranchMerge(a)
            }
            _ => unreachable!("checked by KNOWN"),
        })
    };
    KNOWN.contains(&name).then(parsed)
}

const KNOWN: &[&str] = &[
    "memory_store_batch",
    "memory_segments",
    "memory_query",
    "memory_events",
    "memory_consolidation",
    "lifecycle_policies",
    "lifecycle_preview",
    "lifecycle_apply",
    "snapshot_create",
    "snapshot_list",
    "snapshot_get",
    "snapshot_search",
    "snapshot_context",
    "snapshot_diff",
    "branch_create",
    "branch_list",
    "branch_changes",
    "branch_add",
    "branch_override",
    "branch_hide",
    "branch_revert",
    "branch_search",
    "branch_context",
    "branch_compare",
    "branch_merge",
];

fn to_json<T: serde::Serialize>(v: T) -> Result<Value, String> {
    serde_json::to_value(v).map_err(|e| e.to_string())
}

fn search_request(
    query: Option<String>,
    limit: Option<u32>,
    types: Option<Vec<MemoryType>>,
) -> SearchRequest {
    SearchRequest {
        query,
        limit,
        filters: types.map(|t| SearchFilters {
            memory_types: Some(t),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn compact_hits(r: persistora_core::api::SearchResponse) -> Vec<Value> {
    r.results
        .into_iter()
        .map(|h| {
            json!({
                "id": h.memory.id,
                "version": h.memory.version,
                "memory_type": h.memory.memory_type,
                "content": h.memory.content,
                "fact": h.memory.fact,
                "score": h.score,
                "valid_from": h.memory.valid_from,
                "valid_to": h.memory.valid_to,
            })
        })
        .collect()
}

fn compact_context(r: persistora_core::api::CompileContextResponse) -> Value {
    json!({
        "context": r.context,
        "memory_ids": r.items.iter().map(|i| i.memory_id).collect::<Vec<_>>(),
        "omitted": r.omitted,
        "conflicts": r.conflicts,
        "estimated_tokens": r.estimated_tokens,
        "tokens_are_approximate": r.tokens_are_approximate,
        "valid_at": r.valid_at,
    })
}

fn branch_change(memory_id: Option<Uuid>, kind: BranchChangeKind) -> BranchChangeRequest {
    BranchChangeRequest {
        kind,
        memory_id,
        memory: None,
        changes: None,
    }
}

/// Executes a tool defined here.
pub(crate) async fn call(c: &Client, tool: Tool) -> Result<Value, String> {
    Ok(match tool {
        Tool::StoreBatch(a) => to_json(
            c.create_memories_batch(&BatchCreateMemoriesRequest {
                memories: a
                    .memories
                    .into_iter()
                    .map(StoreArgs::into_request)
                    .collect(),
                atomic: a.atomic,
            })
            .await
            .map_err(client_err)?,
        )?,
        Tool::Segments(a) => {
            wrap_untrusted(to_json(c.list_segments(a.id).await.map_err(client_err)?)?)
        }
        Tool::Query(a) => wrap_untrusted(to_json(
            c.query(&a.sql, a.params.unwrap_or_default())
                .await
                .map_err(client_err)?,
        )?),
        Tool::Events(a) => to_json(
            c.list_events(&ListEventsParams {
                after: a.after,
                limit: a.limit,
                memory_id: a.memory_id,
                types: a.types.map(|t| t.join(",")),
            })
            .await
            .map_err(client_err)?,
        )?,
        Tool::Consolidation(a) => wrap_untrusted(to_json(
            c.consolidation(&ConsolidationRequest {
                entity: a.entity,
                attribute: a.attribute,
                limit: a.limit,
            })
            .await
            .map_err(client_err)?,
        )?),
        Tool::LifecyclePolicies => to_json(c.lifecycle_policies().await.map_err(client_err)?)?,
        Tool::LifecyclePreview(a) => to_json(
            c.lifecycle_preview(&LifecyclePreviewRequest {
                policy_ids: a.policy_ids,
                limit: a.limit,
            })
            .await
            .map_err(client_err)?,
        )?,
        Tool::LifecycleApply(a) => to_json(
            c.lifecycle_apply(&LifecycleApplyRequest {
                items: a.items,
                // A dry run unless `false` was passed, which `parse` only lets through
                // when the operator allowed it.
                dry_run: Some(a.dry_run.unwrap_or(true)),
            })
            .await
            .map_err(client_err)?,
        )?,
        Tool::SnapshotCreate(a) => {
            let filters = SnapshotFilters {
                memory_types: a.memory_types,
                entity: a.entity,
                ..Default::default()
            };
            to_json(
                c.create_snapshot(&CreateSnapshotRequest {
                    name: a.name,
                    description: a.description,
                    visibility: a.shared.and_then(|s| s.then_some(Visibility::Tenant)),
                    filters: (filters != SnapshotFilters::default()).then_some(filters),
                })
                .await
                .map_err(client_err)?,
            )?
        }
        Tool::SnapshotList => to_json(c.list_snapshots().await.map_err(client_err)?)?,
        Tool::SnapshotGet(a) => to_json(c.get_snapshot(a.id).await.map_err(client_err)?)?,
        Tool::SnapshotSearch(a) => {
            let r = c
                .search_snapshot(a.id, &search_request(a.query, a.limit, a.memory_types))
                .await
                .map_err(client_err)?;
            wrap_untrusted(json!({"snapshot_id": a.id, "results": compact_hits(r)}))
        }
        Tool::SnapshotContext(a) => {
            let r = c
                .snapshot_context(
                    a.id,
                    &CompileContextRequest {
                        query: a.query,
                        max_tokens: a.max_tokens,
                        entity: a.entity,
                        ..Default::default()
                    },
                )
                .await
                .map_err(client_err)?;
            let mut v = compact_context(r);
            v["snapshot_id"] = json!(a.id);
            wrap_untrusted(v)
        }
        Tool::SnapshotDiff(a) => to_json(
            c.snapshot_diff(a.id, &SnapshotDiffParams { limit: a.limit })
                .await
                .map_err(client_err)?,
        )?,
        Tool::BranchCreate(a) => to_json(
            c.create_branch(&CreateBranchRequest {
                snapshot_id: a.snapshot_id,
                name: a.name,
                description: a.description,
            })
            .await
            .map_err(client_err)?,
        )?,
        Tool::BranchList => to_json(c.list_branches().await.map_err(client_err)?)?,
        Tool::BranchChanges(a) => {
            wrap_untrusted(to_json(c.branch_changes(a.id).await.map_err(client_err)?)?)
        }
        Tool::BranchAdd(a) => {
            let req = BranchChangeRequest {
                memory: Some(persistora_core::api::CreateMemoryRequest {
                    memory_type: a.memory_type,
                    content: a.content,
                    metadata: a.metadata,
                    importance: a.importance,
                    confidence: a.confidence,
                    source: Some("mcp".into()),
                    visibility: a.shared.and_then(|s| s.then_some(Visibility::Tenant)),
                    fact: a.fact,
                    ..Default::default()
                }),
                ..branch_change(None, BranchChangeKind::Add)
            };
            change_summary(
                c.write_branch_change(a.id, &req)
                    .await
                    .map_err(client_err)?,
            )
        }
        Tool::BranchOverride(a) => {
            let req = BranchChangeRequest {
                changes: Some(BranchOverride {
                    content: a.content,
                    metadata: a.metadata,
                    importance: a.importance,
                    confidence: a.confidence,
                    fact: a.fact,
                    ..Default::default()
                }),
                ..branch_change(Some(a.memory_id), BranchChangeKind::Override)
            };
            change_summary(
                c.write_branch_change(a.id, &req)
                    .await
                    .map_err(client_err)?,
            )
        }
        Tool::BranchHide(a) => {
            let req = branch_change(Some(a.memory_id), BranchChangeKind::Hide);
            change_summary(
                c.write_branch_change(a.id, &req)
                    .await
                    .map_err(client_err)?,
            )
        }
        Tool::BranchRevert(a) => {
            c.revert_branch_change(a.id, a.change_id)
                .await
                .map_err(client_err)?;
            json!({"reverted": a.change_id})
        }
        Tool::BranchSearch(a) => {
            let r = c
                .search_branch(a.id, &search_request(a.query, a.limit, a.memory_types))
                .await
                .map_err(client_err)?;
            wrap_untrusted(json!({"branch_id": a.id, "results": compact_hits(r)}))
        }
        Tool::BranchContext(a) => {
            let r = c
                .branch_context(
                    a.id,
                    &CompileContextRequest {
                        query: a.query,
                        max_tokens: a.max_tokens,
                        entity: a.entity,
                        ..Default::default()
                    },
                )
                .await
                .map_err(client_err)?;
            let mut v = compact_context(r);
            v["branch_id"] = json!(a.id);
            wrap_untrusted(v)
        }
        Tool::BranchCompare(a) => {
            wrap_untrusted(to_json(c.compare_branch(a.id).await.map_err(client_err)?)?)
        }
        Tool::BranchMerge(a) => to_json(
            c.merge_branch(
                a.id,
                &MergeBranchRequest {
                    items: a.items,
                    change_reason: a.change_reason,
                },
            )
            .await
            .map_err(client_err)?,
        )?,
        other => return Err(format!("not an extended tool: {other:?}")),
    })
}

/// What a branch write returns to the model: ids and state, not the stored content again.
fn change_summary(ch: persistora_core::api::BranchChange) -> Value {
    json!({
        "change_id": ch.id,
        "kind": ch.kind,
        "memory_id": ch.memory_id,
        "base_version": ch.base_version,
        "revision": ch.revision,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deny() -> Permissions {
        Permissions::default()
    }

    #[test]
    fn every_known_tool_has_a_definition() {
        let defs = definitions(&json!({}), &json!({}), deny());
        let names: Vec<&str> = defs.iter().filter_map(|d| d["name"].as_str()).collect();
        assert_eq!(names, KNOWN);
        for d in &defs {
            assert_eq!(d["inputSchema"]["additionalProperties"], json!(false));
        }
    }

    #[test]
    fn lifecycle_apply_is_dry_run_unless_the_operator_allows_it() {
        let item =
            json!({"policy_id": Uuid::nil(), "memory_id": Uuid::nil(), "expected_version": 1});
        let real = json!({"items": [item.clone()], "dry_run": false});
        let e = parse("lifecycle_apply", real.clone(), deny())
            .unwrap()
            .unwrap_err();
        assert!(e.contains("dry run"), "{e}");
        let allowed = Permissions {
            allow_lifecycle_apply: true,
            ..deny()
        };
        assert!(matches!(
            parse("lifecycle_apply", real, allowed),
            Some(Ok(Tool::LifecycleApply(LifecycleApplyArgs {
                dry_run: Some(false),
                ..
            })))
        ));
        assert!(matches!(
            parse("lifecycle_apply", json!({"items": [item]}), deny()),
            Some(Ok(Tool::LifecycleApply(LifecycleApplyArgs {
                dry_run: None,
                ..
            })))
        ));
    }

    #[test]
    fn branch_merge_needs_the_operator_opt_in() {
        let args = json!({"id": Uuid::nil(), "items": [{"change_id": Uuid::nil(), "token": "0"}]});
        let e = parse("branch_merge", args.clone(), deny())
            .unwrap()
            .unwrap_err();
        assert!(e.contains("PERSISTORA_MCP_ALLOW_BRANCH_MERGE"), "{e}");
        let allowed = Permissions {
            allow_branch_merge: true,
            ..deny()
        };
        assert!(matches!(
            parse("branch_merge", args, allowed),
            Some(Ok(Tool::BranchMerge(_)))
        ));
        // Branch writes never take an identity or tenant.
        assert!(
            parse(
                "branch_hide",
                json!({"id": Uuid::nil(), "memory_id": Uuid::nil(), "tenant_id": "x"}),
                deny()
            )
            .unwrap()
            .is_err()
        );
        assert!(
            parse(
                "branch_merge",
                json!({"id": Uuid::nil(), "items": [{"change_id": Uuid::nil()}]}),
                allowed
            )
            .unwrap()
            .is_err(),
            "every item needs a token"
        );
    }

    #[test]
    fn arguments_are_strict() {
        assert!(
            parse(
                "memory_query",
                json!({"sql": "SELECT 1", "tenant_id": "x"}),
                deny()
            )
            .unwrap()
            .is_err()
        );
        assert!(
            parse("snapshot_list", json!({"agent_id": "x"}), deny())
                .unwrap()
                .is_err()
        );
        assert!(
            parse("memory_store_batch", json!({"memories": []}), deny())
                .unwrap()
                .is_err()
        );
        let many: Vec<Value> = (0..=MAX_MCP_BATCH)
            .map(|i| json!({"memory_type": "semantic", "content": format!("m{i}")}))
            .collect();
        assert!(
            parse("memory_store_batch", json!({"memories": many}), deny())
                .unwrap()
                .is_err()
        );
        assert!(
            parse("snapshot_search", json!({"query": "x"}), deny())
                .unwrap()
                .is_err(),
            "id is required"
        );
        assert!(
            parse(
                "memory_events",
                json!({"after": "now", "types": ["memory.created"]}),
                deny()
            )
            .unwrap()
            .is_ok()
        );
        assert!(parse("unknown", json!({}), deny()).is_none());
    }
}
