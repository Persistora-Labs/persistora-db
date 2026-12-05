//! OAuth 2.0 / OpenID Connect bearer tokens (JWT access tokens) for a resource server.
//!
//! Persistora is never an authorization server. It accepts a JWT only from an issuer the
//! operator configured, verifies its signature with that issuer's published keys (JWKS),
//! and checks issuer, audience, expiry, not-before and scopes. The token never selects a
//! tenant or agent: storage maps `(issuer, subject)` to one agent through an
//! admin-managed identity binding, and the tenant follows from that agent.
//!
//! This module is I/O-free: configuration and its validation, JWKS parsing with limits,
//! signature and claim verification, and the address policy the JWKS fetcher applies
//! (SSRF protection). Fetching and caching live in the server.

use jsonwebtoken::errors::ErrorKind;
use jsonwebtoken::jwk::{
    AlgorithmParameters, Jwk, JwkSet, KeyAlgorithm, KeyOperations, PublicKeyUse,
};
use jsonwebtoken::{Algorithm, AlgorithmFamily, DecodingKey, Validation};
use serde::Deserialize;
use std::collections::BTreeSet;
use std::net::IpAddr;
use url::Url;

/// Longest bearer token considered (bytes).
pub const MAX_TOKEN_BYTES: usize = 8 * 1024;
/// Largest JWKS document read (bytes).
pub const MAX_JWKS_BYTES: usize = 64 * 1024;
/// Most signature keys kept from one JWKS.
pub const MAX_JWKS_KEYS: usize = 32;
/// Most issuers in one configuration.
pub const MAX_ISSUERS: usize = 16;
/// Largest clock leeway (seconds).
pub const MAX_LEEWAY_SECONDS: u64 = 300;
/// Longest subject accepted (bytes).
pub const MAX_SUBJECT_BYTES: usize = 256;
/// Longest issuer, audience or resource URL (bytes).
pub const MAX_URL_BYTES: usize = 512;

/// Asymmetric algorithms only: shared-secret (`HS*`) and `none` are never accepted.
const ALLOWED_ALGORITHMS: &[(&str, Algorithm)] = &[
    ("RS256", Algorithm::RS256),
    ("RS384", Algorithm::RS384),
    ("RS512", Algorithm::RS512),
    ("PS256", Algorithm::PS256),
    ("PS384", Algorithm::PS384),
    ("PS512", Algorithm::PS512),
    ("ES256", Algorithm::ES256),
    ("ES384", Algorithm::ES384),
    ("EdDSA", Algorithm::EdDSA),
];

fn default_algorithms() -> Vec<String> {
    vec!["RS256".into(), "ES256".into()]
}
fn default_leeway() -> u64 {
    60
}
fn default_cache() -> u64 {
    600
}
fn default_min_refresh() -> u64 {
    30
}

/// One trusted issuer.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IssuerConfig {
    /// The exact `iss` value, e.g. `https://login.example.com/realms/agents`.
    pub issuer: String,
    /// Where the issuer publishes its signing keys. Configured explicitly: Persistora
    /// fetches no URL that a token or a discovery document names.
    pub jwks_uri: String,
    /// Accepted `aud` values (the token must name at least one). Use the resource URI of
    /// this API and, when the MCP endpoint forwards tokens, the MCP resource URI.
    pub audiences: Vec<String>,
    /// Scopes every token must carry (`scope` or `scp`).
    #[serde(default)]
    pub required_scopes: Vec<String>,
    /// Accepted signature algorithms (default RS256 and ES256).
    #[serde(default = "default_algorithms")]
    pub algorithms: Vec<String>,
    /// Clock skew allowed for `exp` and `nbf` (default 60 s, at most 300).
    #[serde(default = "default_leeway")]
    pub leeway_seconds: u64,
}

/// `PERSISTORA_OIDC_CONFIG`. Absent: bearer JWTs are not accepted at all.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OidcConfig {
    pub issuers: Vec<IssuerConfig>,
    /// How long fetched keys are used before a refresh (default 600 s, 60..=86400).
    #[serde(default = "default_cache")]
    pub jwks_cache_seconds: u64,
    /// Least time between two fetches of one issuer's keys, also when a token names an
    /// unknown key id (default 30 s, 1..=300): random key ids cannot make this server
    /// hammer the identity provider.
    #[serde(default = "default_min_refresh")]
    pub jwks_min_refresh_seconds: u64,
    /// This API's resource identifier, published in OAuth protected resource metadata
    /// (RFC 9728) and in `WWW-Authenticate` challenges.
    #[serde(default)]
    pub resource: Option<String>,
    /// Allow JWKS hosts that resolve to private, loopback or link-local addresses (an
    /// in-cluster identity provider). Off by default (SSRF protection).
    #[serde(default)]
    pub allow_private_networks: bool,
    /// Allow `http://` JWKS and issuers. Only for local tests; requires
    /// `allow_private_networks`.
    #[serde(default)]
    pub allow_insecure_http: bool,
}

/// A configuration problem, reported at startup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError(pub String);

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "invalid OIDC configuration: {}", self.0)
    }
}
impl std::error::Error for ConfigError {}

fn bad(msg: impl Into<String>) -> ConfigError {
    ConfigError(msg.into())
}

/// RFC 6749 scope-token characters.
fn is_scope_token(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b == 0x21 || (0x23..=0x5B).contains(&b) || (0x5D..=0x7E).contains(&b))
}

impl OidcConfig {
    /// Parses and validates `PERSISTORA_OIDC_CONFIG` (JSON).
    pub fn from_json(text: &str) -> Result<Self, ConfigError> {
        let cfg: OidcConfig =
            serde_json::from_str(text).map_err(|e| bad(format!("not valid JSON: {e}")))?;
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.allow_insecure_http && !self.allow_private_networks {
            return Err(bad(
                "allow_insecure_http requires allow_private_networks (local tests only)",
            ));
        }
        if self.issuers.is_empty() || self.issuers.len() > MAX_ISSUERS {
            return Err(bad(format!(
                "issuers must contain 1..={MAX_ISSUERS} entries"
            )));
        }
        if !(60..=86_400).contains(&self.jwks_cache_seconds) {
            return Err(bad("jwks_cache_seconds must be 60..=86400"));
        }
        if !(1..=300).contains(&self.jwks_min_refresh_seconds) {
            return Err(bad("jwks_min_refresh_seconds must be 1..=300"));
        }
        if let Some(r) = &self.resource {
            self.check_url("resource", r)?;
        }
        let mut seen = BTreeSet::new();
        for i in &self.issuers {
            self.check_url("issuer", &i.issuer)?;
            self.check_url("jwks_uri", &i.jwks_uri)?;
            if !seen.insert(i.issuer.as_str()) {
                return Err(bad(format!("issuer {} is listed twice", i.issuer)));
            }
            if i.audiences.is_empty() || i.audiences.len() > 16 {
                return Err(bad(format!(
                    "issuer {}: audiences must contain 1..=16 values",
                    i.issuer
                )));
            }
            if i.audiences
                .iter()
                .any(|a| a.is_empty() || a.len() > MAX_URL_BYTES)
            {
                return Err(bad(format!(
                    "issuer {}: empty or oversized audience",
                    i.issuer
                )));
            }
            if i.required_scopes.iter().any(|s| !is_scope_token(s)) {
                return Err(bad(format!("issuer {}: invalid required scope", i.issuer)));
            }
            if i.algorithms.is_empty() {
                return Err(bad(format!(
                    "issuer {}: algorithms must not be empty",
                    i.issuer
                )));
            }
            for a in &i.algorithms {
                if parse_algorithm(a).is_none() {
                    return Err(bad(format!(
                        "issuer {}: algorithm {a} is not allowed (asymmetric RS*, PS*, ES256, ES384, EdDSA only)",
                        i.issuer
                    )));
                }
            }
            if i.leeway_seconds > MAX_LEEWAY_SECONDS {
                return Err(bad(format!(
                    "issuer {}: leeway_seconds must be <= {MAX_LEEWAY_SECONDS}",
                    i.issuer
                )));
            }
        }
        Ok(())
    }

    fn check_url(&self, what: &str, s: &str) -> Result<Url, ConfigError> {
        if s.len() > MAX_URL_BYTES {
            return Err(bad(format!("{what} is longer than {MAX_URL_BYTES} bytes")));
        }
        let u = Url::parse(s).map_err(|e| bad(format!("{what} {s}: {e}")))?;
        let scheme_ok = u.scheme() == "https" || (self.allow_insecure_http && u.scheme() == "http");
        if !scheme_ok {
            return Err(bad(format!("{what} {s} must use https")));
        }
        if u.host_str().is_none() || !u.username().is_empty() || u.password().is_some() {
            return Err(bad(format!("{what} {s} needs a host and no credentials")));
        }
        if u.fragment().is_some() {
            return Err(bad(format!("{what} {s} must not have a fragment")));
        }
        Ok(u)
    }

    /// The configuration for an exact issuer string.
    pub fn issuer(&self, iss: &str) -> Option<&IssuerConfig> {
        self.issuers.iter().find(|i| i.issuer == iss)
    }
}

fn parse_algorithm(s: &str) -> Option<Algorithm> {
    ALLOWED_ALGORITHMS
        .iter()
        .find(|(n, _)| *n == s)
        .map(|(_, a)| *a)
}

/// Why a bearer token was rejected. Codes go to metrics, logs and audit details; they
/// never contain token content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JwtError {
    Malformed,
    UnknownIssuer,
    UnsupportedAlgorithm,
    UnknownKey,
    KeysUnavailable,
    BadSignature,
    Expired,
    NotYetValid,
    WrongIssuer,
    WrongAudience,
    MissingSubject,
}

impl JwtError {
    pub fn code(self) -> &'static str {
        match self {
            JwtError::Malformed => "jwt_malformed",
            JwtError::UnknownIssuer => "jwt_unknown_issuer",
            JwtError::UnsupportedAlgorithm => "jwt_algorithm",
            JwtError::UnknownKey => "jwt_unknown_key",
            JwtError::KeysUnavailable => "jwt_keys_unavailable",
            JwtError::BadSignature => "jwt_signature",
            JwtError::Expired => "jwt_expired",
            JwtError::NotYetValid => "jwt_not_yet_valid",
            JwtError::WrongIssuer => "jwt_issuer",
            JwtError::WrongAudience => "jwt_audience",
            JwtError::MissingSubject => "jwt_subject",
        }
    }
}

impl std::fmt::Display for JwtError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code())
    }
}

/// A token whose signature and time, issuer and audience claims were verified.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedToken {
    pub issuer: String,
    pub subject: String,
    /// From `scope` (space-separated) and `scp` (string or array), deduplicated.
    pub scopes: BTreeSet<String>,
    /// `exp`, seconds since the epoch.
    pub expires_at: u64,
    pub key_id: Option<String>,
}

impl VerifiedToken {
    /// The required scopes this token lacks (empty when it has them all).
    pub fn missing_scopes<'a>(&self, required: &'a [String]) -> Vec<&'a str> {
        required
            .iter()
            .filter(|s| !self.scopes.contains(s.as_str()))
            .map(String::as_str)
            .collect()
    }
}

/// Three base64url segments, within the size limit. Cheap; says nothing about validity.
pub fn looks_like_jwt(token: &str) -> bool {
    token.len() <= MAX_TOKEN_BYTES
        && token.split('.').count() == 3
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
}

#[derive(Deserialize)]
struct IssOnly {
    iss: String,
}

/// The token's `iss`, read WITHOUT verification, only to choose which configured
/// issuer (and keys) to verify it with. Never trusted beyond that choice.
pub fn unverified_issuer(token: &str) -> Result<String, JwtError> {
    if !looks_like_jwt(token) {
        return Err(JwtError::Malformed);
    }
    jsonwebtoken::dangerous::insecure_decode_claims::<IssOnly>(token)
        .map(|c| c.iss)
        .map_err(|_| JwtError::Malformed)
}

/// The token header's `kid`, if any (unverified; used to pick a key).
pub fn key_id(token: &str) -> Result<Option<String>, JwtError> {
    if !looks_like_jwt(token) {
        return Err(JwtError::Malformed);
    }
    jsonwebtoken::decode_header(token)
        .map(|h| h.kid)
        .map_err(|_| JwtError::Malformed)
}

/// Parses a JWKS document. Keys that cannot verify signatures (encryption keys, keys
/// without `verify` in `key_ops`, symmetric keys, unknown key types) are skipped; more
/// than [`MAX_JWKS_KEYS`] usable keys is an error.
pub fn parse_jwks(bytes: &[u8]) -> Result<JwkSet, String> {
    if bytes.len() > MAX_JWKS_BYTES {
        return Err(format!("JWKS larger than {MAX_JWKS_BYTES} bytes"));
    }
    #[derive(Deserialize)]
    struct Raw {
        keys: Vec<serde_json::Value>,
    }
    let raw: Raw =
        serde_json::from_slice(bytes).map_err(|e| format!("JWKS is not valid JSON: {e}"))?;
    let mut keys = Vec::new();
    for v in raw.keys {
        let Ok(k) = serde_json::from_value::<Jwk>(v) else {
            continue;
        };
        if signing_key(&k) {
            keys.push(k);
        }
    }
    if keys.len() > MAX_JWKS_KEYS {
        return Err(format!("JWKS has more than {MAX_JWKS_KEYS} signature keys"));
    }
    Ok(JwkSet { keys })
}

fn signing_key(k: &Jwk) -> bool {
    let asymmetric = matches!(
        k.algorithm,
        AlgorithmParameters::RSA(_)
            | AlgorithmParameters::EllipticCurve(_)
            | AlgorithmParameters::OctetKeyPair(_)
    );
    let usable = !matches!(
        k.common.public_key_use,
        Some(PublicKeyUse::Encryption) | Some(PublicKeyUse::Other(_))
    );
    let ops = k
        .common
        .key_operations
        .as_ref()
        .is_none_or(|ops| ops.contains(&KeyOperations::Verify));
    asymmetric && usable && ops
}

fn family_matches(k: &Jwk, alg: Algorithm) -> bool {
    let fam = match &k.algorithm {
        AlgorithmParameters::RSA(_) => AlgorithmFamily::Rsa,
        AlgorithmParameters::EllipticCurve(_) => AlgorithmFamily::Ec,
        AlgorithmParameters::OctetKeyPair(_) => AlgorithmFamily::Ed,
        _ => return false,
    };
    // A key that declares its algorithm may be used only with that algorithm.
    fam == alg.family()
        && k.common
            .key_algorithm
            .is_none_or(|d| d == KeyAlgorithm::from(alg))
}

/// Picks the verification key: the key with the token's `kid`; without a `kid`, the only
/// key of the right family (ambiguity is an error, never a guess).
fn select_key<'a>(
    keys: &'a JwkSet,
    kid: Option<&str>,
    alg: Algorithm,
) -> Result<&'a Jwk, JwtError> {
    match kid {
        Some(kid) => keys
            .keys
            .iter()
            .find(|k| k.common.key_id.as_deref() == Some(kid) && family_matches(k, alg))
            .ok_or(JwtError::UnknownKey),
        None => {
            let mut it = keys.keys.iter().filter(|k| family_matches(k, alg));
            match (it.next(), it.next()) {
                (Some(k), None) => Ok(k),
                _ => Err(JwtError::UnknownKey),
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Scp {
    One(String),
    Many(Vec<String>),
}

#[derive(Deserialize)]
struct Claims {
    sub: Option<String>,
    exp: u64,
    #[serde(default)]
    scope: Option<String>,
    #[serde(default)]
    scp: Option<Scp>,
}

/// Verifies `token` against `cfg` with `keys`: algorithm allowed, key selected by `kid`,
/// signature, `iss` exact, `aud` intersecting `cfg.audiences`, `exp` required and in the
/// future, `nbf` (if present) not in the future, both within the leeway, and a
/// non-empty subject. Scopes are returned for the caller to check (so a denial can be
/// audited against the mapped agent).
pub fn verify(token: &str, cfg: &IssuerConfig, keys: &JwkSet) -> Result<VerifiedToken, JwtError> {
    if !looks_like_jwt(token) {
        return Err(JwtError::Malformed);
    }
    let header = jsonwebtoken::decode_header(token).map_err(|_| JwtError::Malformed)?;
    let allowed: Vec<Algorithm> = cfg
        .algorithms
        .iter()
        .filter_map(|a| parse_algorithm(a))
        .collect();
    if !allowed.contains(&header.alg) {
        return Err(JwtError::UnsupportedAlgorithm);
    }
    let jwk = select_key(keys, header.kid.as_deref(), header.alg)?;
    let key = DecodingKey::from_jwk(jwk).map_err(|_| JwtError::UnknownKey)?;

    let mut v = Validation::new(header.alg);
    v.algorithms = vec![header.alg];
    v.set_issuer(&[cfg.issuer.as_str()]);
    v.set_audience(&cfg.audiences);
    v.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
    v.leeway = cfg.leeway_seconds.min(MAX_LEEWAY_SECONDS);
    v.validate_exp = true;
    v.validate_nbf = true;
    let data = jsonwebtoken::decode::<Claims>(token, &key, &v).map_err(|e| match e.kind() {
        ErrorKind::ExpiredSignature => JwtError::Expired,
        ErrorKind::ImmatureSignature => JwtError::NotYetValid,
        ErrorKind::InvalidAudience => JwtError::WrongAudience,
        ErrorKind::InvalidIssuer => JwtError::WrongIssuer,
        ErrorKind::InvalidSignature => JwtError::BadSignature,
        ErrorKind::InvalidAlgorithm | ErrorKind::MissingAlgorithm => JwtError::UnsupportedAlgorithm,
        ErrorKind::MissingRequiredClaim(c) if c == "sub" => JwtError::MissingSubject,
        ErrorKind::MissingRequiredClaim(c) if c == "aud" => JwtError::WrongAudience,
        _ => JwtError::Malformed,
    })?;
    let sub = data.claims.sub.unwrap_or_default();
    if sub.is_empty() || sub.len() > MAX_SUBJECT_BYTES || sub.chars().any(char::is_control) {
        return Err(JwtError::MissingSubject);
    }
    let mut scopes = BTreeSet::new();
    if let Some(s) = data.claims.scope {
        scopes.extend(s.split(' ').filter(|x| !x.is_empty()).map(str::to_owned));
    }
    match data.claims.scp {
        Some(Scp::One(s)) => {
            scopes.extend(s.split(' ').filter(|x| !x.is_empty()).map(str::to_owned))
        }
        Some(Scp::Many(v)) => scopes.extend(v),
        None => {}
    }
    Ok(VerifiedToken {
        issuer: cfg.issuer.clone(),
        subject: sub,
        scopes,
        expires_at: data.claims.exp,
        key_id: header.kid,
    })
}

/// Whether the JWKS fetcher may connect to `ip` without `allow_private_networks`:
/// public unicast only. Loopback, private (RFC 1918, ULA), link-local (including cloud
/// metadata at 169.254.169.254), CGNAT, unspecified, multicast, broadcast,
/// documentation, benchmarking and reserved ranges are refused, also when IPv4 is
/// wrapped in IPv6 (mapped, compatible, NAT64 `64:ff9b::/32` including the local-use
/// `64:ff9b:1::/48`, 6to4 `2002::/16` and Teredo `2001::/32`, which are refused whole).
/// Also refused: deprecated site-local `fec0::/10`, discard-only `100::/64`, the IPv6
/// benchmarking, ORCHID and documentation (`3fff::/20`) blocks and the deprecated 6to4
/// relay anycast `192.88.99.0/24`.
pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            !(v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_multicast()
                || v4.is_broadcast()
                || v4.is_documentation()
                || o[0] == 0
                || (o[0] == 100 && (64..=127).contains(&o[1]))
                || (o[0] == 192 && o[1] == 0 && o[2] == 0)
                || (o[0] == 192 && o[1] == 88 && o[2] == 99)
                || (o[0] == 198 && (18..=19).contains(&o[1]))
                || o[0] >= 240)
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_public_ip(IpAddr::V4(v4));
            }
            let s = v6.segments();
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (s[0] & 0xfe00) == 0xfc00
                || (s[0] & 0xffc0) == 0xfe80
                || (s[0] & 0xffc0) == 0xfec0
                || (s[0] == 0x2001 && s[1] == 0x0db8)
                || (s[0] == 0x0064 && s[1] == 0xff9b)
                || s[0] == 0x2002
                || (s[0] == 0x2001 && s[1] == 0)
                || (s[0] == 0x2001 && s[1] == 0x0002 && s[2] == 0)
                || (s[0] == 0x2001 && (s[1] & 0xfff0) == 0x0020)
                || (s[0] == 0x2001 && (s[1] & 0xfff0) == 0x0010)
                || (s[0] & 0xfff0) == 0x3ff0
                || s[..4] == [0x0100, 0, 0, 0]
                || s[..6] == [0, 0, 0, 0, 0, 0])
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use jsonwebtoken::{EncodingKey, Header};
    use serde_json::json;
    use std::time::{SystemTime, UNIX_EPOCH};

    /// PKCS#8 DER for an Ed25519 key from a fixed seed (test-only key material, built at
    /// run time so no private key is committed).
    pub fn ed25519_key(seed: u8) -> EncodingKey {
        let mut der = vec![
            0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22,
            0x04, 0x20,
        ];
        der.extend([seed; 32]);
        EncodingKey::from_ed_der(&der)
    }

    /// PKCS#8 DER for a P-256 key with a fixed scalar.
    pub fn p256_key(scalar: u8) -> EncodingKey {
        let mut der = vec![
            0x30, 0x41, 0x02, 0x01, 0x00, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d,
            0x02, 0x01, 0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x04, 0x27,
            0x30, 0x25, 0x02, 0x01, 0x01, 0x04, 0x20,
        ];
        der.extend([scalar; 32]);
        EncodingKey::from_ec_der(&der)
    }

    pub fn jwk(key: &EncodingKey, alg: Algorithm, kid: &str) -> Jwk {
        let mut j = Jwk::from_encoding_key(key, alg).expect("public key");
        j.common.key_id = Some(kid.into());
        j
    }

    fn now() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
    }

    const ISS: &str = "https://idp.example.test/realms/agents";
    const AUD: &str = "https://persistora.example.test";

    fn cfg() -> IssuerConfig {
        IssuerConfig {
            issuer: ISS.into(),
            jwks_uri: format!("{ISS}/certs"),
            audiences: vec![AUD.into()],
            required_scopes: vec!["persistora".into()],
            algorithms: vec!["EdDSA".into(), "ES256".into()],
            leeway_seconds: 30,
        }
    }

    fn sign(
        key: &EncodingKey,
        alg: Algorithm,
        kid: Option<&str>,
        claims: serde_json::Value,
    ) -> String {
        let mut h = Header::new(alg);
        h.kid = kid.map(str::to_owned);
        jsonwebtoken::encode(&h, &claims, key).expect("sign")
    }

    fn claims() -> serde_json::Value {
        json!({"iss": ISS, "aud": AUD, "sub": "agent-7", "exp": now() + 300, "scope": "persistora openid"})
    }

    #[test]
    fn valid_tokens_verify_with_either_algorithm() {
        let (ed, ec) = (ed25519_key(7), p256_key(9));
        let keys = JwkSet {
            keys: vec![
                jwk(&ed, Algorithm::EdDSA, "ed"),
                jwk(&ec, Algorithm::ES256, "ec"),
            ],
        };
        for (key, alg, kid) in [(&ed, Algorithm::EdDSA, "ed"), (&ec, Algorithm::ES256, "ec")] {
            let t = sign(key, alg, Some(kid), claims());
            assert_eq!(unverified_issuer(&t).unwrap(), ISS);
            let v = verify(&t, &cfg(), &keys).unwrap();
            assert_eq!(v.subject, "agent-7");
            assert_eq!(v.key_id.as_deref(), Some(kid));
            assert!(v.missing_scopes(&cfg().required_scopes).is_empty());
        }
    }

    #[test]
    fn every_claim_is_checked() {
        let ed = ed25519_key(7);
        let keys = JwkSet {
            keys: vec![jwk(&ed, Algorithm::EdDSA, "ed")],
        };
        let with = |patch: serde_json::Value| {
            let mut c = claims();
            for (k, v) in patch.as_object().unwrap() {
                if v.is_null() {
                    c.as_object_mut().unwrap().remove(k);
                } else {
                    c[k] = v.clone();
                }
            }
            verify(&sign(&ed, Algorithm::EdDSA, Some("ed"), c), &cfg(), &keys)
        };
        assert_eq!(
            with(json!({"aud": "https://other.example"})),
            Err(JwtError::WrongAudience)
        );
        assert_eq!(with(json!({"aud": null})), Err(JwtError::WrongAudience));
        assert!(
            with(json!({"aud": ["https://other.example", AUD]})).is_ok(),
            "one matching audience suffices"
        );
        assert_eq!(
            with(json!({"iss": "https://evil.example"})),
            Err(JwtError::WrongIssuer)
        );
        assert_eq!(with(json!({"exp": now() - 120})), Err(JwtError::Expired));
        assert!(
            with(json!({"exp": now() - 10})).is_ok(),
            "inside the leeway"
        );
        assert_eq!(with(json!({"exp": null})), Err(JwtError::Malformed));
        assert_eq!(
            with(json!({"nbf": now() + 120})),
            Err(JwtError::NotYetValid)
        );
        assert_eq!(with(json!({"sub": null})), Err(JwtError::MissingSubject));
        assert_eq!(with(json!({"sub": ""})), Err(JwtError::MissingSubject));
        let v = with(json!({"scope": null, "scp": ["read", "persistora"]})).unwrap();
        assert!(v.missing_scopes(&cfg().required_scopes).is_empty());
        let v = with(json!({"scope": "openid"})).unwrap();
        assert_eq!(v.missing_scopes(&cfg().required_scopes), vec!["persistora"]);
    }

    #[test]
    fn keys_algorithms_and_signatures() {
        let (ed, other) = (ed25519_key(7), ed25519_key(8));
        let keys = JwkSet {
            keys: vec![jwk(&ed, Algorithm::EdDSA, "ed")],
        };
        // Signed by a key the issuer did not publish under that kid.
        let forged = sign(&other, Algorithm::EdDSA, Some("ed"), claims());
        assert_eq!(verify(&forged, &cfg(), &keys), Err(JwtError::BadSignature));
        // Unknown kid (e.g. after rotation, before refresh).
        assert_eq!(
            verify(
                &sign(&ed, Algorithm::EdDSA, Some("new"), claims()),
                &cfg(),
                &keys
            ),
            Err(JwtError::UnknownKey)
        );
        // No kid: the single key of the family is used; two candidates are ambiguous.
        assert!(verify(&sign(&ed, Algorithm::EdDSA, None, claims()), &cfg(), &keys).is_ok());
        let two = JwkSet {
            keys: vec![
                jwk(&ed, Algorithm::EdDSA, "a"),
                jwk(&other, Algorithm::EdDSA, "b"),
            ],
        };
        assert_eq!(
            verify(&sign(&ed, Algorithm::EdDSA, None, claims()), &cfg(), &two),
            Err(JwtError::UnknownKey)
        );
        // An algorithm the issuer config does not allow.
        let mut only_es = cfg();
        only_es.algorithms = vec!["ES256".into()];
        assert_eq!(
            verify(
                &sign(&ed, Algorithm::EdDSA, Some("ed"), claims()),
                &only_es,
                &keys
            ),
            Err(JwtError::UnsupportedAlgorithm)
        );
        // Shared-secret tokens are never accepted, whatever the key set holds.
        let hs = jsonwebtoken::encode(
            &Header::new(Algorithm::HS256),
            &claims(),
            &EncodingKey::from_secret(b"guessable").unwrap(),
        )
        .unwrap();
        assert_eq!(
            verify(&hs, &cfg(), &keys),
            Err(JwtError::UnsupportedAlgorithm)
        );
        // Tampered payload.
        let good = sign(&ed, Algorithm::EdDSA, Some("ed"), claims());
        let mut parts: Vec<&str> = good.split('.').collect();
        let evil = jsonwebtoken::encode(
            &Header::new(Algorithm::EdDSA),
            &json!({"iss": ISS, "aud": AUD, "sub": "admin", "exp": now() + 300}),
            &other,
        )
        .unwrap();
        parts[1] = evil.split('.').nth(1).unwrap();
        assert_eq!(
            verify(&parts.join("."), &cfg(), &keys),
            Err(JwtError::BadSignature)
        );
        // `alg: none` and junk.
        assert_eq!(
            verify("eyJhbGciOiJub25lIn0.eyJzdWIiOiJ4In0.", &cfg(), &keys),
            Err(JwtError::Malformed)
        );
        assert_eq!(
            verify(&"a.b.c".repeat(4000), &cfg(), &keys),
            Err(JwtError::Malformed)
        );
        assert!(!looks_like_jwt("cvx_0123"));
    }

    #[test]
    fn jwks_parsing_skips_unusable_keys_and_is_bounded() {
        let ed = ed25519_key(7);
        let good = serde_json::to_value(jwk(&ed, Algorithm::EdDSA, "ed")).unwrap();
        let mut enc = good.clone();
        enc["use"] = json!("enc");
        enc["kid"] = json!("enc");
        let doc = json!({"keys": [good, enc, {"kty": "oct", "k": "c2VjcmV0", "kid": "hmac"}, {"kty": "weird"}]});
        let set = parse_jwks(doc.to_string().as_bytes()).unwrap();
        assert_eq!(set.keys.len(), 1);
        assert_eq!(set.keys[0].common.key_id.as_deref(), Some("ed"));
        let many = json!({"keys": vec![serde_json::to_value(jwk(&ed, Algorithm::EdDSA, "x")).unwrap(); MAX_JWKS_KEYS + 1]});
        assert!(parse_jwks(many.to_string().as_bytes()).is_err());
        assert!(parse_jwks(&vec![b' '; MAX_JWKS_BYTES + 1]).is_err());
        assert!(parse_jwks(b"not json").is_err());
    }

    #[test]
    fn configuration_is_strict() {
        let ok = r#"{"issuers":[{"issuer":"https://idp.example/r","jwks_uri":"https://idp.example/r/certs","audiences":["https://api.example"]}]}"#;
        let c = OidcConfig::from_json(ok).unwrap();
        assert_eq!(c.issuers[0].algorithms, vec!["RS256", "ES256"]);
        assert_eq!(
            (
                c.jwks_cache_seconds,
                c.jwks_min_refresh_seconds,
                c.issuers[0].leeway_seconds
            ),
            (600, 30, 60)
        );
        let bad_cases = [
            r#"{"issuers":[]}"#,
            r#"{"issuers":[{"issuer":"http://idp.example/r","jwks_uri":"https://idp.example/c","audiences":["a"]}]}"#,
            r#"{"issuers":[{"issuer":"https://idp.example/r","jwks_uri":"https://u:p@idp.example/c","audiences":["a"]}]}"#,
            r#"{"issuers":[{"issuer":"https://idp.example/r","jwks_uri":"https://idp.example/c","audiences":[]}]}"#,
            r#"{"issuers":[{"issuer":"https://idp.example/r","jwks_uri":"https://idp.example/c","audiences":["a"],"algorithms":["HS256"]}]}"#,
            r#"{"issuers":[{"issuer":"https://idp.example/r","jwks_uri":"https://idp.example/c","audiences":["a"],"algorithms":["none"]}]}"#,
            r#"{"issuers":[{"issuer":"https://idp.example/r","jwks_uri":"https://idp.example/c","audiences":["a"],"leeway_seconds":3600}]}"#,
            r#"{"issuers":[{"issuer":"https://idp.example/r","jwks_uri":"https://idp.example/c","audiences":["a"],"required_scopes":["a b"]}]}"#,
            r#"{"issuers":[{"issuer":"https://idp.example/r","jwks_uri":"https://idp.example/c","audiences":["a"],"tenant_claim":"tid"}]}"#,
            r#"{"issuers":[{"issuer":"https://idp.example/r","jwks_uri":"https://idp.example/c","audiences":["a"]}],"jwks_cache_seconds":5}"#,
            r#"{"issuers":[{"issuer":"https://idp.example/r","jwks_uri":"https://idp.example/c","audiences":["a"]}],"allow_insecure_http":true}"#,
            r#"{"issuers":[{"issuer":"https://idp.example/r","jwks_uri":"https://idp.example/c","audiences":["a"]},{"issuer":"https://idp.example/r","jwks_uri":"https://idp.example/c","audiences":["a"]}]}"#,
        ];
        for b in bad_cases {
            assert!(OidcConfig::from_json(b).is_err(), "accepted: {b}");
        }
        let local = r#"{"issuers":[{"issuer":"http://127.0.0.1:9/r","jwks_uri":"http://127.0.0.1:9/c","audiences":["a"]}],"allow_private_networks":true,"allow_insecure_http":true}"#;
        assert!(OidcConfig::from_json(local).is_ok());
    }

    #[test]
    fn only_public_addresses_are_fetchable_by_default() {
        for ip in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "224.0.0.1",
            "255.255.255.255",
            "192.0.2.1",
            "198.18.0.1",
            "240.0.0.1",
            "::1",
            "::",
            "fc00::1",
            "fd12::1",
            "fe80::1",
            "2001:db8::1",
            "::ffff:127.0.0.1",
            "::ffff:169.254.169.254",
            "64:ff9b::a9fe:a9fe",
            // Phase 2 (F-A5): IPv4 wrapped by 6to4, Teredo and local-use NAT64, and the
            // remaining special-purpose blocks.
            "2002:a9fe:a9fe::1",
            "2002:7f00:1::",
            "2002:0808:0808::1",
            "2001:0:4136:e378:8000:63bf:3fff:fdd2",
            "64:ff9b:1::a00:1",
            "fec0::1",
            "100::1",
            "2001:2::1",
            "2001:10::1",
            "2001:20::1",
            "3fff::1",
            "192.88.99.1",
        ] {
            assert!(!is_public_ip(ip.parse().unwrap()), "{ip} must be refused");
        }
        for ip in [
            "93.184.216.34",
            "1.1.1.1",
            "2606:4700::1111",
            "::ffff:8.8.8.8",
            "2001:4860:4860::8888",
            "2a00:1450::1",
        ] {
            assert!(is_public_ip(ip.parse().unwrap()), "{ip} must be allowed");
        }
    }
}
