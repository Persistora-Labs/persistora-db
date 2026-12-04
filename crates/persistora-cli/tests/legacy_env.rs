//! The pre-rebrand `COGNIVEX_*` environment variables keep working (docs/REBRANDING.md).
//! Runs the real `persistora` binary against a closed local port, so no server is needed.

use std::process::{Command, Output};

fn cli(env: &[(&str, &str)]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_persistora"));
    // Start from a clean slate: CI exports PERSISTORA_* variables for other tests.
    for (k, _) in std::env::vars() {
        if k.starts_with("PERSISTORA_") || k.starts_with("COGNIVEX_") {
            cmd.env_remove(k);
        }
    }
    cmd.args(["health"]).envs(env.iter().copied());
    cmd.output().expect("run persistora")
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn legacy_url_variable_is_used_when_the_new_one_is_unset() {
    let o = cli(&[("COGNIVEX_URL", "http://127.0.0.1:9")]);
    let err = stderr(&o);
    assert!(!o.status.success());
    assert!(err.contains("127.0.0.1:9"), "{err}");
    assert!(
        err.contains("COGNIVEX_URL is deprecated; set PERSISTORA_URL"),
        "{err}"
    );
}

#[test]
fn new_variable_wins_over_the_legacy_one() {
    let o = cli(&[
        ("PERSISTORA_URL", "http://127.0.0.1:7"),
        ("COGNIVEX_URL", "http://127.0.0.1:9"),
    ]);
    let err = stderr(&o);
    assert!(err.contains("127.0.0.1:7"), "{err}");
    assert!(!err.contains("127.0.0.1:9"), "{err}");
    assert!(!err.contains("deprecated"), "{err}");
}

#[test]
fn legacy_secret_values_are_never_printed() {
    let secret = "cvx_00000000000000000000000000000000000000000000000000000000deadbeef";
    let o = cli(&[
        ("COGNIVEX_URL", "http://127.0.0.1:9"),
        ("COGNIVEX_API_KEY", secret),
    ]);
    let err = stderr(&o);
    assert!(err.contains("COGNIVEX_API_KEY is deprecated"), "{err}");
    assert!(!err.contains("deadbeef"), "{err}");
    assert!(!String::from_utf8_lossy(&o.stdout).contains("deadbeef"));
}
