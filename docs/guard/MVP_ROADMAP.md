# Persistora Guard: MVP roadmap (draft, 2026-12-04)

**Gate 0 (before any code):** maintainer approval; a final name and trademark search by
counsel (research §7 found no conflicts in registries but a live USPTO mark "PERSISTOR"
and an unknown-owner GitHub org `Persistora`); at least three design-partner
conversations confirming the problem (Persistora DB discovery questionnaire plus tool
questions). No repository is created before Gate 0.

| Phase | Weeks | Scope | Exit criteria (tested) |
|---|---|---|---|
| M0 Spike | 1–2 | Rust proxy for MCP Streamable HTTP to one upstream; JWT auth with operator JWKS; Cedar decision on (agent, tool, args); deny by default; audit to PostgreSQL | Red-team replay: 0 calls allowed outside policy; p99 decision overhead measured on a dev box and recorded |
| M1 MVP core | 3–6 | Bindings (issuer, subject → agent); tool list filtering; JSON-Schema validation; tool description pinning; per-agent/per-tool rate limits (PG-backed); fail-closed; Helm chart; `guard test` | Negative tests per threat T1–T4, T8, T14, T15; Kind e2e; no token passthrough test |
| M2 Approvals | 7–9 | Approval gate (hold or retry-with-id), web UI, Slack/Teams webhook, expiry, argument-digest binding, four-eyes option | Approval cannot be replayed for different args or policy version (tests) |
| M3 Simulation + audit export | 10–11 | `guard simulate` replay with decision diffs; OTLP/JSONL SIEM export; incident grouping (deterministic thresholds) | Simulator flags a seeded unintended change; export verified in a sample SIEM |
| M4 Design-partner pilot | 12–14 | Deploy with 1–2 partners; credential brokering for one cloud (AWS via EKS Pod Identity); DLP patterns | Pilot metrics in PRODUCT_REQUIREMENTS.md §7 |
| v1 (later) | — | CRDs + controller, HTTP/OpenAPI mode, agentgateway/Envoy ext-authz mode, optional Persistora DB security memory, OIDC SSO for UI | Partner-driven |

Staffing assumption: one engineer full time; the Persistora DB maintainer cannot carry
both without slowing DB adoption work (see COMPETITIVE_ANALYSIS.md §5).
