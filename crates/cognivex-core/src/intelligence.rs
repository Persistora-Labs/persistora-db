//! Deterministic memory intelligence: conflict assessment over structured facts and
//! token-budgeted context packing. Pure functions (no I/O, no clock, no randomness):
//! storage supplies the candidates and the reference time; the same inputs always
//! produce the same output. Optional model-assisted stages may add *proposals* on top,
//! but never replace these rules or bypass authorization (docs/AI_PROVIDER_MODEL.md).

use crate::api::{
    ConflictAssessment, ConflictType, ContextConflict, ContextItem, OmissionReason, OmittedItem,
    Resolution,
};
use crate::model::{Fact, Memory};
use crate::ranking::ScoreBreakdown;
use crate::validation::normalize_content;
use chrono::{DateTime, Utc};
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

/// Basis string for assessments made by exact (case-insensitive) fact matching.
pub const BASIS_STRUCTURED: &str = "structured_fact_match";

/// Base heuristic scores (documented in docs/MEMORY_INTELLIGENCE.md). Multiplied by
/// the lower of the two source confidences. Not calibrated probabilities.
pub const SCORE_CONTRADICTION: f32 = 0.9;
pub const SCORE_DUPLICATE: f32 = 0.95;
pub const SCORE_TEMPORAL_CHANGE: f32 = 0.1;

/// A statement being checked: its fact, validity period and source confidence.
#[derive(Debug, Clone)]
pub struct Proposal {
    pub fact: Fact,
    pub valid_from: DateTime<Utc>,
    pub valid_to: Option<DateTime<Utc>>,
    pub confidence: f32,
}

/// Half-open intervals `[a_from, a_to)` and `[b_from, b_to)` (`None` = unbounded).
pub fn periods_overlap(
    a_from: DateTime<Utc>,
    a_to: Option<DateTime<Utc>>,
    b_from: DateTime<Utc>,
    b_to: Option<DateTime<Utc>>,
) -> bool {
    a_to.is_none_or(|t| b_from < t) && b_to.is_none_or(|t| a_from < t)
}

/// Assess one stored memory against a proposal. Returns `None` when the memory has no
/// fact or is about a different entity/attribute. Vector or keyword similarity is
/// deliberately NOT an input: similar wording is not evidence of contradiction.
pub fn assess_conflict(existing: &Memory, proposal: &Proposal) -> Option<ConflictAssessment> {
    let fact = existing.fact.as_ref()?;
    if !fact.same_subject(&proposal.fact) {
        return None;
    }
    let certainty = existing.confidence.min(proposal.confidence).clamp(0.0, 1.0);
    let overlap = periods_overlap(
        existing.valid_from,
        existing.valid_to,
        proposal.valid_from,
        proposal.valid_to,
    );
    let subject = format!("{} / {}", fact.entity, fact.attribute);
    let (conflict_type, base, resolution, explanation) = if fact.same_value(&proposal.fact) {
        (
            ConflictType::Duplicate,
            SCORE_DUPLICATE,
            Resolution::SkipDuplicate,
            format!(
                "Memory {} already states {subject} = \"{}\".",
                existing.id, fact.value
            ),
        )
    } else if !overlap {
        (
            ConflictType::TemporalChange,
            SCORE_TEMPORAL_CHANGE,
            Resolution::KeepBoth,
            format!(
                "Memory {} states {subject} = \"{}\" for a period that does not overlap the \
                 proposal's (\"{}\"): the value changed over time.",
                existing.id, fact.value, proposal.fact.value
            ),
        )
    } else {
        let newer = proposal.valid_from > existing.valid_from;
        let as_confident = proposal.confidence >= existing.confidence;
        let (resolution, why) = match (newer, as_confident) {
            (true, true) => (
                Resolution::SupersedeExisting,
                "the proposal becomes valid later and is at least as confident",
            ),
            (false, _) => (
                Resolution::Review,
                "the proposal is not newer than the stored memory",
            ),
            (true, false) => (
                Resolution::Review,
                "the proposal is newer but less confident than the stored memory",
            ),
        };
        (
            ConflictType::Contradiction,
            SCORE_CONTRADICTION,
            resolution,
            format!(
                "Memory {} states {subject} = \"{}\" but the proposal states \"{}\" for an \
                 overlapping period; recommended: {} because {why}.",
                existing.id,
                fact.value,
                proposal.fact.value,
                match resolution {
                    Resolution::SupersedeExisting => "supersede the stored memory",
                    _ => "review",
                }
            ),
        )
    };
    Some(ConflictAssessment {
        existing_memory_id: existing.id,
        existing_version: existing.version,
        existing_agent_id: existing.agent_id,
        existing_fact: fact.clone(),
        existing_valid_from: existing.valid_from,
        existing_valid_to: existing.valid_to,
        existing_confidence: existing.confidence,
        existing_source: existing.source.clone(),
        proposed_fact: proposal.fact.clone(),
        conflict_type,
        score: round3(base * certainty),
        basis: BASIS_STRUCTURED.to_string(),
        explanation,
        recommended_resolution: resolution,
    })
}

fn round3(x: f32) -> f32 {
    (x * 1000.0).round() / 1000.0
}

fn type_order(t: ConflictType) -> u8 {
    match t {
        ConflictType::Contradiction => 0,
        ConflictType::Duplicate => 1,
        ConflictType::TemporalChange => 2,
    }
}

/// Assess every candidate and return assessments in a total order: contradictions,
/// then duplicates, then temporal changes; score desc; newer `valid_from` first; id.
pub fn assess_all(
    candidates: &[Memory],
    proposal: &Proposal,
    limit: usize,
) -> Vec<ConflictAssessment> {
    let mut out: Vec<ConflictAssessment> = candidates
        .iter()
        .filter_map(|m| assess_conflict(m, proposal))
        .collect();
    out.sort_by(|a, b| {
        type_order(a.conflict_type)
            .cmp(&type_order(b.conflict_type))
            .then(b.score.total_cmp(&a.score))
            .then(b.existing_valid_from.cmp(&a.existing_valid_from))
            .then(a.existing_memory_id.cmp(&b.existing_memory_id))
    });
    out.truncate(limit);
    out
}

// ---------------------------------------------------------------- context packing

/// Name of the only built-in token estimator.
pub const TOKEN_ESTIMATOR: &str = "approx_chars_div_4";

/// Approximate token count: ceil(chars / 4). Typical for English text with BPE
/// tokenizers, but model-specific counts differ (code, non-Latin scripts and numbers
/// usually need more tokens). Always reported as approximate.
pub fn estimate_tokens(text: &str) -> u32 {
    let chars = text.chars().count() as u32;
    chars.div_ceil(4)
}

/// One ranked candidate for context packing (already authorized and filtered).
#[derive(Debug, Clone)]
pub struct PackCandidate {
    pub memory: Memory,
    pub relevance: f64,
    pub breakdown: ScoreBreakdown,
}

#[derive(Debug, Clone, Copy)]
pub struct PackOptions {
    pub max_tokens: u32,
    pub deduplicate: bool,
    pub include_provenance: bool,
}

#[derive(Debug, Clone)]
pub struct Packed {
    pub context: String,
    pub items: Vec<ContextItem>,
    pub omitted: Vec<OmittedItem>,
    pub conflicts: Vec<ContextConflict>,
    pub estimated_tokens: u32,
}

/// The rendered line for one memory. Content is never shortened.
pub fn render_line(m: &Memory) -> String {
    let mut line = format!("- [{}] {}", m.memory_type, m.content.trim());
    if let Some(f) = &m.fact {
        line.push_str(&format!(
            " (fact: {} | {} = {})",
            f.entity, f.attribute, f.value
        ));
    }
    if let Some(s) = &m.source {
        line.push_str(&format!(" (source: {s})"));
    }
    line.push_str(&format!(
        " (valid from {}; memory {})",
        m.valid_from.format("%Y-%m-%d"),
        m.id
    ));
    line
}

/// Header line of the rendered context.
pub fn render_header(valid_at: DateTime<Utc>) -> String {
    format!(
        "Relevant memories (valid at {}):",
        valid_at.format("%Y-%m-%dT%H:%M:%SZ")
    )
}

fn explain(rank: usize, c: &PackCandidate) -> String {
    let b = &c.breakdown;
    let mut parts = vec![format!("rank {rank}")];
    if let Some(k) = b.keyword {
        parts.push(format!("keyword {k:.2}"));
    }
    if let Some(v) = b.vector {
        parts.push(format!("vector {v:.2}"));
    }
    parts.push(format!("recency {:.2}", b.recency));
    parts.push(format!("importance {:.2}", b.importance));
    parts.push(format!("source confidence {:.2}", c.memory.confidence));
    parts.join("; ")
}

/// Greedy, deterministic packing in rank order. A memory that does not fit is
/// omitted (reason `token_budget`) and packing continues with lower-ranked ones, so
/// the budget is used; every omission is reported. Contradictory currently valid
/// facts among ALL candidates are reported in `conflicts`.
pub fn pack(candidates: &[PackCandidate], valid_at: DateTime<Utc>, opts: PackOptions) -> Packed {
    let header = render_header(valid_at);
    // +1 for each newline.
    let mut used = estimate_tokens(&header) + 1;
    let mut lines = vec![header];
    let mut items = Vec::new();
    let mut omitted = Vec::new();
    let mut seen: HashMap<String, Uuid> = HashMap::new();

    for (i, c) in candidates.iter().enumerate() {
        let rank = i + 1;
        let m = &c.memory;
        let line = render_line(m);
        let tokens = estimate_tokens(&line) + 1;
        if opts.deduplicate {
            let key = normalize_content(&m.content).to_lowercase();
            if let Some(first) = seen.get(&key) {
                omitted.push(OmittedItem {
                    memory_id: m.id,
                    rank: rank as u32,
                    reason: OmissionReason::Duplicate,
                    estimated_tokens: tokens,
                    duplicate_of: Some(*first),
                });
                continue;
            }
            seen.insert(key, m.id);
        }
        if used + tokens > opts.max_tokens {
            omitted.push(OmittedItem {
                memory_id: m.id,
                rank: rank as u32,
                reason: OmissionReason::TokenBudget,
                estimated_tokens: tokens,
                duplicate_of: None,
            });
            continue;
        }
        used += tokens;
        lines.push(line);
        items.push(ContextItem {
            memory_id: m.id,
            rank: rank as u32,
            memory_type: m.memory_type,
            agent_id: m.agent_id,
            content: m.content.clone(),
            fact: m.fact.clone(),
            source: m.source.clone(),
            provenance: opts.include_provenance.then(|| m.provenance.clone()),
            source_confidence: m.confidence,
            valid_from: m.valid_from,
            valid_to: m.valid_to,
            created_at: m.created_at,
            relevance: c.relevance,
            breakdown: c.breakdown,
            estimated_tokens: tokens,
            explanation: explain(rank, c),
        });
    }

    Packed {
        context: lines.join("\n"),
        items,
        omitted,
        conflicts: find_conflicts(candidates),
        estimated_tokens: used,
    }
}

/// Groups candidates by fact subject; a subject with more than one distinct value is
/// a conflict. Deterministic order (by entity key, attribute key; ids by rank).
pub fn find_conflicts(candidates: &[PackCandidate]) -> Vec<ContextConflict> {
    type Group<'a> = (&'a Fact, Vec<Uuid>, Vec<String>);
    let mut groups: BTreeMap<(String, String), Group<'_>> = BTreeMap::new();
    for c in candidates {
        if let Some(f) = &c.memory.fact {
            let g = groups
                .entry((Fact::key(&f.entity), Fact::key(&f.attribute)))
                .or_insert_with(|| (f, Vec::new(), Vec::new()));
            g.1.push(c.memory.id);
            let v = Fact::key(&f.value);
            if !g.2.contains(&v) {
                g.2.push(v);
            }
        }
    }
    groups
        .into_values()
        .filter(|g| g.2.len() > 1)
        .map(|(f, ids, _)| ContextConflict {
            entity: f.entity.clone(),
            attribute: f.attribute.clone(),
            memory_ids: ids,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{MemoryType, Visibility};
    use chrono::{Duration, TimeZone};

    fn t(day: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 1, day, 0, 0, 0).unwrap()
    }

    fn fact(e: &str, a: &str, v: &str) -> Fact {
        Fact {
            entity: e.into(),
            attribute: a.into(),
            value: v.into(),
        }
    }

    fn mem(content: &str, f: Option<Fact>, from: DateTime<Utc>, conf: f32) -> Memory {
        Memory {
            id: Uuid::now_v7(),
            tenant_id: Uuid::nil(),
            agent_id: Uuid::nil(),
            user_id: None,
            memory_type: MemoryType::Semantic,
            content: content.into(),
            metadata: serde_json::json!({}),
            embedding: None,
            embedding_dim: None,
            embedding_model: None,
            embedding_model_version: None,
            source: Some("crm".into()),
            provenance: serde_json::json!({}),
            confidence: conf,
            importance: 0.5,
            visibility: Visibility::Tenant,
            occurred_at: None,
            valid_from: from,
            valid_to: None,
            fact: f,
            expires_at: None,
            version: 1,
            created_at: from,
            updated_at: from,
            deleted_at: None,
        }
    }

    fn proposal(v: &str, from: DateTime<Utc>, conf: f32) -> Proposal {
        Proposal {
            fact: fact("customer:acme", "billing_preference", v),
            valid_from: from,
            valid_to: None,
            confidence: conf,
        }
    }

    #[test]
    fn newer_confident_contradiction_recommends_supersession() {
        let old = mem(
            "prefers monthly billing",
            Some(fact("Customer:ACME", "billing_preference", "monthly")),
            t(1),
            1.0,
        );
        let a = assess_conflict(&old, &proposal("annual", t(5), 1.0)).unwrap();
        assert_eq!(a.conflict_type, ConflictType::Contradiction);
        assert_eq!(a.recommended_resolution, Resolution::SupersedeExisting);
        assert_eq!(a.score, 0.9);
        assert_eq!(a.basis, BASIS_STRUCTURED);
        assert!(a.explanation.contains("monthly") && a.explanation.contains("annual"));
    }

    #[test]
    fn older_or_less_confident_contradictions_need_review() {
        let old = mem(
            "x",
            Some(fact("customer:acme", "billing_preference", "monthly")),
            t(5),
            0.9,
        );
        let older = assess_conflict(&old, &proposal("annual", t(1), 1.0)).unwrap();
        assert_eq!(older.recommended_resolution, Resolution::Review);
        let weaker = assess_conflict(&old, &proposal("annual", t(9), 0.4)).unwrap();
        assert_eq!(weaker.recommended_resolution, Resolution::Review);
        assert_eq!(weaker.score, 0.36);
    }

    #[test]
    fn same_value_is_a_duplicate_whatever_the_case_and_spacing() {
        let old = mem(
            "x",
            Some(fact("customer:acme", "billing_preference", "Monthly")),
            t(1),
            1.0,
        );
        let a = assess_conflict(&old, &proposal("  monthly ", t(2), 1.0)).unwrap();
        assert_eq!(a.conflict_type, ConflictType::Duplicate);
        assert_eq!(a.recommended_resolution, Resolution::SkipDuplicate);
    }

    #[test]
    fn non_overlapping_periods_are_a_temporal_change_not_a_contradiction() {
        let mut old = mem(
            "x",
            Some(fact("customer:acme", "billing_preference", "monthly")),
            t(1),
            1.0,
        );
        old.valid_to = Some(t(3));
        let a = assess_conflict(&old, &proposal("annual", t(3), 1.0)).unwrap();
        assert_eq!(a.conflict_type, ConflictType::TemporalChange);
        assert_eq!(a.recommended_resolution, Resolution::KeepBoth);
    }

    #[test]
    fn other_subjects_and_unstructured_memories_are_never_conflicts() {
        // Near-identical wording without a fact: not a contradiction.
        let text_only = mem("Customer prefers monthly billing", None, t(1), 1.0);
        assert!(assess_conflict(&text_only, &proposal("annual", t(2), 1.0)).is_none());
        let other = mem(
            "x",
            Some(fact("customer:globex", "billing_preference", "monthly")),
            t(1),
            1.0,
        );
        assert!(assess_conflict(&other, &proposal("annual", t(2), 1.0)).is_none());
    }

    #[test]
    fn assessments_have_a_total_deterministic_order() {
        let f = |v: &str| Some(fact("customer:acme", "billing_preference", v));
        let ms = vec![
            mem("a", f("annual"), t(1), 1.0),
            mem("b", f("monthly"), t(2), 1.0),
            mem("c", f("weekly"), t(3), 1.0),
        ];
        let p = proposal("annual", t(4), 1.0);
        let a = assess_all(&ms, &p, 10);
        let b = assess_all(&ms.iter().rev().cloned().collect::<Vec<_>>(), &p, 10);
        let ids =
            |v: &[ConflictAssessment]| v.iter().map(|x| x.existing_memory_id).collect::<Vec<_>>();
        assert_eq!(ids(&a), ids(&b));
        assert_eq!(a[0].conflict_type, ConflictType::Contradiction);
        assert_eq!(
            a[0].existing_memory_id, ms[2].id,
            "newest contradiction first"
        );
        assert_eq!(a.last().unwrap().conflict_type, ConflictType::Duplicate);
        assert_eq!(assess_all(&ms, &p, 1).len(), 1);
    }

    fn cand(m: Memory, rel: f64) -> PackCandidate {
        PackCandidate {
            memory: m,
            relevance: rel,
            breakdown: ScoreBreakdown {
                keyword: Some(rel),
                vector: None,
                rrf: None,
                recency: 1.0,
                importance: 0.5,
                confidence: 1.0,
            },
        }
    }

    fn opts(max: u32) -> PackOptions {
        PackOptions {
            max_tokens: max,
            deduplicate: true,
            include_provenance: false,
        }
    }

    #[test]
    fn packing_respects_the_budget_and_never_truncates_content() {
        let long = "word ".repeat(200);
        let cs = vec![
            cand(mem("short fact one", None, t(1), 1.0), 0.9),
            cand(mem(&long, None, t(1), 1.0), 0.8),
            cand(mem("short fact two", None, t(1), 1.0), 0.7),
        ];
        let p = pack(&cs, t(10), opts(120));
        assert!(p.estimated_tokens <= 120, "{}", p.estimated_tokens);
        assert_eq!(p.items.len(), 2);
        assert_eq!(p.omitted.len(), 1);
        assert_eq!(p.omitted[0].reason, OmissionReason::TokenBudget);
        assert_eq!(p.omitted[0].rank, 2);
        // Included content is complete and the context accounts for every line.
        for it in &p.items {
            assert!(p.context.contains(&it.content));
        }
        assert_eq!(
            p.estimated_tokens,
            p.context
                .lines()
                .map(|l| estimate_tokens(l) + 1)
                .sum::<u32>()
        );
    }

    #[test]
    fn duplicates_are_dropped_in_favour_of_the_higher_ranked() {
        let a = mem("Customer prefers  ANNUAL billing", None, t(1), 1.0);
        let b = mem("customer prefers annual billing", None, t(2), 1.0);
        let p = pack(
            &[cand(a.clone(), 0.9), cand(b.clone(), 0.8)],
            t(10),
            opts(1000),
        );
        assert_eq!(p.items.len(), 1);
        assert_eq!(p.items[0].memory_id, a.id);
        assert_eq!(p.omitted[0].reason, OmissionReason::Duplicate);
        assert_eq!(p.omitted[0].duplicate_of, Some(a.id));
    }

    #[test]
    fn conflicting_valid_facts_are_reported_even_if_one_is_omitted() {
        let f = |v: &str| Some(fact("customer:acme", "billing_preference", v));
        let a = mem("annual", f("annual"), t(1), 1.0);
        let b = mem(&"monthly ".repeat(100), f("monthly"), t(1), 1.0);
        let p = pack(
            &[cand(a.clone(), 0.9), cand(b.clone(), 0.8)],
            t(10),
            opts(60),
        );
        assert_eq!(p.items.len(), 1);
        assert_eq!(p.conflicts.len(), 1);
        assert_eq!(p.conflicts[0].memory_ids, vec![a.id, b.id]);
    }

    #[test]
    fn tiny_budgets_return_only_the_header() {
        let p = pack(&[cand(mem("x", None, t(1), 1.0), 1.0)], t(10), opts(16));
        assert!(p.items.is_empty());
        assert_eq!(p.omitted.len(), 1);
        assert!(p.estimated_tokens <= 16);
    }

    #[test]
    fn overlap_is_half_open() {
        assert!(!periods_overlap(t(1), Some(t(2)), t(2), None));
        assert!(periods_overlap(t(1), None, t(2), None));
        assert!(periods_overlap(
            t(1),
            Some(t(3)),
            t(2),
            Some(t(2) + Duration::hours(1))
        ));
    }
}
