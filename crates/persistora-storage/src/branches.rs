//! Writable memory branches (ADR 0015 §5, docs/BRANCHES.md): a private copy-on-write
//! overlay on one snapshot.
//!
//! - **Storage.** `memory_branches` names the branch; `memory_branch_changes` holds only
//!   its changes: `add` (a branch-local memory), `override` (the changed fields of a
//!   captured memory; NULL = inherited) and `hide`. Captured memories stay references to
//!   immutable `memory_versions` rows: nothing is copied at branch creation.
//! - **Reads** go through [`push_branch_relation`], a relation shaped like
//!   `memory_versions` (captured versions with overrides applied, hidden ones removed,
//!   branch-local memories added), filtered by the history read rule
//!   (`Principal::can_read_version`) at read time. Opening a branch re-checks that the
//!   caller may open the branch (creator or admin) AND its snapshot now. Authoritative
//!   search reads `memories` only, so branch content never enters it.
//! - **Tenant closure and purge** are schema-enforced: changes reference the branch and
//!   the snapshot item with composite keys and `ON DELETE CASCADE`, so purging a memory
//!   removes every change derived from it.
//! - **Merging** is explicit and per change: `compare` computes a three-way comparison
//!   and a token per change (`persistora_core::branches`); `merge` re-computes both under
//!   row locks and applies the selected changes in ONE transaction through versioned,
//!   audited writes (version row, audit event, change-feed trigger). No auto-merge.

use crate::audit::{self, AuditEvent};
use crate::memories::{check_superseded_validity, db_now, empty_object, lock_key, snapshot};
use crate::rows::{MEM_COLS, VER_COLS, memory_from_row, strip_embedding};
use crate::segments::replace_segments;
use crate::snapshots::{open_snapshot, push_items_base};
use crate::{Ctx, Result, Store, StoreError, with_retry};
use chrono::{DateTime, Utc};
use persistora_core::api::{
    Branch, BranchApplied, BranchChange, BranchChangeCounts, BranchChangeKind, BranchChangeRequest,
    BranchCompareResponse, BranchComparisonEntry, BranchMemory, BranchMemoryOrigin,
    CreateBranchRequest, MergeApplied, MergeBranchRequest, MergeBranchResponse, MergeState,
};
use persistora_core::branches::{
    TokenInput, apply_override, changed_fields, hide_state, merge_action, merge_token, three_way,
};
use persistora_core::validation::content_hash;
use persistora_core::{ChangeKind, Fact, Memory, Principal};
use serde_json::{Value, json};
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, Postgres, QueryBuilder, Row};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

/// Default `PERSISTORA_MAX_BRANCHES_PER_TENANT`.
pub const DEFAULT_MAX_BRANCHES_PER_TENANT: u32 = 100;
/// Default `PERSISTORA_MAX_BRANCH_CHANGES`.
pub const DEFAULT_MAX_BRANCH_CHANGES: u32 = 1_000;
/// Default `PERSISTORA_MAX_BRANCH_BYTES`: branch-local content, metadata, provenance, facts
/// and embeddings of one branch.
pub const DEFAULT_MAX_BRANCH_BYTES: u64 = 8 * 1024 * 1024;
/// Fact conflicts reported per change.
const MAX_FACT_CONFLICTS: usize = 10;

/// Branch quotas.
#[derive(Debug, Clone, Copy)]
pub struct BranchQuotas {
    pub max_per_tenant: u32,
    pub max_changes: u32,
    pub max_bytes: u64,
}

impl Default for BranchQuotas {
    fn default() -> Self {
        Self {
            max_per_tenant: DEFAULT_MAX_BRANCHES_PER_TENANT,
            max_changes: DEFAULT_MAX_BRANCH_CHANGES,
            max_bytes: DEFAULT_MAX_BRANCH_BYTES,
        }
    }
}

/// Appends a branch's overlay relation, aliased `m`, shaped like `memory_versions` plus
/// `origin` (`base`, `overridden`, `added`) and `change_id`. Tenant-closed (every join is
/// on `tenant_id`); the caller adds the read rule ([`push_relation_readable`] or
/// `search::push_filters`).
pub(crate) fn push_branch_relation(qb: &mut QueryBuilder<Postgres>, tenant: Uuid, branch: Uuid) {
    qb.push(
        "(SELECT v.memory_id, v.version, v.tenant_id, v.agent_id, v.change_kind, \
         v.changed_by, v.change_reason, v.user_id, v.memory_type, \
         COALESCE(bc.content, v.content) AS content, \
         COALESCE(bc.metadata, v.metadata) AS metadata, \
         CASE WHEN bc.content IS NULL THEN v.embedding ELSE bc.embedding END AS embedding, \
         CASE WHEN bc.content IS NULL THEN v.embedding_dim ELSE bc.embedding_dim END \
           AS embedding_dim, \
         CASE WHEN bc.content IS NULL THEN v.embedding_model ELSE bc.embedding_model END \
           AS embedding_model, \
         CASE WHEN bc.content IS NULL THEN v.embedding_model_version \
           ELSE bc.embedding_model_version END AS embedding_model_version, \
         v.source, v.provenance, \
         COALESCE(bc.confidence, v.confidence) AS confidence, \
         COALESCE(bc.importance, v.importance) AS importance, v.visibility, \
         COALESCE(bc.occurred_at, v.occurred_at) AS occurred_at, \
         COALESCE(bc.valid_from, v.valid_from) AS valid_from, \
         COALESCE(bc.valid_to, v.valid_to) AS valid_to, v.expires_at, v.created_at, \
         COALESCE(bc.updated_at, v.recorded_at) AS recorded_at, v.superseded_at, \
         CASE WHEN bc.fact_entity IS NULL THEN v.fact_entity ELSE bc.fact_entity END \
           AS fact_entity, \
         CASE WHEN bc.fact_entity IS NULL THEN v.fact_attribute ELSE bc.fact_attribute END \
           AS fact_attribute, \
         CASE WHEN bc.fact_entity IS NULL THEN v.fact_value ELSE bc.fact_value END \
           AS fact_value, \
         CASE WHEN bc.id IS NULL THEN 'base' ELSE 'overridden' END AS origin, \
         bc.id AS change_id \
         FROM memory_branches b \
         JOIN memory_snapshot_items si \
           ON si.tenant_id = b.tenant_id AND si.snapshot_id = b.snapshot_id \
         JOIN memory_versions v ON v.memory_id = si.memory_id AND v.version = si.version \
           AND v.tenant_id = si.tenant_id \
         LEFT JOIN memory_branch_changes bc ON bc.tenant_id = b.tenant_id \
           AND bc.branch_id = b.id AND bc.target_id = si.memory_id \
         WHERE b.tenant_id = ",
    );
    qb.push_bind(tenant)
        .push(" AND b.id = ")
        .push_bind(branch)
        .push(
            " AND (bc.kind IS NULL OR bc.kind = 'override') \
             UNION ALL \
             SELECT bc.id, 1, bc.tenant_id, bc.created_by, 'create', bc.created_by, \
             NULL::text, bc.user_id, bc.memory_type, bc.content, bc.metadata, bc.embedding, \
             bc.embedding_dim, bc.embedding_model, bc.embedding_model_version, bc.source, \
             bc.provenance, bc.confidence, bc.importance, bc.visibility, bc.occurred_at, \
             bc.valid_from, bc.valid_to, NULL::timestamptz, bc.created_at, bc.updated_at, \
             NULL::timestamptz, bc.fact_entity, bc.fact_attribute, bc.fact_value, 'added', \
             bc.id FROM memory_branch_changes bc WHERE bc.tenant_id = ",
        )
        .push_bind(tenant)
        .push(" AND bc.branch_id = ")
        .push_bind(branch)
        .push(" AND bc.kind = 'add') m");
}

/// The history read rule over the branch relation `m` (`Principal::can_read_version`):
/// owners and admins; others only rows whose captured version was tenant-visible AND
/// whose memory is tenant-visible now.
fn push_relation_readable(qb: &mut QueryBuilder<Postgres>, p: &Principal) {
    qb.push(" WHERE m.tenant_id = ").push_bind(p.tenant_id);
    if !p.role.is_admin() {
        qb.push(" AND (m.agent_id = ").push_bind(p.agent_id).push(
            " OR (m.visibility = 'tenant' AND EXISTS (SELECT 1 FROM memories c \
                 WHERE c.id = m.memory_id AND c.tenant_id = m.tenant_id \
                 AND c.visibility = 'tenant')))",
        );
    }
}

/// A branch row as stored.
#[derive(Debug, Clone)]
pub(crate) struct BranchRow {
    pub id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub snapshot_id: Uuid,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

const BRANCH_COLS: &str =
    "b.id, b.name, b.description, b.snapshot_id, b.created_by, b.created_at, b.updated_at";

fn branch_from_row(r: &PgRow) -> Result<BranchRow> {
    Ok(BranchRow {
        id: r.try_get("id")?,
        name: r.try_get("name")?,
        description: r.try_get("description")?,
        snapshot_id: r.try_get("snapshot_id")?,
        created_by: r.try_get("created_by")?,
        created_at: r.try_get("created_at")?,
        updated_at: r.try_get("updated_at")?,
    })
}

impl BranchRow {
    fn view(&self, counts: (BranchChangeCounts, u64)) -> Branch {
        Branch {
            id: self.id,
            name: self.name.clone(),
            description: self.description.clone(),
            snapshot_id: self.snapshot_id,
            created_by: self.created_by,
            created_at: self.created_at,
            updated_at: self.updated_at,
            changes: counts.0,
            stored_bytes: counts.1,
        }
    }
}

/// Loads the branch if `p` may open it: its creator or a tenant admin (404 otherwise).
async fn open_branch(conn: &mut PgConnection, p: &Principal, id: Uuid) -> Result<BranchRow> {
    let mut qb = QueryBuilder::<Postgres>::new(format!(
        "SELECT {BRANCH_COLS} FROM memory_branches b WHERE b.tenant_id = "
    ));
    qb.push_bind(p.tenant_id).push(" AND b.id = ").push_bind(id);
    if !p.role.is_admin() {
        qb.push(" AND b.created_by = ").push_bind(p.agent_id);
    }
    let row = qb
        .build()
        .fetch_optional(conn)
        .await?
        .ok_or(StoreError::NotFound)?;
    branch_from_row(&row)
}

/// [`open_branch`], and the caller may still open the branch's snapshot (404 otherwise):
/// every branch read and write re-checks both now.
pub(crate) async fn open_branch_checked(
    conn: &mut PgConnection,
    p: &Principal,
    id: Uuid,
) -> Result<BranchRow> {
    let b = open_branch(&mut *conn, p, id).await?;
    open_snapshot(conn, p, b.snapshot_id).await?;
    Ok(b)
}

/// Change counts and stored bytes per branch, over the changes `p` may still see:
/// additions, and overrides/hides whose captured memory `p` may read now.
async fn branch_counts(
    conn: &mut PgConnection,
    p: &Principal,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, (BranchChangeCounts, u64)>> {
    let mut qb = QueryBuilder::<Postgres>::new(
        "SELECT bc.branch_id, \
         count(*) FILTER (WHERE bc.kind = 'add')::int AS added, \
         count(*) FILTER (WHERE bc.kind = 'override')::int AS overridden, \
         count(*) FILTER (WHERE bc.kind = 'hide')::int AS hidden, \
         count(*) FILTER (WHERE bc.applied_at IS NOT NULL)::int AS applied, \
         COALESCE(sum(bc.stored_bytes), 0)::bigint AS bytes \
         FROM memory_branch_changes bc WHERE bc.tenant_id = ",
    );
    qb.push_bind(p.tenant_id)
        .push(" AND bc.branch_id = ANY(")
        .push_bind(ids.to_vec())
        .push(")");
    if !p.role.is_admin() {
        qb.push(
            " AND (bc.kind = 'add' OR EXISTS (SELECT 1 FROM memory_snapshot_items si \
             JOIN memory_versions m ON m.tenant_id = si.tenant_id \
               AND m.memory_id = si.memory_id AND m.version = si.version \
             JOIN memories c ON c.tenant_id = si.tenant_id AND c.id = si.memory_id \
             WHERE si.tenant_id = bc.tenant_id AND si.snapshot_id = bc.snapshot_id \
             AND si.memory_id = bc.target_id AND (m.agent_id = ",
        )
        .push_bind(p.agent_id)
        .push(" OR (m.visibility = 'tenant' AND c.visibility = 'tenant'))))");
    }
    qb.push(" GROUP BY bc.branch_id");
    let mut out = HashMap::new();
    for r in qb.build().fetch_all(conn).await? {
        let n =
            |c: &str| -> Result<u32> { Ok(u32::try_from(r.try_get::<i32, _>(c)?).unwrap_or(0)) };
        let counts = BranchChangeCounts {
            added: n("added")?,
            overridden: n("overridden")?,
            hidden: n("hidden")?,
            applied: n("applied")?,
        };
        let bytes: i64 = r.try_get("bytes")?;
        out.insert(
            r.try_get("branch_id")?,
            (counts, u64::try_from(bytes).unwrap_or(0)),
        );
    }
    Ok(out)
}

/// A stored change (without its memory fields).
#[derive(Debug, Clone)]
struct ChangeRow {
    id: Uuid,
    kind: BranchChangeKind,
    target_id: Option<Uuid>,
    base_version: Option<i32>,
    revision: i32,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    applied: Option<BranchApplied>,
}

const CHANGE_COLS: &str = "bc.id, bc.kind, bc.target_id, bc.base_version, bc.revision, \
     bc.created_at, bc.updated_at, bc.applied_at, bc.applied_by, bc.applied_memory_id, \
     bc.applied_version";

fn change_from_row(r: &PgRow) -> Result<ChangeRow> {
    let kind: String = r.try_get("kind")?;
    let applied_at: Option<DateTime<Utc>> = r.try_get("applied_at")?;
    let applied = match applied_at {
        Some(at) => Some(BranchApplied {
            memory_id: r
                .try_get::<Option<Uuid>, _>("applied_memory_id")?
                .unwrap_or_default(),
            version: r
                .try_get::<Option<i32>, _>("applied_version")?
                .unwrap_or_default(),
            applied_at: at,
            applied_by: r
                .try_get::<Option<Uuid>, _>("applied_by")?
                .unwrap_or_default(),
        }),
        None => None,
    };
    Ok(ChangeRow {
        id: r.try_get("id")?,
        kind: kind
            .parse()
            .map_err(|e: String| StoreError::Database(sqlx::Error::Decode(e.into())))?,
        target_id: r.try_get("target_id")?,
        base_version: r.try_get("base_version")?,
        revision: r.try_get("revision")?,
        created_at: r.try_get("created_at")?,
        updated_at: r.try_get("updated_at")?,
        applied,
    })
}

/// Change rows of a branch (all, or `only`), oldest first; `for_update` locks them.
async fn load_change_rows(
    conn: &mut PgConnection,
    p: &Principal,
    branch: Uuid,
    only: Option<&[Uuid]>,
    for_update: bool,
) -> Result<Vec<ChangeRow>> {
    let mut qb = QueryBuilder::<Postgres>::new(format!(
        "SELECT {CHANGE_COLS} FROM memory_branch_changes bc WHERE bc.tenant_id = "
    ));
    qb.push_bind(p.tenant_id)
        .push(" AND bc.branch_id = ")
        .push_bind(branch);
    if let Some(ids) = only {
        qb.push(" AND bc.id = ANY(")
            .push_bind(ids.to_vec())
            .push(")");
    }
    qb.push(" ORDER BY bc.created_at, bc.id");
    if for_update {
        qb.push(" FOR UPDATE");
    }
    qb.build()
        .fetch_all(conn)
        .await?
        .iter()
        .map(change_from_row)
        .collect()
}

/// The branch's view of its changed memories that `p` may read now, by change id
/// (embedding kept: the merge needs it).
async fn branch_views(
    conn: &mut PgConnection,
    p: &Principal,
    branch: Uuid,
    only: Option<&[Uuid]>,
) -> Result<HashMap<Uuid, Memory>> {
    let mut qb = QueryBuilder::<Postgres>::new(format!("SELECT {VER_COLS}, m.change_id FROM "));
    push_branch_relation(&mut qb, p.tenant_id, branch);
    push_relation_readable(&mut qb, p);
    qb.push(" AND m.change_id IS NOT NULL");
    if let Some(ids) = only {
        qb.push(" AND m.change_id = ANY(")
            .push_bind(ids.to_vec())
            .push(")");
    }
    let mut out = HashMap::new();
    for r in qb.build().fetch_all(conn).await? {
        out.insert(r.try_get("change_id")?, memory_from_row(&r)?);
    }
    Ok(out)
}

/// Captured versions of `targets` in the snapshot that `p` may read now, by memory id.
async fn readable_base(
    conn: &mut PgConnection,
    p: &Principal,
    snapshot: Uuid,
    targets: &[Uuid],
) -> Result<HashMap<Uuid, Memory>> {
    if targets.is_empty() {
        return Ok(HashMap::new());
    }
    let mut qb = QueryBuilder::<Postgres>::new(format!(
        "SELECT {VER_COLS} FROM memory_snapshot_items si \
         JOIN memory_versions m ON m.tenant_id = si.tenant_id \
           AND m.memory_id = si.memory_id AND m.version = si.version \
         JOIN memories c ON c.tenant_id = si.tenant_id AND c.id = si.memory_id"
    ));
    push_items_base(&mut qb, p, snapshot);
    qb.push(" AND si.memory_id = ANY(")
        .push_bind(targets.to_vec())
        .push(")");
    let mut out = HashMap::new();
    for r in qb.build().fetch_all(conn).await? {
        let m = memory_from_row(&r)?;
        out.insert(m.id, m);
    }
    Ok(out)
}

/// Live memories (not deleted, not expired at `now`) among `ids` that `p` may read now;
/// `for_update` locks the rows (whether or not they are readable).
async fn current_live(
    conn: &mut PgConnection,
    p: &Principal,
    ids: &[Uuid],
    now: DateTime<Utc>,
    for_update: bool,
) -> Result<HashMap<Uuid, Memory>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let mut qb = QueryBuilder::<Postgres>::new(format!(
        "SELECT {MEM_COLS} FROM memories m WHERE m.tenant_id = "
    ));
    qb.push_bind(p.tenant_id)
        .push(" AND m.id = ANY(")
        .push_bind(ids.to_vec())
        .push(") ORDER BY m.id");
    if for_update {
        qb.push(" FOR UPDATE");
    }
    let mut out = HashMap::new();
    for r in qb.build().fetch_all(conn).await? {
        let m = memory_from_row(&r)?;
        let live = m.deleted_at.is_none() && m.expires_at.is_none_or(|e| e > now);
        if live && p.can_read(m.agent_id, m.visibility) {
            out.insert(m.id, m);
        }
    }
    Ok(out)
}

/// Readable live memories whose fact has the same entity and attribute as one of
/// `facts` (case-insensitive) but another value, by the index into `facts`.
async fn fact_conflicts(
    conn: &mut PgConnection,
    p: &Principal,
    now: DateTime<Utc>,
    facts: &[(Fact, Option<Uuid>)],
) -> Result<Vec<Vec<Uuid>>> {
    let mut out = vec![Vec::new(); facts.len()];
    if facts.is_empty() {
        return Ok(out);
    }
    let entities: Vec<String> = facts.iter().map(|(f, _)| f.entity.to_lowercase()).collect();
    let attributes: Vec<String> = facts
        .iter()
        .map(|(f, _)| f.attribute.to_lowercase())
        .collect();
    let mut qb = QueryBuilder::<Postgres>::new(
        "SELECT m.id, lower(m.fact_entity) AS e, lower(m.fact_attribute) AS a, m.fact_value \
         FROM memories m WHERE m.tenant_id = ",
    );
    qb.push_bind(p.tenant_id)
        .push(" AND m.deleted_at IS NULL AND (m.expires_at IS NULL OR m.expires_at > ")
        .push_bind(now)
        .push(")");
    if !p.role.is_admin() {
        qb.push(" AND (m.agent_id = ")
            .push_bind(p.agent_id)
            .push(" OR m.visibility = 'tenant')");
    }
    qb.push(" AND (lower(m.fact_entity), lower(m.fact_attribute)) IN (SELECT * FROM unnest(")
        .push_bind(entities)
        .push("::text[], ")
        .push_bind(attributes)
        .push("::text[])) ORDER BY m.id");
    let rows = qb.build().fetch_all(conn).await?;
    for r in &rows {
        let id: Uuid = r.try_get("id")?;
        let e: String = r.try_get("e")?;
        let a: String = r.try_get("a")?;
        let v: String = r.try_get("fact_value")?;
        for (i, (f, exclude)) in facts.iter().enumerate() {
            if f.entity.to_lowercase() == e
                && f.attribute.to_lowercase() == a
                && f.value != v
                && *exclude != Some(id)
                && out[i].len() < MAX_FACT_CONFLICTS
            {
                out[i].push(id);
            }
        }
    }
    Ok(out)
}

/// Bytes a change stores (counted against the branch quota).
fn stored_bytes(m: &Memory, content: bool) -> i64 {
    let json_len = |v: &Value| serde_json::to_string(v).map(|s| s.len()).unwrap_or(0);
    let mut n = json_len(&m.metadata) + json_len(&m.provenance);
    if content {
        n += m.content.len() + m.embedding.as_ref().map_or(0, |e| e.len() * 4);
    }
    if let Some(f) = &m.fact {
        n += f.entity.len() + f.attribute.len() + f.value.len();
    }
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// Fails unless the branch stays within its change-count and byte quotas after replacing
/// `old_bytes` with `new_bytes` (`new_row`: one more change).
async fn check_quota(
    conn: &mut PgConnection,
    p: &Principal,
    branch: Uuid,
    quotas: BranchQuotas,
    new_row: bool,
    old_bytes: i64,
    new_bytes: i64,
) -> Result<()> {
    let row = sqlx::query(
        "SELECT count(*) AS n, COALESCE(sum(stored_bytes), 0)::bigint AS bytes \
         FROM memory_branch_changes WHERE tenant_id = $1 AND branch_id = $2",
    )
    .bind(p.tenant_id)
    .bind(branch)
    .fetch_one(conn)
    .await?;
    let n: i64 = row.try_get("n")?;
    let bytes: i64 = row.try_get("bytes")?;
    if new_row && n >= i64::from(quotas.max_changes) {
        return Err(StoreError::Conflict {
            code: "branch_quota_exceeded",
            message: format!("a branch may hold at most {} changes", quotas.max_changes),
        });
    }
    let after = bytes - old_bytes + new_bytes;
    if u64::try_from(after).unwrap_or(0) > quotas.max_bytes {
        return Err(StoreError::Conflict {
            code: "branch_quota_exceeded",
            message: format!(
                "a branch may store at most {} bytes of changes",
                quotas.max_bytes
            ),
        });
    }
    Ok(())
}

fn may_change(b: &BranchRow, p: &Principal) -> Result<()> {
    if !p.role.can_write() {
        return Err(StoreError::Forbidden(
            "changing a branch requires the writer or admin role".into(),
        ));
    }
    if b.created_by != p.agent_id {
        return Err(StoreError::Forbidden(
            "only the branch's creator may change it".into(),
        ));
    }
    Ok(())
}

/// Provenance of a merged branch-local memory: the branch's provenance plus where it
/// came from (ids only).
fn merged_provenance(prov: &Value, branch: &BranchRow, change: Uuid) -> Value {
    let mut out = match prov {
        Value::Object(o) => o.clone(),
        _ => Default::default(),
    };
    out.insert(
        "cognivex_branch".into(),
        json!({ "branch_id": branch.id, "snapshot_id": branch.snapshot_id, "change_id": change }),
    );
    Value::Object(out)
}

/// The decision for one change, computed from rows already authorized for `p`.
struct Decision {
    entry: BranchComparisonEntry,
    /// Fields the merge writes (`override`).
    write: Vec<String>,
}

fn decide(
    branch: &BranchRow,
    c: &ChangeRow,
    base: Option<&Memory>,
    view: Option<&Memory>,
    current: Option<&Memory>,
) -> Option<Decision> {
    // Overrides and hides of captured memories the caller cannot read now are omitted.
    if c.kind != BranchChangeKind::Add && base.is_none() {
        return None;
    }
    let mut entry = BranchComparisonEntry {
        change_id: c.id,
        kind: c.kind,
        action: merge_action(c.kind),
        memory_id: c.target_id,
        base_version: c.base_version,
        current_version: current.map(|m| m.version),
        state: MergeState::Ready,
        fields: Vec::new(),
        authoritative_changed: Vec::new(),
        fact_conflicts: Vec::new(),
        token: None,
    };
    let mut write = Vec::new();
    match c.kind {
        BranchChangeKind::Add => {
            view?;
        }
        BranchChangeKind::Override => {
            let (base, view) = (base?, view?);
            let tw = three_way(base, view, current);
            write = tw
                .fields_to_write()
                .into_iter()
                .map(str::to_string)
                .collect();
            entry.state = tw.state;
            entry.fields = tw.fields;
            entry.authoritative_changed = tw.authoritative_changed;
        }
        BranchChangeKind::Hide => {
            entry.state = hide_state(c.base_version.unwrap_or(0), current.map(|m| m.version));
        }
    }
    if c.applied.is_some() {
        entry.state = MergeState::Applied;
    }
    if entry.state.approvable() {
        entry.token = Some(merge_token(&TokenInput {
            branch_id: branch.id,
            change_id: c.id,
            revision: c.revision,
            base_version: c.base_version,
            current_version: entry.current_version,
            state: entry.state,
        }));
    }
    Some(Decision { entry, write })
}

/// Maps a foreign-key violation (23503) to `err`.
pub(crate) fn fk_violation(e: StoreError, err: StoreError) -> StoreError {
    match &e {
        StoreError::Database(sqlx::Error::Database(db))
            if db.code().as_deref() == Some("23503") =>
        {
            err
        }
        _ => e,
    }
}

impl Store {
    /// Creates a branch of a snapshot the caller may open. Writers and admins.
    pub async fn create_branch(
        &self,
        ctx: &Ctx,
        req: &CreateBranchRequest,
        quotas: BranchQuotas,
    ) -> Result<Branch> {
        let p = &ctx.principal;
        if !p.role.can_write() {
            return Err(StoreError::Forbidden(
                "creating branches requires the writer or admin role".into(),
            ));
        }
        let mut tx = self.begin_scoped(p).await?;
        open_snapshot(&mut tx, p, req.snapshot_id).await?;
        lock_key(&mut tx, &format!("branches:{}", p.tenant_id)).await?;
        let n: i64 =
            sqlx::query_scalar("SELECT count(*) FROM memory_branches WHERE tenant_id = $1")
                .bind(p.tenant_id)
                .fetch_one(&mut *tx)
                .await?;
        if n >= i64::from(quotas.max_per_tenant) {
            return Err(StoreError::Conflict {
                code: "branch_quota_exceeded",
                message: format!(
                    "a tenant may have at most {} branches; delete one first",
                    quotas.max_per_tenant
                ),
            });
        }
        let id = Uuid::now_v7();
        let ts = db_now(&mut tx, None).await?;
        let row = sqlx::query(
            "INSERT INTO memory_branches AS b (tenant_id, id, snapshot_id, name, description, \
             created_by, created_at, updated_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $7) \
             ON CONFLICT (tenant_id, created_by, name) DO NOTHING \
             RETURNING b.id, b.name, b.description, b.snapshot_id, b.created_by, \
             b.created_at, b.updated_at",
        )
        .bind(p.tenant_id)
        .bind(id)
        .bind(req.snapshot_id)
        .bind(&req.name)
        .bind(&req.description)
        .bind(p.agent_id)
        .bind(ts)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| StoreError::Conflict {
            code: "branch_name_taken",
            message: format!("you already have a branch named `{}`", req.name),
        })?;
        let b = branch_from_row(&row)?;
        audit::write(
            &mut tx,
            &AuditEvent::success(ctx, "branch.create", Some(id))
                .resource("branch")
                .with_details(json!({ "snapshot_id": req.snapshot_id })),
        )
        .await?;
        tx.commit().await?;
        Ok(b.view(Default::default()))
    }

    /// The caller's branches (admins: the tenant's), newest first.
    pub async fn list_branches(&self, ctx: &Ctx) -> Result<Vec<Branch>> {
        let p = &ctx.principal;
        let (mut tx, _) = self.begin_read(p, false).await?;
        let mut qb = QueryBuilder::<Postgres>::new(format!(
            "SELECT {BRANCH_COLS} FROM memory_branches b WHERE b.tenant_id = "
        ));
        qb.push_bind(p.tenant_id);
        if !p.role.is_admin() {
            qb.push(" AND b.created_by = ").push_bind(p.agent_id);
        }
        qb.push(" ORDER BY b.created_at DESC, b.id LIMIT 1000");
        let rows = qb
            .build()
            .fetch_all(&mut *tx)
            .await?
            .iter()
            .map(branch_from_row)
            .collect::<Result<Vec<_>>>()?;
        let ids: Vec<Uuid> = rows.iter().map(|b| b.id).collect();
        let counts = branch_counts(&mut tx, p, &ids).await?;
        tx.commit().await?;
        Ok(rows
            .iter()
            .map(|b| b.view(counts.get(&b.id).copied().unwrap_or_default()))
            .collect())
    }

    /// One branch (404 unless the caller may open it and its snapshot now).
    pub async fn get_branch(&self, ctx: &Ctx, id: Uuid) -> Result<Branch> {
        with_retry(|| async {
            let p = &ctx.principal;
            let (mut tx, _) = self.begin_read(p, false).await?;
            let b = open_branch_checked(&mut tx, p, id).await?;
            let counts = branch_counts(&mut tx, p, &[id]).await?;
            tx.commit().await?;
            Ok(b.view(counts.get(&id).copied().unwrap_or_default()))
        })
        .await
    }

    /// Deletes a branch and its changes (creator or admin). Authoritative memories and
    /// the snapshot are never touched.
    pub async fn delete_branch(&self, ctx: &Ctx, id: Uuid) -> Result<()> {
        let p = &ctx.principal;
        let mut tx = self.begin_scoped(p).await?;
        // Like every branch read and write, deleting re-opens the branch and its
        // snapshot (AGENTS.md invariant 28): a creator who can no longer open the
        // snapshot gets 404; a tenant admin can still delete the branch.
        open_branch_checked(&mut tx, p, id).await?;
        let n: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM memory_branch_changes WHERE tenant_id = $1 AND branch_id = $2",
        )
        .bind(p.tenant_id)
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM memory_branches WHERE tenant_id = $1 AND id = $2")
            .bind(p.tenant_id)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        audit::write(
            &mut tx,
            &AuditEvent::success(ctx, "branch.delete", Some(id))
                .resource("branch")
                .with_details(json!({ "changes": n })),
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Adds, overrides or hides in a branch (its creator, writer or admin). A captured
    /// memory has at most one change: a new override or hide replaces it (revision + 1).
    /// Embeddings of new content must already be resolved by the caller.
    pub async fn write_branch_change(
        &self,
        ctx: &Ctx,
        branch: Uuid,
        req: &BranchChangeRequest,
        quotas: BranchQuotas,
    ) -> Result<BranchChange> {
        let p = &ctx.principal;
        let mut tx = self.begin_scoped(p).await?;
        let b = open_branch_checked(&mut tx, p, branch).await?;
        may_change(&b, p)?;
        lock_key(&mut tx, &format!("branch:{}:{}", p.tenant_id, branch)).await?;
        let ts = db_now(&mut tx, None).await?;

        let change_id = match req.kind {
            BranchChangeKind::Add => {
                let m = req
                    .memory
                    .as_ref()
                    .ok_or_else(|| StoreError::Invalid("memory is required for `add`".into()))?;
                let fact = m.fact.as_ref().map(Fact::canonical);
                let view = Memory {
                    id: Uuid::nil(),
                    tenant_id: p.tenant_id,
                    agent_id: p.agent_id,
                    user_id: m.user_id.clone(),
                    memory_type: m.memory_type,
                    content: m.content.clone(),
                    metadata: m.metadata.clone().unwrap_or_else(empty_object),
                    embedding: m.embedding.clone(),
                    embedding_dim: None,
                    embedding_model: None,
                    embedding_model_version: None,
                    source: m.source.clone(),
                    provenance: m.provenance.clone().unwrap_or_else(empty_object),
                    confidence: m.confidence.unwrap_or(1.0),
                    importance: m.importance.unwrap_or(0.5),
                    visibility: m.visibility.unwrap_or_default(),
                    occurred_at: m.occurred_at,
                    valid_from: m.valid_from.unwrap_or(ts),
                    valid_to: m.valid_to,
                    fact: fact.clone(),
                    expires_at: None,
                    version: 1,
                    created_at: ts,
                    updated_at: ts,
                    deleted_at: None,
                };
                let bytes = stored_bytes(&view, true);
                check_quota(&mut tx, p, branch, quotas, true, 0, bytes).await?;
                let id = Uuid::now_v7();
                sqlx::query(
                    "INSERT INTO memory_branch_changes (tenant_id, branch_id, snapshot_id, id, \
                     kind, created_by, created_at, updated_at, memory_type, content, metadata, \
                     embedding, embedding_dim, embedding_model, embedding_model_version, \
                     user_id, source, provenance, confidence, importance, visibility, \
                     occurred_at, valid_from, valid_to, fact_entity, fact_attribute, \
                     fact_value, stored_bytes) VALUES ($1, $2, $3, $4, 'add', $5, $6, $6, $7, \
                     $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21, $22, \
                     $23, $24, $25, $26)",
                )
                .bind(p.tenant_id)
                .bind(branch)
                .bind(b.snapshot_id)
                .bind(id)
                .bind(p.agent_id)
                .bind(ts)
                .bind(m.memory_type.as_str())
                .bind(&m.content)
                .bind(&view.metadata)
                .bind(m.embedding.clone().map(pgvector::Vector::from))
                .bind(m.embedding.as_ref().map(|e| e.len() as i32))
                .bind(m.embedding.as_ref().and(m.embedding_model.clone()))
                .bind(m.embedding.as_ref().and(m.embedding_model_version.clone()))
                .bind(&m.user_id)
                .bind(&m.source)
                .bind(&view.provenance)
                .bind(view.confidence)
                .bind(view.importance)
                .bind(view.visibility.as_str())
                .bind(view.occurred_at)
                .bind(view.valid_from)
                .bind(view.valid_to)
                .bind(fact.as_ref().map(|f| f.entity.clone()))
                .bind(fact.as_ref().map(|f| f.attribute.clone()))
                .bind(fact.as_ref().map(|f| f.value.clone()))
                .bind(i32::try_from(bytes).unwrap_or(i32::MAX))
                .execute(&mut *tx)
                .await?;
                id
            }
            BranchChangeKind::Override | BranchChangeKind::Hide => {
                let target = req
                    .memory_id
                    .ok_or_else(|| StoreError::Invalid("memory_id is required".into()))?;
                let base = readable_base(&mut tx, p, b.snapshot_id, &[target])
                    .await?
                    .remove(&target)
                    .ok_or(StoreError::NotFound)?;
                let existing = sqlx::query(
                    "SELECT id, applied_at IS NOT NULL AS applied, stored_bytes \
                     FROM memory_branch_changes \
                     WHERE tenant_id = $1 AND branch_id = $2 AND target_id = $3 FOR UPDATE",
                )
                .bind(p.tenant_id)
                .bind(branch)
                .bind(target)
                .fetch_optional(&mut *tx)
                .await?;
                let (old_id, old_bytes) = match &existing {
                    Some(r) => {
                        if r.try_get::<bool, _>("applied")? {
                            return Err(StoreError::Conflict {
                                code: "change_applied",
                                message: "this change was already merged; it cannot be edited"
                                    .into(),
                            });
                        }
                        (
                            Some(r.try_get::<Uuid, _>("id")?),
                            i64::from(r.try_get::<i32, _>("stored_bytes")?),
                        )
                    }
                    None => (None, 0),
                };
                // Only the fields that differ from the captured version are stored.
                let mut set = OverrideColumns::default();
                let mut bytes = 0;
                if req.kind == BranchChangeKind::Override {
                    let o = req.changes.as_ref().ok_or_else(|| {
                        StoreError::Invalid("changes are required for `override`".into())
                    })?;
                    let view = apply_override(&base, o);
                    let changed = changed_fields(&base, &view);
                    if changed.is_empty() {
                        return Err(StoreError::BadRequest {
                            code: "override_changes_nothing",
                            message: "every given field equals the captured value".into(),
                        });
                    }
                    if view.valid_to.is_some_and(|t| t <= view.valid_from) {
                        return Err(StoreError::BadRequest {
                            code: "invalid_request",
                            message: "valid_to must be after valid_from".into(),
                        });
                    }
                    set = OverrideColumns::from_view(&view, &changed, o);
                    bytes = set.bytes();
                }
                check_quota(
                    &mut tx,
                    p,
                    branch,
                    quotas,
                    old_id.is_none(),
                    old_bytes,
                    bytes,
                )
                .await?;
                let id = old_id.unwrap_or_else(Uuid::now_v7);
                set.upsert(
                    &mut tx,
                    p,
                    &b,
                    id,
                    req.kind,
                    target,
                    base.version,
                    ts,
                    bytes,
                    old_id.is_some(),
                )
                .await?;
                id
            }
        };
        sqlx::query("UPDATE memory_branches SET updated_at = $3 WHERE tenant_id = $1 AND id = $2")
            .bind(p.tenant_id)
            .bind(branch)
            .bind(ts)
            .execute(&mut *tx)
            .await?;
        let mut changes = load_changes(&mut tx, p, &b, Some(&[change_id])).await?;
        let change = changes.pop().ok_or(StoreError::NotFound)?;
        audit::write(
            &mut tx,
            &AuditEvent::success(ctx, "branch.change", Some(branch))
                .resource("branch")
                .with_details(json!({
                    "change_id": change.id,
                    "kind": change.kind.as_str(),
                    "memory_id": change.memory_id,
                    "revision": change.revision,
                })),
        )
        .await?;
        tx.commit().await?;
        Ok(change)
    }

    /// Removes a change that has not been merged (its creator). Nothing else changes.
    pub async fn revert_branch_change(&self, ctx: &Ctx, branch: Uuid, change: Uuid) -> Result<()> {
        let p = &ctx.principal;
        let mut tx = self.begin_scoped(p).await?;
        let b = open_branch_checked(&mut tx, p, branch).await?;
        may_change(&b, p)?;
        lock_key(&mut tx, &format!("branch:{}:{}", p.tenant_id, branch)).await?;
        let applied: Option<bool> = sqlx::query_scalar(
            "DELETE FROM memory_branch_changes WHERE tenant_id = $1 AND branch_id = $2 \
             AND id = $3 AND applied_at IS NULL RETURNING false",
        )
        .bind(p.tenant_id)
        .bind(branch)
        .bind(change)
        .fetch_optional(&mut *tx)
        .await?;
        if applied.is_none() {
            let exists: Option<bool> = sqlx::query_scalar(
                "SELECT true FROM memory_branch_changes \
                 WHERE tenant_id = $1 AND branch_id = $2 AND id = $3",
            )
            .bind(p.tenant_id)
            .bind(branch)
            .bind(change)
            .fetch_optional(&mut *tx)
            .await?;
            return Err(if exists.is_some() {
                StoreError::Conflict {
                    code: "change_applied",
                    message: "this change was already merged; it cannot be reverted".into(),
                }
            } else {
                StoreError::NotFound
            });
        }
        let ts = db_now(&mut tx, None).await?;
        sqlx::query("UPDATE memory_branches SET updated_at = $3 WHERE tenant_id = $1 AND id = $2")
            .bind(p.tenant_id)
            .bind(branch)
            .bind(ts)
            .execute(&mut *tx)
            .await?;
        audit::write(
            &mut tx,
            &AuditEvent::success(ctx, "branch.revert", Some(branch))
                .resource("branch")
                .with_details(json!({ "change_id": change })),
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// The branch's changes the caller may still see, oldest first.
    pub async fn branch_changes(&self, ctx: &Ctx, branch: Uuid) -> Result<Vec<BranchChange>> {
        with_retry(|| async {
            let p = &ctx.principal;
            let (mut tx, _) = self.begin_read(p, false).await?;
            let b = open_branch_checked(&mut tx, p, branch).await?;
            let changes = load_changes(&mut tx, p, &b, None).await?;
            if self.audit_reads() {
                let ids: Vec<Uuid> = changes.iter().map(|c| c.id).collect();
                audit::write(
                    &mut tx,
                    &AuditEvent::success(ctx, "branch.list_changes", Some(branch))
                        .resource("branch")
                        .with_details(json!({ "returned_ids": ids })),
                )
                .await?;
            }
            tx.commit().await?;
            Ok(changes)
        })
        .await
    }

    /// The branch's memories the caller may read now (captured ones with overrides
    /// applied, hidden ones removed, branch-local ones added), keyset-paginated by id.
    pub async fn branch_memories(
        &self,
        ctx: &Ctx,
        branch: Uuid,
        cursor: Option<Uuid>,
        limit: u32,
    ) -> Result<(Vec<BranchMemory>, Option<Uuid>)> {
        with_retry(|| async {
            let p = &ctx.principal;
            let (mut tx, _) = self.begin_read(p, false).await?;
            open_branch_checked(&mut tx, p, branch).await?;
            let mut qb = QueryBuilder::<Postgres>::new(format!(
                "SELECT {VER_COLS}, m.origin, m.change_id FROM "
            ));
            push_branch_relation(&mut qb, p.tenant_id, branch);
            push_relation_readable(&mut qb, p);
            if let Some(c) = cursor {
                qb.push(" AND m.memory_id > ").push_bind(c);
            }
            qb.push(" ORDER BY m.memory_id LIMIT ")
                .push_bind(i64::from(limit) + 1);
            let rows = qb.build().fetch_all(&mut *tx).await?;
            let mut items = Vec::with_capacity(rows.len());
            for r in &rows {
                let origin: String = r.try_get("origin")?;
                items.push(BranchMemory {
                    memory: strip_embedding(memory_from_row(r)?, false),
                    origin: match origin.as_str() {
                        "overridden" => BranchMemoryOrigin::Overridden,
                        "added" => BranchMemoryOrigin::Added,
                        _ => BranchMemoryOrigin::Base,
                    },
                    change_id: r.try_get("change_id")?,
                });
            }
            let next = if items.len() > limit as usize {
                items.truncate(limit as usize);
                items.last().map(|i| i.memory.id)
            } else {
                None
            };
            if self.audit_reads() {
                let ids: Vec<Uuid> = items.iter().map(|i| i.memory.id).collect();
                audit::write(
                    &mut tx,
                    &AuditEvent::success(ctx, "branch.list_memories", Some(branch))
                        .resource("branch")
                        .with_details(json!({ "returned_ids": ids })),
                )
                .await?;
            }
            tx.commit().await?;
            Ok((items, next))
        })
        .await
    }

    /// Three-way comparison of every change the caller may see (base snapshot version,
    /// branch, current authoritative memory), with a merge token for approvable ones.
    /// Read-only; one snapshot and one reference time.
    pub async fn compare_branch(&self, ctx: &Ctx, branch: Uuid) -> Result<BranchCompareResponse> {
        with_retry(|| async {
            let p = &ctx.principal;
            let (mut tx, now) = self.begin_read(p, false).await?;
            let b = open_branch_checked(&mut tx, p, branch).await?;
            let decisions = decide_all(&mut tx, p, &b, None, now, false).await?;
            let entries: Vec<BranchComparisonEntry> =
                decisions.into_iter().map(|(_, d)| d.entry).collect();
            if self.audit_reads() {
                let ids: Vec<Uuid> = entries.iter().map(|e| e.change_id).collect();
                audit::write(
                    &mut tx,
                    &AuditEvent::success(ctx, "branch.compare", Some(branch))
                        .resource("branch")
                        .with_details(json!({ "change_ids": ids })),
                )
                .await?;
            }
            tx.commit().await?;
            Ok(BranchCompareResponse {
                branch_id: branch,
                snapshot_id: b.snapshot_id,
                reference_time: now,
                entries,
            })
        })
        .await
    }

    /// Applies the selected changes in ONE transaction, each only if its decision (state
    /// and token) recomputed under row locks still matches what the approver saw. All or
    /// nothing. The approver must be able to open the branch (creator or admin), hold the
    /// writer role, and have modify rights on every memory updated or deleted.
    pub async fn merge_branch(
        &self,
        ctx: &Ctx,
        branch: Uuid,
        req: &MergeBranchRequest,
    ) -> Result<MergeBranchResponse> {
        let p = &ctx.principal;
        if !p.role.can_write() {
            return Err(StoreError::Forbidden(
                "merging requires the writer or admin role".into(),
            ));
        }
        let mut tx = self.begin_scoped(p).await?;
        let b = open_branch_checked(&mut tx, p, branch).await?;
        lock_key(&mut tx, &format!("branch:{}:{}", p.tenant_id, branch)).await?;
        let now = db_now(&mut tx, None).await?;
        let ids: Vec<Uuid> = req.items.iter().map(|i| i.change_id).collect();
        let decisions = decide_all(&mut tx, p, &b, Some(&ids), now, true).await?;
        let by_id: HashMap<Uuid, usize> = decisions
            .iter()
            .enumerate()
            .map(|(i, (c, _))| (c.id, i))
            .collect();
        let views = branch_views(&mut tx, p, branch, Some(&ids)).await?;
        let reason = req
            .change_reason
            .clone()
            .unwrap_or_else(|| format!("merged from branch {}", b.id));

        let mut applied = Vec::with_capacity(req.items.len());
        for item in &req.items {
            let i = *by_id.get(&item.change_id).ok_or(StoreError::NotFound)?;
            let (c, d) = &decisions[i];
            if d.entry.state == MergeState::Applied {
                return Err(StoreError::Conflict {
                    code: "change_applied",
                    message: format!("change {} was already merged", c.id),
                });
            }
            if !d.entry.state.approvable() {
                return Err(StoreError::Conflict {
                    code: "merge_not_approvable",
                    message: format!("change {} is {:?} now; compare again", c.id, d.entry.state),
                });
            }
            if d.entry.token.as_deref() != Some(item.token.as_str()) {
                return Err(StoreError::Conflict {
                    code: "merge_token_mismatch",
                    message: format!(
                        "change {}: the change or its memory changed since compare; \
                         compare again",
                        c.id
                    ),
                });
            }
            let view = views.get(&c.id);
            let (memory_id, version) = match c.kind {
                BranchChangeKind::Add => {
                    let v = view.ok_or(StoreError::NotFound)?;
                    merge_create(&mut tx, ctx, &b, c.id, v, &reason).await?
                }
                BranchChangeKind::Override => {
                    let v = view.ok_or(StoreError::NotFound)?;
                    let target = c.target_id.ok_or(StoreError::NotFound)?;
                    merge_update(&mut tx, ctx, &b, c.id, target, v, &d.write, &reason).await?
                }
                BranchChangeKind::Hide => {
                    let target = c.target_id.ok_or(StoreError::NotFound)?;
                    merge_delete(&mut tx, ctx, &b, c.id, target, &reason).await?
                }
            };
            sqlx::query(
                "UPDATE memory_branch_changes SET applied_at = $4, applied_by = $5, \
                 applied_memory_id = $6, applied_version = $7 \
                 WHERE tenant_id = $1 AND branch_id = $2 AND id = $3 AND applied_at IS NULL",
            )
            .bind(p.tenant_id)
            .bind(branch)
            .bind(c.id)
            .bind(now)
            .bind(p.agent_id)
            .bind(memory_id)
            .bind(version)
            .execute(&mut *tx)
            .await?;
            applied.push(MergeApplied {
                change_id: c.id,
                action: d.entry.action,
                memory_id,
                version,
            });
        }
        sqlx::query("UPDATE memory_branches SET updated_at = $3 WHERE tenant_id = $1 AND id = $2")
            .bind(p.tenant_id)
            .bind(branch)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        audit::write(
            &mut tx,
            &AuditEvent::success(ctx, "branch.merge", Some(branch))
                .resource("branch")
                .with_details(json!({
                    "applied": applied.len(),
                    "change_ids": ids,
                    "memory_ids": applied.iter().map(|a| a.memory_id).collect::<Vec<_>>(),
                })),
        )
        .await?;
        tx.commit().await?;
        Ok(MergeBranchResponse {
            branch_id: branch,
            applied,
        })
    }
}

/// Every change of the branch the caller may see (or `only` those), with its decision.
/// `lock` locks the change rows and the memories they target (merge).
async fn decide_all(
    conn: &mut PgConnection,
    p: &Principal,
    b: &BranchRow,
    only: Option<&[Uuid]>,
    now: DateTime<Utc>,
    lock: bool,
) -> Result<Vec<(ChangeRow, Decision)>> {
    let rows = load_change_rows(&mut *conn, p, b.id, only, lock).await?;
    if let Some(ids) = only
        && rows.len() != ids.len()
    {
        return Err(StoreError::NotFound);
    }
    let targets: Vec<Uuid> = rows.iter().filter_map(|c| c.target_id).collect();
    let base = readable_base(&mut *conn, p, b.snapshot_id, &targets).await?;
    let current = current_live(&mut *conn, p, &targets, now, lock).await?;
    let views = branch_views(&mut *conn, p, b.id, only).await?;
    let mut out = Vec::with_capacity(rows.len());
    for c in rows {
        let t = c.target_id;
        let d = decide(
            b,
            &c,
            t.and_then(|t| base.get(&t)),
            views.get(&c.id),
            t.and_then(|t| current.get(&t)),
        );
        match d {
            Some(d) => out.push((c, d)),
            // An explicitly selected change the caller cannot see is "not found".
            None if only.is_some() => return Err(StoreError::NotFound),
            None => {}
        }
    }
    // Structured-fact conflicts of added and overridden facts (informational).
    let facts: Vec<(usize, Fact, Option<Uuid>)> = out
        .iter()
        .enumerate()
        .filter(|(_, (c, _))| c.kind != BranchChangeKind::Hide)
        .filter_map(|(i, (c, _))| {
            views
                .get(&c.id)
                .and_then(|v| v.fact.clone())
                .map(|f| (i, f, c.target_id))
        })
        .collect();
    let pairs: Vec<(Fact, Option<Uuid>)> = facts.iter().map(|(_, f, t)| (f.clone(), *t)).collect();
    let found = fact_conflicts(&mut *conn, p, now, &pairs).await?;
    for ((i, _, _), ids) in facts.iter().zip(found) {
        out[*i].1.entry.fact_conflicts = ids;
    }
    Ok(out)
}

/// Every change the caller may see, as API objects (or `only` these).
async fn load_changes(
    conn: &mut PgConnection,
    p: &Principal,
    b: &BranchRow,
    only: Option<&[Uuid]>,
) -> Result<Vec<BranchChange>> {
    let rows = load_change_rows(&mut *conn, p, b.id, only, false).await?;
    let hide_targets: Vec<Uuid> = rows
        .iter()
        .filter(|c| c.kind == BranchChangeKind::Hide)
        .filter_map(|c| c.target_id)
        .collect();
    let hidden_readable: HashSet<Uuid> = readable_base(&mut *conn, p, b.snapshot_id, &hide_targets)
        .await?
        .into_keys()
        .collect();
    let mut views = branch_views(&mut *conn, p, b.id, only).await?;
    let mut out = Vec::with_capacity(rows.len());
    for c in rows {
        let memory = match c.kind {
            BranchChangeKind::Hide => {
                if !c.target_id.is_some_and(|t| hidden_readable.contains(&t)) {
                    continue;
                }
                None
            }
            _ => match views.remove(&c.id) {
                Some(m) => Some(strip_embedding(m, false)),
                None => continue,
            },
        };
        out.push(BranchChange {
            id: c.id,
            kind: c.kind,
            memory_id: c.target_id,
            base_version: c.base_version,
            revision: c.revision,
            created_at: c.created_at,
            updated_at: c.updated_at,
            memory,
            applied: c.applied,
        });
    }
    Ok(out)
}

/// Override columns to store: only fields that differ from the captured version.
#[derive(Default)]
struct OverrideColumns {
    content: Option<String>,
    metadata: Option<Value>,
    embedding: Option<Vec<f32>>,
    embedding_model: Option<String>,
    embedding_model_version: Option<String>,
    confidence: Option<f32>,
    importance: Option<f32>,
    occurred_at: Option<DateTime<Utc>>,
    valid_from: Option<DateTime<Utc>>,
    valid_to: Option<DateTime<Utc>>,
    fact: Option<Fact>,
}

impl OverrideColumns {
    fn from_view(
        view: &Memory,
        changed: &[&str],
        o: &persistora_core::api::BranchOverride,
    ) -> Self {
        let has = |f: &str| changed.contains(&f);
        let content = has("content");
        Self {
            content: content.then(|| view.content.clone()),
            metadata: has("metadata").then(|| view.metadata.clone()),
            embedding: if content { o.embedding.clone() } else { None },
            embedding_model: if content && o.embedding.is_some() {
                o.embedding_model.clone()
            } else {
                None
            },
            embedding_model_version: if content && o.embedding.is_some() {
                o.embedding_model_version.clone()
            } else {
                None
            },
            confidence: has("confidence").then_some(view.confidence),
            importance: has("importance").then_some(view.importance),
            occurred_at: if has("occurred_at") {
                view.occurred_at
            } else {
                None
            },
            valid_from: has("valid_from").then_some(view.valid_from),
            valid_to: if has("valid_to") { view.valid_to } else { None },
            fact: if has("fact") { view.fact.clone() } else { None },
        }
    }

    fn bytes(&self) -> i64 {
        let json_len = |v: &Value| serde_json::to_string(v).map(|s| s.len()).unwrap_or(0);
        let n = self.content.as_ref().map_or(0, String::len)
            + self.metadata.as_ref().map_or(0, json_len)
            + self.embedding.as_ref().map_or(0, |e| e.len() * 4)
            + self
                .fact
                .as_ref()
                .map_or(0, |f| f.entity.len() + f.attribute.len() + f.value.len());
        i64::try_from(n).unwrap_or(i64::MAX)
    }

    #[allow(clippy::too_many_arguments)]
    async fn upsert(
        &self,
        conn: &mut PgConnection,
        p: &Principal,
        b: &BranchRow,
        id: Uuid,
        kind: BranchChangeKind,
        target: Uuid,
        base_version: i32,
        ts: DateTime<Utc>,
        bytes: i64,
        exists: bool,
    ) -> Result<()> {
        let sql = if exists {
            "UPDATE memory_branch_changes SET kind = $5, revision = revision + 1, \
             updated_at = $8, content = $9, metadata = $10, embedding = $11, \
             embedding_dim = $12, embedding_model = $13, embedding_model_version = $14, \
             confidence = $15, importance = $16, occurred_at = $17, valid_from = $18, \
             valid_to = $19, fact_entity = $20, fact_attribute = $21, fact_value = $22, \
             stored_bytes = $23 \
             WHERE tenant_id = $1 AND branch_id = $2 AND id = $4 AND target_id = $6 \
             AND base_version = $7 AND snapshot_id = $3 AND created_by = $24"
        } else {
            "INSERT INTO memory_branch_changes (tenant_id, branch_id, snapshot_id, id, kind, \
             target_id, base_version, created_by, created_at, updated_at, content, metadata, \
             embedding, embedding_dim, embedding_model, embedding_model_version, confidence, \
             importance, occurred_at, valid_from, valid_to, fact_entity, fact_attribute, \
             fact_value, stored_bytes) VALUES ($1, $2, $3, $4, $5, $6, $7, $24, $8, $8, $9, \
             $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21, $22, $23)"
        };
        let n = sqlx::query(sql)
            .bind(p.tenant_id)
            .bind(b.id)
            .bind(b.snapshot_id)
            .bind(id)
            .bind(kind.as_str())
            .bind(target)
            .bind(base_version)
            .bind(ts)
            .bind(&self.content)
            .bind(&self.metadata)
            .bind(self.embedding.clone().map(pgvector::Vector::from))
            .bind(self.embedding.as_ref().map(|e| e.len() as i32))
            .bind(&self.embedding_model)
            .bind(&self.embedding_model_version)
            .bind(self.confidence)
            .bind(self.importance)
            .bind(self.occurred_at)
            .bind(self.valid_from)
            .bind(self.valid_to)
            .bind(self.fact.as_ref().map(|f| f.entity.clone()))
            .bind(self.fact.as_ref().map(|f| f.attribute.clone()))
            .bind(self.fact.as_ref().map(|f| f.value.clone()))
            .bind(i32::try_from(bytes).unwrap_or(i32::MAX))
            .bind(p.agent_id)
            .execute(conn)
            .await?
            .rows_affected();
        if n != 1 {
            return Err(StoreError::NotFound);
        }
        Ok(())
    }
}

/// Creates the authoritative memory for an `add` (owned by the approver).
async fn merge_create(
    conn: &mut PgConnection,
    ctx: &Ctx,
    b: &BranchRow,
    change: Uuid,
    v: &Memory,
    reason: &str,
) -> Result<(Uuid, i32)> {
    let p = &ctx.principal;
    let ts = db_now(&mut *conn, None).await?;
    let id = Uuid::now_v7();
    let hash = content_hash(v.memory_type, &v.content);
    sqlx::query(
        "INSERT INTO memories (id, tenant_id, agent_id, user_id, memory_type, content, \
         metadata, embedding, embedding_dim, embedding_model, embedding_model_version, source, \
         provenance, confidence, importance, visibility, occurred_at, valid_from, valid_to, \
         expires_at, content_hash, idempotency_key, request_hash, version, created_at, \
         updated_at, fact_entity, fact_attribute, fact_value) VALUES ($1, $2, $3, $4, $5, $6, \
         $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, NULL, $20, NULL, NULL, 1, \
         $21, $21, $22, $23, $24)",
    )
    .bind(id)
    .bind(p.tenant_id)
    .bind(p.agent_id)
    .bind(&v.user_id)
    .bind(v.memory_type.as_str())
    .bind(&v.content)
    .bind(&v.metadata)
    .bind(v.embedding.clone().map(pgvector::Vector::from))
    .bind(v.embedding_dim)
    .bind(&v.embedding_model)
    .bind(&v.embedding_model_version)
    .bind(&v.source)
    .bind(merged_provenance(&v.provenance, b, change))
    .bind(v.confidence)
    .bind(v.importance)
    .bind(v.visibility.as_str())
    .bind(v.occurred_at)
    .bind(v.valid_from)
    .bind(v.valid_to)
    .bind(&hash)
    .bind(ts)
    .bind(v.fact.as_ref().map(|f| f.entity.clone()))
    .bind(v.fact.as_ref().map(|f| f.attribute.clone()))
    .bind(v.fact.as_ref().map(|f| f.value.clone()))
    .execute(&mut *conn)
    .await?;
    snapshot(
        &mut *conn,
        id,
        p.tenant_id,
        ChangeKind::Create,
        Some(p.agent_id),
        Some(reason),
        ts,
    )
    .await?;
    audit::write(
        &mut *conn,
        &AuditEvent::success(ctx, "memory.create", Some(id)).with_details(json!({
            "status": "created",
            "memory_type": v.memory_type.as_str(),
            "has_embedding": v.embedding.is_some(),
            "has_fact": v.fact.is_some(),
            "branch_id": b.id,
            "change_id": change,
        })),
    )
    .await?;
    Ok((id, 1))
}

/// Writes the branch's changed fields (`write`) onto the current memory.
#[allow(clippy::too_many_arguments)]
async fn merge_update(
    conn: &mut PgConnection,
    ctx: &Ctx,
    b: &BranchRow,
    change: Uuid,
    id: Uuid,
    v: &Memory,
    write: &[String],
    reason: &str,
) -> Result<(Uuid, i32)> {
    let p = &ctx.principal;
    let row = sqlx::query(sql!(
        "SELECT {MEM_COLS} FROM memories m WHERE m.id = $1 AND m.tenant_id = $2 \
         AND m.deleted_at IS NULL FOR UPDATE"
    ))
    .bind(id)
    .bind(p.tenant_id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or(StoreError::NotFound)?;
    let cur = memory_from_row(&row)?;
    if !p.can_read(cur.agent_id, cur.visibility) {
        return Err(StoreError::NotFound);
    }
    if !p.can_modify(cur.agent_id) {
        return Err(StoreError::Forbidden(
            "only the owning agent or an admin may modify this memory".into(),
        ));
    }
    if write.is_empty() {
        // Authoritative memory already has the branch's values: nothing to write.
        return Ok((id, cur.version));
    }
    let w = |f: &str| write.iter().any(|x| x == f);
    let mut next = cur.clone();
    let content_changed = w("content") && v.content != cur.content;
    if w("content") {
        next.content.clone_from(&v.content);
        next.embedding.clone_from(&v.embedding);
        next.embedding_dim = v.embedding_dim;
        next.embedding_model.clone_from(&v.embedding_model);
        next.embedding_model_version
            .clone_from(&v.embedding_model_version);
    }
    if w("metadata") {
        next.metadata = v.metadata.clone();
    }
    if w("fact") {
        next.fact.clone_from(&v.fact);
    }
    if w("confidence") {
        next.confidence = v.confidence;
    }
    if w("importance") {
        next.importance = v.importance;
    }
    if w("occurred_at") {
        next.occurred_at = v.occurred_at;
    }
    if w("valid_from") {
        next.valid_from = v.valid_from;
    }
    if w("valid_to") {
        next.valid_to = v.valid_to;
    }
    if next.valid_to.is_some_and(|t| t <= next.valid_from) {
        return Err(StoreError::Conflict {
            code: "merge_not_approvable",
            message: format!(
                "change {change}: merged validity would end before it starts; compare again"
            ),
        });
    }
    if w("valid_from") || w("valid_to") {
        check_superseded_validity(&mut *conn, p.tenant_id, id, next.valid_from, next.valid_to)
            .await?;
    }
    let ts = db_now(&mut *conn, Some(cur.updated_at)).await?;
    let hash = content_hash(cur.memory_type, &next.content);
    let version: i32 = sqlx::query_scalar(
        "UPDATE memories AS m SET content = $3, metadata = $4, embedding = $5, \
         embedding_dim = $6, embedding_model = $7, embedding_model_version = $8, \
         confidence = $9, importance = $10, occurred_at = $11, valid_from = $12, \
         valid_to = $13, content_hash = $14, version = m.version + 1, updated_at = $15, \
         fact_entity = $16, fact_attribute = $17, fact_value = $18 \
         WHERE m.id = $1 AND m.tenant_id = $2 RETURNING m.version",
    )
    .bind(id)
    .bind(p.tenant_id)
    .bind(&next.content)
    .bind(&next.metadata)
    .bind(next.embedding.clone().map(pgvector::Vector::from))
    .bind(next.embedding_dim)
    .bind(&next.embedding_model)
    .bind(&next.embedding_model_version)
    .bind(next.confidence)
    .bind(next.importance)
    .bind(next.occurred_at)
    .bind(next.valid_from)
    .bind(next.valid_to)
    .bind(&hash)
    .bind(ts)
    .bind(next.fact.as_ref().map(|f| f.entity.clone()))
    .bind(next.fact.as_ref().map(|f| f.attribute.clone()))
    .bind(next.fact.as_ref().map(|f| f.value.clone()))
    .fetch_one(&mut *conn)
    .await?;
    snapshot(
        &mut *conn,
        id,
        p.tenant_id,
        ChangeKind::Update,
        Some(p.agent_id),
        Some(reason),
        ts,
    )
    .await?;
    let segments = if content_changed {
        replace_segments(&mut *conn, p.tenant_id, id, &next.content, None, ts).await?
    } else {
        None
    };
    audit::write(
        &mut *conn,
        &AuditEvent::success(ctx, "memory.update", Some(id)).with_details(json!({
            "version": version,
            "content_changed": content_changed,
            "segments": segments,
            "fields": write,
            "branch_id": b.id,
            "change_id": change,
        })),
    )
    .await?;
    Ok((id, version))
}

/// Soft-deletes the memory a `hide` targets.
async fn merge_delete(
    conn: &mut PgConnection,
    ctx: &Ctx,
    b: &BranchRow,
    change: Uuid,
    id: Uuid,
    reason: &str,
) -> Result<(Uuid, i32)> {
    let p = &ctx.principal;
    let row = sqlx::query(sql!(
        "SELECT {MEM_COLS} FROM memories m WHERE m.id = $1 AND m.tenant_id = $2 \
         AND m.deleted_at IS NULL FOR UPDATE"
    ))
    .bind(id)
    .bind(p.tenant_id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or(StoreError::NotFound)?;
    let cur = memory_from_row(&row)?;
    if !p.can_read(cur.agent_id, cur.visibility) {
        return Err(StoreError::NotFound);
    }
    if !p.can_modify(cur.agent_id) {
        return Err(StoreError::Forbidden(
            "only the owning agent or an admin may delete this memory".into(),
        ));
    }
    let ts = db_now(&mut *conn, Some(cur.updated_at)).await?;
    let version: i32 = sqlx::query_scalar(
        "UPDATE memories SET deleted_at = $3, updated_at = $3, version = version + 1 \
         WHERE id = $1 AND tenant_id = $2 RETURNING version",
    )
    .bind(id)
    .bind(p.tenant_id)
    .bind(ts)
    .fetch_one(&mut *conn)
    .await?;
    snapshot(
        &mut *conn,
        id,
        p.tenant_id,
        ChangeKind::Delete,
        Some(p.agent_id),
        Some(reason),
        ts,
    )
    .await?;
    audit::write(
        &mut *conn,
        &AuditEvent::success(ctx, "memory.delete", Some(id))
            .with_details(json!({ "branch_id": b.id, "change_id": change })),
    )
    .await?;
    Ok((id, version))
}
