//! Compatibility with the names used before the rebrand.
//!
//! Persistora DB was called Cognivex DB until v0.3.0-alpha.1. Every environment
//! variable is now `PERSISTORA_*`. The old `COGNIVEX_*` name is still read when the new
//! one is unset, so existing deployments, scripts and secrets keep working; when both
//! are set the new name wins. Binaries print one deprecation warning per legacy name
//! in use and never print values.
//!
//! The list of every legacy identifier that is kept on purpose (database roles, RLS
//! settings, stored keys, hash domain separators) is in `docs/REBRANDING.md`.

/// Prefix of every current environment variable.
pub const ENV_PREFIX: &str = "PERSISTORA_";
/// Prefix of the pre-rebrand environment variables, still accepted.
pub const LEGACY_ENV_PREFIX: &str = "COGNIVEX_";

/// The legacy name of a `PERSISTORA_*` variable: `PERSISTORA_URL` → `COGNIVEX_URL`.
/// `None` for names outside the `PERSISTORA_` namespace.
pub fn legacy_env_name(name: &str) -> Option<String> {
    name.strip_prefix(ENV_PREFIX)
        .filter(|rest| !rest.is_empty())
        .map(|rest| format!("{LEGACY_ENV_PREFIX}{rest}"))
}

/// The legacy variable to read instead of `name`, if any: only when `name` is a
/// `PERSISTORA_*` variable that is unset and its `COGNIVEX_*` counterpart is set.
/// `is_set` reports whether a variable exists (an empty value counts as set).
pub fn legacy_fallback(name: &str, is_set: impl Fn(&str) -> bool) -> Option<String> {
    if is_set(name) {
        return None;
    }
    legacy_env_name(name).filter(|legacy| is_set(legacy))
}

/// Like [`std::env::var`], but falls back to the legacy `COGNIVEX_*` name when the
/// `PERSISTORA_*` variable is unset. Prints a deprecation warning (name only) on
/// stderr when the legacy name is used.
pub fn env_var(name: &str) -> Result<String, std::env::VarError> {
    match legacy_fallback(name, |n| std::env::var_os(n).is_some()) {
        Some(legacy) => {
            warn_legacy(&legacy, name);
            std::env::var(legacy)
        }
        None => std::env::var(name),
    }
}

/// The deprecation message for a legacy variable. Never includes the value.
pub fn deprecation_message(legacy: &str, current: &str) -> String {
    format!("warning: {legacy} is deprecated; set {current} instead (the old name still works)")
}

fn warn_legacy(legacy: &str, current: &str) {
    eprintln!("{}", deprecation_message(legacy, current));
}

/// Points every `env = "PERSISTORA_*"` argument of a clap command (and its
/// subcommands) at the legacy `COGNIVEX_*` variable when only the legacy one is set,
/// and returns the legacy names that will be used. Call it on `Cli::command()` before
/// parsing; clap then reads values, defaults and precedence exactly as before.
#[cfg(feature = "clap")]
pub fn with_legacy_env(cmd: clap::Command) -> (clap::Command, Vec<(String, String)>) {
    with_legacy_env_from(cmd, |n| std::env::var_os(n).is_some())
}

/// [`with_legacy_env`] with an explicit lookup, for tests.
#[cfg(feature = "clap")]
pub fn with_legacy_env_from(
    mut cmd: clap::Command,
    is_set: impl Fn(&str) -> bool + Copy,
) -> (clap::Command, Vec<(String, String)>) {
    let mut used = Vec::new();
    let swaps: Vec<(clap::Id, String, String)> = cmd
        .get_arguments()
        .filter_map(|a| {
            let env = a.get_env()?.to_str()?;
            let legacy = legacy_fallback(env, is_set)?;
            Some((a.get_id().clone(), env.to_owned(), legacy))
        })
        .collect();
    for (id, current, legacy) in swaps {
        // clap stores env names as &'static str; this leaks one short string per
        // legacy variable actually in use, once per process.
        let name: &'static str = Box::leak(legacy.clone().into_boxed_str());
        cmd = cmd.mut_arg(id, |a| a.env(name));
        used.push((legacy, current));
    }
    let subs: Vec<String> = cmd
        .get_subcommands()
        .map(|s| s.get_name().to_owned())
        .collect();
    for sub in subs {
        let mut sub_used = Vec::new();
        cmd = cmd.mut_subcommand(&sub, |s| {
            let (s, u) = with_legacy_env_from(s, is_set);
            sub_used = u;
            s
        });
        used.extend(sub_used);
    }
    used.sort();
    used.dedup();
    (cmd, used)
}

/// Prints one deprecation warning per legacy variable in use.
pub fn warn_legacy_in_use(used: &[(String, String)]) {
    for (legacy, current) in used {
        warn_legacy(legacy, current);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(names: &'static [&'static str]) -> impl Fn(&str) -> bool + Copy {
        move |n| names.contains(&n)
    }

    #[test]
    fn maps_new_names_to_legacy_names() {
        assert_eq!(
            legacy_env_name("PERSISTORA_URL").as_deref(),
            Some("COGNIVEX_URL")
        );
        assert_eq!(
            legacy_env_name("PERSISTORA_MCP_ALLOW_BRANCH_MERGE").as_deref(),
            Some("COGNIVEX_MCP_ALLOW_BRANCH_MERGE")
        );
        assert_eq!(legacy_env_name("PERSISTORA_"), None);
        assert_eq!(legacy_env_name("DATABASE_URL"), None);
        assert_eq!(legacy_env_name("COGNIVEX_URL"), None);
    }

    #[test]
    fn new_name_wins_when_both_are_set() {
        let s = set(&["PERSISTORA_URL", "COGNIVEX_URL"]);
        assert_eq!(legacy_fallback("PERSISTORA_URL", s), None);
    }

    #[test]
    fn legacy_name_is_used_only_when_new_name_is_unset() {
        let s = set(&["COGNIVEX_URL"]);
        assert_eq!(
            legacy_fallback("PERSISTORA_URL", s).as_deref(),
            Some("COGNIVEX_URL")
        );
        assert_eq!(legacy_fallback("PERSISTORA_API_KEY", s), None);
        assert_eq!(legacy_fallback("PERSISTORA_URL", set(&[])), None);
    }

    #[test]
    fn deprecation_message_names_both_variables_and_no_value() {
        let m = deprecation_message("COGNIVEX_ADMIN_TOKEN", "PERSISTORA_ADMIN_TOKEN");
        assert!(m.contains("COGNIVEX_ADMIN_TOKEN") && m.contains("PERSISTORA_ADMIN_TOKEN"));
        assert!(!m.contains('='));
    }

    #[cfg(feature = "clap")]
    mod clap_glue {
        use super::*;
        use clap::{Arg, Command};

        fn cmd() -> Command {
            Command::new("t")
                .arg(Arg::new("url").long("url").env("PERSISTORA_URL"))
                .arg(
                    Arg::new("key")
                        .long("key")
                        .env("PERSISTORA_API_KEY")
                        .global(true),
                )
                .subcommand(
                    Command::new("serve").arg(Arg::new("bind").long("bind").env("PERSISTORA_BIND")),
                )
        }

        fn env_of(c: &Command, id: &str) -> String {
            c.get_arguments()
                .find(|a| a.get_id() == id)
                .and_then(|a| a.get_env())
                .and_then(|e| e.to_str())
                .unwrap()
                .to_owned()
        }

        #[test]
        fn swaps_only_args_whose_legacy_variable_alone_is_set() {
            let (c, used) = with_legacy_env_from(cmd(), set(&["COGNIVEX_URL", "COGNIVEX_BIND"]));
            assert_eq!(env_of(&c, "url"), "COGNIVEX_URL");
            assert_eq!(env_of(&c, "key"), "PERSISTORA_API_KEY");
            let serve = c.find_subcommand("serve").unwrap();
            assert_eq!(env_of(serve, "bind"), "COGNIVEX_BIND");
            assert_eq!(
                used,
                vec![
                    ("COGNIVEX_BIND".to_owned(), "PERSISTORA_BIND".to_owned()),
                    ("COGNIVEX_URL".to_owned(), "PERSISTORA_URL".to_owned()),
                ]
            );
        }

        #[test]
        fn leaves_args_alone_when_the_new_variable_is_set() {
            let (c, used) = with_legacy_env_from(cmd(), set(&["PERSISTORA_URL", "COGNIVEX_URL"]));
            assert_eq!(env_of(&c, "url"), "PERSISTORA_URL");
            assert!(used.is_empty());
        }
    }
}
