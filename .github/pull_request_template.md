<!--
Sections follow the task template in AGENTS.md §3. Write "n/a" rather than deleting a
section. Never paste API keys, tokens or real memory content.
Title: a conventional commit (feat:, fix:, docs:, test:, refactor:, perf:, ci:, security:).
-->

## 1. Objective

## 2. Architecture and dependencies

<!-- Crates/files touched, new dependencies (license/advisory check: `cargo deny check`), ADR if this is a major decision. -->

## 3. Acceptance criteria

## 4. Implementation

## 5. Automated tests

<!-- Commands you ran and their actual results. DB tests run in CI at minimum. Do not claim a result you did not observe. -->

## 6. Security considerations

<!-- Invariants touched (AGENTS.md §2). Security-relevant changes need a negative test (cross-tenant, role, injection, limits). -->

## 7. Documentation changes

<!-- API reference, data model, OpenAPI (`cargo run -p persistora-server -- openapi > docs/api/openapi.json`), DEVELOPMENT_STATUS.md evidence, ADRs. -->

## 8. Review findings

## 9. Remaining limitations

## Checklist

- [ ] `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings` pass
- [ ] `cargo test --workspace` passes; DB tests pass in CI (`integration` job)
- [ ] SDK / Studio checks pass if touched (`sdk/python`, `sdk/typescript`, `studio`; commands in AGENTS.md §4)
- [ ] New behaviour has tests at the right layer; security-relevant changes include a negative test
- [ ] No secrets, keys or real memory content in code, tests, logs or this description
- [ ] Docs updated; no claim without executed evidence (invariant 11)
