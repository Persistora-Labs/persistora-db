//! Authentication primitives for Persistora DB.
//!
//! - API keys: `cvx_` + 64 hex chars (256 bits from the OS CSPRNG). Only the SHA-256 of
//!   the key is stored. Because keys are high-entropy random values (not passwords),
//!   a fast hash is appropriate and allows indexed lookup; brute force is infeasible.
//! - Admin token: an operator secret compared in constant time.
//! - Rate limiting: per-agent token bucket, in process memory (per replica).
//! - Pre-authentication protection: per-client budget of failed attempts (per replica).
//! - OIDC: verification of JWT access tokens from configured issuers ([`oidc`]).

pub mod keys;
pub mod oidc;
pub mod preauth;
pub mod rate_limit;

pub use keys::{ApiKey, KeyError, constant_time_eq, hash_key, parse_bearer};
pub use preauth::PreAuthLimiter;
pub use rate_limit::{RateDecision, RateLimiter};
