# Security Policy

## Reporting a vulnerability

Please **do not** open public issues for security problems. Report privately through
GitHub Security Advisories: <https://github.com/vsakati6691/COGNIVEX/security/advisories/new>.

Include affected version/commit, a description, reproduction steps and impact. We aim
to acknowledge reports within 5 business days and to agree on a disclosure timeline
with the reporter. Credit is given unless you prefer otherwise.

## Supported versions

Cognivex is pre-release (0.3.0-alpha.1, unreleased). Only the latest `main` receives fixes.

## Scope

In scope: the Rust crates, migrations, Python SDK, MCP server, Docker/Compose files and
CI configuration in this repository. Particularly valuable: cross-tenant data access,
authentication/authorization bypass, injection, audit-log evasion, and prompt-injection
paths through the MCP server that cause unauthorized actions.

See [docs/SECURITY_MODEL.md](docs/SECURITY_MODEL.md) and
[docs/THREAT_MODEL.md](docs/THREAT_MODEL.md) for the design and known residual risks.
