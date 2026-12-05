//! pgvector compatibility (E2E_TEST_REPORT_2026-12-04, defect D4).
//!
//! Approximate and adaptive vector search set `hnsw.iterative_scan` in every HNSW query
//! (`search.rs`, `segments.rs`). pgvector added that setting in 0.8.0; older versions
//! reject it, so vector search fails with HTTP 500 although the schema is complete.
//! Readiness therefore also requires a supported pgvector ([`crate::Store::ready`]).
//!
//! The extension version comes from `pg_extension.extversion` and is parsed into
//! numbers and compared numerically, never as a string (`0.10.0` is newer than
//! `0.8.0`). Anything that is not `MAJOR.MINOR[.PATCH]` fails closed. Because the
//! catalog version can disagree with the library the server actually loaded (a
//! package changed without `ALTER EXTENSION vector UPDATE`), a supported version is
//! also checked for the setting itself once the library is loaded.

use std::fmt;

/// Oldest pgvector this binary supports: 0.8.0 introduced `hnsw.iterative_scan`.
pub const MIN_PGVECTOR_VERSION: PgvectorVersion = PgvectorVersion::new(0, 8, 0);

/// The setting HNSW search sets per transaction.
pub(crate) const ITERATIVE_SCAN_SETTING: &str = "hnsw.iterative_scan";

/// The extension name in `pg_extension`.
pub(crate) const EXTENSION_NAME: &str = "vector";

/// Longest `extversion` echoed back in a diagnostic.
const MAX_REPORTED_LEN: usize = 64;

/// A pgvector version. Ordering compares `major`, then `minor`, then `patch`, as
/// integers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PgvectorVersion {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl PgvectorVersion {
    pub const fn new(major: u32, minor: u32, patch: u32) -> Self {
        Self {
            major,
            minor,
            patch,
        }
    }

    /// Parse `MAJOR.MINOR` or `MAJOR.MINOR.PATCH` (a missing patch is 0). Every
    /// component is one or more ASCII digits that fit in `u32`. Anything else (white
    /// space, signs, empty or extra components, suffixes such as `-rc1`) is `None`.
    pub fn parse(s: &str) -> Option<Self> {
        let mut parts = s.split('.');
        let major = component(parts.next()?)?;
        let minor = component(parts.next()?)?;
        let patch = match parts.next() {
            None => 0,
            Some(p) => component(p)?,
        };
        if parts.next().is_some() {
            return None;
        }
        Some(Self::new(major, minor, patch))
    }
}

/// One numeric component. `u32::from_str` alone would also accept a leading `+`.
fn component(s: &str) -> Option<u32> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

impl fmt::Display for PgvectorVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// State of the pgvector extension in the connected database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PgvectorStatus {
    /// At least [`MIN_PGVECTOR_VERSION`], and the loaded library defines
    /// `hnsw.iterative_scan`.
    Supported(PgvectorVersion),
    /// Installed, but older than [`MIN_PGVECTOR_VERSION`].
    Unsupported(PgvectorVersion),
    /// No `vector` extension in this database.
    Missing,
    /// `extversion` is not `MAJOR.MINOR[.PATCH]` (truncated for reporting).
    Malformed(String),
    /// The catalog version is supported, but the library loaded by the server does
    /// not define `hnsw.iterative_scan` (it is older than the catalog says).
    SettingMissing(PgvectorVersion),
}

impl PgvectorStatus {
    pub fn is_supported(&self) -> bool {
        matches!(self, Self::Supported(_))
    }

    /// Stable machine-readable state (the `schema-status` JSON and logs).
    pub fn code(&self) -> &'static str {
        match self {
            Self::Supported(_) => "supported",
            Self::Unsupported(_) => "unsupported",
            Self::Missing => "missing",
            Self::Malformed(_) => "malformed",
            Self::SettingMissing(_) => "setting_missing",
        }
    }

    /// The installed version, when it could be parsed.
    pub fn version(&self) -> Option<PgvectorVersion> {
        match self {
            Self::Supported(v) | Self::Unsupported(v) | Self::SettingMissing(v) => Some(*v),
            Self::Missing | Self::Malformed(_) => None,
        }
    }

    /// What the operator should do, or `None` when supported. Contains versions only,
    /// never connection details.
    pub fn remedy(&self) -> Option<String> {
        let min = MIN_PGVECTOR_VERSION;
        match self {
            Self::Supported(_) => None,
            Self::Unsupported(v) => Some(format!(
                "pgvector {v} is installed in this database, but Persistora needs pgvector \
                 >= {min} (vector search sets {ITERATIVE_SCAN_SETTING}, added in 0.8.0): \
                 install pgvector >= {min} on the PostgreSQL server, then run \
                 `ALTER EXTENSION vector UPDATE;` in this database as the extension owner"
            )),
            Self::Missing => Some(format!(
                "the pgvector extension (`vector`) is not installed in this database: \
                 install pgvector >= {min} on the PostgreSQL server and apply the \
                 migrations as the owner role (`persistora-server migrate`)"
            )),
            Self::Malformed(raw) => Some(format!(
                "cannot parse the installed pgvector version {raw:?} (expected \
                 MAJOR.MINOR[.PATCH]); Persistora needs pgvector >= {min}"
            )),
            Self::SettingMissing(v) => Some(format!(
                "the catalog reports pgvector {v}, but the pgvector library loaded by \
                 PostgreSQL does not define {ITERATIVE_SCAN_SETTING} (the library is older \
                 than the catalog version): install a pgvector library >= {min} on the \
                 PostgreSQL server"
            )),
        }
    }
}

/// Classify `pg_extension.extversion` (`None` = extension not installed) before the
/// library check. A supported result is only provisional: [`with_setting_check`]
/// confirms it.
pub(crate) fn classify_version(extversion: Option<&str>) -> PgvectorStatus {
    let Some(raw) = extversion else {
        return PgvectorStatus::Missing;
    };
    match PgvectorVersion::parse(raw) {
        None => PgvectorStatus::Malformed(raw.chars().take(MAX_REPORTED_LEN).collect()),
        Some(v) if v < MIN_PGVECTOR_VERSION => PgvectorStatus::Unsupported(v),
        Some(v) => PgvectorStatus::Supported(v),
    }
}

/// Apply the library check to a provisional result: a supported version whose loaded
/// library does not define `hnsw.iterative_scan` is not supported.
pub(crate) fn with_setting_check(status: PgvectorStatus, setting_defined: bool) -> PgvectorStatus {
    match status {
        PgvectorStatus::Supported(v) if !setting_defined => PgvectorStatus::SettingMissing(v),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(major: u32, minor: u32, patch: u32) -> PgvectorVersion {
        PgvectorVersion::new(major, minor, patch)
    }

    #[test]
    fn parses_two_and_three_component_versions() {
        assert_eq!(PgvectorVersion::parse("0.8.0"), Some(v(0, 8, 0)));
        assert_eq!(PgvectorVersion::parse("0.8.7"), Some(v(0, 8, 7)));
        assert_eq!(PgvectorVersion::parse("0.8"), Some(v(0, 8, 0)));
        assert_eq!(PgvectorVersion::parse("1.0.0"), Some(v(1, 0, 0)));
        assert_eq!(PgvectorVersion::parse("0.10.0"), Some(v(0, 10, 0)));
        assert_eq!(
            PgvectorVersion::parse("4294967295.0"),
            Some(v(u32::MAX, 0, 0))
        );
    }

    #[test]
    fn rejects_malformed_versions() {
        for s in [
            "",
            ".",
            "0",
            "8",
            "abc",
            "0.8.x",
            "0.8.0-rc1",
            "0.8.0+build",
            " 0.8.0",
            "0.8.0 ",
            "0.8.0\n",
            "+0.8.0",
            "0.+8.0",
            "-0.8.0",
            "0..8",
            "0.8.",
            ".0.8",
            "0.8.0.1",
            "v0.8.0",
            "0,8,0",
            "٠.٨.٠",          // non-ASCII digits
            "4294967296.0.0", // u32 overflow
            "0.99999999999999999999.0",
        ] {
            assert_eq!(PgvectorVersion::parse(s), None, "{s:?} must not parse");
        }
    }

    #[test]
    fn compares_numerically_not_lexicographically() {
        // As strings, "0.10.0" < "0.8.0" and "0.8.10" < "0.8.9"; as versions they are not.
        assert!(v(0, 10, 0) > v(0, 8, 0));
        assert!(v(0, 8, 10) > v(0, 8, 9));
        assert!(v(1, 0, 0) > v(0, 99, 99));
        assert!(v(0, 7, 99) < MIN_PGVECTOR_VERSION);
        assert_eq!(
            v(0, 8, 0).cmp(&MIN_PGVECTOR_VERSION),
            std::cmp::Ordering::Equal
        );
        assert_eq!(MIN_PGVECTOR_VERSION.to_string(), "0.8.0");
    }

    #[test]
    fn supported_versions() {
        for (raw, want) in [
            ("0.8.0", v(0, 8, 0)),
            ("0.8.7", v(0, 8, 7)),
            ("0.8", v(0, 8, 0)),
            ("0.9.0", v(0, 9, 0)),
            ("0.10.0", v(0, 10, 0)),
            ("1.0.0", v(1, 0, 0)),
        ] {
            let s = with_setting_check(classify_version(Some(raw)), true);
            assert_eq!(s, PgvectorStatus::Supported(want), "{raw}");
            assert!(s.is_supported());
            assert_eq!(s.code(), "supported");
            assert_eq!(s.version(), Some(want));
            assert_eq!(s.remedy(), None);
        }
    }

    #[test]
    fn unsupported_versions_are_refused_with_a_remedy() {
        for (raw, want) in [
            ("0.7.4", v(0, 7, 4)),
            ("0.6.2", v(0, 6, 2)),
            ("0.5.1", v(0, 5, 1)),
            ("0.7", v(0, 7, 0)),
            ("0.0.0", v(0, 0, 0)),
        ] {
            // Even if the setting happened to be defined, the catalog version decides.
            for setting in [true, false] {
                let s = with_setting_check(classify_version(Some(raw)), setting);
                assert_eq!(s, PgvectorStatus::Unsupported(want), "{raw}");
                assert!(!s.is_supported());
                assert_eq!(s.code(), "unsupported");
                assert_eq!(s.version(), Some(want));
                let r = s.remedy().expect("remedy");
                assert!(r.contains(&format!("pgvector {want}")), "{r}");
                assert!(r.contains(">= 0.8.0"), "{r}");
                assert!(r.contains("ALTER EXTENSION vector UPDATE"), "{r}");
            }
        }
    }

    #[test]
    fn missing_extension_is_not_supported() {
        let s = with_setting_check(classify_version(None), false);
        assert_eq!(s, PgvectorStatus::Missing);
        assert!(!s.is_supported());
        assert_eq!(s.code(), "missing");
        assert_eq!(s.version(), None);
        assert!(s.remedy().expect("remedy").contains("not installed"));
    }

    #[test]
    fn malformed_versions_fail_closed() {
        for raw in [
            "",
            "abc",
            "0.8.x",
            "0.8.0-rc1",
            " 0.8.0",
            "0.8.0.1",
            "99999999999.0",
        ] {
            let s = with_setting_check(classify_version(Some(raw)), true);
            assert_eq!(s, PgvectorStatus::Malformed(raw.to_string()), "{raw:?}");
            assert!(!s.is_supported());
            assert_eq!(s.code(), "malformed");
            assert_eq!(s.version(), None);
            assert!(s.remedy().expect("remedy").contains("cannot parse"));
        }
    }

    #[test]
    fn malformed_version_is_truncated_in_diagnostics() {
        let long = "x".repeat(10_000);
        let PgvectorStatus::Malformed(reported) = classify_version(Some(&long)) else {
            panic!("expected malformed");
        };
        assert_eq!(reported.chars().count(), MAX_REPORTED_LEN);
        // Multi-byte characters are truncated on character boundaries.
        let wide = "é".repeat(100);
        let PgvectorStatus::Malformed(reported) = classify_version(Some(&wide)) else {
            panic!("expected malformed");
        };
        assert_eq!(reported.chars().count(), MAX_REPORTED_LEN);
    }

    #[test]
    fn supported_catalog_version_without_the_setting_is_not_supported() {
        let s = with_setting_check(classify_version(Some("0.8.7")), false);
        assert_eq!(s, PgvectorStatus::SettingMissing(v(0, 8, 7)));
        assert!(!s.is_supported());
        assert_eq!(s.code(), "setting_missing");
        assert_eq!(s.version(), Some(v(0, 8, 7)));
        assert!(s.remedy().expect("remedy").contains(ITERATIVE_SCAN_SETTING));
    }
}
