use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;
use utoipa::ToSchema;
use uuid::Uuid;

/// The four memory types of the Persistora agent-memory model.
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

    /// Whether this principal may read a *historical* version of a memory.
    ///
    /// Owners and tenant admins may read every version. Any other agent may read a
    /// version only if BOTH that version was tenant-visible when recorded (content that
    /// was private at the time is never disclosed retroactively by a later change to
    /// `tenant`) AND the memory is tenant-visible now (making a memory private revokes
    /// peers' access to its whole history). `current` is `None` when the memory no
    /// longer exists (purged), which denies non-owners.
    pub fn can_read_version(
        &self,
        owner: Uuid,
        version_visibility: Visibility,
        current: Option<Visibility>,
    ) -> bool {
        self.role.is_admin()
            || owner == self.agent_id
            || (version_visibility == Visibility::Tenant && current == Some(Visibility::Tenant))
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

/// A structured statement carried by a memory: `entity`.`attribute` = `value`
/// (for example `customer:acme` / `billing_preference` / `monthly`). Optional. When
/// present it enables deterministic conflict detection: two currently valid memories
/// with the same entity and attribute (compared case-insensitively) but different
/// values are a potential contradiction. Vector similarity alone is never treated as
/// a contradiction.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Fact {
    /// The subject, e.g. `customer:acme`. 1..=256 bytes.
    pub entity: String,
    /// The property, e.g. `billing_preference`. 1..=256 bytes.
    pub attribute: String,
    /// The asserted value, e.g. `annual`. 1..=1024 bytes.
    pub value: String,
}

impl Fact {
    /// Trim and collapse internal whitespace in every part (stored form).
    pub fn canonical(&self) -> Fact {
        let c = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
        Fact {
            entity: c(&self.entity),
            attribute: c(&self.attribute),
            value: c(&self.value),
        }
    }

    /// Case-insensitive comparison key for one part (matches SQL `lower()` for the
    /// ASCII and common Unicode cases; the database compares with `lower()`).
    pub fn key(s: &str) -> String {
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    }

    /// Whether `other` is about the same entity and attribute.
    pub fn same_subject(&self, other: &Fact) -> bool {
        Self::key(&self.entity) == Self::key(&other.entity)
            && Self::key(&self.attribute) == Self::key(&other.attribute)
    }

    /// Whether `other` asserts the same value (case- and whitespace-insensitive).
    pub fn same_value(&self, other: &Fact) -> bool {
        Self::key(&self.value) == Self::key(&other.value)
    }
}

/// Typed, directed relationship between two memories of the same tenant
/// (`source` --type--> `target`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum RelationType {
    /// `source` replaces `target`; `target`'s validity ends when `source` becomes valid.
    /// Created only through the supersede operation (transactional).
    Supersedes,
    /// `source` and `target` assert incompatible things.
    Contradicts,
    /// `source` is evidence for `target`.
    Supports,
    /// `source` was derived (e.g. consolidated or summarized) from `target`.
    DerivedFrom,
    /// Loosely related.
    RelatedTo,
    /// `source` repeats `target`.
    DuplicateOf,
}

impl RelationType {
    pub const ALL: [RelationType; 6] = [
        RelationType::Supersedes,
        RelationType::Contradicts,
        RelationType::Supports,
        RelationType::DerivedFrom,
        RelationType::RelatedTo,
        RelationType::DuplicateOf,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            RelationType::Supersedes => "supersedes",
            RelationType::Contradicts => "contradicts",
            RelationType::Supports => "supports",
            RelationType::DerivedFrom => "derived_from",
            RelationType::RelatedTo => "related_to",
            RelationType::DuplicateOf => "duplicate_of",
        }
    }

    /// Relation types whose chains must stay acyclic (a memory cannot transitively
    /// supersede, derive from, or duplicate itself).
    pub fn must_be_acyclic(self) -> bool {
        matches!(
            self,
            RelationType::Supersedes | RelationType::DerivedFrom | RelationType::DuplicateOf
        )
    }
}

impl fmt::Display for RelationType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for RelationType {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|t| t.as_str() == s)
            .ok_or_else(|| format!("unknown relation type `{s}`"))
    }
}

/// A stored relationship between two memories.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct MemoryRelation {
    pub id: Uuid,
    pub source_id: Uuid,
    pub target_id: Uuid,
    pub relation_type: RelationType,
    /// Agent that asserted the relationship.
    pub created_by: Option<Uuid>,
    pub reason: Option<String>,
    /// Asserting agent's confidence in the relationship (0..=1), if given. A
    /// client-supplied heuristic, not a calibrated probability.
    pub confidence: Option<f32>,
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
    /// Optional structured statement (entity, attribute, value).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fact: Option<Fact>,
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

#[cfg(test)]
mod tests {
    use super::*;
    use Visibility::{Private, Tenant};

    fn principal(role: Role) -> Principal {
        Principal {
            tenant_id: Uuid::new_v4(),
            agent_id: Uuid::new_v4(),
            agent_name: "a".into(),
            role,
            rate_limit_per_minute: 60,
            query_timeout_ms: 1000,
        }
    }

    #[test]
    fn historical_versions_need_past_and_current_tenant_visibility() {
        let peer = principal(Role::Writer);
        let owner = Uuid::new_v4();
        // Only tenant-then AND tenant-now is readable by a peer.
        assert!(peer.can_read_version(owner, Tenant, Some(Tenant)));
        // Private when recorded: not disclosed retroactively.
        assert!(!peer.can_read_version(owner, Private, Some(Tenant)));
        // Made private later: access to history is revoked.
        assert!(!peer.can_read_version(owner, Tenant, Some(Private)));
        assert!(!peer.can_read_version(owner, Private, Some(Private)));
        // Purged memory: no current row.
        assert!(!peer.can_read_version(owner, Tenant, None));
    }

    #[test]
    fn owners_and_admins_read_all_versions() {
        let me = principal(Role::Reader);
        assert!(me.can_read_version(me.agent_id, Private, Some(Private)));
        assert!(me.can_read_version(me.agent_id, Private, None));
        let admin = principal(Role::Admin);
        assert!(admin.can_read_version(Uuid::new_v4(), Private, Some(Private)));
    }
}
