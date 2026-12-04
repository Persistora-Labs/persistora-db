# Persistora Guard (design only)

A proposed deny-by-default security gateway for AI agents' tool calls (MCP and HTTP):
identity, argument-level policy, human approvals, rate limits, DLP, audit and policy
simulation. **Design documents only. No repository, code, release or commitment exists;
building it requires maintainer approval (Gate 0 in [MVP_ROADMAP.md](MVP_ROADMAP.md)).**

| Document | Content |
|---|---|
| [PRODUCT_REQUIREMENTS.md](PRODUCT_REQUIREMENTS.md) | Problem, users, functional and non-functional requirements, pilot metrics |
| [ARCHITECTURE.md](ARCHITECTURE.md) | Components, decision path, Cedar policy model, data stores, Persistora DB as optional advisory memory, stack recommendation (Rust) |
| [THREAT_MODEL.md](THREAT_MODEL.md) | Trust boundaries, threats T1–T16 mapped to OWASP ASI01–ASI10 / LLM01–LLM10 / MCP best practices, invariants |
| [COMPETITIVE_ANALYSIS.md](COMPETITIVE_ANALYSIS.md) | Landscape, positioning hypothesis, honest risks |
| [MVP_ROADMAP.md](MVP_ROADMAP.md) | Gate 0 and phases M0–M4 with tested exit criteria |
| [BUSINESS_MODEL.md](BUSINESS_MODEL.md) | Open core, value-metric hypotheses, kill criteria |
| [research/GUARD_RESEARCH_2026-12.md](research/GUARD_RESEARCH_2026-12.md) | Dated sources for all of the above |

**Core principle:** enforcement never depends exclusively (or at all) on an AI model or
on a memory database. Decisions come from authenticated identity plus deterministic
policy; Persistora DB is optional, advisory and asynchronous.

## Naming check (2026-12-04, not legal clearance)

"Persistora Guard" / `persistora-guard` was not found as a package or project on
GitHub, npm, PyPI, crates.io, Docker Hub or GHCR, and a USPTO search showed no
"persistora" marks. Open points: the live USPTO mark **PERSISTOR** (reg. 2138586) and an
existing GitHub organization `Persistora` of unknown ownership. "Guard" is a crowded
suffix in AI security. A trademark search by counsel is required before any public use.
Fallback names if needed: Persistora Warden, Persistora Bastion, Persistora Gateway.
Details in [research §7](research/GUARD_RESEARCH_2026-12.md).
