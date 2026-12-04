//! Deterministic, dependency-free "hash" embeddings (feature hashing).
//!
//! This is NOT a semantic embedding model. It maps lowercase word unigrams and bigrams
//! into a fixed-dimension signed bag-of-words vector and L2-normalizes it. Texts that
//! share words get high cosine similarity; paraphrases with no shared words do not.
//!
//! It exists so Persistora can run, be tested and be demonstrated fully offline with no
//! model download and no paid API. Production deployments should configure a real
//! embedding model (local or remote) or supply embeddings from the client.

use sha2::{Digest, Sha256};

pub const HASH_MODEL_NAME: &str = "cognivex-hash-v1";

const STOPWORDS: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "by", "for", "from", "has", "in", "is", "it", "its",
    "of", "on", "or", "that", "the", "to", "was", "were", "will", "with",
];

fn tokens(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(|t| t.to_lowercase())
        .filter(|t| !STOPWORDS.contains(&t.as_str()))
        .collect()
}

fn bucket(feature: &str, dim: usize) -> (usize, f32) {
    let digest = Sha256::digest(feature.as_bytes());
    let mut idx_bytes = [0u8; 8];
    idx_bytes.copy_from_slice(&digest[..8]);
    let idx = (u64::from_le_bytes(idx_bytes) % dim as u64) as usize;
    let sign = if digest[8] & 1 == 0 { 1.0 } else { -1.0 };
    (idx, sign)
}

/// Embed `text` into a `dim`-dimensional unit vector. Returns `None` if the text has
/// no indexable tokens (a zero vector has no defined cosine similarity).
pub fn hash_embed(text: &str, dim: usize) -> Option<Vec<f32>> {
    if dim == 0 {
        return None;
    }
    let toks = tokens(text);
    if toks.is_empty() {
        return None;
    }
    let mut v = vec![0.0f32; dim];
    for t in &toks {
        let (i, s) = bucket(&format!("u:{t}"), dim);
        v[i] += s;
    }
    for pair in toks.windows(2) {
        let (i, s) = bucket(&format!("b:{} {}", pair[0], pair[1]), dim);
        v[i] += 0.5 * s;
    }
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm == 0.0 || !norm.is_finite() {
        return None;
    }
    v.iter_mut().for_each(|x| *x /= norm);
    Some(v)
}

/// Cosine similarity; `None` if either vector has zero norm or lengths differ.
pub fn cosine(a: &[f32], b: &[f32]) -> Option<f64> {
    if a.len() != b.len() || a.is_empty() {
        return None;
    }
    let (mut dot, mut na, mut nb) = (0.0f64, 0.0f64, 0.0f64);
    for (x, y) in a.iter().zip(b) {
        let (x, y) = (f64::from(*x), f64::from(*y));
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    if na == 0.0 || nb == 0.0 {
        return None;
    }
    Some(dot / (na.sqrt() * nb.sqrt()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn deterministic_and_normalized() {
        let a = hash_embed("The user prefers dark mode", 384).expect("embed");
        let b = hash_embed("The user prefers dark mode", 384).expect("embed");
        assert_eq!(a, b);
        let n: f32 = a.iter().map(|x| x * x).sum::<f32>().sqrt();
        assert!((n - 1.0).abs() < 1e-5);
    }

    #[test]
    fn shared_words_are_more_similar() {
        let q = hash_embed("what theme does the user prefer", 384).expect("embed");
        let rel = hash_embed("user prefers the dark theme", 384).expect("embed");
        let unrel = hash_embed("quarterly revenue grew in europe", 384).expect("embed");
        assert!(cosine(&q, &rel).expect("cos") > cosine(&q, &unrel).expect("cos"));
    }

    #[test]
    fn empty_text_has_no_embedding() {
        assert!(hash_embed("  ,,, the a  ", 64).is_none());
    }

    proptest! {
        #[test]
        fn always_unit_or_none(s in ".{0,200}", dim in 1usize..512) {
            if let Some(v) = hash_embed(&s, dim) {
                prop_assert_eq!(v.len(), dim);
                prop_assert!(v.iter().all(|x| x.is_finite()));
                let n: f32 = v.iter().map(|x| x * x).sum::<f32>().sqrt();
                prop_assert!((n - 1.0).abs() < 1e-3);
            }
        }
    }
}
