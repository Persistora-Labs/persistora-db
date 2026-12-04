use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

pub const KEY_PREFIX: &str = "cvx_";
const KEY_HEX_LEN: usize = 64;

#[derive(Debug, PartialEq, Eq)]
pub enum KeyError {
    Rng,
    Malformed,
}

impl std::fmt::Display for KeyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            KeyError::Rng => f.write_str("operating system RNG unavailable"),
            KeyError::Malformed => f.write_str("malformed API key"),
        }
    }
}

impl std::error::Error for KeyError {}

/// A freshly generated API key. The plaintext is returned to the caller exactly once.
pub struct ApiKey {
    pub plaintext: String,
    /// First 12 characters (`cvx_` + 8 hex), safe to log/display for identification.
    pub display_prefix: String,
    pub hash: Vec<u8>,
}

impl std::fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never print the secret.
        f.debug_struct("ApiKey")
            .field("display_prefix", &self.display_prefix)
            .finish_non_exhaustive()
    }
}

impl ApiKey {
    pub fn generate() -> Result<Self, KeyError> {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|_| KeyError::Rng)?;
        let plaintext = format!("{KEY_PREFIX}{}", hex::encode(bytes));
        Ok(Self {
            display_prefix: plaintext[..KEY_PREFIX.len() + 8].to_string(),
            hash: hash_key(&plaintext),
            plaintext,
        })
    }
}

pub fn hash_key(key: &str) -> Vec<u8> {
    Sha256::digest(key.as_bytes()).to_vec()
}

/// Extract and syntactically validate a `cvx_` key from an `Authorization` header value.
pub fn parse_bearer(header: &str) -> Result<&str, KeyError> {
    let token = header
        .strip_prefix("Bearer ")
        .or_else(|| header.strip_prefix("bearer "))
        .ok_or(KeyError::Malformed)?
        .trim();
    let hex_part = token.strip_prefix(KEY_PREFIX).ok_or(KeyError::Malformed)?;
    if hex_part.len() != KEY_HEX_LEN || !hex_part.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(KeyError::Malformed);
    }
    Ok(token)
}

/// Constant-time byte comparison (length is not secret).
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && bool::from(a.ct_eq(b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn generated_keys_parse_and_differ() {
        let a = ApiKey::generate().expect("rng");
        let b = ApiKey::generate().expect("rng");
        assert_ne!(a.plaintext, b.plaintext);
        assert_eq!(
            parse_bearer(&format!("Bearer {}", a.plaintext)),
            Ok(a.plaintext.as_str())
        );
        assert_eq!(hash_key(&a.plaintext), a.hash);
        assert!(!format!("{a:?}").contains(&a.plaintext));
    }

    #[test]
    fn rejects_malformed() {
        assert!(parse_bearer("Basic abc").is_err());
        assert!(parse_bearer("Bearer cvx_123").is_err());
        assert!(parse_bearer(&format!("Bearer cvx_{}", "g".repeat(64))).is_err());
        assert!(parse_bearer(&format!("Bearer xyz_{}", "a".repeat(64))).is_err());
    }

    #[test]
    fn ct_eq() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
    }

    proptest! {
        #[test]
        fn parse_never_panics(s in "\\PC{0,200}") {
            let _ = parse_bearer(&s);
        }
    }
}
