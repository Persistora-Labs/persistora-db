//! Writable memory branches (ADR 0015 §5): the pure parts. Applying an override to a
//! captured version, the bounded three-way comparison (base snapshot version, branch,
//! current authoritative memory), and merge tokens. No I/O; storage calls these with rows
//! it has already authorized.
//!
//! Rules:
//! - Only the eight overridable fields take part ([`OVERRIDE_FIELDS`]).
//! - Current = base version: `ready`. Otherwise, per field the branch changed:
//!   authoritative unchanged → `branch_only`; changed to the branch's value →
//!   `both_same`; changed to another value → `conflict`. Any conflict makes the change
//!   `conflict`; else `rebasable` (only `branch_only` fields are written on merge).
//! - A hide is `ready` only while the memory is at the base version (`stale` otherwise):
//!   deleting a memory that changed since the experiment started is never implied.
//! - The merge token is a hash of everything the decision depends on, so any concurrent
//!   change (to the branch change or to the memory) invalidates an earlier token.

use crate::api::{
    BranchChangeKind, BranchOverride, FieldComparison, FieldMergeStatus, MergeAction, MergeState,
};
use crate::model::{Fact, Memory};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

/// Overridable fields, in comparison order.
pub const OVERRIDE_FIELDS: [&str; 8] = [
    "content",
    "metadata",
    "fact",
    "confidence",
    "importance",
    "occurred_at",
    "valid_from",
    "valid_to",
];

/// The JSON value of an overridable field of `m`.
pub fn field_value(m: &Memory, field: &str) -> Value {
    match field {
        "content" => json!(m.content),
        "metadata" => m.metadata.clone(),
        "fact" => json!(m.fact),
        "confidence" => json!(m.confidence),
        "importance" => json!(m.importance),
        "occurred_at" => json!(m.occurred_at),
        "valid_from" => json!(m.valid_from),
        "valid_to" => json!(m.valid_to),
        _ => Value::Null,
    }
}

/// The branch's view of `base` with `o` applied (facts in canonical form). Embeddings
/// are not touched: storage decides which embedding describes the content.
pub fn apply_override(base: &Memory, o: &BranchOverride) -> Memory {
    let mut m = base.clone();
    if let Some(c) = &o.content {
        m.content.clone_from(c);
    }
    if let Some(md) = &o.metadata {
        m.metadata = md.clone();
    }
    if let Some(f) = &o.fact {
        m.fact = Some(Fact::canonical(f));
    }
    if let Some(v) = o.confidence {
        m.confidence = v;
    }
    if let Some(v) = o.importance {
        m.importance = v;
    }
    if let Some(t) = o.occurred_at {
        m.occurred_at = Some(t);
    }
    if let Some(t) = o.valid_from {
        m.valid_from = t;
    }
    if let Some(t) = o.valid_to {
        m.valid_to = Some(t);
    }
    m
}

/// Fields whose value differs between `a` and `b`, in [`OVERRIDE_FIELDS`] order.
pub fn changed_fields(a: &Memory, b: &Memory) -> Vec<&'static str> {
    OVERRIDE_FIELDS
        .into_iter()
        .filter(|f| field_value(a, f) != field_value(b, f))
        .collect()
}

/// The result of a three-way comparison.
#[derive(Debug, Clone, PartialEq)]
pub struct ThreeWay {
    pub state: MergeState,
    pub fields: Vec<FieldComparison>,
    pub authoritative_changed: Vec<String>,
}

impl ThreeWay {
    /// Fields a merge writes: those only the branch changed.
    pub fn fields_to_write(&self) -> Vec<&str> {
        self.fields
            .iter()
            .filter(|f| f.status == FieldMergeStatus::BranchOnly)
            .map(|f| f.field.as_str())
            .collect()
    }
}

/// Compares an override: `base` is the captured version, `branch` the branch's view of
/// it, `current` the live memory if the caller may read it now (`None`: deleted,
/// expired, purged or unreadable).
pub fn three_way(base: &Memory, branch: &Memory, current: Option<&Memory>) -> ThreeWay {
    let changed = changed_fields(base, branch);
    let Some(cur) = current else {
        return ThreeWay {
            state: MergeState::Unavailable,
            fields: changed
                .iter()
                .map(|f| FieldComparison {
                    field: (*f).to_string(),
                    base: field_value(base, f),
                    branch: field_value(branch, f),
                    current: Value::Null,
                    status: FieldMergeStatus::BranchOnly,
                })
                .collect(),
            authoritative_changed: Vec::new(),
        };
    };
    let same_version = cur.version == base.version;
    let mut fields = Vec::with_capacity(changed.len());
    let mut conflict = false;
    for f in &changed {
        let (b, br, c) = (
            field_value(base, f),
            field_value(branch, f),
            field_value(cur, f),
        );
        let status = if same_version || c == b {
            FieldMergeStatus::BranchOnly
        } else if c == br {
            FieldMergeStatus::BothSame
        } else {
            conflict = true;
            FieldMergeStatus::Conflict
        };
        fields.push(FieldComparison {
            field: (*f).to_string(),
            base: b,
            branch: br,
            current: c,
            status,
        });
    }
    let authoritative_changed = if same_version {
        Vec::new()
    } else {
        OVERRIDE_FIELDS
            .into_iter()
            .filter(|f| !changed.contains(f) && field_value(base, f) != field_value(cur, f))
            .map(str::to_string)
            .collect()
    };
    let state = if same_version {
        MergeState::Ready
    } else if conflict {
        MergeState::Conflict
    } else {
        MergeState::Rebasable
    };
    ThreeWay {
        state,
        fields,
        authoritative_changed,
    }
}

/// State of a hide: `ready` while the memory is at the base version.
pub fn hide_state(base_version: i32, current_version: Option<i32>) -> MergeState {
    match current_version {
        None => MergeState::Unavailable,
        Some(v) if v == base_version => MergeState::Ready,
        Some(_) => MergeState::Stale,
    }
}

/// What approving a change of this kind does.
pub fn merge_action(kind: BranchChangeKind) -> MergeAction {
    match kind {
        BranchChangeKind::Add => MergeAction::Create,
        BranchChangeKind::Override => MergeAction::Update,
        BranchChangeKind::Hide => MergeAction::Delete,
    }
}

/// Inputs of a merge decision. The token commits to all of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TokenInput {
    pub branch_id: Uuid,
    pub change_id: Uuid,
    pub revision: i32,
    pub base_version: Option<i32>,
    pub current_version: Option<i32>,
    pub state: MergeState,
}

/// Merge token: 32 hex characters of SHA-256 over the decision inputs. Not a secret (it
/// authorizes nothing by itself); it pins the approval to what the approver saw.
pub fn merge_token(t: &TokenInput) -> String {
    let mut h = Sha256::new();
    h.update(b"cognivex-branch-merge-v1\0");
    h.update(t.branch_id.as_bytes());
    h.update(t.change_id.as_bytes());
    h.update(t.revision.to_be_bytes());
    for v in [t.base_version, t.current_version] {
        match v {
            Some(n) => {
                h.update([1u8]);
                h.update(n.to_be_bytes());
            }
            None => h.update([0u8]),
        }
    }
    h.update(format!("{:?}", t.state).as_bytes());
    h.finalize()
        .iter()
        .take(16)
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{MemoryType, Visibility};
    use chrono::{TimeZone, Utc};
    use proptest::prelude::*;

    fn mem(version: i32) -> Memory {
        let t = Utc
            .with_ymd_and_hms(2026, 1, 1, 0, 0, 0)
            .single()
            .expect("time");
        Memory {
            id: Uuid::nil(),
            tenant_id: Uuid::nil(),
            agent_id: Uuid::nil(),
            user_id: None,
            memory_type: MemoryType::Semantic,
            content: "base".into(),
            metadata: json!({}),
            embedding: None,
            embedding_dim: None,
            embedding_model: None,
            embedding_model_version: None,
            source: None,
            provenance: json!({}),
            confidence: 0.5,
            importance: 0.5,
            visibility: Visibility::Tenant,
            occurred_at: None,
            valid_from: t,
            valid_to: None,
            fact: None,
            expires_at: None,
            version,
            created_at: t,
            updated_at: t,
            deleted_at: None,
        }
    }

    fn content(c: &str) -> BranchOverride {
        BranchOverride {
            content: Some(c.into()),
            ..Default::default()
        }
    }

    #[test]
    fn unchanged_authoritative_is_ready() {
        let base = mem(3);
        let branch = apply_override(&base, &content("new"));
        let tw = three_way(&base, &branch, Some(&base));
        assert_eq!(tw.state, MergeState::Ready);
        assert_eq!(tw.fields_to_write(), vec!["content"]);
        assert!(tw.authoritative_changed.is_empty());
    }

    #[test]
    fn disjoint_changes_rebase_and_overlapping_conflict() {
        let base = mem(3);
        let branch = apply_override(&base, &content("branch"));
        let mut cur = mem(4);
        cur.importance = 0.9;
        let tw = three_way(&base, &branch, Some(&cur));
        assert_eq!(tw.state, MergeState::Rebasable);
        assert_eq!(tw.authoritative_changed, vec!["importance".to_string()]);
        assert_eq!(tw.fields_to_write(), vec!["content"]);

        cur.content = "authoritative".into();
        let tw = three_way(&base, &branch, Some(&cur));
        assert_eq!(tw.state, MergeState::Conflict);
        assert!(tw.fields_to_write().is_empty());

        cur.content = "branch".into();
        let tw = three_way(&base, &branch, Some(&cur));
        assert_eq!(tw.state, MergeState::Rebasable);
        assert_eq!(tw.fields[0].status, FieldMergeStatus::BothSame);
        assert!(tw.fields_to_write().is_empty());
    }

    #[test]
    fn unavailable_and_hide() {
        let base = mem(2);
        let branch = apply_override(&base, &content("x"));
        let tw = three_way(&base, &branch, None);
        assert_eq!(tw.state, MergeState::Unavailable);
        assert!(tw.fields.iter().all(|f| f.current.is_null()));
        assert_eq!(hide_state(2, Some(2)), MergeState::Ready);
        assert_eq!(hide_state(2, Some(3)), MergeState::Stale);
        assert_eq!(hide_state(2, None), MergeState::Unavailable);
    }

    #[test]
    fn facts_compare_in_canonical_form() {
        let base = mem(1);
        let o = BranchOverride {
            fact: Some(Fact {
                entity: "  customer:acme ".into(),
                attribute: "plan".into(),
                value: "gold   tier".into(),
            }),
            ..Default::default()
        };
        let branch = apply_override(&base, &o);
        assert_eq!(
            branch.fact.as_ref().map(|f| f.value.as_str()),
            Some("gold tier")
        );
        assert_eq!(changed_fields(&base, &branch), vec!["fact"]);
    }

    fn token(rev: i32, cur: Option<i32>, state: MergeState) -> String {
        merge_token(&TokenInput {
            branch_id: Uuid::from_u128(1),
            change_id: Uuid::from_u128(2),
            revision: rev,
            base_version: Some(1),
            current_version: cur,
            state,
        })
    }

    #[test]
    fn token_pins_every_input() {
        let t = token(1, Some(1), MergeState::Ready);
        assert_eq!(t.len(), 32);
        assert_eq!(t, token(1, Some(1), MergeState::Ready), "deterministic");
        assert_ne!(t, token(2, Some(1), MergeState::Ready), "branch edit");
        assert_ne!(
            t,
            token(1, Some(2), MergeState::Ready),
            "authoritative edit"
        );
        assert_ne!(t, token(1, None, MergeState::Ready));
        assert_ne!(t, token(1, Some(1), MergeState::Rebasable));
    }

    fn arb_override() -> impl Strategy<Value = BranchOverride> {
        (
            proptest::option::of("[a-c]{1,3}"),
            proptest::option::of(0u8..=4),
            proptest::option::of(0u8..=4),
        )
            .prop_map(|(c, conf, imp)| BranchOverride {
                content: c,
                confidence: conf.map(|v| f32::from(v) / 4.0),
                importance: imp.map(|v| f32::from(v) / 4.0),
                ..Default::default()
            })
    }

    proptest! {
        /// Conflict iff some field changed on both sides to different values; a merge of
        /// a non-conflicting change yields the branch's values on the branch's fields and
        /// authoritative values everywhere else.
        #[test]
        fn three_way_is_a_sound_merge(ob in arb_override(), oc in arb_override(), bump in any::<bool>()) {
            let base = mem(1);
            let branch = apply_override(&base, &ob);
            let mut cur = apply_override(&base, &oc);
            if bump { cur.version = 2; }
            let tw = three_way(&base, &branch, Some(&cur));
            let bf = changed_fields(&base, &branch);
            let cf = changed_fields(&base, &cur);
            if !bump {
                prop_assert_eq!(tw.state, MergeState::Ready);
            } else {
                let expect_conflict = bf.iter().any(|f| cf.contains(f)
                    && field_value(&branch, f) != field_value(&cur, f));
                prop_assert_eq!(tw.state == MergeState::Conflict, expect_conflict);
                if !expect_conflict {
                    let mut merged = cur.clone();
                    for f in tw.fields_to_write() {
                        match f {
                            "content" => merged.content.clone_from(&branch.content),
                            "confidence" => merged.confidence = branch.confidence,
                            "importance" => merged.importance = branch.importance,
                            _ => {}
                        }
                    }
                    for f in OVERRIDE_FIELDS {
                        let want = if bf.contains(&f) { field_value(&branch, f) } else { field_value(&cur, f) };
                        prop_assert_eq!(field_value(&merged, f), want);
                    }
                }
            }
            prop_assert_eq!(tw.fields.len(), bf.len());
        }
    }
}
