# Persistora Guard: business model (hypotheses, 2026-12-04)

Hypotheses only; no product, customers or prices exist. Same principle as Persistora
DB: **security enforcement stays in the Apache-2.0 core**; revenue comes from assurance,
operations and integrations around it.

| Offer | Status | Content |
|---|---|---|
| Guard Community | Not built | Proxy, Cedar policies, approvals, audit, simulator, Helm |
| Guard Enterprise | Hypothesis | Support SLAs, policy packs for common MCP servers (GitHub, Kubernetes, cloud CLIs) maintained and tested, SSO for the approval UI, SIEM connectors, deployment reviews |
| Bundle with Persistora DB | Hypothesis | One support contract covering governed memory and governed tool access |

Value metric to test: per production cluster (like DB support), optionally banded by
number of governed agents. No prices are proposed publicly; test only with design
partners after they evaluate (PRICING_HYPOTHESES.md method).

Buyers: platform security / AppSec teams adopting agents internally; open-source agent
platforms that need a reference policy layer. Channel: open source + integrations with
agentgateway/Envoy and MCP clients; design partners from Persistora DB's ICP C
(security and SRE automation).

Kill criteria (stop before M2 if any holds): fewer than three partners confirm they would
deploy a self-hosted tool firewall within six months; agentgateway or Teleport ships
argument-level approvals + simulation in open source; the maintainer cannot staff it
without stalling Persistora DB.
