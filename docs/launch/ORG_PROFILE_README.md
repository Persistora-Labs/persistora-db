# Draft: Persistora Labs organization profile README

> **Draft for the maintainer, not published.** GitHub shows an organization profile from
> `profile/README.md` in a public repository named `.github` owned by the organization.
> `Persistora-Labs/.github` does not exist (checked 2026-12-04, HTTP 404). To publish:
> create that public repository, add the text below the line as `profile/README.md`,
> and check the rendering on <https://github.com/Persistora-Labs>.
>
> Rules kept in this text: Persistora DB is the only product, and it is presented as an
> alpha. The text names no future products, no company registration, no customers,
> users, partners or funding, and no performance claims. Install lines point at the
> source until the release artifacts are published and verified (RELEASE_CHECKLIST.md
> §5). After that, the maintainer may add the image and chart lines from the release
> notes.

---

<!-- profile/README.md -->

# Persistora Labs

**Building infrastructure for autonomous intelligence.**

Persistora Labs builds open-source infrastructure for AI agents that run for a long time,
work together and need to be accountable for what they remember.

## Persistora DB

[**Persistora DB**](https://github.com/Persistora-Labs/persistora-db) is open-source
(Apache-2.0), governed memory infrastructure for autonomous AI agents, built on
PostgreSQL + pgvector.

- **Per-agent identity and permissions.** Keys and roles for each agent. Tenant
  isolation is enforced in every query and by PostgreSQL row-level security.
- **Facts with history.** Bitemporal versions and `as_of` reads. Supersession happens in
  one transaction, with an audit event that never contains content.
- **Deterministic memory intelligence.** Conflicts are detected by explicit rules on
  structured facts, not by a model's guess. Context compilation fits a token budget.
- **Works offline.** No external AI service is required. The project ships a REST API,
  Python and TypeScript SDKs, a CLI, an MCP server, the Persistora Studio console and a
  Helm chart.

**Status: public alpha (`v0.4.0-alpha.1`), not production-ready, no external security
audit.** Six features are experimental: the SQL query interface, the change feed,
lifecycle policies, snapshots, writable branches and OIDC authentication.

```bash
git clone https://github.com/Persistora-Labs/persistora-db && cd persistora-db
bash scripts/quickstart.sh     # Docker Compose: PostgreSQL, the API and Studio on 127.0.0.1
```

[Documentation](https://persistora-labs.github.io/persistora-db/) ·
[What is tested](https://github.com/Persistora-Labs/persistora-db/blob/main/docs/DEVELOPMENT_STATUS.md) ·
[Security policy](https://github.com/Persistora-Labs/persistora-db/blob/main/SECURITY.md) ·
[Contributing](https://github.com/Persistora-Labs/persistora-db/blob/main/CONTRIBUTING.md)

## Get involved

Try the quickstart and tell us what breaks. Critique the security model and the conflict
rules, or pick up a [good first issue](https://github.com/Persistora-Labs/persistora-db/labels/good%20first%20issue).
Report vulnerabilities privately as described in the security policy.
