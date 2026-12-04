//! Deterministic hybrid ranking.
//!
//! Retrieval produces candidates from up to two retrieval channels (keyword and vector)
//! plus structured filtering. This module fuses them with recency, importance and
//! confidence into a single score in `[0, 1]`, with a total, deterministic order
//! (score desc, created_at desc, id asc). No randomness, no wall-clock reads: the
//! reference time is an explicit parameter.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use utoipa::ToSchema;
use uuid::Uuid;

/// Reciprocal-rank-fusion constant (Cormack et al., 2009).
pub const RRF_K: f64 = 60.0;
pub const DEFAULT_HALF_LIFE_HOURS: f64 = 168.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Fusion {
    /// Weighted sum of normalized signals.
    #[default]
    Weighted,
    /// Reciprocal rank fusion of keyword/vector ranks, plus weighted metadata signals.
    Rrf,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RankWeights {
    #[serde(default = "d_keyword")]
    pub keyword: f64,
    #[serde(default = "d_vector")]
    pub vector: f64,
    #[serde(default = "d_recency")]
    pub recency: f64,
    #[serde(default = "d_importance")]
    pub importance: f64,
    #[serde(default = "d_confidence")]
    pub confidence: f64,
}

fn d_keyword() -> f64 {
    0.35
}
fn d_vector() -> f64 {
    0.45
}
fn d_recency() -> f64 {
    0.10
}
fn d_importance() -> f64 {
    0.07
}
fn d_confidence() -> f64 {
    0.03
}

impl Default for RankWeights {
    fn default() -> Self {
        Self {
            keyword: d_keyword(),
            vector: d_vector(),
            recency: d_recency(),
            importance: d_importance(),
            confidence: d_confidence(),
        }
    }
}

impl RankWeights {
    pub fn all(&self) -> [f64; 5] {
        [
            self.keyword,
            self.vector,
            self.recency,
            self.importance,
            self.confidence,
        ]
    }
}

/// Per-signal contributions, each normalized to `[0, 1]` before weighting.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct ScoreBreakdown {
    /// Normalized keyword relevance (`None` if no keyword query).
    pub keyword: Option<f64>,
    /// Cosine similarity clamped to `[0,1]` (`None` if no vector query).
    pub vector: Option<f64>,
    /// Reciprocal rank fusion value normalized to `[0,1]` (RRF mode only).
    pub rrf: Option<f64>,
    pub recency: f64,
    pub importance: f64,
    pub confidence: f64,
}

/// A retrieval candidate as produced by the storage layer.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub id: Uuid,
    pub created_at: DateTime<Utc>,
    /// Time used for recency: `occurred_at` if known, else `created_at`.
    pub event_time: DateTime<Utc>,
    /// Raw keyword relevance (e.g. `ts_rank_cd`), `None` if not matched by keyword.
    pub keyword_raw: Option<f64>,
    /// Cosine similarity in `[-1, 1]`, `None` if not matched by vector search.
    pub vector_similarity: Option<f64>,
    /// 1-based rank within the keyword channel.
    pub keyword_rank: Option<usize>,
    /// 1-based rank within the vector channel.
    pub vector_rank: Option<usize>,
    pub importance: f32,
    pub confidence: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct RankParams {
    pub fusion: Fusion,
    pub weights: RankWeights,
    pub half_life_hours: f64,
    pub now: DateTime<Utc>,
    pub has_keyword_query: bool,
    pub has_vector_query: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Ranked {
    pub candidate: Candidate,
    pub score: f64,
    pub breakdown: ScoreBreakdown,
}

/// Exponential recency decay in `(0, 1]`. Future timestamps count as age 0.
pub fn recency(event_time: DateTime<Utc>, now: DateTime<Utc>, half_life_hours: f64) -> f64 {
    let age_ms = (now - event_time).num_milliseconds().max(0) as f64;
    let age_hours = age_ms / 3_600_000.0;
    let hl = if half_life_hours.is_finite() && half_life_hours > 0.0 {
        half_life_hours
    } else {
        DEFAULT_HALF_LIFE_HOURS
    };
    let r = 0.5_f64.powf(age_hours / hl);
    if r.is_finite() {
        r.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn unit(x: f64) -> f64 {
    if x.is_finite() {
        x.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Score and order candidates. Pure and deterministic.
pub fn rank(candidates: Vec<Candidate>, p: &RankParams) -> Vec<Ranked> {
    let max_kw = candidates
        .iter()
        .filter_map(|c| c.keyword_raw)
        .filter(|v| v.is_finite())
        .fold(0.0_f64, f64::max);

    let w = p.weights;
    let w_kw = if p.has_keyword_query {
        w.keyword.max(0.0)
    } else {
        0.0
    };
    let w_vec = if p.has_vector_query {
        w.vector.max(0.0)
    } else {
        0.0
    };
    let w_rec = w.recency.max(0.0);
    let w_imp = w.importance.max(0.0);
    let w_conf = w.confidence.max(0.0);
    let total = w_kw + w_vec + w_rec + w_imp + w_conf;
    let channels = usize::from(p.has_keyword_query) + usize::from(p.has_vector_query);

    let mut out: Vec<Ranked> = candidates
        .into_iter()
        .map(|c| {
            let kw = p.has_keyword_query.then(|| match c.keyword_raw {
                Some(v) if max_kw > 0.0 => unit(v / max_kw),
                _ => 0.0,
            });
            let vec = p
                .has_vector_query
                .then(|| unit(c.vector_similarity.unwrap_or(0.0)));
            let rec = recency(c.event_time, p.now, p.half_life_hours);
            let imp = unit(f64::from(c.importance));
            let conf = unit(f64::from(c.confidence));

            let (score, rrf) = if total <= 0.0 {
                (0.0, None)
            } else {
                match p.fusion {
                    Fusion::Weighted => {
                        let s = w_kw * kw.unwrap_or(0.0)
                            + w_vec * vec.unwrap_or(0.0)
                            + w_rec * rec
                            + w_imp * imp
                            + w_conf * conf;
                        (unit(s / total), None)
                    }
                    Fusion::Rrf => {
                        let mut raw = 0.0;
                        if p.has_keyword_query
                            && let Some(r) = c.keyword_rank
                        {
                            raw += 1.0 / (RRF_K + r as f64);
                        }
                        if p.has_vector_query
                            && let Some(r) = c.vector_rank
                        {
                            raw += 1.0 / (RRF_K + r as f64);
                        }
                        let max_raw = channels as f64 / (RRF_K + 1.0);
                        let rrf = if max_raw > 0.0 {
                            unit(raw / max_raw)
                        } else {
                            0.0
                        };
                        let s = (w_kw + w_vec) * rrf + w_rec * rec + w_imp * imp + w_conf * conf;
                        (unit(s / total), (channels > 0).then_some(rrf))
                    }
                }
            };

            Ranked {
                breakdown: ScoreBreakdown {
                    keyword: kw,
                    vector: vec,
                    rrf,
                    recency: rec,
                    importance: imp,
                    confidence: conf,
                },
                score,
                candidate: c,
            }
        })
        .collect();

    out.sort_by(compare);
    out
}

/// Total order: score desc, created_at desc, id asc.
fn compare(a: &Ranked, b: &Ranked) -> Ordering {
    b.score
        .total_cmp(&a.score)
        .then_with(|| b.candidate.created_at.cmp(&a.candidate.created_at))
        .then_with(|| a.candidate.id.cmp(&b.candidate.id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, TimeZone};
    use proptest::prelude::*;

    fn t0() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0)
            .single()
            .expect("valid date")
    }

    fn cand(n: u128, kw: Option<f64>, sim: Option<f64>, imp: f32, age_h: i64) -> Candidate {
        let created = t0() - Duration::hours(age_h);
        Candidate {
            id: Uuid::from_u128(n),
            created_at: created,
            event_time: created,
            keyword_raw: kw,
            vector_similarity: sim,
            keyword_rank: kw.map(|_| 1),
            vector_rank: sim.map(|_| 1),
            importance: imp,
            confidence: 1.0,
        }
    }

    fn params(fusion: Fusion) -> RankParams {
        RankParams {
            fusion,
            weights: RankWeights::default(),
            half_life_hours: DEFAULT_HALF_LIFE_HOURS,
            now: t0(),
            has_keyword_query: true,
            has_vector_query: true,
        }
    }

    #[test]
    fn recency_half_life() {
        let r = recency(t0() - Duration::hours(168), t0(), 168.0);
        assert!((r - 0.5).abs() < 1e-9);
        assert_eq!(recency(t0() + Duration::hours(5), t0(), 168.0), 1.0);
    }

    #[test]
    fn better_match_ranks_first() {
        let out = rank(
            vec![
                cand(1, Some(0.1), Some(0.2), 0.5, 1),
                cand(2, Some(0.9), Some(0.95), 0.5, 1),
            ],
            &params(Fusion::Weighted),
        );
        assert_eq!(out[0].candidate.id, Uuid::from_u128(2));
    }

    #[test]
    fn ties_break_by_created_then_id() {
        let mut a = cand(5, None, None, 0.5, 0);
        let mut b = cand(3, None, None, 0.5, 0);
        a.created_at = t0();
        b.created_at = t0();
        let p = RankParams {
            has_keyword_query: false,
            has_vector_query: false,
            ..params(Fusion::Weighted)
        };
        let out = rank(vec![a, b], &p);
        assert_eq!(out[0].candidate.id, Uuid::from_u128(3));
    }

    #[test]
    fn zero_weights_give_zero_scores() {
        let p = RankParams {
            weights: RankWeights {
                keyword: 0.0,
                vector: 0.0,
                recency: 0.0,
                importance: 0.0,
                confidence: 0.0,
            },
            ..params(Fusion::Weighted)
        };
        let out = rank(vec![cand(1, Some(1.0), Some(1.0), 1.0, 0)], &p);
        assert_eq!(out[0].score, 0.0);
    }

    fn arb_candidate() -> impl Strategy<Value = Candidate> {
        (
            any::<u128>(),
            proptest::option::of(0.0f64..10.0),
            proptest::option::of(-1.0f64..=1.0),
            0.0f32..=1.0,
            0.0f32..=1.0,
            0i64..100_000,
            1usize..1000,
            1usize..1000,
        )
            .prop_map(|(id, kw, sim, imp, conf, age, kr, vr)| {
                let created = t0() - Duration::hours(age);
                Candidate {
                    id: Uuid::from_u128(id),
                    created_at: created,
                    event_time: created,
                    keyword_raw: kw,
                    vector_similarity: sim,
                    keyword_rank: kw.map(|_| kr),
                    vector_rank: sim.map(|_| vr),
                    importance: imp,
                    confidence: conf,
                }
            })
    }

    proptest! {
        #[test]
        fn scores_are_bounded(cands in proptest::collection::vec(arb_candidate(), 0..50), rrf in any::<bool>()) {
            let fusion = if rrf { Fusion::Rrf } else { Fusion::Weighted };
            for r in rank(cands, &params(fusion)) {
                prop_assert!(r.score >= 0.0 && r.score <= 1.0, "score {}", r.score);
                prop_assert!(r.breakdown.recency >= 0.0);
                prop_assert!(r.breakdown.recency <= 1.0);
            }
        }

        #[test]
        fn ranking_is_permutation_invariant(cands in proptest::collection::vec(arb_candidate(), 0..30), seed in any::<u64>()) {
            let p = params(Fusion::Weighted);
            let a: Vec<Uuid> = rank(cands.clone(), &p).into_iter().map(|r| r.candidate.id).collect();
            let mut shuffled = cands;
            // deterministic pseudo-shuffle
            let n = shuffled.len();
            if n > 1 {
                let mut s = seed;
                for i in (1..n).rev() {
                    s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    let j = (s % (i as u64 + 1)) as usize;
                    shuffled.swap(i, j);
                }
            }
            let b: Vec<Uuid> = rank(shuffled, &p).into_iter().map(|r| r.candidate.id).collect();
            prop_assert_eq!(a, b);
        }

        #[test]
        fn importance_is_monotone(c in arb_candidate(), bump in 0.0f32..=1.0) {
            let p = params(Fusion::Weighted);
            let mut hi = c.clone();
            hi.importance = (c.importance + bump).min(1.0);
            let lo_score = rank(vec![c], &p)[0].score;
            let hi_score = rank(vec![hi], &p)[0].score;
            prop_assert!(hi_score + 1e-12 >= lo_score);
        }
    }
}
