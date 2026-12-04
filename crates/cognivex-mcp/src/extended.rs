//! MCP tools for capabilities added after v0.3: batch ingestion, segments, the read-only
//! SQL subset, the change feed, consolidation proposals, lifecycle policies (preview and
//! a dry-run-by-default apply) and memory snapshots.
//!
//! Every tool calls the public `/v1` API with the agent's own key, so the server applies
//! that agent's permissions, limits and audit identity. Content-bearing results are
//! wrapped as untrusted data.

use crate::{StoreArgs, Tool, client_err, wrap_untrusted};
use cognivex_client::Client;
use cognivex_core::MemoryType;
use cognivex_core::Visibility;
use cognivex_core::api::{
    BatchCreateMemoriesRequest, CompileContextRequest, ConsolidationRequest, CreateSnapshotRequest,
    LifecycleApplyItem, LifecycleApplyRequest, LifecyclePreviewRequest, ListEventsParams,
    SearchFilters, SearchRequest, SnapshotDiffParams, SnapshotFilters,
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

/// Most memories in one `memory_store_batch` call (the server may allow more).
pub const MAX_MCP_BATCH: usize = 100;

/// What the operator allows beyond the default (read and non-destructive write) tools.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Permissions {
    /// Expose `memory_delete` (soft delete). `COGNIVEX_MCP_ALLOW_DELETE`.
    pub allow_delete: bool,
    /// Let `lifecycle_apply` run with `dry_run: false`.
    /// `COGNIVEX_MCP_ALLOW_LIFECYCLE_APPLY`.
    pub allow_lifecycle_apply: bool,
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
struct NoArgs {}

/// The tools defined here, as listed by `tools/list`.
pub(crate) fn definitions(types: &Value, store_item: &Value, perms: Permissions) -> Vec<Value> {
    let uuid = json!({"type": "string", "format": "uuid"});
    let apply_note = if perms.allow_lifecycle_apply {
        "Pass dry_run: false to apply (each item is re-checked under the row lock; the \
         change is versioned and audited)."
    } else {
        "This server only allows dry runs (the operator has not set \
         COGNIVEX_MCP_ALLOW_LIFECYCLE_APPLY)."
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
                Cognivex parses and rewrites the SQL; it is never sent to the database as \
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
                                a dry run (operator setting COGNIVEX_MCP_ALLOW_LIFECYCLE_APPLY)"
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
];

fn to_json<T: serde::Serialize>(v: T) -> Result<Value, String> {
    serde_json::to_value(v).map_err(|e| e.to_string())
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
                .search_snapshot(
                    a.id,
                    &SearchRequest {
                        query: a.query,
                        limit: a.limit,
                        filters: a.memory_types.map(|t| SearchFilters {
                            memory_types: Some(t),
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                )
                .await
                .map_err(client_err)?;
            let results: Vec<Value> = r
                .results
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
                .collect();
            wrap_untrusted(json!({"snapshot_id": a.id, "results": results}))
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
            wrap_untrusted(json!({
                "snapshot_id": a.id,
                "context": r.context,
                "memory_ids": r.items.iter().map(|i| i.memory_id).collect::<Vec<_>>(),
                "omitted": r.omitted,
                "conflicts": r.conflicts,
                "estimated_tokens": r.estimated_tokens,
                "tokens_are_approximate": r.tokens_are_approximate,
                "valid_at": r.valid_at,
            }))
        }
        Tool::SnapshotDiff(a) => to_json(
            c.snapshot_diff(a.id, &SnapshotDiffParams { limit: a.limit })
                .await
                .map_err(client_err)?,
        )?,
        other => return Err(format!("not an extended tool: {other:?}")),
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
