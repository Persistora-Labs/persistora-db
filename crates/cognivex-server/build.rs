//! Embeds the git commit (from `COGNIVEX_GIT_COMMIT`, set by the container build and CI)
//! into the binary as `COGNIVEX_BUILD_COMMIT`; "unknown" when not provided.
fn main() {
    println!("cargo:rerun-if-env-changed=COGNIVEX_GIT_COMMIT");
    let commit = std::env::var("COGNIVEX_GIT_COMMIT")
        .ok()
        .map(|c| {
            c.trim()
                .chars()
                .filter(char::is_ascii_alphanumeric)
                .take(40)
                .collect::<String>()
        })
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| "unknown".into());
    println!("cargo:rustc-env=COGNIVEX_BUILD_COMMIT={commit}");
}
