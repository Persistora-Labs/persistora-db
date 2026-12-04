//! Deterministic memory lifecycle evaluation (no I/O).
//!
//! A lifecycle policy is structured tenant configuration: a conjunction of criteria on a
//! memory's *structured* fields (age since the last change, type, importance,
//! confidence, supersession, validity) and one action (expire, soft delete, lower
//! importance). [`evaluate`] is a pure function of the policy, the memory's fields and
//! an explicit reference time: the same inputs always give the same recommendation,
//! with one human-readable reason per criterion. It never looks at content and never
//! uses similarity, and it decides nothing: preview returns its output, and only an
//! explicit, authorized apply call changes a memory (AGENTS.md invariants 18 and 22).

use crate::api::{LifecycleAction, LifecycleChange, LifecyclePolicy};
use crate::model::MemoryType;
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use sha2::{Digest, Sha256};
use uuid::Uuid;

/// Policies per tenant.
pub const MAX_POLICIES: i64 = 50;
pub const DEFAULT_PREVIEW_LIMIT: u32 = 100;
pub const MAX_PREVIEW_LIMIT: u32 = 500;
pub const MAX_APPLY_ITEMS: usize = 100;
/// Upper bound of `unchanged_for_hours` (10 years).
pub const MAX_UNCHANGED_HOURS: u32 = 87_600;
/// Upper bound of `expire_after_hours` (1 year).
pub const MAX_EXPIRE_AFTER_HOURS: u32 = 8_760;

/// The structured fields of a live memory that a policy may look at.
#[derive(Debug, Clone, PartialEq)]
pub struct Subject {
    pub id: Uuid,
    pub version: i32,
    pub memory_type: MemoryType,
    pub importance: f32,
    pub confidence: f32,
    pub updated_at: DateTime<Utc>,
    pub valid_to: Option<DateTime<Utc>>,
    pub expires_at: Option<DateTime<Utc>>,
    /// Target of a `supersedes` relationship.
    pub superseded: bool,
}

/// A policy matched: why, and what applying it would change.
#[derive(Debug, Clone, PartialEq)]
pub struct Evaluation {
    pub reasons: Vec<String>,
    pub change: LifecycleChange,
}

fn ts(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// Importance after `lower_importance`, rounded to 4 decimals (stable, readable).
pub fn lowered_importance(importance: f32, factor: f32) -> f32 {
    ((importance * factor) * 10_000.0).round() / 10_000.0
}

/// Evaluate `policy` against `s` at `now`. `None` when any criterion fails or the action
/// would change nothing (already expiring sooner, importance already minimal).
/// Disabled policies are filtered by the caller, not here.
pub fn evaluate(policy: &LifecyclePolicy, s: &Subject, now: DateTime<Utc>) -> Option<Evaluation> {
    let m = &policy.matcher;
    let mut reasons = Vec::new();

    let threshold = now - Duration::hours(i64::from(m.unchanged_for_hours));
    if s.updated_at > threshold {
        return None;
    }
    let age_h = (now - s.updated_at).num_hours();
    reasons.push(format!(
        "unchanged for {age_h} h since {} (policy: at least {} h)",
        ts(s.updated_at),
        m.unchanged_for_hours
    ));

    if let Some(types) = &m.memory_types {
        if !types.contains(&s.memory_type) {
            return None;
        }
        let list: Vec<&str> = types.iter().map(|t| t.as_str()).collect();
        reasons.push(format!(
            "memory_type {} is one of [{}]",
            s.memory_type,
            list.join(", ")
        ));
    }
    if let Some(max) = m.max_importance {
        if s.importance > max {
            return None;
        }
        reasons.push(format!(
            "importance {} <= {max} (max_importance)",
            s.importance
        ));
    }
    if let Some(max) = m.max_confidence {
        if s.confidence > max {
            return None;
        }
        reasons.push(format!(
            "confidence {} <= {max} (max_confidence)",
            s.confidence
        ));
    }
    if let Some(want) = m.superseded {
        if s.superseded != want {
            return None;
        }
        reasons.push(if want {
            "superseded by a newer memory (target of a supersedes relationship)".to_owned()
        } else {
            "not superseded".to_owned()
        });
    }
    if let Some(want) = m.validity_ended {
        let ended = s.valid_to.is_some_and(|t| t <= now);
        if ended != want {
            return None;
        }
        reasons.push(match (want, s.valid_to) {
            (true, Some(t)) => format!("validity ended at {}", ts(t)),
            (_, Some(t)) => format!("still valid until {}", ts(t)),
            (_, None) => "still valid (no end of validity)".to_owned(),
        });
    }

    let change = match policy.action {
        LifecycleAction::Delete => LifecycleChange {
            action: LifecycleAction::Delete,
            expires_at: None,
            importance: None,
        },
        LifecycleAction::Expire => {
            let hours = policy.expire_after_hours.unwrap_or(0);
            let at = now + Duration::hours(i64::from(hours));
            if s.expires_at.is_some_and(|e| e <= at) {
                return None;
            }
            reasons.push(match s.expires_at {
                Some(e) => format!("expires_at {} would move earlier to {}", ts(e), ts(at)),
                None => format!("no expiry yet; would expire at {} (+{hours} h)", ts(at)),
            });
            LifecycleChange {
                action: LifecycleAction::Expire,
                expires_at: Some(at),
                importance: None,
            }
        }
        LifecycleAction::LowerImportance => {
            let factor = policy.importance_factor.unwrap_or(1.0);
            let new = lowered_importance(s.importance, factor);
            if new >= s.importance {
                return None;
            }
            reasons.push(format!(
                "importance would go from {} to {new} (x{factor})",
                s.importance
            ));
            LifecycleChange {
                action: LifecycleAction::LowerImportance,
                expires_at: None,
                importance: Some(new),
            }
        }
    };
    Some(Evaluation { reasons, change })
}

/// Stable recommendation id for one policy, memory and memory version. Policies are
/// immutable (only `enabled` changes), so the id identifies one exact proposal.
pub fn recommendation_id(policy_id: Uuid, memory_id: Uuid, version: i32) -> String {
    let mut h = Sha256::new();
    h.update(b"cognivex-lifecycle-v1");
    h.update(policy_id.as_bytes());
    h.update(memory_id.as_bytes());
    h.update(version.to_be_bytes());
    let d = h.finalize();
    let hex: String = d.iter().take(16).map(|b| format!("{b:02x}")).collect();
    format!("l1.{hex}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::LifecycleMatch;
    use chrono::TimeZone;
    use proptest::prelude::*;

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 3, 12, 0, 0).unwrap()
    }

    fn policy(action: LifecycleAction, m: LifecycleMatch) -> LifecyclePolicy {
        LifecyclePolicy {
            id: Uuid::from_u128(1),
            name: "p".into(),
            action,
            matcher: m,
            expire_after_hours: (action == LifecycleAction::Expire).then_some(24),
            importance_factor: (action == LifecycleAction::LowerImportance).then_some(0.5),
            enabled: true,
            created_by: None,
            created_at: now(),
            updated_at: now(),
        }
    }

    fn subject(age_h: i64) -> Subject {
        Subject {
            id: Uuid::from_u128(7),
            version: 3,
            memory_type: MemoryType::Working,
            importance: 0.2,
            confidence: 0.9,
            updated_at: now() - Duration::hours(age_h),
            valid_to: None,
            expires_at: None,
            superseded: false,
        }
    }

    fn matcher(h: u32) -> LifecycleMatch {
        LifecycleMatch {
            unchanged_for_hours: h,
            ..Default::default()
        }
    }

    #[test]
    fn age_threshold_is_inclusive() {
        let p = policy(LifecycleAction::Delete, matcher(72));
        assert!(evaluate(&p, &subject(72), now()).is_some());
        assert!(evaluate(&p, &subject(71), now()).is_none());
        let e = evaluate(&p, &subject(100), now()).unwrap();
        assert_eq!(
            e.reasons,
            vec!["unchanged for 100 h since 2026-11-29T08:00:00Z (policy: at least 72 h)"]
        );
    }

    #[test]
    fn every_criterion_must_hold_and_is_explained() {
        let m = LifecycleMatch {
            unchanged_for_hours: 1,
            memory_types: Some(vec![MemoryType::Working, MemoryType::Episodic]),
            max_importance: Some(0.3),
            max_confidence: Some(0.95),
            superseded: Some(false),
            validity_ended: Some(false),
        };
        let p = policy(LifecycleAction::Delete, m.clone());
        let e = evaluate(&p, &subject(5), now()).unwrap();
        assert_eq!(e.reasons.len(), 6, "{:?}", e.reasons);
        assert!(e.reasons[1].contains("working is one of [working, episodic]"));

        let mut s = subject(5);
        s.memory_type = MemoryType::Semantic;
        assert!(evaluate(&p, &s, now()).is_none());
        let mut s = subject(5);
        s.importance = 0.31;
        assert!(evaluate(&p, &s, now()).is_none());
        let mut s = subject(5);
        s.confidence = 0.96;
        assert!(evaluate(&p, &s, now()).is_none());
        let mut s = subject(5);
        s.superseded = true;
        assert!(evaluate(&p, &s, now()).is_none());
        let mut s = subject(5);
        s.valid_to = Some(now());
        assert!(
            evaluate(&p, &s, now()).is_none(),
            "valid_to == now has ended"
        );
    }

    #[test]
    fn validity_and_supersession_positive() {
        let m = LifecycleMatch {
            unchanged_for_hours: 0,
            superseded: Some(true),
            validity_ended: Some(true),
            ..Default::default()
        };
        let p = policy(LifecycleAction::Delete, m);
        let mut s = subject(0);
        s.superseded = true;
        s.valid_to = Some(now() - Duration::hours(1));
        let e = evaluate(&p, &s, now()).unwrap();
        assert!(e.reasons[1].starts_with("superseded"));
        assert_eq!(e.reasons[2], "validity ended at 2026-12-03T11:00:00Z");
    }

    #[test]
    fn expire_never_postpones_an_earlier_expiry() {
        let p = policy(LifecycleAction::Expire, matcher(0));
        let e = evaluate(&p, &subject(1), now()).unwrap();
        assert_eq!(e.change.expires_at, Some(now() + Duration::hours(24)));
        let mut s = subject(1);
        s.expires_at = Some(now() + Duration::hours(2));
        assert!(evaluate(&p, &s, now()).is_none());
        s.expires_at = Some(now() + Duration::hours(48));
        let e = evaluate(&p, &s, now()).unwrap();
        assert!(e.reasons.last().unwrap().contains("would move earlier"));
    }

    #[test]
    fn lower_importance_rounds_and_stops_at_zero() {
        let p = policy(LifecycleAction::LowerImportance, matcher(0));
        let e = evaluate(&p, &subject(1), now()).unwrap();
        assert_eq!(e.change.importance, Some(0.1));
        let mut s = subject(1);
        s.importance = 0.0;
        assert!(evaluate(&p, &s, now()).is_none());
        assert_eq!(lowered_importance(0.333_33, 0.5), 0.1667);
    }

    #[test]
    fn recommendation_ids_are_stable_and_distinct() {
        let a = recommendation_id(Uuid::from_u128(1), Uuid::from_u128(2), 3);
        assert_eq!(
            a,
            recommendation_id(Uuid::from_u128(1), Uuid::from_u128(2), 3)
        );
        assert!(a.starts_with("l1.") && a.len() == 35);
        assert_ne!(
            a,
            recommendation_id(Uuid::from_u128(1), Uuid::from_u128(2), 4)
        );
        assert_ne!(
            a,
            recommendation_id(Uuid::from_u128(2), Uuid::from_u128(2), 3)
        );
    }

    proptest! {
        /// Pure and deterministic; a match always explains every given criterion, and
        /// never proposes an expiry later than an existing one or a higher importance.
        #[test]
        fn evaluation_is_deterministic_and_monotone(
            age in 0i64..2000, hours in 0u32..1000, imp in 0.0f32..=1.0, conf in 0.0f32..=1.0,
            max_imp in proptest::option::of(0.0f32..=1.0),
            superseded in any::<bool>(), want_sup in proptest::option::of(any::<bool>()),
            exp_in in proptest::option::of(1i64..5000), action in 0u8..3,
        ) {
            let action = [LifecycleAction::Delete, LifecycleAction::Expire,
                LifecycleAction::LowerImportance][action as usize];
            let m = LifecycleMatch { unchanged_for_hours: hours, max_importance: max_imp,
                superseded: want_sup, ..Default::default() };
            let p = policy(action, m);
            let mut s = subject(age);
            s.importance = imp;
            s.confidence = conf;
            s.superseded = superseded;
            s.expires_at = exp_in.map(|h| now() + Duration::hours(h));
            let a = evaluate(&p, &s, now());
            prop_assert_eq!(&a, &evaluate(&p, &s, now()));
            if let Some(e) = a {
                prop_assert!(age >= i64::from(hours));
                let criteria = 1 + usize::from(max_imp.is_some()) + usize::from(want_sup.is_some());
                prop_assert!(e.reasons.len() >= criteria);
                if let (Some(new), Some(old)) = (e.change.expires_at, s.expires_at) {
                    prop_assert!(new < old);
                }
                if let Some(new) = e.change.importance {
                    prop_assert!(new < s.importance);
                }
            }
        }
    }
}
