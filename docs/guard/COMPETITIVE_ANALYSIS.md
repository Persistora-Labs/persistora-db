# Persistora Guard: competitive analysis (2026-12-04)

Summary of [research/GUARD_RESEARCH_2026-12.md](research/GUARD_RESEARCH_2026-12.md) §1–§2,
where every fact has a dated source. Vendor claims are labelled as such there.

## 1. Market reading

- One analyst estimate puts AI-agent security at **$1.65B (2026) → $13.52B (2032)**
  (MarketsandMarkets, May 2026); other estimates differ widely. These are estimates, not
  evidence of demand for this product.
- Consolidation is fast: Protect AI and Portkey (Palo Alto Networks), Prompt Security
  (SentinelOne), Lakera (Check Point), Pangea (CrowdStrike), Aim (Cato), CalypsoAI (F5),
  Invariant Labs (Snyk), Acuvity (Proofpoint), and F5's announced acquisition of Zenity
  (2026-12-03). Large vendors are buying, not building; standalone startups face
  platform competition.

## 2. Landscape

| Category | Examples | Strength | Gap relevant to Guard |
|---|---|---|---|
| Open-source MCP/agent gateways | agentgateway (LF), Agent Router (ex-Envoy AI Gateway), IBM ContextForge, Microsoft MCP Gateway, Docker MCP Gateway, Lasso MCP Gateway | Routing, federation, auth, rate limits; strong communities (agentgateway ~6.6k★) | Per-argument deny-by-default policy, human approvals, policy simulation and incident history are not documented together |
| Identity-centric access | Teleport (MCP access) | New tools denied by default, every call audited, just-in-time approvals | AGPL/commercial; broader infra-access product; not tool-argument-centric |
| API gateways with AI plugins | Kong AI Gateway (MCP tool ACLs; OAuth plugin enterprise-only), Cloudflare MCP portals (SaaS) | Mature gateways, enterprise channels | Kong's MCP OAuth is enterprise/preview; Cloudflare is SaaS-only |
| Guardrail / detection platforms | Prisma AIRS + Portkey, Prompt Security, Lakera/Check Point, CrowdStrike AIDR, Zenity, Noma | Detection, posture, enterprise sales | Mostly closed, SaaS or platform-bound; ML-based detection |
| Policy engines | OPA, Cedar, Cerbos | Proven, analyzable | Not MCP-aware; need a PEP |
| Libraries | Microsoft Agent Governance Toolkit, Invariant guardrails, LLM Guard | Easy to embed | In-process: an injected agent can bypass a library it hosts |

## 3. Positioning hypothesis

"**Deny-by-default tool firewall with human approvals and policy simulation, self-hosted
on Kubernetes, Apache-2.0.**" Differentiators to validate:

1. **Argument-level, analyzable policy (Cedar) with simulation before rollout**: none of
   the open gateways documents replay-based policy diffs.
2. **Human approval as a first-class decision**, bound to exact arguments and policy
   version, with audit.
3. **Governance-grade audit and incident history**, optionally backed by Persistora DB's
   versioned, access-controlled memory: same team, same invariants.

## 4. Honest risks

- **agentgateway** could add approvals and simulation; it has the community, LF
  neutrality and Solo.io's enterprise edition. Integration (Guard as an ext-authz/policy
  service for agentgateway) may beat competing with it.
- **Teleport** already ships deny-by-default MCP tools and JIT approvals.
- Buyers in this market are being consolidated into platforms; a single-maintainer
  project has no sales channel.
- "Guard" is a crowded suffix (Lakera Guard, Llama Guard, Prompt Guard, NeMo Guardrails,
  Guardrails AI, LLM Guard, MCP Guardian…).

## 5. Recommendation

Do not start a second product before Persistora DB has design partners. If approved,
build the MVP as a **policy decision and approval service that can run standalone and
as an external authorizer for agentgateway/Envoy**, to ride existing gateways instead of
fighting them.
