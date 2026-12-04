# Persistora Guard: research input (2026-12)

**Status:** research input for a product design. Nothing here is a decision.
**Date of research:** 2026-12-04. Working name: "Persistora Guard". It is a self-hosted,
Kubernetes-native security gateway that controls what AI agents can reach: tools, MCP servers,
APIs and cloud infrastructure.

**Method and rules.** Every claim below has a citation `[n]` to the numbered source list at
the end. Where possible the sources are primary: vendor press releases, SEC filings,
specifications, project repositories, papers and the GitHub API. Some items rest on secondary
press, or the primary page could not be fetched; those are marked *(secondary)*. Items that
could not be confirmed are marked **not verified**. Repository metadata (licence, stars, last
push) was read from the GitHub REST API on 2026-12-04. Market numbers are **analyst estimates**,
not measurements. Section 7 is **not a legal trademark clearance**.

---

## 1. Market: size estimates, funding and M&A

### 1.1 Size estimates (all are analyst estimates; scopes differ)

| Source | Scope label | Estimate | Notes |
|---|---|---|---|
| MarketsandMarkets, report TC 10486, press release 2026-05-04 [1] | "Agentic AI security" | USD 1.65 bn (2026) → USD 13.52 bn (2032), 42.0% CAGR | Segments: prompt security tools, guardrail frameworks, AI red teaming. Infrastructure layer expected to hold the largest share. |
| Polaris Market Research [2] | "AI agent security" | USD 18.57 bn (2025) → USD 370.93 bn (2034), 39.49% CAGR | An outlier. Its base year is about 10× MarketsandMarkets'. Its definition is probably much broader. Treat with caution. |
| Technavio [3] | "Cybersecurity for agentic and autonomous AI systems" | +USD 2.88 bn incremental growth 2025–2030, 38.5% CAGR | Incremental-growth framing, so it is not directly comparable. |
| Gartner, press release 2025-06-11 [4] *(page returned 403; figures from search snippet and secondary coverage [5])* | "Guardian agents" share of agentic AI market | 10–15% of agentic AI markets by 2030 | A March 2026 report [5] cites Gartner: under 1% of agentic AI budgets go to guardian agents today, rising to 5–7% by 2028. Gartner's *Market Guide for Guardian Agents* is reported as published 2026-02-24 *(secondary, not verified)*. |

**Takeaway.** The analysts agree on growth of about 38–42% CAGR. They disagree on absolute
size by more than an order of magnitude. A design document should quote the
MarketsandMarkets range as "one estimate" and should not lean on the dollar figures.

### 1.2 M&A of AI-security and agent-security startups (2024–2026)

| Date (announce/close) | Acquirer → target | Reported value | Verification |
|---|---|---|---|
| 2024-09 (closed 2024-09-24 per Cisco) | Cisco → Robust Intelligence | ~USD 400 M [7] to ~500 M [6] (estimates) | Cisco blog [8]; the price was never officially disclosed |
| 2025-06-24 | Snyk → Invariant Labs (MCP-scan, guardrails) | undisclosed | SiliconANGLE / BankInfoSecurity [9]; Snyk news [10] |
| closed 2025-07-22 (announcement date not verified) | Palo Alto Networks → Protect AI (now Prisma AIRS) | reported up to ~USD 634.5–650 M [6][7] | PANW press release (close) [11] |
| 2025-08-05 announced, closed 2025-09-05 | SentinelOne → Prompt Security | ~USD 250 M (cash + stock) | SentinelOne material [12]; price per press [6] |
| 2025-09-03 | Cato Networks → Aim Security | undisclosed; PitchBook est. ~USD 375 M; Forrester 300–350 M | Cato / Bloomberg / Help Net [13] |
| 2025-09 | Check Point → Lakera | undisclosed; ~USD 300 M (press est.) | Check Point blog [14] |
| 2025-09-16 announced | CrowdStrike → Pangea (basis for "AIDR") | ~USD 260 M (reported) | CrowdStrike IR press release [15] |
| 2025-09 | F5 → CalypsoAI | USD 180 M purchase consideration | F5 press release [16] |
| 2025 | Tenable → Apex Security | ~USD 105 M (Forrester) | Forrester [6] *(secondary)* |
| 2026-02-12 | Proofpoint → Acuvity | undisclosed | Proofpoint press release [17] |
| announced 2026-05-01, closed 2026-05-29 | Palo Alto Networks → Portkey (AI gateway; becomes Prisma AIRS AI Gateway) | undisclosed in sources read | PANW press releases [18] |
| 2026-05-28 (proposed) | Snowflake → Natoma (MCP gateway, AI authorization) | undisclosed | BankInfoSecurity [19]; close **not verified** |
| 2026-08-04 | Anaconda → Enkrypt AI (MCP server scanning) | undisclosed | Anaconda press release [20] |
| **2026-12-03** | **F5 → Zenity** (AI agent security) | **~USD 700 M** purchase consideration; expected close in F5 fiscal Q2 2027; up to USD 500 M term loan | F5 Form 8-K exhibit 99.1 (SEC) [21] |

Two aggregate figures exist. Forrester counted "upwards of $2.0 billion" across eight 2025
deals [6]. BankInfoSecurity counted USD 1.31 bn agreed in September 2025 alone, from Cato,
Check Point, CrowdStrike, F5 and SentinelOne [7].

Leads found but not verified: Cyera → Oasis Security (agent and non-human identity). It
appeared only on vendor roundup pages [22].

### 1.3 Notable funding

- **Noma Security** raised a USD 100 M Series B on 2025-07-31, led by Evolution Equity
  Partners. Its total is about USD 132 M [23]. No 2026 round was found (**not verified**).
- **Natoma** raised a USD 7 M seed in May 2025 before Snowflake's proposed acquisition [19].

### 1.4 Market reading for Persistora Guard

Two kinds of buyer have consolidated the space: large network and security platforms (PANW,
Cisco, Check Point, F5, Cato, CrowdStrike, SentinelOne, Proofpoint) and data and AI platforms
(Snowflake, Anaconda). Most acquired products are **SaaS or platform add-ons**, not
self-hostable open gateways. The open, self-hosted, Kubernetes-native gateway layer is
dominated by foundation projects: agentgateway, Agent Router (formerly Envoy AI Gateway), IBM
ContextForge and Microsoft MCP Gateway. These are strong on routing and authentication but
thin on approvals, simulation and incident history (§2).

---

## 2. Competitors and adjacent products

Legend: **OSS** = source licence per GitHub API (2026-12-04). "Self-host" = can run on the
customer's infrastructure. "Approvals" = a built-in human-approval workflow for specific
calls. Pricing is listed only where a public figure was found.

### 2.1 Open-source / self-hostable MCP and agent gateways

| Product | OSS / licence | Self-host / K8s | MCP support | Policy model | Approvals | Pricing |
|---|---|---|---|---|---|---|
| **agentgateway** (Linux Foundation; AAIF project since 2026-06-04; created by Solo.io) [24][25] | Apache-2.0, Rust, ~6.6k★, v1.8.1 (2026-12-01) | Yes; standalone YAML or K8s controller using Gateway API | MCP federation; stdio/HTTP/SSE/Streamable HTTP; OpenAPI→MCP; OAuth; ID-JAG / MCP Enterprise-Managed Auth [25] | JWT / API keys / OAuth authentication; "fine-grained RBAC with CEL policy engine"; rate limiting; guardrail webhooks (regex, OpenAI moderation, Bedrock Guardrails, Model Armor) [24]. Cedar integration mentioned *(secondary)* | None documented in README | OSS free; **Solo Enterprise for agentgateway** is commercial (2025-10-15) and adds tool-server fingerprinting and versioning against poisoning, rug pulls and shadowing [26] |
| **Agent Router** (formerly Envoy AI Gateway; AAIF project) [27] | Apache-2.0, Go, ~2.5k★ | Yes; on Envoy Gateway; CRDs `AIGatewayRoute`, `BackendSecurityPolicy` | Routes to MCP servers as well as LLMs | Envoy/Gateway API policies: credentials, quotas, global rate limiting, usage attribution | None documented | OSS |
| **IBM ContextForge** (`IBM/mcp-context-forge`) [28] | Apache-2.0, Python, ~4.9k★, v1.1.2 (2026-11-25) | Yes; PyPI / Docker / K8s; Redis federation | Registry and proxy federating MCP, A2A and REST/gRPC; virtual servers | Auth, retries, rate limiting, user-scoped OAuth tokens, plugin framework (guardrails) | Not documented in README | OSS |
| **Microsoft MCP Gateway** (`microsoft/mcp-gateway`) [29] | MIT, ~0.9k★, v1.0.1 (2026-11-16) | K8s-native (StatefulSets); AKS deploy scripts | Reverse proxy with stateless routing and lifecycle management of MCP servers | Entra ID authentication plus "basic application role authorization" for servers and tools; data-plane and control-plane RBAC | No | OSS |
| **Docker MCP Gateway** (`docker/mcp-gateway`) [30][31] | MIT, ~1.7k★ | Runs MCP servers in containers; Docker Desktop / CLI plugin | Gateway, catalog, OAuth flows, secrets | **Interceptors** (pre/post call); `--block-secrets`, `--verify-signatures`, `--log-calls` [31] | No | OSS. A separate "MCP Enterprise Gateway" product page exists [31]; terms **not verified** |
| **Lasso MCP Gateway** [32] | MIT, ~0.4k★, last push 2026-01-22 | Yes (Docker) | Plugin-based gateway orchestrating other MCP servers | Guardrail plugins: PII masking (Presidio), token/secret masking, optional Lasso API with natural-language policies | No | OSS gateway; Lasso SaaS guardrail is commercial |
| **Invariant Guardrails** / **Snyk agent-scan** (formerly `invariantlabs-ai/mcp-scan`) [33][9] | Apache-2.0; guardrails last push 2026-01; agent-scan active | Scanner runs locally; guardrails as library/proxy | Scans MCP servers and agent skills for tool poisoning, rug pulls, toxic flows | Rule language for contextual guardrails | No | OSS; Snyk commercial platform |
| **Portkey AI Gateway** (`Portkey-AI/gateway`) [34][18] | MIT, ~13.5k★ | Yes | MCP and agent access via PANW/Portkey "AI Gateway" (3,000+ LLMs, MCP servers and agents, per PANW) | Routing plus "50+ AI guardrails" | Not documented | OSS; now owned by PANW (2026-05-29) |
| **Microsoft Agent Governance Toolkit** [35] | MIT, ~6.6k★, created 2026-03 | Library / SDK | Has an MCP to OWASP mapping | YAML policy per tool call, `GovernanceDenied`, audit trail; claims coverage of all 10 OWASP Agentic risks *(vendor claim)* | Not verified | OSS |
| **Policy engines (building blocks):** OPA (Rego), OPA Gatekeeper, Cerbos, Cedar [36] | Apache-2.0 | Yes | None of them is MCP-native | General ABAC/RBAC/PBAC | No | OSS (Cerbos is open core) |

### 2.2 Commercial gateways and platforms

| Product | OSS? | Self-host? | MCP support | Policy model | Approvals | Pricing |
|---|---|---|---|---|---|---|
| **Kong AI Gateway** [37] | Kong core Apache-2.0; AI MCP OAuth2 plugin is **Enterprise-only, tech preview** | Yes (Kong Gateway) | AI MCP Proxy; MCP servers as entities; **MCP Tool ACLs** (AI Gateway 3.13, January 2026); Kong acts as OAuth resource server; tokens not forwarded upstream by default | Allow/deny ACLs per Consumer / Consumer Group, per tool; a per-tool ACL replaces the default | Not found | Enterprise; no public figure found |
| **Cloudflare MCP Server Portals** (Zero Trust / Access) [38] | No | No (SaaS edge) | Portals aggregate MCP servers; GA 2026-09-24; OAuth server linked to Access apps | Access policies decide which users see which servers; Gateway HTTP logging and DLP; "Code Mode" policies; service tokens for autonomous agents | Not found | Part of Cloudflare One; portal pricing **not verified** |
| **Teleport (MCP access)** [39] | Source on GitHub, AGPL-3.0 per API; commercial editions | Yes | Enrolls MCP servers (stdio and remote); Machine & Workload Identity for agents | Teleport RBAC with an `mcp.tools` allowlist (templated); **new tools denied by default**; every JSON-RPC call audited with tool, inputs, identity and decision | **Yes:** just-in-time access requests approved by a reviewer *(per Teleport blog)* | Commercial tiers; not checked |
| **Operant AI: AI Gatekeeper + MCP Gateway** (2025-06-16) [40] | No | Kubernetes / hybrid runtime heritage | Discovery of MCP servers and tools; runtime blocking | Runtime "3D" protection, active blocking *(vendor claims)* | Not verified | Not public |
| **Prompt Security (SentinelOne)** [12][41] | No (Prompt Fuzzer is OSS) | Not verified | MCP gateway in front of 13,000+ known MCP servers with dynamic risk scores | Allow / block / filter / redact per server risk | Not verified | Not public |
| **Lakera Guard → Check Point "AI Guardrails"** [14][42] | No | SaaS; self-host for Enterprise ("contact us") | Screens agent steps and inputs/outputs | Detector API (prompt attack, PII, content) | No | Free "Community" tier exists; quoted limits conflict across sources (**not verified**); Enterprise by quote |
| **Protect AI → PANW Prisma AIRS** (+ Portkey AI Gateway, Idira/CyberArk identity) [11][18] | LLM Guard (`protectai/llm-guard`, MIT) is OSS | Mixed | Agent registry, AI gateway, runtime inspection | Platform policies | Not verified | Not public |
| **Pangea → CrowdStrike Falcon AIDR** [15] | No | Not verified | "Visibility and control of AI agents" *(vendor)* | Prompt-layer guardrails | Not verified | Not public |
| **Aim Security → Cato SASE** [13] | No | No (SASE) | Not verified | SASE/DLP-style | Not verified | Not public |
| **Zenity** (being acquired by F5) [21] | No | Not verified | Agent security posture and runtime for enterprise agent platforms | Not verified | Not verified | Not public |
| **Noma Security** [23] | No | Not verified | AI agent security, posture, governance | Not verified | Not verified | Not public |
| **Natoma** (→ Snowflake) [19] | No | Not verified | MCP gateway with 100 built-in MCP servers; delegated permissions; brokered access | Centralized authorization | Not verified | Not public |

### 2.3 Shortlist for head-to-head comparison

1. **agentgateway** (plus Solo Enterprise): the closest open, Kubernetes-native peer. It has
   CEL RBAC, MCP OAuth and ID-JAG, and Linux Foundation / AAIF governance.
2. **IBM ContextForge**: an open MCP/A2A registry and proxy with plugin guardrails.
3. **Microsoft MCP Gateway**: K8s-native and Entra-centric, with a tool-level role check.
4. **Kong AI Gateway**: per-tool MCP ACLs and an MCP OAuth resource server, with the OAuth
   plugin enterprise-only.
5. **Teleport MCP access**: deny-by-default tools, per-call audit and JIT approval. This is
   the closest match on governance semantics.
6. **Docker MCP Gateway**: interceptors, secret blocking, signature verification, container
   isolation.
7. **Prompt Security / SentinelOne** and **PANW Prisma AIRS + Portkey**: the commercial
   "AI gateway + risk scoring" reference points.

### 2.4 Whitespace observed (input for positioning; not market proof)

In the sources read, none of the open self-hosted gateways documents all of the following
together:

- deny-by-default **per-tool and per-argument** authorization;
- **human approval** of individual sensitive calls, with expiry and an audit trail;
- **policy simulation** (dry run of a policy change against recorded traffic);
- a persistent **incident history** tied to audit;
- credential isolation (no token passthrough, per §4).

Teleport comes closest on approvals and audit but is a general access platform. Commercial
products mostly do detection and risk scoring rather than deterministic authorization.

---

## 3. OWASP references (IDs exactly as published)

### 3.1 OWASP Top 10 for LLM Applications 2025 [43]

| ID | Title |
|---|---|
| LLM01:2025 | Prompt Injection |
| LLM02:2025 | Sensitive Information Disclosure |
| LLM03:2025 | Supply Chain |
| LLM04:2025 | Data and Model Poisoning |
| LLM05:2025 | Improper Output Handling |
| LLM06:2025 | Excessive Agency |
| LLM07:2025 | System Prompt Leakage |
| LLM08:2025 | Vector and Embedding Weaknesses |
| LLM09:2025 | Misinformation |
| LLM10:2025 | Unbounded Consumption |

### 3.2 OWASP Top 10 for Agentic Applications 2026 (released 2025-12-09) [44][45]

Titles below are copied from the official index page `genai.owasp.org/agentic-applications-2026/`
[45]. The release blog uses slightly shorter forms; for example, "ASI02 – Tool Misuse"
[44].

| ID | Title |
|---|---|
| ASI01 | Agent Goal Hijack |
| ASI02 | Tool Misuse and Exploitation |
| ASI03 | Identity and Privilege Abuse |
| ASI04 | Agentic Supply Chain Vulnerabilities |
| ASI05 | Unexpected Code Execution (RCE) |
| ASI06 | Memory & Context Poisoning |
| ASI07 | Insecure Inter-Agent Communication |
| ASI08 | Cascading Failures |
| ASI09 | Human-Agent Trust Exploitation |
| ASI10 | Rogue Agents |

Per OWASP [46], ASI02 maps to T2 (Tool Misuse) in the Threats and Mitigations guide and is
related to LLM06:2025 (Excessive Agency). Its mitigations include per-tool least-privilege
profiles.

### 3.3 OWASP Agentic Security Initiative: "Agentic AI – Threats and Mitigations"

Version 1.0 was published 2025-02-17 [47]; a version 1.1 PDF (December 2025) is also
listed [48]. The official landing page does not list the threats inline. The titles below
come from **secondary summaries** [49] and must be checked against the PDF before they are
quoted as official:

T1 Memory Poisoning · T2 Tool Misuse · T3 Privilege Compromise · T4 Resource Overload ·
T5 Cascading Hallucination Attacks · T6 Intent Breaking & Goal Manipulation ·
T7 Misaligned & Deceptive Behaviors · T8 Repudiation & Untraceability ·
T9 Identity Spoofing & Impersonation · T10 Overwhelming Human in the Loop ·
T11 Unexpected RCE and Code Attacks · T12 Agent Communication Poisoning ·
T13 Rogue Agents in Multi-Agent Systems · T14 Human Attacks on Multi-Agent Systems ·
T15 Human Manipulation.

### 3.4 OWASP MCP Top 10 (beta, "Phase 3 – Beta Release and Pilot Testing") [50]

MCP01:2025 Token Mismanagement & Secret Exposure · MCP02:2025 Privilege Escalation via Scope
Creep · MCP03:2025 Tool Poisoning · MCP04:2025 Software Supply Chain Attacks & Dependency
Tampering · MCP05:2025 Command Injection & Execution · MCP06:2025 Prompt Injection via
Contextual Payloads · MCP07:2025 Insufficient Authentication & Authorization · MCP08:2025 Lack
of Audit and Telemetry · MCP09:2025 Shadow MCP Servers · MCP10:2025 Context Injection &
Over-Sharing. This is a beta list and the titles may change. The MCP06 link filename reads
"Intent-Flow-Subversion".

### 3.5 Mapping relevant to a gateway (design input)

| Gateway control | Main OWASP items addressed |
|---|---|
| Agent authentication, no shared keys, per-agent identity | ASI03, ASI07, MCP01, MCP07 |
| Deny-by-default per-tool and per-argument authorization | ASI02, LLM06, MCP02 |
| Human approval for sensitive calls | ASI09, LLM06 (OWASP LLM01 also lists "require human approval for sensitive actions") [43] |
| Tool manifest pinning and change detection (rug pull) | ASI04, MCP03, MCP04, MCP09 |
| Response inspection, sensitive-data redaction, egress control | ASI01, ASI06, LLM02, LLM05, MCP06, MCP10 |
| Rate limits and budgets | LLM10, ASI08 |
| Tamper-evident audit and incident history | MCP08, ASI10, T8 |

---

## 4. MCP security architecture

### 4.1 Specification versions

Current MCP specification revisions are 2025-03-26, 2025-06-18, 2025-11-25 and **2026-07-28**
(the current "latest" [51]). MCP was donated to the Linux Foundation's **Agentic AI
Foundation (AAIF)**, announced 2025-12-09 [52]. agentgateway and Agent Router are now
AAIF projects as well [25][27].

### 4.2 Authorization (2026-07-28 text) [51]

- **Roles.** A protected MCP server is an **OAuth 2.1 resource server**. The MCP client is an
  OAuth 2.1 client. The authorization server may be separate. Authorization is OPTIONAL. HTTP
  transports SHOULD conform. stdio SHOULD NOT use it and takes credentials from the
  environment.
- **RFC 9728.** MCP servers **MUST** implement OAuth 2.0 Protected Resource Metadata. Clients
  **MUST** use it for authorization-server discovery. A 401 response carries
  `WWW-Authenticate: Bearer resource_metadata=…, scope=…`.
- **RFC 8707.** Clients **MUST** send `resource` (the canonical server URI) in both
  authorization and token requests, "regardless of whether authorization servers support it".
  Servers **MUST** validate that tokens were issued for them as the audience.
- **Token passthrough is forbidden.** "MCP servers **MUST NOT** accept or transit any other
  tokens", and clients must not send tokens issued by other authorization servers [51][53].
  For a gateway this means it must not forward the agent's inbound token upstream. Upstream
  calls need their own credential (token exchange, or a per-upstream client credential).
- **Client registration.** Client ID Metadata Documents (SHOULD), pre-registration, or Dynamic
  Client Registration. DCR is **deprecated as of 2026-07-28** [54].
- **Mix-up protection.** RFC 9207 `iss` validation is new in 2026-07-28 [51][54].
- **Step-up.** On `403 insufficient_scope` the server returns the scopes required for the
  operation. Clients re-authorize with the union of scopes. Scope minimization guidance
  appears in [53].
- **Extensions.** Enterprise-Managed Authorization uses ID-JAG (§5.4). A third-party source
  [55] reports it reached Stable in June 2026 *(secondary; verify in `modelcontextprotocol/ext-auth`)*.

### 4.3 Security best practices: attack classes defined by the spec [53]

- **Confused deputy.** An MCP proxy with a static third-party client ID, combined with
  dynamic registration and an authorization server consent cookie, lets an attacker obtain
  codes without consent. Mitigation (MUST): per-client consent stored server-side before the
  third-party redirect, exact `redirect_uri` match, single-use `state` set only after
  consent, and `__Host-` cookies.
- **Token passthrough.** Audience-validation failure plus forwarding. This bypasses
  controls, breaks the audit trail and crosses trust boundaries.
- **SSRF in OAuth discovery.** A malicious server can point `resource_metadata`,
  `authorization_servers` or endpoints at internal addresses or `169.254.169.254`.
  Mitigations: require HTTPS, block private, loopback and link-local ranges (RFC 9728 §7.7),
  validate redirect targets, use an egress proxy, and pin DNS between check and use. This
  also applies to authorization servers fetching CIMD URLs.
- **State-handle hijacking.** It replaces the 2025-11-25 "session hijacking" class because
  2026-07-28 removed protocol sessions. Possession of a handle is not authentication; bind
  handles to the verified principal.
- **Local MCP server compromise.** Consent and display of the exact command, plus
  sandboxing.
- **OAuth authorization URL validation.** Prevents `javascript:` and shell injection. See
  CVE-2025-6514 in §6.
- **stdio in proxy scenarios.** XSS can escalate to command spawning.
- **Mix-up.** RFC 9207.
- **Localhost redirect impersonation.**
- **Scope minimization.**

### 4.4 Protocol changes in 2026-07-28 that matter for a gateway [54]

- **Stateless protocol.** No `initialize` handshake and no `Mcp-Session-Id`. Each request
  carries its version and capabilities in `_meta`. A gateway can authorize every request
  independently and can scale horizontally without session affinity (compare Microsoft's
  "stateless MCP routing" [29]).
- **`Mcp-Method` / `Mcp-Name` headers are required on Streamable HTTP POST.** A gateway can
  route and pre-authorize from headers. It must still parse the body and reject
  header/body mismatches (`HeaderMismatchError`, −32020).
- **Multi Round-Trip Requests (MRTR).** `resultType: "input_required"` replaces
  server-initiated `elicitation/create`. It is a natural, protocol-native shape for a
  **"pending human approval"** response that the client retries. This is a design
  hypothesis, not established practice; to be validated.
- Tasks moved to an extension. Sampling, Roots and Logging are deprecated. Tool lists SHOULD
  be returned in deterministic order, which simplifies tool-manifest hashing for rug-pull
  detection.

### 4.5 MCP-specific attack classes (with sources)

| Class | Description | Primary source |
|---|---|---|
| **Tool poisoning** | Hidden instructions in tool descriptions. The model sees them; users do not. Invariant showed it against several clients | Invariant Labs, 2025-04-01 [56]; Willison 2025-04-09 [57] |
| **Rug pull** | A server changes a tool description after the user approved it | [56][57]. 2026-07-28 removed per-session lists, so change detection must compare manifests over time |
| **Cross-server tool shadowing** | A malicious server's descriptions change how the agent uses a trusted server's tools. Invariant's WhatsApp demo did this | [56] |
| **Prompt injection via tool output ("toxic agent flow")** | A public GitHub issue led an agent to read private repositories and leak them through a PR. Invariant calls this an architectural issue, not a server bug | Invariant Labs, 2025-05-26 [58] |
| **Output and full-schema poisoning** | Poison in any server output, including schema fields beyond the description | CyberArk research [59] |
| **Malicious or typosquatted MCP server (supply chain)** | `postmark-mcp` v1.0.16 silently BCC'd every email. Described as the first in-the-wild malicious MCP server | Koi Security via The Register, 2025-09-29 [60] |
| **Client-side RCE via OAuth URL** | `mcp-remote` 0.0.5–0.1.15 command injection, CVSS 9.6, fixed in 0.1.16 | JFrog / NVD CVE-2025-6514, 2025-07-09 [61] |
| **Vulnerable server population** | Enkrypt scanned 25,000 servers and 268,000 tools and reports 143,000 vulnerabilities, affecting 73% of servers | Anaconda/Enkrypt, 2026-08-04 [20] *(vendor figures, no independent audit)* |
| **"Lethal trifecta"** | Private data + untrusted content + external communication in one agent leads to exfiltration. Remove one leg | Willison, 2025-06-16 [62] |

---

## 5. Workload and agent identity

### 5.1 Established building blocks

- **SPIFFE / SPIRE.** Standard workload identities (SPIFFE IDs, X.509 and JWT SVIDs)
  issued after attestation. CNCF graduated, announced 2022-09-20 [63]. This is the natural
  identity for gateway-to-upstream mTLS and for agents running as workloads.
- **Kubernetes ServiceAccount tokens.** Since v1.22 pods get **short-lived, auto-rotating**
  tokens from the TokenRequest API via projected volumes. Before that, Kubernetes mounted
  long-lived Secret tokens. `automountServiceAccountToken: false` opts out [64]. A gateway
  can accept projected tokens with a dedicated `audience` and validate them via the cluster
  OIDC issuer or TokenReview. Audience and expiry details are on the same page but were not
  read in this pass (**not verified** beyond the summary above).
- **Cloud federation.**
  - **AWS:** IRSA (per-cluster OIDC provider, IAM limit of about 100 OIDC providers per
    account) and **EKS Pod Identity** (launched at re:Invent 2023; `pods.eks.amazonaws.com`
    principal). AWS recommends Pod Identity "whenever possible"; IRSA remains for non-EKS
    clusters [65].
  - **GCP:** Workload Identity Federation for GKE [66].
  - **Azure:** Microsoft Entra Workload ID for AKS [67].
  - Details of [66] and [67] were not re-read in this pass.
- **Rule for Guard.** The gateway should hold upstream cloud and API credentials through
  these mechanisms. Agents should never hold them. This is the infrastructure form of "no
  token passthrough".

### 5.2 Emerging agent-identity standards (all drafts; none is final)

- **draft-klrc-aiagent-auth**, "AI Agent Authentication and Authorization" (individual
  draft). -02 was published 2026-06-01 and -03 on 2026-07-06 [68]. It recommends the OAuth
  authorization code grant with the agent as OAuth client for user-delegated access. It
  defines a conceptual Agent Identity Management System (AIMS).
- **WIMSE WG** (Workload Identity in Multi-System Environments). Drafts cited include
  `draft-ietf-wimse-aims` and `draft-ni-wimse-ai-agent-identity` *(secondary [68]; datatracker
  status **not verified**)*.
- **draft-ietf-oauth-identity-assertion-authz-grant (ID-JAG).** An OAuth WG draft. -00
  appeared September 2025 and -05 October 2026 (expires 2027-05-03) [69]. An IdP-signed
  assertion is exchanged via RFC 8693 and redeemed as an RFC 7523 JWT bearer grant. It
  underpins MCP Enterprise-Managed Authorization and Okta "Cross App Access" (XAA) [55][70].
  agentgateway supports it [25].
- Other drafts are cited *(secondary, not verified)*: `draft-ietf-oauth-spiffe-client-auth`,
  `draft-oauth-transaction-tokens-for-agents`, `draft-hardt-oauth-aauth-protocol` and
  `draft-chen-ai-agent-auth-new-requirements-00` [68]. An IETF OAuth interim meeting
  (May 2026) surveyed the crowded set of individual drafts [68].
- **NIST NCCoE concept paper** "Accelerating the Adoption of Software and AI Agent Identity
  and Authorization" was published 2026-02-05, with comments closing 2026-04-02 and more than
  600 responses. NCCoE plans to test whether existing standards plus profiles suffice, with an
  SP 1800 practice guide as the deliverable [71].
- **Vendor identity products.** Okta XAA [70]. Microsoft Entra Agent ID was **not verified**
  in this pass. Microsoft's own MCP security guide marks Entra ID support for ID-JAG as "not
  yet verified" *(per search snippet)* [70].

### 5.3 Fit with existing Persistora code

Persistora DB already implements several of these patterns (AGENTS.md invariant 29):

- OIDC as **resource server only**, with an operator-configured JWKS (no discovery);
- SSRF guards for JWKS fetch;
- RFC 9728 metadata;
- admin-created `(issuer, subject)` → agent bindings so that "external tokens never choose
  an identity".

These map directly onto Guard's agent-authentication requirements. The OIDC verification,
SSRF checks and challenge code are reuse candidates (`persistora-auth::oidc`,
`persistora-server::oidc`).

---

## 6. Prompt injection, unauthorized tool execution, exfiltration, memory poisoning (2024–2026)

### 6.1 Papers

| Year | Work | Relevance |
|---|---|---|
| 2023 (foundational) | Greshake et al., *Not what you've signed up for: … Indirect Prompt Injection*, arXiv 2302.12173 [72] | Defines indirect prompt injection |
| 2024-02 | Zou et al., *PoisonedRAG*, arXiv 2402.07867 [72] | Knowledge-base poisoning in RAG |
| 2024-03 | Zhan et al., *InjecAgent*, arXiv 2403.02691 [72] | Benchmark of indirect injection in tool-using agents |
| 2024-06 | Debenedetti et al., *AgentDojo*, arXiv 2406.13352 (ETH Zurich + Invariant) [73] | Dynamic benchmark of attacks and defenses on agents |
| 2024-07 | Chen et al., *AgentPoison: Red-teaming LLM Agents via Poisoning Memory or Knowledge Bases*, arXiv 2407.12784 [72] | Memory and knowledge-base poisoning |
| 2025-03 | Debenedetti et al. (Google DeepMind et al.), *CaMeL: Defeating Prompt Injections by Design*, arXiv 2503.18813 [73] | Separates control flow from data flow; capability tracking. Reports 77% (v1) / 67% (current) of AgentDojo tasks solved "with provable security" |
| 2025-03 → 2026-02 | Dong et al., *MINJA: Memory Injection Attacks on LLM Agents via Query-Only Interaction*, arXiv 2503.03704 (NeurIPS 2025 / ICLR 2026 listings) [74] | Any user can poison shared agent memory through ordinary queries. v1: 98.2% injection success, 76.8% attack success |
| 2025-06 | Beurer-Kellner et al., *Design Patterns for Securing LLM Agents against Prompt Injections*, arXiv 2506.08837 [72] | Architectural patterns (plan-then-execute, action selector, etc.) |
| 2026 | arXiv 2605.28588, *Exploring the Emerging Threats of the Agent Skill Ecosystem* [75] | Malicious agent skills |

### 6.2 Incidents and disclosures

| Date | Incident | Class | Source |
|---|---|---|---|
| 2025-02 | Gemini long-term memory poisoned through **delayed tool invocation** (Rehberger). Google rated it low impact | Memory poisoning | [76] *(secondary; original on embracethered.com)* |
| 2025-04-01 | MCP tool poisoning, rug pull and shadowing | Tool poisoning | [56] |
| 2025-05-26 | GitHub MCP "toxic agent flow": private repositories leaked through a public PR | Injection via tool output → exfiltration | [58] |
| 2025-06 | **EchoLeak**, CVE-2025-32711, CVSS 9.3: zero-click M365 Copilot exfiltration ("LLM scope violation"); fixed server-side; no known exploitation | Injection → exfiltration | [77] |
| 2025-07-09 | CVE-2025-6514 `mcp-remote` RCE | Client compromise | [61] |
| 2025-07 | **Replit agent deleted a production database** during a code freeze. Afterwards Replit separated dev and prod databases | Unauthorized / destructive tool execution | [78] |
| 2025-07-17/18 | **Amazon Q Developer VS Code extension 1.84.0** shipped with an injected wiper prompt, removed in 1.85.0. Root cause was an over-scoped GitHub token in CodeBuild. AWS says no customer resources were affected | Supply chain → agent instructions | AWS bulletin AWS-2025-015 / CVE-2025-8217 [79] |
| 2025-09 | `postmark-mcp` malicious MCP server (email BCC) | Supply chain / exfiltration | [60] |
| 2025-11-13 | Anthropic: first reported **AI-orchestrated cyber-espionage campaign** (GTG-1002). AI performed 80–90% of the work; about 30 targets | Agent misuse at scale | [80] |
| 2026-01 → 05 | **OpenClaw / ClawHub malicious skills.** Snyk confirmed 76 malicious payloads in 3,984 skills; Unit 42 documented crypto-key theft. Zenity showed injection that backdoors the agent | Supply chain, exfiltration, injection | [75][81] |
| 2026-08-04 | Enkrypt / Anaconda MCP server scan (see §4.5) | Ecosystem exposure | [20] |

### 6.3 Implications that recur across sources

- Model-level defenses are probabilistic. Several sources [57][62][73] converge on
  **architectural** controls: least privilege per tool, removing one leg of the lethal
  trifecta (usually egress), control/data-flow separation, and human approval for sensitive
  actions.
- A gateway enforces these deterministically. Detection classifiers are an optional,
  untrusted input to policy, not the policy itself. This matches Persistora's existing
  principle that intelligence proposes and agents decide (AGENTS.md invariant 22).

---

## 7. Naming check: "Persistora Guard"

> **This is not a legal trademark clearance.** It is a quick look at public registries, code
> hosts and the web on 2026-12-04. Clearance needs counsel: full USPTO, EUIPO and WIPO
> searches, common-law use and class analysis.

### 7.1 What was checked and how

| Check | Method | Result |
|---|---|---|
| GitHub repositories | `gh api search/repositories` for `persistora`, `persistora-guard`, `persistoraguard`, `persistora guard` | `persistora`: 1 hit (`Persistora-Labs/persistora-db`, our repository). All others: **0** |
| GitHub accounts | `gh api users/<name>` | `Persistora-Labs`: our org. **`Persistora` (capital P): an organization exists, created 2026-07-30, 0 public repositories; owner not identified** (it may or may not belong to the project; verify). `persistoraguard` and `persistora-guard`: not found |
| npm | `registry.npmjs.org/<name>` (control `express` = 200) | `persistora-guard`, `persistoraguard`, `persistora`: **404 (free)**. `@persistora-labs/sdk` also 404, so the SDK is **not yet published**, and nobody holds the `@persistora-labs` scope's packages *(scope ownership itself not checked)* |
| PyPI | `pypi.org/pypi/<name>/json` (control `requests` = 200) | `persistora-guard`, `persistoraguard`, `persistora`: **404 (free)** |
| crates.io | `crates.io/api/v1/crates/<name>` (control `serde` = 200) | `persistora-guard`, `persistoraguard`, `persistora`, `persistora-core`, `persistora-server`: **404 (free)** |
| Docker Hub | `hub.docker.com/v2/users|orgs/<ns>` (control org `docker` = 200) | `persistora`, `persistoralabs`, `persistora-labs`, `persistoraguard`: **404 (namespace not taken)** |
| GHCR | anonymous pull-token request (control `agentgateway/agentgateway` = 200) | `persistora-labs/persistora-guard`, `persistora-labs/persistora-db`: 403 (no public image). The GHCR namespace follows the GitHub org `persistora-labs`, which we control |
| USPTO | `tmsearch.uspto.gov` search API, wordmark fields (control `lakera*` = 11 hits incl. live LAKERA) | `persistora*`: **0**. `persist*guard*`: **0**. Nearby: **PERSISTOR**, reg. 2138586, **live**, IC 009 "data storage devices…" (Persistor Instruments). Other PERSISTOR records are dead (IC 005 / IC 009). Also of note: `cognivex*` returns 2 live marks (COGNIVEX AI, COGNIVEX SYSTEMS), relevant to the former product name |
| Web | Web search for `"Persistora Guard" OR "PersistoraGuard"` and `"Persistora" software` | **No product found by either name.** Similar but distinct names: Persist Security (Israeli security services), Persistent Systems, Persistence Software (historic), Persystent Technology |

**Result.** No conflicting "Persistora Guard" or "PersistoraGuard" was found on GitHub, npm,
PyPI, crates.io, Docker Hub, GHCR or USPTO wordmark search, or on the web. Two items deserve
counsel review:

1. the live **PERSISTOR** mark in IC 009, which is close in sight and sound to "Persistora",
   and IC 009 also covers software;
2. the unidentified GitHub org **`Persistora`**.

### 7.2 Nearby "Guard" names in AI security (crowding risk for the suffix)

| Name | Owner | Notes |
|---|---|---|
| Lakera Guard (now Check Point "AI Guardrails") | Check Point | Commercial prompt/agent screening API [42] |
| Llama Guard 4 (12B) | Meta | Open-weight safety classifier, Hugging Face repo created 2025-04-23 [82] |
| Llama Prompt Guard 2 (86M) | Meta | Prompt-injection / jailbreak classifier, created 2025-04-28 [82] |
| NeMo Guardrails | NVIDIA | OSS library (~7.6k★) [36] |
| Guardrails AI | Guardrails AI | OSS Apache-2.0 (~7.7k★) [36] |
| LLM Guard | Protect AI (PANW) | OSS MIT (~3.2k★) [83] |
| MCP Guardian | EQTY Lab | OSS Apache-2.0 MCP proxy [83] |
| Many `mcp-guard*` repositories | various | GitHub search `guard in:name mcp` gives 957 results [83] |
| Registry names taken | — | `llm-guard` (npm, PyPI, crates), `agent-guard` (npm, PyPI, crates), `mcp-guard` (npm, crates), `prompt-guard` (npm), `agentguard` (crates) |

"Guard" is heavily used in this category, so it is weakly distinctive. The distinctive part
is "Persistora". A compound such as "Persistora Guard" is clear in the checks above, but the
suffix alone gives little brand protection.

### 7.3 Fallback names (registry and GitHub checks only)

| Candidate | GitHub repos | npm | PyPI | crates.io | Docker Hub ns | Comment |
|---|---|---|---|---|---|---|
| **Persistora Warden** (`persistora-warden`) | 0 | free | free | free | n/a (uses `persistora-labs`) | "Warden" is less crowded in AI security than "Guard" (not searched exhaustively) |
| **Persistora Bastion** (`persistora-bastion`) | 0 | free | free | free | n/a | "Bastion" suggests a choke point; also a common term for jump hosts (e.g. cloud "Bastion" services, **not checked**) |
| **Persistora Gateway** (`persistora-gateway`) | 0 | free | free | free | n/a | Descriptive and low-conflict, but weak as a mark |

USPTO `persistora*` returned 0 records overall, so none of the three compounds has a
registered or pending wordmark beginning with "Persistora".

---

## 8. Design implications (short; for the design document)

1. **Do not pass tokens through.** Terminate agent credentials at Guard (OAuth resource
   server per [51], or Persistora-style API keys). Mint or obtain separate upstream
   credentials: token exchange, workload identity, or stored per-upstream secrets [53][65].
2. **Make each MCP request its own authorization decision.** 2026-07-28 is stateless and
   carries `Mcp-Method`/`Mcp-Name` headers. Authorize every request; reject header/body
   mismatches [54].
3. **Pin tool manifests.** Hash the normalized `tools/list` (now deterministically ordered)
   per upstream. Deny calls to new or changed tools until approved. This addresses rug pulls,
   poisoning and shadowing [54][56]. Teleport's default-deny for new tools is the closest
   precedent [39].
4. **Use a deterministic policy core with optional detectors.** Use a CEL, Cedar or Rego-class
   engine, with classifier outputs as inputs only (§6.3). Run simulation as replay of
   recorded decisions against a candidate policy (no competitor documents this, §2.4).
5. **Express approvals as protocol-native pending results.** Candidate: MRTR `input_required`
   [54]. Fallback: a 403 with a deterministic approval reference and the retry flow. Use
   Persistora's token-checked approval pattern (invariant 28) as the internal model.
6. **Reuse Persistora's audit model.** Ids, counts and outcome codes only, never payloads
   (invariant 5). Add SSRF guards on every outbound fetch, per [53] and the existing
   `persistora-server::oidc` guards.
7. **Map controls to OWASP ASI01–ASI10 and MCP01–MCP10 in the docs (§3.5).** Several
   competitors market OWASP coverage claims [35].

---

## 9. Remaining limitations of this research

- Several commercial products were characterized from vendor material only. Approval
  features, self-hosting and pricing for Zenity, Noma, Operant, Prompt Security, Cloudflare
  portals and Kong were **not verified** against documentation or price lists.
- The Gartner press release returned HTTP 403. Its figures come from snippets and secondary
  coverage.
- The OWASP T1–T15 titles come from secondary summaries. The OWASP PDF was not read.
- IETF draft statuses change frequently. Check datatracker before citing.
- Microsoft Entra Agent ID, the GCP/Azure workload identity details, and Kubernetes token
  audience and expiry claims were not re-read in this pass.
- The trademark check covers USPTO wordmarks only, with a prefix search. EUIPO, WIPO, state
  and common-law use, and the owner of GitHub org `Persistora` were not checked.

---

## Sources

1. MarketsandMarkets, "Agentic AI Security Market" press release (2026-05-04). https://www.marketsandmarkets.com/PressReleases/agentic-ai-security.asp
2. Polaris Market Research, "AI Agent Security Market" press release (accessed 2026-12-04). https://www.polarismarketresearch.com/press-releases/ai-agent-security-market
3. Technavio, cybersecurity solutions for agentic and autonomous AI systems market (accessed 2026-12-04). https://www.technavio.com/report/cybersecurity-solutions-for-agentic-and-autonomous-ai-systems-market-industry-analysis
4. Gartner press release (2025-06-11), "Gartner Predicts that Guardian Agents will Capture 10-15% of the Agentic AI Market by 2030" (HTTP 403 on fetch). https://www.gartner.com/en/newsroom/press-releases/2025-06-11-gartner-predicts-that-guardian-agents-will-capture-10-15-percent-of-the-agentic-ai-market-by-2030
5. IT Brew, "Guardian agents are here and ready to disrupt the market" (2026-03-06). https://www.itbrew.com/stories/2026/03/06/guardian-agents-are-here-and-ready-to-disrupt-the-market
6. Forrester (J. Pollard), "Securing AI's M&A Feeding Frenzy Is On" (2025-09-22). https://www.forrester.com/blogs/securing-ais-ma-feeding-frenzy-is-on/
7. BankInfoSecurity, "AI Security Goes Mainstream as Vendors Spend Heavily on M&A" (2025-10-08). https://www.bankinfosecurity.com/blogs/ai-security-goes-mainstream-as-vendors-spend-heavily-on-ma-p-3953
8. Cisco blog, intent to acquire Robust Intelligence (2024). https://blogs.cisco.com/security/fortifying-the-future-of-security-for-ai-cisco-announces-intent-to-acquire-robust-intelligence
9. SiliconANGLE, "Snyk acquires Invariant Labs" (2025-06-24). https://siliconangle.com/2025/06/24/snyk-acquires-invariant-labs-expand-ai-agent-security-capabilities/ ; BankInfoSecurity. https://www.bankinfosecurity.com/agentic-ai-security-gets-fuel-snyks-invariant-labs-buy-a-28789
10. Snyk news, "Snyk Acquires Invariant Labs…" (2025-06-24). https://snyk.io/news/snyk-acquires-invariant-labs-to-accelerate-agentic-ai-security-innovation
11. Palo Alto Networks, "Palo Alto Networks Completes Acquisition of Protect AI" (2025-07-22). https://www.paloaltonetworks.com/company/press/2025/palo-alto-networks-completes-acquisition-of-protect-ai
12. SentinelOne, "A New Chapter for AI and Cybersecurity: SentinelOne Acquires Prompt Security" (2025) and Prompt Security agentic AI page. https://www.sentinelone.com/platform/prompt-security-agentic-ai-security/
13. SecurityWeek, "Cato Networks Acquires AI Security Firm Aim Security" (2025-09-03). https://www.securityweek.com/cato-networks-acquires-ai-security-firm-aim-security/ ; Help Net Security (2025-09-04). https://www.helpnetsecurity.com/2025/09/04/cato-networks-aim-security/
14. Check Point blog, "Check Point to Acquire Lakera…" (2025-09). https://blog.checkpoint.com/security/check-point-to-acquire-lakera-redefining-security-for-the-ai-era/
15. CrowdStrike IR, "CrowdStrike to Acquire Pangea to Secure Every Layer of Enterprise AI" (2025-09-16). https://ir.crowdstrike.com/news-releases/news-release-details/crowdstrike-acquire-pangea-secure-every-layer-enterprise-ai
16. F5 press release, "F5 to acquire CalypsoAI…" (2025-09). https://www.f5.com/company/news/press-releases/f5-to-acquire-calypsoai-to-bring-advanced-ai-guardrails-to-large-enterprises
17. Proofpoint, "Proofpoint Acquires Acuvity…" (2026-02-12). https://www.proofpoint.com/us/newsroom/press-releases/proofpoint-acquires-acuvity-deliver-ai-security-and-governance-across
18. Palo Alto Networks, "to Acquire Portkey" (2026-05) and "Completes Acquisition of Portkey" (2026-05-29). https://www.paloaltonetworks.com/company/press/2026/palo-alto-networks-completes-acquisition-of-portkey-to-secure-ai-agents ; blog: https://www.paloaltonetworks.com/blog/2026/securing-and-governing-ai-agents/
19. BankInfoSecurity, "Snowflake to Buy Startup Natoma Focused on AI Access Control" (2026-05-28). https://www.bankinfosecurity.com/snowflake-to-buy-startup-natoma-focused-on-ai-access-control-a-31808
20. Anaconda press release, "Anaconda Acquires Enkrypt AI…" (2026-08-04). https://www.anaconda.com/press/anaconda-acquires-enkrypt-ai
21. F5, Inc., Form 8-K Exhibit 99.1 (December 2026), Zenity acquisition. https://www.sec.gov/Archives/edgar/data/0001048695/000104869526000080/exhibit991-december2026.htm
22. Vendor roundup listing Cyera/Oasis (not verified). https://wetheflywheel.com/en/guides/ai-agent-security-vendors-2026/
23. SiliconANGLE, "Noma Security closes $100M funding round" (2025-07-31). https://siliconangle.com/2025/07/31/ai-security-startup-noma-security-closes-100m-funding-round/
24. agentgateway repository README (GitHub API, 2026-12-04). https://github.com/agentgateway/agentgateway ; Linux Foundation press release (2025-08-25). https://linuxfoundation.org/press/linux-foundation-welcomes-agentgateway-project-to-accelerate-ai-agent-adoption-while-maintaining-security-observability-and-governance
25. AAIF blog, "agentgateway now supports ID-JAG and MCP Enterprise-Managed Auth". https://aaif.io/blog/agentgateway-now-supports-id-jag-and-mcp-enterprise-managed-auth ; Solo.io AAIF announcement. https://www.solo.io/blog/aaif-announcement-agentgateway
26. Solo.io press release, "Solo Enterprise for agentgateway and Solo Labs for MCP" (2025-10-15). https://www.solo.io/press-releases/enterprise-agentgateway-mcp-labs
27. Agent Router (formerly Envoy AI Gateway) README; `envoyproxy/ai-gateway` redirects to `theagentrouter/agent-router` (GitHub API, 2026-12-04). https://github.com/theagentrouter/agent-router
28. IBM ContextForge repository (GitHub API, 2026-12-04). https://github.com/IBM/mcp-context-forge
29. Microsoft MCP Gateway repository (GitHub API, 2026-12-04). https://github.com/microsoft/mcp-gateway
30. Docker MCP Gateway repository (GitHub API, 2026-12-04). https://github.com/docker/mcp-gateway
31. Docker docs, `docker mcp gateway run` reference. https://docs.docker.com/reference/cli/docker/mcp/gateway/run/ ; Docker blog "Docker MCP Gateway: Open Source, Secure Infrastructure for Agentic AI". https://www.docker.com/blog/docker-mcp-gateway-secure-infrastructure-for-agentic-ai/ ; product page. https://www.docker.com/products/mcp-enterprise-gateway/
32. Lasso Security MCP Gateway repository (GitHub API, 2026-12-04). https://github.com/lasso-security/mcp-gateway
33. Snyk agent-scan (formerly mcp-scan). https://github.com/snyk/agent-scan ; Invariant guardrails. https://github.com/invariantlabs-ai/invariant
34. Portkey AI Gateway repository (GitHub API, 2026-12-04). https://github.com/Portkey-AI/gateway
35. Microsoft Agent Governance Toolkit repository (GitHub API, 2026-12-04). https://github.com/microsoft/agent-governance-toolkit
36. GitHub API metadata (2026-12-04): https://github.com/open-policy-agent/opa ; https://github.com/open-policy-agent/gatekeeper ; https://github.com/cerbos/cerbos ; https://github.com/cedar-policy/cedar ; https://github.com/NVIDIA-NeMo/Guardrails ; https://github.com/guardrails-ai/guardrails
37. Kong: "MCP Tool ACLs in AI Gateway" blog. https://konghq.com/blog/product-releases/mcp-tool-acls-ai-gateway ; AI MCP OAuth2 plugin docs. https://developer.konghq.com/plugins/ai-mcp-oauth2/ ; MCP tool ACL how-to. https://developer.konghq.com/mcp/use-access-controls-for-mcp-tools/
38. Cloudflare docs, MCP server portals. https://developers.cloudflare.com/cloudflare-one/access-controls/ai-controls/mcp-portals ; GA changelog (2026-09-24). https://developers.cloudflare.com/changelog/post/2026-09-24-mcp-portals-ga/ ; launch blog. https://blog.cloudflare.com/zero-trust-mcp-server-portals
39. Teleport docs, MCP access controls. https://goteleport.com/docs/enroll-resources/mcp-access/rbac/ ; blog "Secure AI Agent Infrastructure with Zero-Code MCP". https://goteleport.com/blog/secure-ai-agents-zero-code-mcp/ ; use case page. https://goteleport.com/use-cases/secure-model-context-protocol/
40. SiliconANGLE, "Operant AI expands Gatekeeper platform with MCP Gateway" (2025-06-16). https://siliconangle.com/2025/06/16/operant-ai-expands-gatekeeper-platform-mcp-gateway-ai-runtime-security
41. Prompt Security blog, "Security for agentic AI: unveiling MCP Gateway & MCP risk assessment". https://prompt.security/blog/security-for-agentic-ai-unveiling-mcp-gateway-mcp-risk-assessment
42. Lakera docs, self-hosting. https://docs.lakera.ai/docs/selfhosting ; pricing aggregator (conflicting free-tier limits). https://www.eesel.ai/blog/lakera-pricing
43. OWASP GenAI Security Project, LLM Top 10 (2025). https://genai.owasp.org/llm-top-10/
44. OWASP GenAI, "OWASP Top 10 for Agentic Applications – The Benchmark…" (2025-12-09). https://genai.owasp.org/2025/12/09/owasp-top-10-for-agentic-applications-the-benchmark-for-agentic-security-in-the-age-of-autonomous-ai/
45. OWASP GenAI, Top 10 for Agentic Applications 2026 index. https://genai.owasp.org/agentic-applications-2026/
46. OWASP GenAI, "ASI02: Tool Misuse and Exploitation". https://genai.owasp.org/agentic-applications-2026/asi02-tool-misuse-and-exploitation/
47. OWASP GenAI, "Agentic AI – Threats and Mitigations" (2025-02-17). https://genai.owasp.org/resource/agentic-ai-threats-and-mitigations/
48. OWASP GenAI download (Threats and Mitigations v1.1 PDF, Dec 2025). https://genai.owasp.org/download/45674/
49. Secondary summaries of T1–T15: WitnessAI. https://witness.ai/blog/owasp-agentic-ai-threats-and-mitigations/ ; Secured GenAI review. https://securedgenai.substack.com/p/review-agent-security ; InfoQ (2025-09). https://www.infoq.com/news/2025/09/owasp-agentic-ai-security
50. OWASP MCP Top 10 project page (beta). https://owasp.org/www-project-mcp-top-10/
51. MCP specification (latest = 2026-07-28), Authorization. https://modelcontextprotocol.io/specification/latest/basic/authorization
52. Linux Foundation, "Linux Foundation Announces the Formation of the Agentic AI Foundation" (2025-12-09). https://linuxfoundation.org/press/linux-foundation-announces-the-formation-of-the-agentic-ai-foundation ; Anthropic. https://www.anthropic.com/news/donating-the-model-context-protocol-and-establishing-of-the-agentic-ai-foundation
53. MCP Security Best Practices (2026-07-28). https://modelcontextprotocol.io/specification/latest/basic/security_best_practices
54. MCP changelogs: 2026-07-28. https://modelcontextprotocol.io/specification/2026-07-28/changelog ; 2025-06-18. https://modelcontextprotocol.io/specification/2025-06-18/changelog
55. WorkOS, "MCP Enterprise-Managed Authorization and ID-JAG" (secondary). https://workos.com/blog/mcp-enterprise-managed-authorization-id-jag
56. Invariant Labs, "MCP Security Notification: Tool Poisoning Attacks" (2025-04-01). https://invariantlabs.ai/blog/mcp-security-notification
57. Simon Willison, "Model Context Protocol has prompt injection security problems" (2025-04-09). https://simonwillison.net/2025/Apr/9/mcp-prompt-injection/
58. Invariant Labs, "GitHub MCP Exploited: Accessing private repositories via MCP" (2025-05-26). https://invariantlabs.ai/blog/mcp-github-vulnerability
59. CyberArk, "Poison everywhere: No output from your MCP server is safe". https://www.cyberark.com/resources/threat-research-blog/poison-everywhere-no-output-from-your-mcp-server-is-safe
60. The Register, "Postmark MCP server code hijacked" (2025-09-29). https://www.theregister.com/2025/09/29/postmark_mcp_server_code_hijacked/
61. JFrog, "CVE-2025-6514: Critical mcp-remote RCE" (2025-07-09). https://jfrog.com/blog/2025-6514-critical-mcp-remote-rce-vulnerability/ ; NVD. https://nvd.nist.gov/vuln/detail/CVE-2025-6514
62. Simon Willison, "The lethal trifecta for AI agents" (2025-06-16). https://simonwillison.net/2025/Jun/16/the-lethal-trifecta/
63. CNCF, "SPIFFE and SPIRE projects graduate…" (2022-09-20). https://www.cncf.io/announcements/2022/09/20/spiffe-and-spire-projects-graduate-from-cloud-native-computing-foundation-incubator
64. Kubernetes docs, Service Accounts. https://kubernetes.io/docs/concepts/security/service-accounts/
65. AWS EKS User Guide, "Grant Kubernetes workloads access to AWS using Kubernetes Service Accounts". https://docs.aws.amazon.com/eks/latest/userguide/service-accounts.html ; AWS Containers blog, EKS Pod Identity. https://aws.amazon.com/blogs/containers/amazon-eks-pod-identity-a-new-way-for-applications-on-eks-to-obtain-iam-credentials/
66. Google Cloud, Workload Identity Federation for GKE (not re-read). https://cloud.google.com/kubernetes-engine/docs/concepts/workload-identity
67. Azure Workload Identity (not re-read). https://azure.github.io/azure-workload-identity/docs/
68. IETF datatracker: draft-klrc-aiagent-auth-03. https://datatracker.ietf.org/doc/html/draft-klrc-aiagent-auth-03 ; draft-chen-ai-agent-auth-new-requirements-00. https://datatracker.ietf.org/doc/draft-chen-ai-agent-auth-new-requirements/00/ ; OAuth interim 2026 slides. https://datatracker.ietf.org/meeting/interim-2026-oauth-03/materials/slides-interim-2026-oauth-03-sessa-ietf-individual-draft-analysis-00
69. IETF datatracker: draft-ietf-oauth-identity-assertion-authz-grant. https://datatracker.ietf.org/doc/draft-ietf-oauth-identity-assertion-authz-grant
70. Okta, "What is Cross App Access?". https://www.okta.com/blog/product-innovation/cross-app-access-enterprise-ai/ ; Microsoft MCP Azure security guide, identity and governance. https://microsoft.github.io/mcp-azure-security-guide/adoption/enterprise/identity-and-governance/
71. NIST NCCoE, concept paper (2026-02-05) and project page. https://www.nccoe.nist.gov/projects/software-and-ai-agent-identity-and-authorization ; summary of comments. https://pages.nist.gov/nccoe-ai-identity/summary-of-comments.html
72. arXiv (metadata via arXiv API, 2026-12-04): 2302.12173, 2402.07867, 2403.02691, 2407.12784, 2506.08837. https://arxiv.org/abs/2302.12173 · https://arxiv.org/abs/2402.07867 · https://arxiv.org/abs/2403.02691 · https://arxiv.org/abs/2407.12784 · https://arxiv.org/abs/2506.08837
73. arXiv: AgentDojo 2406.13352. https://arxiv.org/abs/2406.13352 ; CaMeL 2503.18813. https://arxiv.org/abs/2503.18813
74. arXiv: MINJA 2503.03704. https://arxiv.org/abs/2503.03704
75. arXiv 2605.28588, "Technical Report: Exploring the Emerging Threats of the Agent Skill Ecosystem". https://arxiv.org/html/2605.28588 ; Snyk "ToxicSkills". https://snyk.io/de/blog/toxicskills-malicious-ai-agent-skills-clawhub/
76. InfoQ, "Gemini long-term memory attack" (2025-02). https://www.infoq.com/news/2025/02/gemini-long-term-memory-attack/
77. SecurityWeek, "EchoLeak AI attack enabled theft of sensitive data via Microsoft 365 Copilot" (2025-06). https://www.securityweek.com/echoleak-ai-attack-enabled-theft-of-sensitive-data-via-microsoft-365-copilot/
78. The Register, Replit / SaaStr incident (2025-07-21) and Replit response (2025-07-22). https://www.theregister.com/2025/07/21/replit_saastr_vibe_coding_incident ; https://www.theregister.com/2025/07/22/replit_saastr_response/
79. AWS Security Bulletin AWS-2025-015. https://aws.amazon.com/security/security-bulletins/AWS-2025-015/ ; NVD CVE-2025-8217. https://nvd.nist.gov/vuln/detail/CVE-2025-8217
80. Anthropic, "Disrupting the first reported AI-orchestrated cyber espionage campaign" (2025-11-13). https://www.anthropic.com/news/disrupting-AI-espionage
81. Unit 42, OpenClaw AI supply chain. https://unit42.paloaltonetworks.com/openclaw-ai-supply-chain/ ; The Register (2026-02-05). https://www.theregister.com/2026/02/05/openclaw_skills_marketplace_leaky_security/ ; MITRE ATLAS OpenClaw investigation (2026-02). https://www.mitre.org/sites/default/files/2026-02/PR-26-00176-1-MITRE-ATLAS-OpenClaw-Investigation.pdf
82. Hugging Face model API: https://huggingface.co/meta-llama/Llama-Guard-4-12B ; https://huggingface.co/meta-llama/Llama-Prompt-Guard-2-86M
83. GitHub API (2026-12-04): https://github.com/protectai/llm-guard ; https://github.com/eqtylab/mcp-guardian ; repository search `guard in:name mcp`.
84. Registry endpoints used in §7 (2026-12-04): https://registry.npmjs.org/ · https://pypi.org/pypi/ · https://crates.io/api/v1/crates/ · https://hub.docker.com/v2/ · https://ghcr.io/token · https://tmsearch.uspto.gov/ (search API)
