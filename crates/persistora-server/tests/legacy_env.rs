//! The pre-rebrand `COGNIVEX_*` environment variables keep configuring the server
//! (docs/REBRANDING.md). No database is needed: the URL points at a closed local port,
//! so the server gets past argument parsing and fails to connect.

use std::process::{Command, Output};

fn server(args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_persistora-server"));
    for (k, _) in std::env::vars() {
        if k.starts_with("PERSISTORA_") || k.starts_with("COGNIVEX_") {
            cmd.env_remove(k);
        }
    }
    cmd.args(args).envs(env.iter().copied());
    cmd.output().expect("run persistora-server")
}

const URL: &str = "postgres://cognivex:s3cret-pw@127.0.0.1:9/cognivex";

#[test]
fn missing_database_url_is_a_usage_error() {
    let o = server(&["migrate"], &[]);
    assert_eq!(o.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&o.stderr).contains("--database-url"));
}

#[test]
fn legacy_database_url_is_accepted() {
    let o = server(&["migrate"], &[("COGNIVEX_DATABASE_URL", URL)]);
    let err = String::from_utf8_lossy(&o.stderr);
    // Parsing succeeded (not clap's exit code 2); connecting to the closed port failed.
    assert_eq!(o.status.code(), Some(1), "{err}");
    assert!(
        err.contains("COGNIVEX_DATABASE_URL is deprecated; set PERSISTORA_DATABASE_URL"),
        "{err}"
    );
    assert!(
        !err.contains("s3cret-pw"),
        "the URL's password leaked: {err}"
    );
}

#[test]
fn legacy_and_new_names_mix_per_variable() {
    // New name for the URL, legacy name for a tuning knob with a range check: the
    // legacy value is parsed (and rejected) exactly as the new name would be.
    let o = server(
        &["migrate"],
        &[
            ("PERSISTORA_DATABASE_URL", URL),
            ("COGNIVEX_HNSW_EF_SEARCH", "0"),
        ],
    );
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(2), "{err}");
    assert!(
        err.contains("COGNIVEX_HNSW_EF_SEARCH is deprecated"),
        "{err}"
    );
    assert!(
        !err.contains("PERSISTORA_DATABASE_URL is deprecated"),
        "{err}"
    );
}
