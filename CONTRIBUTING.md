# Contributing to Cognivex DB

Thank you for helping. Cognivex is Apache-2.0 licensed; by contributing you agree your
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
   python -m unittest discover -s sdk/python/tests
   ```
   Run DB tests too if you touched storage, auth or routes (see AGENTS.md §4).
6. Open a pull request; CI must be green. Maintainers review; nothing is merged without
   review and passing checks.

## Guidelines

- Correctness and security before performance. Add a failing test first for bugs.
- No new mandatory external services or paid APIs.
- New dependencies must pass `cargo deny check` (permissive licenses only).
- Benchmarks must be reproducible and must report losses as well as wins.
- Report security issues privately — see [SECURITY.md](SECURITY.md), not public issues.

Participation is governed by our [Code of Conduct](CODE_OF_CONDUCT.md).
