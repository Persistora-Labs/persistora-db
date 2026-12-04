# Security Policy

## Reporting a vulnerability

Please **do not** open public issues, pull requests or discussions for security
problems. Report privately through GitHub private vulnerability reporting:
<https://github.com/Persistora-Labs/persistora-db/security/advisories/new> (or the
**Report a vulnerability** button on the repository's Security tab). Only you and the
maintainers can see the report.

If that form is not available to you, open a public issue that says only that you have
a security report and asks for a private channel. Include **no details** about the
vulnerability in it.

Include affected version/commit, a description, reproduction steps and impact. Never
include real API keys, tokens or personal data; synthetic reproductions are enough.

## What to expect

Persistora is maintained on a **best-effort** basis. There is no service-level agreement
and no guaranteed response or fix time. We aim to acknowledge a report within 5
business days, keep you informed while we investigate, and agree on a disclosure
timeline with you. Fixed vulnerabilities are disclosed through GitHub security advisories.
Credit is given unless you prefer otherwise. Nobody, including design partners, gets
private early access to fixes.

## Supported versions

Persistora is **alpha** software and not production-ready.

| Version | Supported |
|---|---|
| `main` | Yes: fixes land here first |
| `0.3.0-alpha.x` (latest alpha tag, once tagged) | Yes, best-effort: fixes ship in the next alpha |
| Older alphas and untagged commits | No: upgrade to the latest alpha |

## Scope

In scope: the Rust crates, migrations, Python and TypeScript SDKs, MCP server, Studio,
Helm chart, Docker/Compose files and CI/release configuration in this repository.
Particularly valuable: cross-tenant data access, authentication/authorization bypass,
injection, audit-log evasion, and prompt-injection paths through the MCP server or
compiled context that cause unauthorized actions.

See [docs/SECURITY_MODEL.md](docs/SECURITY_MODEL.md) and
[docs/THREAT_MODEL.md](docs/THREAT_MODEL.md) for the design and known residual risks.
