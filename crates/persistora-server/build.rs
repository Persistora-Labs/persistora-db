//! Embeds the git commit (from `PERSISTORA_GIT_COMMIT`, set by the container build and CI)
//! (or the legacy `COGNIVEX_GIT_COMMIT`) into the binary as `PERSISTORA_BUILD_COMMIT`; "unknown" when not provided.
fn main() {
    println!("cargo:rerun-if-env-changed=PERSISTORA_GIT_COMMIT");
    // Legacy name from before the rebrand (docs/REBRANDING.md); the new name wins.
    println!("cargo:rerun-if-env-changed=COGNIVEX_GIT_COMMIT");
    let commit = std::env::var("PERSISTORA_GIT_COMMIT")
        .or_else(|_| std::env::var("COGNIVEX_GIT_COMMIT"))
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
    println!("cargo:rustc-env=PERSISTORA_BUILD_COMMIT={commit}");
}
