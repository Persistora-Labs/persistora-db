# Contributing to Persistora DB

Thank you for helping. Persistora is Apache-2.0 licensed; by contributing you agree your
contribution is licensed under the same terms (inbound = outbound).

## Workflow

1. Open an issue (or comment on one) describing the problem or proposal. Larger design
   changes should come with an ADR in `docs/adr/`.
2. Fork, branch from `main` (`feat/...`, `fix/...`), keep changes small.
3. Follow the invariants and task template in [AGENTS.md](AGENTS.md).
4. Use conventional commit messages: `feat:`, `fix:`, `docs:`, `test:`, `refactor:`,
   `perf:`, `ci:`, `security:`.
5. Before pushing:
   ```bash
   cargo fmt --all -- --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   python -m unittest discover -s sdk/python/tests -v
   ```
   If you touched the TypeScript SDK or Studio, also run their checks:
   ```bash
   (cd sdk/typescript && npm ci && npm run lint && npm run typecheck && npm test)
   (cd studio && npm ci && npm run lint && npm run typecheck && npm test && npm run build)
   ```
   Run DB tests too if you touched storage, auth or routes (see AGENTS.md §4). After
   changing routes or wire types, regenerate `docs/api/openapi.json` (AGENTS.md §4;
   CI diffs it).
6. Open a pull request; CI must be green. Maintainers review; nothing is merged without
   review and passing checks.

### Branch protection on `main`

`main` is protected by two repository rulesets (Settings → Rules → Rulesets):

1. **main: required CI and history protection** — no bypass for anyone:
   - force pushes and branch deletion are blocked;
   - all five CI jobs must pass on a branch that is up to date with `main`:
     `fmt / clippy / unit tests`, `integration (PostgreSQL + pgvector)`,
     `licenses / advisories / secrets`, `container build / SBOM / scan`,
     `benchmark smoke (release build)`.
2. **main: pull request review** — changes land only through pull requests with
   1 approving review (new pushes dismiss earlier approvals) and all review
   conversations resolved. Repository **admins may bypass this ruleset when merging a
   pull request** (bypass mode "pull request"), which lets the single maintainer merge
   their own PRs, since GitHub never lets an author approve their own PR. The bypass
   cannot skip CI (ruleset 1) and does not allow direct pushes. Bypasses are recorded
   in the ruleset insights log.

Code-owner review (`.github/CODEOWNERS`) is not yet required. Once there is a second
maintainer, remove the admin bypass from ruleset 2 and require code-owner review.

## Guidelines

- Correctness and security before performance. Add a failing test first for bugs.
- No new mandatory external services or paid APIs.
- New dependencies must pass `cargo deny check` (permissive licenses only).
- Benchmarks must be reproducible and must report losses as well as wins.
- Report security issues privately — see [SECURITY.md](SECURITY.md), not public issues.

Participation is governed by our [Code of Conduct](CODE_OF_CONDUCT.md).
