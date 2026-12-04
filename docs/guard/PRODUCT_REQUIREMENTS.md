# Persistora Guard: product requirements (draft, 2026-12-04)

**Status: design proposal only.** No repository, code, package or name has been created.
Implementation needs the maintainer's approval. Working name "Persistora Guard" (naming
caveats: [research §7](research/GUARD_RESEARCH_2026-12.md#7-naming-check-persistora-guard)).

## 1. Problem

Agents now call tools, MCP servers, internal APIs and cloud control planes with real
credentials. Today most deployments give an agent a long-lived token and trust the model
to behave. Incidents in 2025–2026 (tool poisoning, prompt injection through tool output,
destructive actions, data exfiltration; research §6) show that the decision "may this
agent make this call, with these arguments, now?" must be enforced **outside the model**,
deny by default, with a human in the loop for sensitive actions and an audit trail a
security team can use.

## 2. Product

A self-hosted, Kubernetes-native **policy enforcement point** between agents and the
tools they call (MCP servers, HTTP APIs, cloud APIs). It authenticates the agent,
authorizes each call against declarative policy (tool + arguments + context), pauses
sensitive calls for human approval, validates requests and responses, protects
sensitive data, rate-limits, and records an audit and incident history.

## 3. Users

| Persona | Needs |
|---|---|
| Platform / security engineer (buyer, operator) | Deny-by-default control over agent tool use, audit for the SOC, works on their K8s with their IdP |
| Agent developer | Clear errors, a policy simulator, no SDK lock-in (speaks MCP and HTTP) |
| Approver (on-call lead, data owner) | Approve/deny a pending action quickly with full context |
| Auditor | Who did what, under which policy version, approved by whom |

## 4. Functional requirements

| ID | Requirement | Priority |
|---|---|---|
| F1 | **Agent authentication**: OIDC/JWT (incl. Kubernetes projected service-account tokens and SPIFFE JWT-SVIDs), mTLS (X.509-SVID), API keys as fallback. Identity → agent principal by explicit binding (no claim chooses a tenant) | MVP |
| F2 | **MCP gateway**: Streamable HTTP front end; upstream stdio/HTTP MCP servers; tool list filtering (agents see only tools they may call); OAuth 2.1 resource-server behaviour with RFC 9728 metadata; **no token passthrough** | MVP |
| F3 | **HTTP/API gateway mode** for non-MCP tools (REST, OpenAPI-described) | v1 |
| F4 | **Tool-level authorization**: deny by default; policies on agent, tool, server, argument values (paths, regex, ranges, allowlists), time, environment, request rate | MVP |
| F5 | **Human approval**: policies may require approval; call is held (or returns an "approval required" result the client can retry); approvers via web UI, Slack/Teams webhook, CLI; expiry; four-eyes option | MVP (UI + webhook) |
| F6 | **Request/response validation**: JSON Schema of tool inputs/outputs; tool-description pinning (hash) to detect rug pulls; size limits; content-type checks | MVP |
| F7 | **Sensitive-data protection**: detect and redact/block secrets and configured PII patterns in arguments and results; egress allowlists | v1 (patterns MVP) |
| F8 | **Rate limiting and quotas**: per agent, per tool, global (shared state) | MVP |
| F9 | **Credential brokering**: the gateway holds upstream credentials (from Kubernetes Secrets / External Secrets / cloud workload identity) and injects per-call, scoped; agents never see them | v1 |
| F10 | **Security audit**: every decision (allow/deny/approve/timeout) with policy version, identity, tool, argument digests; export to SIEM (OTLP logs, JSONL) | MVP |
| F11 | **Policy simulation**: replay recorded calls against a candidate policy; show decision diffs before rollout; `guard test` for policy unit tests in CI | MVP (CLI) |
| F12 | **Incident history**: group denied/anomalous calls into incidents; notes; link to approvals; optional memory backend (Persistora DB) for investigator context | v1 |
| F13 | **Kubernetes-native**: Helm chart, CRDs for `ToolPolicy`, `McpServer`, `AgentBinding`; GitOps-friendly; restricted PSS | MVP Helm, v1 CRDs |

## 5. Non-functional requirements

- **Enforcement never depends on a model or on a memory database.** ML classifiers and
  Persistora DB may add signals; the allow/deny decision is computed from policy and
  deterministic checks, and fails closed if a dependency is down.
- Fail closed by default; explicit, audited break-glass.
- p99 added latency ≤ 10 ms for a policy decision without approval (target, to be measured).
- No telemetry; self-hosted; Apache-2.0 core (same principle as Persistora DB).
- Secrets never logged; audit stores argument **digests** by default, raw values only
  if the operator opts in per tool.
- Horizontal scale with shared state in PostgreSQL (rate limits, approvals).

## 6. Out of scope (MVP)

LLM prompt/response firewall for chat traffic (other products do this), endpoint/browser
agents, SaaS hosting, automatic policy generation by a model (may be offered later as
*proposals* only).

## 7. Success metrics (for a design-partner pilot)

Time to first enforced deny-by-default policy ≤ 1 day; zero allowed calls outside policy
in red-team replay; approval round-trip median < 2 minutes; policy simulation catches
≥ 1 unintended decision change before rollout; added p99 latency within target.
