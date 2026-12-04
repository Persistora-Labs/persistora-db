//! The pre-rebrand `COGNIVEX_*` environment variables keep configuring the MCP server
//! (docs/REBRANDING.md). stdin is empty, so the stdio server starts and exits at once.

use std::process::{Command, Output, Stdio};

fn mcp(env: &[(&str, &str)]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_persistora-mcp"));
    for (k, _) in std::env::vars() {
        if k.starts_with("PERSISTORA_") || k.starts_with("COGNIVEX_") {
            cmd.env_remove(k);
        }
    }
    cmd.envs(env.iter().copied()).stdin(Stdio::null());
    cmd.output().expect("run persistora-mcp")
}

const KEY: &str = "cvx_00000000000000000000000000000000000000000000000000000000deadbeef";

#[test]
fn api_key_is_required() {
    let o = mcp(&[]);
    assert!(!o.status.success());
    assert!(String::from_utf8_lossy(&o.stderr).contains("PERSISTORA_API_KEY must be set"));
}

#[test]
fn legacy_api_key_variable_is_accepted_and_never_printed() {
    let o = mcp(&[
        ("COGNIVEX_API_KEY", KEY),
        ("COGNIVEX_URL", "http://127.0.0.1:9"),
    ]);
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "{err}");
    assert!(err.contains("stdin closed"), "{err}");
    assert!(
        err.contains("COGNIVEX_API_KEY is deprecated; set PERSISTORA_API_KEY"),
        "{err}"
    );
    assert!(err.contains("COGNIVEX_URL is deprecated"), "{err}");
    assert!(!err.contains("deadbeef"), "{err}");
}

#[test]
fn new_api_key_variable_needs_no_warning() {
    let o = mcp(&[("PERSISTORA_API_KEY", KEY), ("COGNIVEX_API_KEY", "ignored")]);
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "{err}");
    assert!(!err.contains("deprecated"), "{err}");
}
