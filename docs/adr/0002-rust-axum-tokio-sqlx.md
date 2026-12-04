# ADR 0002: Rust with Axum, Tokio and sqlx

- Status: Accepted
- Date: 2026-12-02

## Context

The server must be memory-safe, predictable under load, easy to ship as one static-ish
binary, and suitable for a later native engine.

## Decision

Rust (edition 2024) with Tokio (async runtime), Axum (HTTP), sqlx (PostgreSQL driver with
embedded migrations), utoipa (OpenAPI generated from code), tracing (logs), prometheus
(metrics), clap (CLIs), proptest (property tests). Workspace split: `persistora-core`
(pure types, validation, ranking — no I/O), `-auth`, `-storage`, `-server`, `-client`,
`-cli`, `-mcp`, plus a `tests` crate. Dependencies are license-checked with cargo-deny.

## Alternatives considered

- **Go:** fast to write, but weaker type-level guarantees and less suited to a future engine.
- **Actix-web / Hyper directly:** Axum offers the same performance class with simpler
  middleware composition via Tower.
- **Diesel / SeaORM:** compile-time schemas are heavier; the SQL here (RLS GUCs, pgvector
  operators, advisory locks) is clearer as hand-written parameterized SQL.

## Consequences

- Pure `core` crate enables fast unit and property tests without a database.
- sqlx queries are checked at runtime, not compile time (no `DATABASE_URL` needed to
  build); integration tests must cover them.
- Windows development needs the GNU toolchain or MSVC build tools (see AGENTS.md).
