//! Rust client for the Cognivex DB REST API (`/v1`).

use chrono::{DateTime, Utc};
use cognivex_core::api::*;
use cognivex_core::{Agent, Memory};
use reqwest::{Method, RequestBuilder, StatusCode};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::time::Duration;
use uuid::Uuid;

pub use cognivex_core;

#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error("transport error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("API error {status} {code}: {message}")]
    Api {
        status: u16,
        code: String,
        message: String,
        request_id: Option<String>,
    },
    #[error("missing credential: {0}")]
    MissingCredential(&'static str),
}

impl ClientError {
    pub fn status(&self) -> Option<u16> {
        match self {
            ClientError::Api { status, .. } => Some(*status),
            _ => None,
        }
    }
    pub fn code(&self) -> Option<&str> {
        match self {
            ClientError::Api { code, .. } => Some(code),
            _ => None,
        }
    }
}

pub type Result<T> = std::result::Result<T, ClientError>;

#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    base: String,
    api_key: Option<String>,
    admin_token: Option<String>,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client")
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}

impl Client {
    pub fn new(base_url: impl Into<String>) -> Result<Self> {
        Ok(Self {
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(60))
                .build()?,
            base: base_url.into().trim_end_matches('/').to_string(),
            api_key: None,
            admin_token: None,
        })
    }

    pub fn with_api_key(mut self, key: impl Into<String>) -> Self {
        self.api_key = Some(key.into());
        self
    }

    pub fn with_admin_token(mut self, token: impl Into<String>) -> Self {
        self.admin_token = Some(token.into());
        self
    }

    fn req(&self, method: Method, path: &str) -> Result<RequestBuilder> {
        let key = self
            .api_key
            .as_ref()
            .ok_or(ClientError::MissingCredential("api key (COGNIVEX_API_KEY)"))?;
        Ok(self
            .http
            .request(method, format!("{}{path}", self.base))
            .bearer_auth(key))
    }

    async fn send<T: DeserializeOwned>(rb: RequestBuilder) -> Result<T> {
        let resp = rb.send().await?;
        let status = resp.status();
        if status.is_success() {
            return Ok(resp.json::<T>().await?);
        }
        let body = resp.json::<ErrorBody>().await.ok();
        Err(match body {
            Some(b) => ClientError::Api {
                status: status.as_u16(),
                code: b.error.code,
                message: b.error.message,
                request_id: b.error.request_id,
            },
            None => ClientError::Api {
                status: status.as_u16(),
                code: "unknown".into(),
                message: status.canonical_reason().unwrap_or("error").into(),
                request_id: None,
            },
        })
    }

    async fn json<B: Serialize, T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: &B,
    ) -> Result<T> {
        Self::send(self.req(method, path)?.json(body)).await
    }

    pub async fn health(&self) -> Result<HealthResponse> {
        Self::send(self.http.get(format!("{}/health", self.base))).await
    }

    pub async fn ready(&self) -> Result<bool> {
        let r = self.http.get(format!("{}/ready", self.base)).send().await?;
        Ok(r.status() == StatusCode::OK)
    }

    pub async fn create_tenant(&self, req: &CreateTenantRequest) -> Result<CreateTenantResponse> {
        let token = self
            .admin_token
            .as_ref()
            .ok_or(ClientError::MissingCredential(
                "admin token (COGNIVEX_ADMIN_TOKEN)",
            ))?;
        Self::send(
            self.http
                .post(format!("{}/v1/admin/tenants", self.base))
                .bearer_auth(token)
                .json(req),
        )
        .await
    }

    pub async fn create_agent(&self, req: &CreateAgentRequest) -> Result<CreateAgentResponse> {
        self.json(Method::POST, "/v1/agents", req).await
    }

    pub async fn whoami(&self) -> Result<Agent> {
        Self::send(self.req(Method::GET, "/v1/agents/me")?).await
    }

    /// Admin: list agents of the tenant (cursor pagination by id).
    pub async fn list_agents(
        &self,
        limit: Option<u32>,
        after: Option<Uuid>,
    ) -> Result<ListAgentsResponse> {
        let mut q: Vec<(&str, String)> = Vec::new();
        if let Some(l) = limit {
            q.push(("limit", l.to_string()));
        }
        if let Some(a) = after {
            q.push(("after", a.to_string()));
        }
        Self::send(self.req(Method::GET, "/v1/agents")?.query(&q)).await
    }

    pub async fn get_agent(&self, id: Uuid) -> Result<Agent> {
        Self::send(self.req(Method::GET, &format!("/v1/agents/{id}"))?).await
    }

    /// Admin: change role, rate limit, query budget or enabled state.
    pub async fn update_agent(&self, id: Uuid, req: &UpdateAgentRequest) -> Result<Agent> {
        self.json(Method::PATCH, &format!("/v1/agents/{id}"), req)
            .await
    }

    /// Admin: API key metadata of an agent (never the keys themselves).
    pub async fn list_api_keys(&self, agent_id: Uuid) -> Result<ListApiKeysResponse> {
        Self::send(self.req(Method::GET, &format!("/v1/agents/{agent_id}/keys"))?).await
    }

    /// Admin: issue a new key; `revoke_existing` (default true) revokes the others.
    pub async fn rotate_api_key(
        &self,
        agent_id: Uuid,
        req: &RotateApiKeyRequest,
    ) -> Result<RotateApiKeyResponse> {
        self.json(Method::POST, &format!("/v1/agents/{agent_id}/keys"), req)
            .await
    }

    /// Admin: revoke one key (idempotent).
    pub async fn revoke_api_key(&self, agent_id: Uuid, key_id: Uuid) -> Result<ApiKeyInfo> {
        Self::send(self.req(
            Method::DELETE,
            &format!("/v1/agents/{agent_id}/keys/{key_id}"),
        )?)
        .await
    }

    /// Admin: bind an OIDC identity (issuer + subject) to an agent. The issuer must be
    /// configured on the server.
    pub async fn create_agent_identity(
        &self,
        agent_id: Uuid,
        req: &CreateAgentIdentityRequest,
    ) -> Result<AgentIdentity> {
        self.json(
            Method::POST,
            &format!("/v1/agents/{agent_id}/identities"),
            req,
        )
        .await
    }

    /// Admin: an agent's OIDC identity bindings, active and revoked.
    pub async fn list_agent_identities(
        &self,
        agent_id: Uuid,
    ) -> Result<ListAgentIdentitiesResponse> {
        Self::send(self.req(Method::GET, &format!("/v1/agents/{agent_id}/identities"))?).await
    }

    /// Admin: revoke an identity binding (idempotent).
    pub async fn revoke_agent_identity(
        &self,
        agent_id: Uuid,
        identity_id: Uuid,
    ) -> Result<AgentIdentity> {
        Self::send(self.req(
            Method::DELETE,
            &format!("/v1/agents/{agent_id}/identities/{identity_id}"),
        )?)
        .await
    }

    pub async fn create_memory(&self, req: &CreateMemoryRequest) -> Result<CreateMemoryResponse> {
        self.json(Method::POST, "/v1/memories", req).await
    }

    /// `POST /v1/memories/batch`. A rejected atomic batch (HTTP 400/409 with per-item
    /// results) is returned as `Ok` with `committed: false`; other errors are `Err`.
    pub async fn create_memories_batch(
        &self,
        req: &BatchCreateMemoriesRequest,
    ) -> Result<BatchCreateMemoriesResponse> {
        let resp = self
            .req(Method::POST, "/v1/memories/batch")?
            .json(req)
            .send()
            .await?;
        let status = resp.status();
        let bytes = resp.bytes().await?;
        if (status.is_success() || status.as_u16() == 400 || status.as_u16() == 409)
            && let Ok(b) = serde_json::from_slice::<BatchCreateMemoriesResponse>(&bytes)
        {
            return Ok(b);
        }
        let body = serde_json::from_slice::<ErrorBody>(&bytes).ok();
        Err(match body {
            Some(b) => ClientError::Api {
                status: status.as_u16(),
                code: b.error.code,
                message: b.error.message,
                request_id: b.error.request_id,
            },
            None => ClientError::Api {
                status: status.as_u16(),
                code: "unknown".into(),
                message: status.canonical_reason().unwrap_or("error").into(),
                request_id: None,
            },
        })
    }

    pub async fn get_memory(
        &self,
        id: Uuid,
        as_of: Option<DateTime<Utc>>,
        include_embedding: bool,
    ) -> Result<Memory> {
        let mut rb = self.req(Method::GET, &format!("/v1/memories/{id}"))?;
        let mut q: Vec<(&str, String)> = Vec::new();
        if let Some(t) = as_of {
            q.push((
                "as_of",
                t.to_rfc3339_opts(chrono::SecondsFormat::Micros, true),
            ));
        }
        if include_embedding {
            q.push(("include_embedding", "true".into()));
        }
        if !q.is_empty() {
            rb = rb.query(&q);
        }
        Self::send(rb).await
    }

    pub async fn update_memory(&self, id: Uuid, patch: &UpdateMemoryRequest) -> Result<Memory> {
        self.json(Method::PATCH, &format!("/v1/memories/{id}"), patch)
            .await
    }

    pub async fn delete_memory(&self, id: Uuid, purge: bool) -> Result<DeleteMemoryResponse> {
        let mut rb = self.req(Method::DELETE, &format!("/v1/memories/{id}"))?;
        if purge {
            rb = rb.query(&[("purge", "true")]);
        }
        Self::send(rb).await
    }

    pub async fn search(&self, req: &SearchRequest) -> Result<SearchResponse> {
        self.json(Method::POST, "/v1/memories/search", req).await
    }

    /// Deterministic conflict check on structured facts.
    pub async fn detect_conflicts(
        &self,
        req: &DetectConflictsRequest,
    ) -> Result<DetectConflictsResponse> {
        self.json(Method::POST, "/v1/memories/conflicts", req).await
    }

    /// Read-only consolidation proposals (same fact, overlapping validity). Never writes.
    pub async fn consolidation(&self, req: &ConsolidationRequest) -> Result<ConsolidationResponse> {
        self.json(Method::POST, "/v1/memories/consolidation", req)
            .await
    }

    /// Supersede memory `id` by `req.superseded_by` (transactional).
    pub async fn supersede(&self, id: Uuid, req: &SupersedeRequest) -> Result<SupersedeResponse> {
        self.json(Method::POST, &format!("/v1/memories/{id}/supersede"), req)
            .await
    }

    /// Assert a relationship from memory `id` to `req.target_id`.
    pub async fn create_relation(
        &self,
        id: Uuid,
        req: &CreateRelationRequest,
    ) -> Result<CreateRelationResponse> {
        self.json(
            Method::POST,
            &format!("/v1/memories/{id}/relationships"),
            req,
        )
        .await
    }

    /// Bounded relationship traversal around memory `id`.
    pub async fn relationships(
        &self,
        id: Uuid,
        depth: Option<u32>,
        types: Option<&str>,
        limit: Option<u32>,
    ) -> Result<RelationshipsResponse> {
        let mut q: Vec<(&str, String)> = Vec::new();
        if let Some(d) = depth {
            q.push(("depth", d.to_string()));
        }
        if let Some(t) = types {
            q.push(("types", t.to_string()));
        }
        if let Some(l) = limit {
            q.push(("limit", l.to_string()));
        }
        Self::send(
            self.req(Method::GET, &format!("/v1/memories/{id}/relationships"))?
                .query(&q),
        )
        .await
    }

    /// Compile relevant, authorized, currently valid memory within a token budget.
    pub async fn compile_context(
        &self,
        req: &CompileContextRequest,
    ) -> Result<CompileContextResponse> {
        self.json(Method::POST, "/v1/context/compile", req).await
    }

    /// The caller's readable, live memories, newest first (cursor pagination).
    pub async fn list_memories(&self, params: &ListMemoriesParams) -> Result<ListMemoriesResponse> {
        Self::send(self.req(Method::GET, "/v1/memories")?.query(params)).await
    }

    /// Authorization-aware counts (memories, versions, relationships, agents, audit).
    pub async fn stats(&self) -> Result<StatsResponse> {
        Self::send(self.req(Method::GET, "/v1/stats")?).await
    }

    /// Audit events, newest first: the tenant's for admins, the caller's own otherwise.
    pub async fn list_audit(&self, params: &ListAuditParams) -> Result<ListAuditResponse> {
        Self::send(self.req(Method::GET, "/v1/audit")?.query(params)).await
    }

    /// Run one read-only `SELECT` of the SQL subset (`POST /v1/query`, docs/SQL.md).
    /// Pass values as `params` (`$1`, `$2`, …), never spliced into `sql`.
    pub async fn query(&self, sql: &str, params: Vec<serde_json::Value>) -> Result<QueryResponse> {
        self.json(
            Method::POST,
            "/v1/query",
            &QueryRequest {
                sql: sql.to_string(),
                params,
            },
        )
        .await
    }

    /// One page of the change feed (committed, content-free events this agent may
    /// read). Resume with `next_cursor` as `after`; `after = "now"` starts at the end.
    pub async fn list_events(&self, params: &ListEventsParams) -> Result<ListEventsResponse> {
        Self::send(self.req(Method::GET, "/v1/events")?.query(params)).await
    }

    /// The tenant's lifecycle policies.
    pub async fn lifecycle_policies(&self) -> Result<ListLifecyclePoliciesResponse> {
        Self::send(self.req(Method::GET, "/v1/lifecycle/policies")?).await
    }

    /// Create a lifecycle policy (admin role).
    pub async fn create_lifecycle_policy(
        &self,
        req: &CreateLifecyclePolicyRequest,
    ) -> Result<LifecyclePolicy> {
        self.json(Method::POST, "/v1/lifecycle/policies", req).await
    }

    /// Enable or disable a lifecycle policy (admin role).
    pub async fn set_lifecycle_policy_enabled(
        &self,
        id: Uuid,
        enabled: bool,
    ) -> Result<LifecyclePolicy> {
        self.json(
            Method::PATCH,
            &format!("/v1/lifecycle/policies/{id}"),
            &UpdateLifecyclePolicyRequest { enabled },
        )
        .await
    }

    /// Delete a lifecycle policy (admin role).
    pub async fn delete_lifecycle_policy(&self, id: Uuid) -> Result<()> {
        self.delete_no_content(&format!("/v1/lifecycle/policies/{id}"))
            .await
    }

    /// `DELETE` returning 204 No Content.
    async fn delete_no_content(&self, path: &str) -> Result<()> {
        let resp = self.req(Method::DELETE, path)?.send().await?;
        let status = resp.status();
        if status.is_success() {
            return Ok(());
        }
        let body = resp.json::<ErrorBody>().await.ok();
        Err(match body {
            Some(b) => ClientError::Api {
                status: status.as_u16(),
                code: b.error.code,
                message: b.error.message,
                request_id: b.error.request_id,
            },
            None => ClientError::Api {
                status: status.as_u16(),
                code: "unknown".into(),
                message: status.canonical_reason().unwrap_or("error").into(),
                request_id: None,
            },
        })
    }

    /// Read-only lifecycle recommendations with reasons. Never changes anything.
    pub async fn lifecycle_preview(
        &self,
        req: &LifecyclePreviewRequest,
    ) -> Result<LifecyclePreviewResponse> {
        self.json(Method::POST, "/v1/lifecycle/preview", req).await
    }

    /// Apply lifecycle recommendations: a dry run unless `req.dry_run == Some(false)`.
    pub async fn lifecycle_apply(
        &self,
        req: &LifecycleApplyRequest,
    ) -> Result<LifecycleApplyResponse> {
        self.json(Method::POST, "/v1/lifecycle/apply", req).await
    }

    /// The current segments of a memory stored with `segmentation`.
    pub async fn list_segments(&self, id: Uuid) -> Result<ListSegmentsResponse> {
        Self::send(self.req(Method::GET, &format!("/v1/memories/{id}/segments"))?).await
    }

    pub async fn list_versions(
        &self,
        id: Uuid,
        limit: Option<u32>,
        after_version: Option<i32>,
    ) -> Result<ListVersionsResponse> {
        let mut q: Vec<(&str, String)> = Vec::new();
        if let Some(l) = limit {
            q.push(("limit", l.to_string()));
        }
        if let Some(a) = after_version {
            q.push(("after_version", a.to_string()));
        }
        Self::send(
            self.req(Method::GET, &format!("/v1/memories/{id}/versions"))?
                .query(&q),
        )
        .await
    }

    // ---------------------------------------------------------------- snapshots (experimental)

    /// Capture the caller's readable live memories as a snapshot (writer or admin).
    pub async fn create_snapshot(&self, req: &CreateSnapshotRequest) -> Result<Snapshot> {
        self.json(Method::POST, "/v1/snapshots", req).await
    }

    /// Snapshots the caller may open, newest first.
    pub async fn list_snapshots(&self) -> Result<ListSnapshotsResponse> {
        Self::send(self.req(Method::GET, "/v1/snapshots")?).await
    }

    /// Inspect a snapshot (with the number of items readable now).
    pub async fn get_snapshot(&self, id: Uuid) -> Result<Snapshot> {
        Self::send(self.req(Method::GET, &format!("/v1/snapshots/{id}"))?).await
    }

    /// Delete a snapshot (creator or admin). Memories are untouched.
    pub async fn delete_snapshot(&self, id: Uuid) -> Result<()> {
        self.delete_no_content(&format!("/v1/snapshots/{id}")).await
    }

    /// One page of captured memories readable now.
    pub async fn snapshot_memories(
        &self,
        id: Uuid,
        params: &ListSnapshotMemoriesParams,
    ) -> Result<ListSnapshotMemoriesResponse> {
        Self::send(
            self.req(Method::GET, &format!("/v1/snapshots/{id}/memories"))?
                .query(params),
        )
        .await
    }

    /// One memory as captured by the snapshot.
    pub async fn snapshot_memory(&self, id: Uuid, memory_id: Uuid) -> Result<SnapshotMemory> {
        Self::send(self.req(
            Method::GET,
            &format!("/v1/snapshots/{id}/memories/{memory_id}"),
        )?)
        .await
    }

    /// Hybrid search inside a snapshot.
    pub async fn search_snapshot(&self, id: Uuid, req: &SearchRequest) -> Result<SearchResponse> {
        self.json(Method::POST, &format!("/v1/snapshots/{id}/search"), req)
            .await
    }

    /// Compile context from a snapshot (`valid_at` defaults to the capture time).
    pub async fn snapshot_context(
        &self,
        id: Uuid,
        req: &CompileContextRequest,
    ) -> Result<CompileContextResponse> {
        self.json(Method::POST, &format!("/v1/snapshots/{id}/context"), req)
            .await
    }

    /// How authoritative memory differs from a snapshot (content-free).
    pub async fn snapshot_diff(
        &self,
        id: Uuid,
        params: &SnapshotDiffParams,
    ) -> Result<SnapshotDiffResponse> {
        Self::send(
            self.req(Method::GET, &format!("/v1/snapshots/{id}/diff"))?
                .query(params),
        )
        .await
    }

    // ---------------------------------------------------------------- branches (experimental)

    /// Create a writable branch of a snapshot (writer or admin).
    pub async fn create_branch(&self, req: &CreateBranchRequest) -> Result<Branch> {
        self.json(Method::POST, "/v1/branches", req).await
    }

    /// The caller's branches (admins: the tenant's), newest first.
    pub async fn list_branches(&self) -> Result<ListBranchesResponse> {
        Self::send(self.req(Method::GET, "/v1/branches")?).await
    }

    /// Inspect a branch.
    pub async fn get_branch(&self, id: Uuid) -> Result<Branch> {
        Self::send(self.req(Method::GET, &format!("/v1/branches/{id}"))?).await
    }

    /// Delete a branch and its changes (creator or admin). Memories are untouched.
    pub async fn delete_branch(&self, id: Uuid) -> Result<()> {
        self.delete_no_content(&format!("/v1/branches/{id}")).await
    }

    /// Add, override or hide in a branch (its creator).
    pub async fn write_branch_change(
        &self,
        id: Uuid,
        req: &BranchChangeRequest,
    ) -> Result<BranchChange> {
        self.json(Method::POST, &format!("/v1/branches/{id}/changes"), req)
            .await
    }

    /// The branch's changes the caller may still see.
    pub async fn branch_changes(&self, id: Uuid) -> Result<ListBranchChangesResponse> {
        Self::send(self.req(Method::GET, &format!("/v1/branches/{id}/changes"))?).await
    }

    /// Remove a change that has not been merged.
    pub async fn revert_branch_change(&self, id: Uuid, change_id: Uuid) -> Result<()> {
        self.delete_no_content(&format!("/v1/branches/{id}/changes/{change_id}"))
            .await
    }

    /// One page of the branch's memories readable now.
    pub async fn branch_memories(
        &self,
        id: Uuid,
        params: &ListSnapshotMemoriesParams,
    ) -> Result<ListBranchMemoriesResponse> {
        Self::send(
            self.req(Method::GET, &format!("/v1/branches/{id}/memories"))?
                .query(params),
        )
        .await
    }

    /// Hybrid search inside a branch.
    pub async fn search_branch(&self, id: Uuid, req: &SearchRequest) -> Result<SearchResponse> {
        self.json(Method::POST, &format!("/v1/branches/{id}/search"), req)
            .await
    }

    /// Compile context from a branch.
    pub async fn branch_context(
        &self,
        id: Uuid,
        req: &CompileContextRequest,
    ) -> Result<CompileContextResponse> {
        self.json(Method::POST, &format!("/v1/branches/{id}/context"), req)
            .await
    }

    /// Three-way comparison and merge tokens.
    pub async fn compare_branch(&self, id: Uuid) -> Result<BranchCompareResponse> {
        Self::send(self.req(Method::GET, &format!("/v1/branches/{id}/compare"))?).await
    }

    /// Approve selected changes (one transaction, all or nothing).
    pub async fn merge_branch(
        &self,
        id: Uuid,
        req: &MergeBranchRequest,
    ) -> Result<MergeBranchResponse> {
        self.json(Method::POST, &format!("/v1/branches/{id}/merge"), req)
            .await
    }
}
