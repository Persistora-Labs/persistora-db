//! Static guard for AGENTS.md invariant 2 on version history: every statement that
//! reads or writes `memory_versions` filters by tenant itself, even where it keys on a
//! globally unique memory id that the same transaction already checked against the
//! tenant. Row-level security hides a missing filter from every database test (the
//! runtime role is always scoped to one tenant), so this test reads the SQL instead.
//!
//! Phase 5 review (finding P2-13 of the Phase 2 review): the version snapshot written on
//! every mutation, the "current change kind" sub-select of snapshot items and one
//! snapshot-item join keyed on ids only.

/// Every storage module that may hold SQL (this guard excluded).
const SOURCES: &[(&str, &str)] = &[
    ("audit.rs", include_str!("audit.rs")),
    ("batch.rs", include_str!("batch.rs")),
    ("branches.rs", include_str!("branches.rs")),
    ("events.rs", include_str!("events.rs")),
    ("identity.rs", include_str!("identity.rs")),
    ("insights.rs", include_str!("insights.rs")),
    ("intelligence.rs", include_str!("intelligence.rs")),
    ("lib.rs", include_str!("lib.rs")),
    ("lifecycle.rs", include_str!("lifecycle.rs")),
    ("memories.rs", include_str!("memories.rs")),
    ("pgvector_compat.rs", include_str!("pgvector_compat.rs")),
    ("query.rs", include_str!("query.rs")),
    ("rows.rs", include_str!("rows.rs")),
    ("search.rs", include_str!("search.rs")),
    ("segments.rs", include_str!("segments.rs")),
    ("snapshots.rs", include_str!("snapshots.rs")),
];

/// The SQL from `at` to the end of the string literal (or query-builder fragment) it is
/// in: the next quote followed by `)`, `;` or `,`.
fn fragment(src: &str, at: usize) -> &str {
    let rest = &src[at..];
    let end = ["\")", "\";", "\","]
        .iter()
        .filter_map(|t| rest.find(t))
        .min()
        .unwrap_or(rest.len());
    &rest[..end]
}

/// Statements over `memory_versions` that do not name the tenant themselves, as
/// `file:line: kind`.
fn unfiltered(file: &str, src: &str) -> (usize, Vec<String>) {
    const TABLE: &str = "memory_versions";
    let mut checked = 0;
    let mut missing = Vec::new();
    for (at, _) in src.match_indices(TABLE) {
        let line_start = src[..at].rfind('\n').map_or(0, |i| i + 1);
        let before = &src[line_start..at];
        if before.trim_start().starts_with("//") {
            continue; // a comment
        }
        // The SQL keyword right before the table name; anything else (a quoted table
        // name, a backticked mention) is not a statement.
        let keyword = before
            .trim_end()
            .rsplit(|c: char| !c.is_ascii_alphabetic())
            .next()
            .unwrap_or("");
        if !matches!(keyword, "FROM" | "JOIN" | "UPDATE" | "INTO") {
            continue;
        }
        let sql = fragment(src, at);
        let alias = sql[TABLE.len()..]
            .split_whitespace()
            .next()
            .filter(|w| w.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
            .filter(|w| !matches!(*w, "SET" | "WHERE" | "AS" | "ON"));
        // An aliased read or join must constrain its own alias's tenant; an UPDATE,
        // DELETE or INSERT … SELECT must bind the tenant.
        let ok = match (keyword, alias) {
            ("FROM" | "JOIN", Some(a)) => sql.contains(&format!("{a}.tenant_id")),
            _ => sql.contains("tenant_id = $"),
        };
        checked += 1;
        if !ok {
            let line = src[..at].matches('\n').count() + 1;
            missing.push(format!("{file}:{line}: {keyword} {TABLE}"));
        }
    }
    (checked, missing)
}

#[test]
fn every_memory_versions_statement_filters_by_tenant_itself() {
    let mut checked = 0;
    let mut missing = Vec::new();
    for (file, src) in SOURCES {
        let (n, m) = unfiltered(file, src);
        checked += n;
        missing.extend(m);
    }
    assert!(
        missing.is_empty(),
        "statements over memory_versions without their own tenant filter \
         (AGENTS.md invariant 2):\n{}",
        missing.join("\n")
    );
    // The scan must keep finding the statements it guards (a renamed file or a
    // reformatted keyword would otherwise make it pass vacuously).
    assert!(checked >= 14, "only {checked} statements found");
}

#[test]
fn the_guard_rejects_statements_keyed_on_ids_only() {
    // The statements as they were before the Phase 5 fix.
    let before = concat!(
        "sqlx::query(\"UPDATE memory_versions SET superseded_at = $1 WHERE memory_id = $2 ",
        "AND superseded_at IS NULL\")\n",
        "const S: &str = \"INSERT INTO memory_versions (memory_id, tenant_id) SELECT id, ",
        "tenant_id FROM memories WHERE id = $5\";\n",
        "const I: &str = \"(SELECT cv.change_kind FROM memory_versions cv ",
        "WHERE cv.memory_id = c.id) FROM memory_snapshot_items si ",
        "JOIN memory_versions m ON m.memory_id = si.memory_id AND m.version = si.version ",
        "JOIN memories c ON c.tenant_id = si.tenant_id AND c.id = si.memory_id\";\n",
        "/// `memory_versions` in a comment, and a table name: \"memory_versions\",\n",
    );
    let (checked, missing) = unfiltered("before.rs", before);
    assert_eq!(checked, 4);
    assert_eq!(
        missing,
        [
            "before.rs:1: UPDATE memory_versions",
            "before.rs:2: INTO memory_versions",
            "before.rs:3: FROM memory_versions",
            "before.rs:3: JOIN memory_versions",
        ]
    );
    let after = concat!(
        "\"UPDATE memory_versions SET superseded_at = $1 WHERE tenant_id = $3 ",
        "AND memory_id = $2\";\n",
        "\"JOIN memory_versions m ON m.tenant_id = si.tenant_id AND m.memory_id = si.memory_id\";\n",
    );
    assert_eq!(unfiltered("after.rs", after), (2, Vec::new()));
}
