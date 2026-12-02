use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;
use utoipa::ToSchema;
use uuid::Uuid;

/// The four memory types of the Cognivex agent-memory model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum MemoryType {
    /// Previous interactions and events.
    Episodic,
    /// Facts and knowledge.
    #[default]
    Semantic,
    /// Learned processes and workflows.
    Procedural,
    /// Temporary task context (expires by default).
    Working,
}

impl MemoryType {
    pub const ALL: [MemoryType; 4] = [
        MemoryType::Episodic,
        MemoryType::Semantic,
        MemoryType::Procedural,
        MemoryType::Working,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            MemoryType::Episodic => "episodic",
            MemoryType::Semantic => "semantic",
            MemoryType::Procedural => "procedural",
            MemoryType::Working => "working",
        }
    }
}

impl fmt::Display for MemoryType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for MemoryType {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "episodic" => Ok(Self::Episodic),
            "semantic" => Ok(Self::Semantic),
            "procedural" => Ok(Self::Procedural),
            "working" => Ok(Self::Working),
            other => Err(format!("unknown memory type `{other}`")),
        }
    }
}

/// Who may read a memory besides its owning agent and tenant admins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Visibility {
    /// Only the owning agent and tenant admins.
    #[default]
    Private,
    /// Every agent in the same tenant may read; only owner/admin may write.
    Tenant,
}

impl Visibility {
    pub fn as_str(self) -> &'static str {
        match self {
            Visibility::Private => "private",
            Visibility::Tenant => "tenant",
        }
    }
}

impl FromStr for Visibility {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "private" => Ok(Self::Private),
            "tenant" => Ok(Self::Tenant),
            other => Err(format!("unknown visibility `{other}`")),
        }
    }
}

/// Role of an authenticated agent identity within its tenant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Manage agents; read/write/purge every memory in the tenant.
    Admin,
    /// Create, update and delete its own memories; read own + tenant-visible memories.
    Writer,
    /// Read own + tenant-visible memories only.
    Reader,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Admin => "admin",
            Role::Writer => "writer",
            Role::Reader => "reader",
        }
    }
    pub fn can_write(self) -> bool {
        matches!(self, Role::Admin | Role::Writer)
    }
    pub fn is_admin(self) -> bool {
        matches!(self, Role::Admin)
    }
}

impl FromStr for Role {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "admin" => Ok(Self::Admin),
            "writer" => Ok(Self::Writer),
            "reader" => Ok(Self::Reader),
            other => Err(format!("unknown role `{other}`")),
        }
    }
}

/// The kind of change recorded in a memory's version history.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    Create,
    Update,
    Delete,
    Expire,
}

impl ChangeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ChangeKind::Create => "create",
            ChangeKind::Update => "update",
            ChangeKind::Delete => "delete",
            ChangeKind::Expire => "expire",
        }
    }
    /// Whether the memory is considered to exist in this version.
    pub fn is_live(self) -> bool {
        matches!(self, ChangeKind::Create | ChangeKind::Update)
    }
}

impl FromStr for ChangeKind {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "create" => Ok(Self::Create),
            "update" => Ok(Self::Update),
            "delete" => Ok(Self::Delete),
            "expire" => Ok(Self::Expire),
            other => Err(format!("unknown change kind `{other}`")),
        }
    }
}

/// An authenticated identity. Always derived from credentials, never from request bodies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct Principal {
    pub tenant_id: Uuid,
    pub agent_id: Uuid,
    pub agent_name: String,
    pub role: Role,
    pub rate_limit_per_minute: u32,
    pub query_timeout_ms: u32,
}

impl Principal {
    /// Whether this principal may read a memory with the given owner and visibility.
    /// Tenant equality must already have been enforced by the caller (and by RLS).
    pub fn can_read(&self, owner: Uuid, visibility: Visibility) -> bool {
        self.role.is_admin() || owner == self.agent_id || visibility == Visibility::Tenant
    }

    /// Whether this principal may modify a memory owned by `owner`.
    pub fn can_modify(&self, owner: Uuid) -> bool {
        self.role.is_admin() || (self.role.can_write() && owner == self.agent_id)
    }
}

/// An agent identity as returned by the API.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Agent {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub role: Role,
    pub rate_limit_per_minute: u32,
    pub query_timeout_ms: u32,
    pub disabled: bool,
    pub created_at: DateTime<Utc>,
}

/// The current state of a memory record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Memory {
    pub id: Uuid,
    pub tenant_id: Uuid,
    /// Owning agent.
    pub agent_id: Uuid,
    pub user_id: Option<String>,
    pub memory_type: MemoryType,
    pub content: String,
    #[schema(value_type = Object)]
    pub metadata: serde_json::Value,
    /// Present only when requested (`include_embedding`) to keep responses small.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub embedding: Option<Vec<f32>>,
    pub embedding_dim: Option<i32>,
    pub embedding_model: Option<String>,
    pub embedding_model_version: Option<String>,
    pub source: Option<String>,
    #[schema(value_type = Object)]
    pub provenance: serde_json::Value,
    pub confidence: f32,
    pub importance: f32,
    pub visibility: Visibility,
    /// When the event described by the memory happened (event time).
    pub occurred_at: Option<DateTime<Utc>>,
    /// Start of the period during which the information is considered true (valid time).
    pub valid_from: DateTime<Utc>,
    /// End of the validity period (exclusive); `None` = still valid.
    pub valid_to: Option<DateTime<Utc>>,
    /// When the memory stops being returned and is reaped.
    pub expires_at: Option<DateTime<Utc>>,
    pub version: i32,
    /// When the memory was first recorded (transaction time of version 1).
    pub created_at: DateTime<Utc>,
    /// When the current version was recorded.
    pub updated_at: DateTime<Utc>,
    pub deleted_at: Option<DateTime<Utc>>,
}

/// One immutable entry of a memory's bitemporal history.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct MemoryVersion {
    pub memory_id: Uuid,
    pub version: i32,
    pub change_kind: ChangeKind,
    /// Agent that made the change (`None` for system changes such as expiry).
    pub changed_by: Option<Uuid>,
    pub change_reason: Option<String>,
    /// Transaction time: when this version was recorded.
    pub recorded_at: DateTime<Utc>,
    /// Transaction time: when this version was superseded (corrected/deleted). `None` = current.
    pub superseded_at: Option<DateTime<Utc>>,
    /// Snapshot of the memory as of this version.
    pub memory: Memory,
}
