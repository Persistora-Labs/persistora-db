# Persistora Guard: threat model (draft, 2026-12-04)

Method: STRIDE per trust boundary, mapped to the OWASP Top 10 for Agentic Applications
2026 (ASI01–ASI10), the OWASP Top 10 for LLM Applications 2025 (LLM01–LLM10) and the MCP
specification's security best practices (IDs and sources in
[research §3–§4](research/GUARD_RESEARCH_2026-12.md#3-owasp-references-ids-exactly-as-published)).
Design proposal; nothing is implemented or tested.

## 1. Assets

Upstream credentials (cloud, SaaS, internal APIs); data reachable through tools; the
policy set and its history; approval decisions; audit log; agent identities and
bindings; the gateway's own signing/TLS keys.

## 2. Trust boundaries

```
 [agent runtime + model] ──B1──► [guard-proxy] ──B3──► [upstream MCP servers / APIs]
          ▲                         │   ▲
   untrusted tool output ◄──────────┘   │B2
                                   [guard-control, PostgreSQL, approvers, IdP]
```

- **B1** agent → proxy: the agent and its model are **untrusted** (they may be
  prompt-injected). Only the agent's workload identity is trusted, and only for what
  policy grants.
- **B2** control plane: trusted operators and approvers; still audited.
- **B3** proxy → upstream: upstream servers are **semi-trusted**: their tool descriptions
  and outputs can be malicious (tool poisoning, rug pull).

## 3. Threats and controls

| # | Threat | OWASP / MCP mapping | Controls in the design | Residual risk |
|---|---|---|---|---|
| T1 | Prompt injection makes the agent call a tool it should not (goal hijack) | ASI01, LLM01 | Decision is policy-only, outside the model; deny by default; argument constraints; approvals for sensitive tools | Allowed tools can still be misused within policy; tight argument constraints needed |
| T2 | Tool misuse / excessive agency (destructive or bulk actions) | ASI02, LLM06 | Per-tool and per-argument policy, rate limits and quotas, approval for destructive verbs, dry-run tools preferred | Approver fatigue; mitigate with scoped, expiring approvals and summaries |
| T3 | Identity spoofing / privilege abuse (stolen token, confused deputy) | ASI03; MCP "confused deputy", "token passthrough" | Asymmetric JWT/mTLS; audience checks (RFC 8707 resource); explicit bindings; **no token passthrough**; gateway injects its own scoped upstream credentials; short-lived tokens | Compromised workload can act as itself within policy |
| T4 | Malicious or changed MCP server (tool poisoning, rug pull, cross-server shadowing) | ASI04, LLM03; MCP tool poisoning | Server allowlist; pinned server versions and **tool description hashes**; tool list filtered per agent; description changes require re-approval; namespaced tool names | Zero-day in an allowed server |
| T5 | Unexpected code execution through tools | ASI05 | Policy forbids exec-style tools by default; argument allowlists; sandboxed upstreams recommended | Upstream sandbox quality |
| T6 | Memory and context poisoning | ASI06, LLM04 | Guard never takes decisions from memory; optional Persistora DB writes only by Guard's identity; reads marked untrusted; provenance and history kept | Investigators can still be misled by poisoned notes |
| T7 | Insecure inter-agent communication (agent A drives agent B's tools) | ASI07 | Each agent authenticates separately; delegation only via explicit policy (`on_behalf_of` claims verified), never inferred | Delegation standards immature (drafts) |
| T8 | Cascading failures / DoS (loops, retries) | ASI08, LLM10 | Global rate limits in PostgreSQL, circuit breakers per upstream, request deadlines, body limits | Shared PostgreSQL becomes a bottleneck; cache with bounded staleness |
| T9 | Human-agent trust exploitation (approver tricked by a misleading summary) | ASI09 | Approval UI shows raw arguments and diff from usual, not a model summary only; four-eyes for high risk; approvals bound to exact argument digest | Social engineering of approvers |
| T10 | Rogue agent (compromised or misaligned) | ASI10 | Kill switch per agent/binding; anomaly-based incident creation (deterministic thresholds); audit | Detection lag |
| T11 | Data exfiltration through arguments or responses | LLM02, ASI02 | DLP on args and results; egress allowlists; response size limits; per-tool data classification | Covert channels in allowed fields |
| T12 | Tampering with policy | — | Policies versioned and signed by commit (GitOps), activation requires simulation + test pass, audit of every change, RBAC on control plane | Insider with admin rights |
| T13 | Audit tampering or leakage | LLM02 | Append-only audit table, digests instead of raw arguments by default, outbox export, no secrets ever logged | DB superuser can still alter rows; export to SIEM promptly |
| T14 | Bypass: agent calls the tool directly | — | NetworkPolicy/egress controls so tools are reachable only from the proxy; upstream credentials only in the gateway | A gateway is not a boundary if network bypass exists; documented as deployment requirement |
| T15 | SSRF via configured upstream or JWKS URLs | MCP SSRF | Operator-configured URLs only; private-address checks (reuse Persistora `oidc.rs` design); no discovery from requests | Misconfiguration |
| T16 | Gateway compromise (RCE in proxy) | — | Rust, minimal dependencies, restricted PSS, read-only FS, no shell image, signed images, fuzzing of parsers | Supply chain |

## 4. Security invariants (proposed, to enforce in code and tests)

1. Default deny: no policy → no call.
2. Decisions never depend on a model or on a memory database.
3. Agents never receive upstream credentials; tokens presented by agents are never forwarded.
4. Every decision writes an audit event in the same transaction as its state change.
5. Audit never contains secrets; raw arguments only by explicit per-tool opt-in.
6. An approval is bound to one (agent, tool, argument digest, policy version) and expires.
7. Fail closed when PostgreSQL, the IdP JWKS or the policy store is unavailable (break-glass is explicit, time-boxed and audited).
8. Tool descriptions are pinned; a change blocks the tool until re-approved.
