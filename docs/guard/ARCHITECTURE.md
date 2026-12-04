# Persistora Guard: architecture (draft, 2026-12-04)

Design proposal; nothing implemented. Requirements: [PRODUCT_REQUIREMENTS.md](PRODUCT_REQUIREMENTS.md).

## 1. Components

```
          agents (LangGraph, OpenAI Agents SDK, Claude/MCP clients, CI bots)
             │  MCP (Streamable HTTP) / HTTP, with OIDC JWT, SA token, SPIFFE SVID or mTLS
             ▼
 ┌──────────────────────── guard-proxy (data plane, N replicas) ────────────────────────┐
 │ 1 authn  →  2 identity binding  →  3 request validation (schema, size, pinned tool    │
 │ descriptions)  →  4 DLP on args  →  5 policy decision (Cedar, in-process, deny by      │
 │ default)  →  6 rate limit (local + PG)  →  7 approval gate  →  8 credential inject  →   │
 │ upstream call  →  9 response validation + DLP  →  10 audit event (async, outbox)       │
 └───────────────┬──────────────────────────────┬───────────────────────────────────────┘
                 │ PostgreSQL (authoritative)    │ upstream MCP servers / APIs / cloud APIs
                 ▼                               ▼
   policies (versioned), bindings,        credentials from K8s Secrets / External Secrets /
   approvals, rate counters, audit,       workload identity (IRSA/EKS Pod Identity, GKE, Azure)
   incidents
                 ▲
 ┌───────────────┴─── guard-control (control plane) ───┐     ┌── optional ──────────────┐
 │ admin API, approval UI/API, webhooks (Slack/Teams),  │────►│ Persistora DB: security  │
 │ policy simulator, incident manager, SIEM exporter,   │     │ memory for investigators │
 │ K8s controller (CRDs → policies)                     │     │ (never in the decision)  │
 └──────────────────────────────────────────────────────┘     └──────────────────────────┘
```

## 2. Request lifecycle (decision path)

1. **Authenticate** the caller: JWT against an operator-configured JWKS (OIDC, K8s
   service-account issuer, SPIFFE trust bundle), or mTLS. Asymmetric algorithms only; JWKS
   fetched with SSRF guards (reuse the design of `persistora-server::oidc`).
2. **Bind** `(issuer, subject)` → agent principal through an admin-created binding
   (same rule as Persistora invariant 29: no claim selects a tenant or role).
3. **Validate** the request: JSON-RPC shape, method allowlist, tool exists on the
   pinned server version, tool description hash matches the pinned hash (rug-pull
   defence), arguments match the tool's JSON Schema, size limits.
4. **DLP on arguments**: secret and PII detectors (deterministic patterns + entropy);
   action per policy: allow, redact, block.
5. **Policy decision** with Cedar: principal (agent, groups, environment), action
   (`mcp:call`, `http:POST` …), resource (server/tool/path), context (arguments, time,
   approval state, risk labels, rate state). Default deny. Decision + policy version id
   recorded.
6. **Rate limit**: token bucket per (agent, tool) with a local cache and PostgreSQL as
   the shared source of truth.
7. **Approval gate** when policy says `requires_approval`: persist a pending request
   (arguments digest, rendered summary), notify approvers, then either hold the
   connection (≤ configured timeout) or return an MCP error / "input required" style
   result the client retries with the approval id. Decision re-evaluated on resume
   (policy may have changed).
8. **Credential injection**: the gateway, not the agent, holds upstream credentials;
   scoped per tool; short-lived where the upstream supports it.
9. **Response validation and DLP**: output schema, size, secret/PII redaction, and
   marking tool output as untrusted for the client (no instructions elevation).
10. **Audit** via a transactional outbox: identity, tool, decision, policy version,
    approval id, argument/response digests, latency. SIEM export is asynchronous.

## 3. Policy model

Cedar (Apache-2.0, `cedar-policy` crate) is preferred over OPA/Rego for the MVP: it is
analyzable (validation against a schema, policy diffs), fast in-process in Rust, and its
default-deny semantics match the product. Example:

```cedar
// Illustrative; the entity schema (McpTool with a `tool` attribute, context shape) is not final.
// Read-only GitHub tools for support agents, only on the docs repo.
permit (principal in Group::"support-agents", action == Action::"mcp:call",
        resource in McpServer::"github")
when { ["get_issue", "search_issues"].contains(resource.tool) &&
       context.args.repo == "acme/docs" };

// Any destructive Kubernetes tool needs a human.
permit (principal in Group::"sre-agents", action == Action::"mcp:call",
        resource in McpServer::"kubernetes")
when { ["delete_pod", "scale_deployment"].contains(resource.tool) &&
       context.approval.status == "approved" && context.env != "prod" };
```

Policies are stored versioned in PostgreSQL, authored as files or CRDs (GitOps), and
must pass `guard test` (policy unit tests) and `guard simulate` (replay of recorded
traffic, decision diff) before activation.

## 4. Data stores

| Store | Content | Why |
|---|---|---|
| PostgreSQL (required) | policies+versions, bindings, approvals, rate counters, audit outbox, incidents, pinned tool manifests | Transactions, RLS for multi-tenant, one dependency, operators know it |
| Persistora DB (optional) | Security memory: incident narratives, investigator notes, past approvals rationale, per-tool behaviour summaries, with provenance and history | Gives investigators and *advisory* risk scoring context; access-controlled and audited; **never consulted for allow/deny** |
| SIEM (optional) | Exported audit | Customer's system of record |

### Evaluation of Persistora DB as security-memory backend

Fits: per-agent identity and audit, append-only history, provenance, deterministic
conflict detection (e.g. contradicting risk labels from two analysts), snapshots for
"what did we know when we approved X". Risks: memory poisoning (OWASP ASI06): any
agent-writable memory can be poisoned, so Guard writes to it with its own identity only,
treats reads as untrusted, and keeps it out of the decision path; extra latency if
consulted inline (hence async). Verdict: **optional, advisory, asynchronous**.

## 5. Technology stack (recommendation)

| Concern | Choice | Reason |
|---|---|---|
| Language | **Rust** (tokio, hyper/axum, rustls) | Memory safety in a security-critical proxy, predictable latency, same toolchain and reviewers as Persistora DB, reuse of auth/SSRF code |
| Policy | Cedar (`cedar-policy`) | Analyzable, default deny, embeddable |
| Identity | `jsonwebtoken`-style verification with an operator JWKS; SPIFFE via workload API (optional) | Standards; no custom identity |
| Storage | PostgreSQL 15+ via sqlx | Same as Persistora |
| UI | React + Vite (reuse Studio patterns) | Approvals and simulator |
| Deploy | Helm chart, CRDs via kube-rs controller (v1) | K8s-native |
| Alternatives considered | Envoy/agentgateway ext_authz plugin (smaller, but tied to their proxy and lifecycle); Go (fine, but splits the team); OPA (mature, but Rego is harder to analyse and adds a sidecar) | |

## 6. Deployment

Helm chart: `guard-proxy` Deployment (HPA, PDB, restricted PSS, NetworkPolicy allowing
egress only to configured upstreams), `guard-control` Deployment, migration Job,
`existingSecret` for DB and IdP config, ServiceMonitor. Agents reach tools only through
the proxy (enforced with NetworkPolicy / egress controls; the gateway is not a security
boundary if agents can bypass it).
