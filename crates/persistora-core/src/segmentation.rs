//! Deterministic segmentation of long memories (opt-in, `segmentation` on create).
//!
//! A segment is a contiguous span `[start, end)` of the parent memory's content, in
//! Unicode scalar values (Rust `chars`, Python `str` indices; JavaScript strings index
//! UTF-16 code units, so convert there). Segments never change the parent: the original
//! memory is stored whole, and segments are derived rows that inherit everything else
//! (owner, visibility, validity, expiry, deletion) from it at read time.
//!
//! The algorithm is a pure function of `(content, config)`:
//!
//! 1. Split the content into **units** that cover it exactly. Trailing whitespace stays
//!    with the unit it follows, so units concatenate back to the content.
//!    - `sentence`: after `.`, `!`, `?` (and their CJK forms, plus any closing quotes or
//!      brackets) followed by whitespace, and after every line break.
//!    - `paragraph`: after a whitespace run with at least two line breaks.
//!    - `turn`: before every line that starts with a speaker label (`Name:` or
//!      `[time] Name:`, the label at most 40 characters without sentence punctuation).
//!      Text without labels falls back to one unit per line.
//! 2. Units longer than `max_tokens` are cut at the last whitespace that fits (or hard
//!    at the limit for one unbroken word).
//! 3. Units are packed greedily, in order, into segments of at most `max_tokens`.
//! 4. With `overlap_tokens > 0`, each segment after the first also starts with the
//!    trailing units of the previous segment that fit in `overlap_tokens`, as long as
//!    one new unit still fits under `max_tokens`. Every segment adds new text.
//!
//! Tokens use the default estimator (`approx_chars_div_4`), the same one context
//! compilation counts with. [`merge_spans`] reassembles any set of segments of one
//! parent into non-overlapping spans: overlapping text is never returned twice.

use crate::intelligence::estimate_tokens;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// Default and bounds of `max_tokens` (approximate tokens per segment).
pub const DEFAULT_SEGMENT_MAX_TOKENS: u32 = 256;
pub const MIN_SEGMENT_MAX_TOKENS: u32 = 16;
pub const MAX_SEGMENT_MAX_TOKENS: u32 = 2048;

/// How unit boundaries are found (see the module docs).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SegmentationStrategy {
    Sentence,
    Paragraph,
    Turn,
}

impl SegmentationStrategy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sentence => "sentence",
            Self::Paragraph => "paragraph",
            Self::Turn => "turn",
        }
    }
}

impl std::str::FromStr for SegmentationStrategy {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "sentence" => Ok(Self::Sentence),
            "paragraph" => Ok(Self::Paragraph),
            "turn" => Ok(Self::Turn),
            other => Err(format!("unknown segmentation strategy {other:?}")),
        }
    }
}

/// `segmentation` of a create request. Validated by
/// [`crate::validation::validate_segmentation`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SegmentationConfig {
    pub strategy: SegmentationStrategy,
    /// Approximate tokens per segment, 16..=2048 (default 256).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u32>,
    /// Approximate tokens repeated from the end of the previous segment,
    /// 0..=max_tokens/2 (default 0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overlap_tokens: Option<u32>,
}

impl SegmentationConfig {
    pub fn max(&self) -> u32 {
        self.max_tokens.unwrap_or(DEFAULT_SEGMENT_MAX_TOKENS)
    }
    pub fn overlap(&self) -> u32 {
        self.overlap_tokens.unwrap_or(0)
    }
}

/// One segment of a parent's content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    pub seq: u32,
    /// Offsets in Unicode scalar values, `[start, end)`.
    pub start: usize,
    pub end: usize,
    pub text: String,
    pub approx_tokens: u32,
}

fn tokens(chars: usize) -> usize {
    chars.div_ceil(4)
}

fn is_terminal(c: char) -> bool {
    matches!(c, '.' | '!' | '?' | '。' | '！' | '？' | '…')
}

fn is_closer(c: char) -> bool {
    matches!(
        c,
        '"' | '\'' | ')' | ']' | '}' | '”' | '’' | '»' | '」' | '』'
    )
}

/// End offsets of the units (exclusive), increasing, the last one `chars.len()`.
fn unit_ends(chars: &[char], strategy: SegmentationStrategy) -> Vec<usize> {
    let n = chars.len();
    let mut ends = Vec::new();
    // Ends after a whitespace run starting at `i` (returns the run's end).
    let ws_run = |mut i: usize| {
        while i < n && chars[i].is_whitespace() {
            i += 1;
        }
        i
    };
    match strategy {
        SegmentationStrategy::Sentence => {
            let mut i = 0;
            while i < n {
                let c = chars[i];
                if c == '\n' || c == '\r' || c == '\u{2028}' || c == '\u{2029}' {
                    let e = ws_run(i);
                    ends.push(e);
                    i = e;
                    continue;
                }
                if is_terminal(c) {
                    let mut j = i + 1;
                    while j < n && (is_terminal(chars[j]) || is_closer(chars[j])) {
                        j += 1;
                    }
                    if j < n && chars[j].is_whitespace() {
                        let e = ws_run(j);
                        ends.push(e);
                        i = e;
                        continue;
                    }
                    i = j;
                    continue;
                }
                i += 1;
            }
        }
        SegmentationStrategy::Paragraph => {
            let mut i = 0;
            while i < n {
                if chars[i].is_whitespace() {
                    let e = ws_run(i);
                    if chars[i..e].iter().filter(|c| **c == '\n').count() >= 2 && e < n {
                        ends.push(e);
                    }
                    i = e;
                } else {
                    i += 1;
                }
            }
        }
        SegmentationStrategy::Turn => {
            let line_starts: Vec<usize> = std::iter::once(0)
                .chain((0..n).filter(|&i| chars[i] == '\n').map(|i| i + 1))
                .filter(|&s| s < n)
                .collect();
            let labelled: Vec<usize> = line_starts
                .iter()
                .copied()
                .filter(|&s| s > 0 && starts_with_speaker(&chars[s..]))
                .collect();
            let cuts = if labelled.is_empty() && !starts_with_speaker(chars) {
                line_starts.into_iter().filter(|&s| s > 0).collect()
            } else {
                labelled
            };
            ends.extend(cuts);
        }
    }
    ends.retain(|&e| e > 0 && e < n);
    ends.dedup();
    ends.push(n);
    ends
}

/// `Name: ` or `[stamp] Name: ` at the start of `line` (label ≤ 40 chars, starts with a
/// letter, no sentence punctuation), followed by whitespace or the line end.
fn starts_with_speaker(line: &[char]) -> bool {
    let mut i = 0;
    while i < line.len() && (line[i] == ' ' || line[i] == '\t') {
        i += 1;
    }
    if i < line.len() && line[i] == '[' {
        let close = line[i..]
            .iter()
            .take(42)
            .position(|c| *c == ']' || *c == '\n');
        match close {
            Some(p) if line[i + p] == ']' => {
                i += p + 1;
                while i < line.len() && (line[i] == ' ' || line[i] == '\t') {
                    i += 1;
                }
            }
            _ => return false,
        }
    }
    let start = i;
    if start >= line.len() || !line[start].is_alphabetic() {
        return false;
    }
    while i < line.len() && i - start <= 40 {
        let c = line[i];
        if c == ':' {
            return i > start && (i + 1 >= line.len() || line[i + 1].is_whitespace());
        }
        if c == '\n' || is_terminal(c) || !(c.is_alphanumeric() || " _-'.".contains(c)) {
            return false;
        }
        i += 1;
    }
    false
}

/// Cuts unit `[s, e)` into pieces of at most `max` tokens (at whitespace when possible).
fn split_long(chars: &[char], s: usize, e: usize, max: usize, out: &mut Vec<usize>) {
    let limit = max * 4; // chars per piece
    let mut start = s;
    while tokens(e - start) > max {
        let hard = start + limit;
        let cut = (start + 1..=hard)
            .rev()
            .find(|&k| chars[k - 1].is_whitespace() && !chars[k].is_whitespace())
            .unwrap_or(hard);
        out.push(cut);
        start = cut;
    }
    out.push(e);
}

/// Segments `content` with `cfg` (assumed valid). Empty content has no segments.
pub fn segment(content: &str, cfg: &SegmentationConfig) -> Vec<Segment> {
    let chars: Vec<char> = content.chars().collect();
    let n = chars.len();
    if n == 0 {
        return Vec::new();
    }
    let max = cfg.max().max(1) as usize;
    let overlap = (cfg.overlap() as usize).min(max / 2);
    // Unit boundaries (exclusive ends), long units split.
    let mut ends = Vec::new();
    let mut s = 0;
    for e in unit_ends(&chars, cfg.strategy) {
        split_long(&chars, s, e, max, &mut ends);
        s = e;
    }
    let starts: Vec<usize> = std::iter::once(0)
        .chain(ends[..ends.len() - 1].iter().copied())
        .collect();

    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut u = 0; // first unit not yet covered
    while u < ends.len() {
        // Overlap: earliest unit start in the previous segment whose tail fits.
        let mut seg_start = starts[u];
        if let Some(&(prev_start, prev_end)) = spans.last()
            && overlap > 0
        {
            let first_new_end = ends[u];
            for k in (0..u).rev() {
                let b = starts[k];
                if b <= prev_start
                    || tokens(prev_end - b) > overlap
                    || tokens(first_new_end - b) > max
                {
                    break;
                }
                seg_start = b;
            }
        }
        let mut end = ends[u];
        u += 1;
        while u < ends.len() && tokens(ends[u] - seg_start) <= max {
            end = ends[u];
            u += 1;
        }
        spans.push((seg_start, end));
    }
    spans
        .into_iter()
        .enumerate()
        .map(|(i, (s, e))| {
            let text: String = chars[s..e].iter().collect();
            let approx_tokens = estimate_tokens(&text);
            Segment {
                seq: i as u32,
                start: s,
                end: e,
                text,
                approx_tokens,
            }
        })
        .collect()
}

/// Upper bound on segments per memory (validation rejects configurations that would
/// produce more). With the default 64 KiB content limit and the smallest `max_tokens`
/// (16 tokens = 64 characters), content yields about 1,024 segments.
pub const MAX_SEGMENTS_PER_MEMORY: usize = 2048;

/// SHA-256 of the exact content (UTF-8): what `memories.content_sha256` holds and what
/// a segment records as the content it was cut from.
pub fn content_sha256(content: &str) -> Vec<u8> {
    use sha2::{Digest, Sha256};
    Sha256::digest(content.as_bytes()).to_vec()
}

/// Merges `[start, end)` spans (any order, overlapping or touching) into sorted,
/// disjoint spans: the deterministic reassembly of segments of one parent.
pub fn merge_spans(spans: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut v: Vec<(usize, usize)> = spans.iter().copied().filter(|(s, e)| e > s).collect();
    v.sort_unstable();
    let mut out: Vec<(usize, usize)> = Vec::with_capacity(v.len());
    for (s, e) in v {
        match out.last_mut() {
            Some(last) if s <= last.1 => last.1 = last.1.max(e),
            _ => out.push((s, e)),
        }
    }
    out
}

/// The text of `[start, end)` (Unicode scalar values) of `content`.
pub fn slice_chars(content: &str, start: usize, end: usize) -> String {
    content
        .chars()
        .skip(start)
        .take(end.saturating_sub(start))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn cfg(strategy: SegmentationStrategy, max: u32, overlap: u32) -> SegmentationConfig {
        SegmentationConfig {
            strategy,
            max_tokens: Some(max),
            overlap_tokens: Some(overlap),
        }
    }

    fn check(content: &str, c: &SegmentationConfig) -> Vec<Segment> {
        let segs = segment(content, c);
        let n = content.chars().count();
        assert!(!segs.is_empty());
        assert_eq!(segs[0].start, 0);
        assert_eq!(segs.last().unwrap().end, n);
        for (i, s) in segs.iter().enumerate() {
            assert_eq!(s.seq as usize, i);
            assert!(s.end > s.start);
            assert_eq!(s.text, slice_chars(content, s.start, s.end));
            assert!(
                s.approx_tokens <= c.max(),
                "segment {i} has {} > {} tokens",
                s.approx_tokens,
                c.max()
            );
            if i > 0 {
                let p = &segs[i - 1];
                assert!(s.start > p.start && s.end > p.end, "progress");
                assert!(s.start <= p.end, "no gaps");
                if c.overlap() == 0 {
                    assert_eq!(s.start, p.end);
                }
            }
        }
        let spans: Vec<_> = segs.iter().map(|s| (s.start, s.end)).collect();
        assert_eq!(merge_spans(&spans), vec![(0, n)]);
        segs
    }

    #[test]
    fn short_content_is_one_segment() {
        let s = check("Hello there.", &cfg(SegmentationStrategy::Sentence, 256, 0));
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].text, "Hello there.");
    }

    #[test]
    fn sentences_pack_and_concatenate() {
        let text = "Alice moved to Paris in 2021. She works at Acme! Is that right? Yes. \
                    Bob lives in Rome.";
        let segs = check(text, &cfg(SegmentationStrategy::Sentence, 16, 0));
        assert!(segs.len() >= 2);
        assert_eq!(
            segs.iter().map(|s| s.text.as_str()).collect::<String>(),
            text
        );
        // Boundaries fall after sentence ends.
        for s in &segs[..segs.len() - 1] {
            let t = s.text.trim_end();
            assert!(
                t.ends_with('.') || t.ends_with('!') || t.ends_with('?'),
                "{t:?}"
            );
        }
    }

    #[test]
    fn decimals_and_abbreviations_without_space_do_not_split() {
        let segs = segment(
            "Pi is 3.14159 and e is 2.718.",
            &cfg(SegmentationStrategy::Sentence, 16, 0),
        );
        assert_eq!(segs.len(), 1);
    }

    #[test]
    fn paragraphs_split_on_blank_lines() {
        let p = "word ".repeat(40);
        let text = format!("{p}\n\n{p}\n\n{p}");
        let segs = check(&text, &cfg(SegmentationStrategy::Paragraph, 64, 0));
        assert_eq!(segs.len(), 3);
        assert!(segs[0].text.ends_with("\n\n"));
    }

    #[test]
    fn turns_split_before_speaker_labels() {
        let text = "User: I adopted a cat named Miso last spring.\n\
                    Assistant: Congratulations! How is Miso settling in?\n\
                    User: Great, she loves the window.\nShe sleeps all day.\n\
                    [2023-05-01 10:00] Assistant: Cats do that.";
        let segs = check(text, &cfg(SegmentationStrategy::Turn, 16, 0));
        assert_eq!(
            segs[0].text,
            "User: I adopted a cat named Miso last spring.\n"
        );
        assert!(segs[1].text.starts_with("Assistant: Congratulations!"));
        // A line without a label stays with its turn.
        assert!(segs.iter().any(|s| s.text.contains("window.\nShe sleeps")));
        assert!(
            segs.last()
                .unwrap()
                .text
                .starts_with("[2023-05-01 10:00] Assistant:")
        );
        assert!(!starts_with_speaker(
            &"Note: this is fine. Really: no".chars().collect::<Vec<_>>()[9..]
        ));
        assert!(!starts_with_speaker(
            &"http://x".chars().collect::<Vec<_>>()
        ));
    }

    #[test]
    fn overlap_repeats_the_previous_tail_and_progresses() {
        let text = (0..30)
            .map(|i| format!("Sentence number {i} is here."))
            .collect::<Vec<_>>()
            .join(" ");
        let segs = check(&text, &cfg(SegmentationStrategy::Sentence, 32, 8));
        assert!(
            segs.windows(2).any(|w| w[1].start < w[0].end),
            "some overlap"
        );
    }

    #[test]
    fn unbroken_text_is_hard_split() {
        let text = "x".repeat(1000);
        let segs = check(&text, &cfg(SegmentationStrategy::Sentence, 16, 0));
        assert_eq!(segs.len(), 1000usize.div_ceil(64));
    }

    #[test]
    fn multibyte_offsets_are_scalar_values() {
        let text = "日本語の文です。次の文です。ünïcödé text here. 🎉 done.";
        let segs = check(text, &cfg(SegmentationStrategy::Sentence, 16, 0));
        assert_eq!(
            segs.iter().map(|s| s.text.as_str()).collect::<String>(),
            text
        );
    }

    #[test]
    fn merge_spans_is_order_independent() {
        assert_eq!(
            merge_spans(&[(10, 20), (0, 5), (4, 12), (30, 31), (20, 22)]),
            vec![(0, 22), (30, 31)]
        );
        assert_eq!(merge_spans(&[]), vec![]);
    }

    proptest! {
        #[test]
        fn segmentation_invariants(
            words in proptest::collection::vec("[a-zA-Z]{1,12}|[.!?]|\n|\n\n|User:|日本|🎉", 1..300),
            sep in "[ \t]{1,2}",
            max in 16u32..200,
            overlap_frac in 0u32..=50,
            strategy in prop_oneof![
                Just(SegmentationStrategy::Sentence),
                Just(SegmentationStrategy::Paragraph),
                Just(SegmentationStrategy::Turn)
            ],
        ) {
            let text = words.join(&sep);
            let c = cfg(strategy, max, max * overlap_frac / 100);
            let a = check(&text, &c);
            // Deterministic.
            prop_assert_eq!(a, segment(&text, &c));
        }
    }
}
