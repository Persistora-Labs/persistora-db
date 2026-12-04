# Enterprise readiness assessment (2026-12-04)

Scope: Persistora DB at `v0.4.0-alpha.1` (release candidate `168b6ce`). Method: read the
code, chart and docs in this repository on 2026-12-04; every "exists" row names where.
"Tested" means an automated test or CI drill exercises it; "documented" means a written
procedure that the project has **not** executed end to end.

**No compliance certification is claimed or implied** (no SOC 2, HIPAA, ISO 27001, PCI,
FedRAMP). There has been no external security audit. This is an alpha.

## 1. Summary

| Area | State | Verdict for an enterprise pilot |
|---|---|---|
| OIDC / enterprise SSO for agents | Exists, experimental | Usable in a pilot; Studio has no SSO |
| Granular access control | Roles + private/tenant visibility | Coarse; no groups, ABAC or field-level rules |
| Shared rate limiting | Per replica only | Gap for multi-replica fairness |
| Tenant quotas | Snapshots/branches only | Gap: no memory, storage or request quotas per tenant |
| Encryption | TLS in transit; at rest delegated to PostgreSQL/disk | Acceptable with managed PostgreSQL; no app-level or field encryption |
| Audit export | API with paging; no SIEM sink | Gap: no streaming or scheduled export |
| Backup and restore | Documented + CI drill | Good for logical; PITR delegated to provider |
| Disaster recovery | Documented checklist | Never exercised cross-region |
| Kubernetes HA | HPA, PDB, spread, anti-affinity, CNPG example | Good; DB HA is the operator's |
| AWS EKS | Reviewed design doc | Not executed on a real account |
| Terraform | None | Gap |
| External secrets | `existingSecret` everywhere; ESO example | Good |
| Prometheus / Grafana | `/metrics`, ServiceMonitor, PrometheusRule, dashboard | Good |
| Upgrade and rollback | Expand/contract policy + drills | Good for alpha |
| Data retention | TTL, expiry, lifecycle (dry run), purge, event retention | Good primitives; no legal-hold |
| Data portability | JSONL export/import (CLI) | Good for memories; audit/history not exported |

## 2. Existing capabilities (with evidence)

| Capability | What exists | Evidence |
|---|---|---|
| Agent identity | One API key per agent (`cvx_` prefix, SHA-256 hashed); identity only from credentials | AGENTS.md invariant 1; `crates/persistora-auth` |
| OIDC bearer tokens | JWT verified against an operator-configured JWKS; tokens reach an agent only via an admin-created `(issuer, subject)` binding; asymmetric algs only; SSRF guards on JWKS fetch | docs/AUTHENTICATION.md; `crates/persistora-auth/src/oidc.rs`; invariant 29. **Experimental** |
| MCP OAuth resource server | `persistora-mcp --http` publishes RFC 9728 metadata and forwards the credential only to its API | `crates/persistora-mcp/src/http.rs` |
| Roles | `reader`, `writer`, `admin` per agent; disable/enable; key rotation and revocation | `crates/persistora-core/src/model.rs` (`can_modify`); `examples/use-cases/enterprise_multi_agent.py` (CI) |
| Visibility | `private` (owner) or `tenant`; 404 for unreadable; historical reads via `can_read_version` | invariant 6 |
| Tenant isolation | RLS on every tenant table **and** explicit `tenant_id` filters; no RLS bypass; app never superuser | invariants 2, 8; DB tests in `tests/` |
| Per-agent limits | Token-bucket rate limit, query budget, per-agent `statement_timeout`, request deadline, body limits | docs/SECURITY_MODEL.md §5 |
| Resource caps | `PERSISTORA_MAX_SNAPSHOTS_PER_TENANT`, `…_MAX_BRANCHES_PER_TENANT`, `…_MAX_BRANCH_BYTES`, `…_MAX_BRANCH_CHANGES`, `…_MAX_SNAPSHOT_ITEMS`, `…_MAX_BATCH_ITEMS`, `…_EVENTS_MAX_STREAMS` | `crates/persistora-server/src/main.rs` |
| Encryption in transit | Optional server TLS (`--features tls`, aws-lc-rs); PostgreSQL TLS (`verify-full`) | CI `tls` job; release drill "PostgreSQL TLS" |
| Audit | `audit_events` row in the same transaction as every mutation; denied calls audited; never content or secrets; `/v1/audit` (admins: tenant; others: own) | invariants 4, 5; docs/AUTHENTICATION.md "Auditing" |
| History | Append-only `memory_versions`; `as_of` reads; valid time | invariant 4 |
| Backup / restore | Logical backup role (`deploy/sql/backup-role.sql`), restore procedure incl. change-feed reset; CI drill | docs/operations/BACKUP_RESTORE.md; `scripts/drills/` |
| HA on Kubernetes | Chart: `autoscaling` (HPA), `podDisruptionBudget`, `topologySpreadConstraints`, `podAntiAffinity: soft`, NetworkPolicy, restricted PSS, migration Job; CNPG example | `charts/persistora-db/values.yaml`; `deploy/kubernetes/cnpg-cluster.yaml`; Kind e2e in CI |
| Secrets | Chart references `existingSecret` / `secretKeyRef`, never templates values | invariant 15; helm-unittest |
| External Secrets | ExternalSecret example for AWS Secrets Manager via IRSA | docs/deployment/EKS.md |
| Observability | `/metrics` (not routed via Service/Ingress), ServiceMonitor, PrometheusRule, Grafana dashboard | `charts/persistora-db/templates/`; `deploy/grafana/persistora-dashboard.json` |
| Upgrades / rollback | Additive migrations, readiness checks exact schema checksums, `…_breaking_…` naming, server pods never migrate; drills: upgrade from v0.2, mixed versions | docs/operations/UPGRADES.md; invariant 14; `scripts/release-drills.sh` |
| Retention | `ttl_seconds` / `expires_at` with reaper, lifecycle policies (preview + dry-run apply), admin purge, `PERSISTORA_EVENT_RETENTION_HOURS` | docs/LIFECYCLE.md; invariant 26 |
| Portability | `persistora memory export` / import as JSON Lines of create requests | docs/IMPORT_EXPORT.md |
| Supply chain | Signed multi-arch images, provenance, SBOMs, critical-CVE gate, signed chart | `.github/workflows/release.yml` (not yet run on a tag) |

## 3. Missing capabilities and roadmap

Priority: **P1** = a pilot with a regulated buyer is likely blocked; **P2** = needed for
production at scale; **P3** = differentiating later. Effort is a rough engineering
estimate for one experienced engineer, not a commitment.

| # | Gap | Why it matters | Proposed approach | Priority | Effort |
|---|---|---|---|---|---|
| E1 | **Shared (global) rate limiting** | With N replicas an agent gets N× its limit (documented) | PostgreSQL-backed token bucket per agent with a short local cache (invariant 16 requires global state in PostgreSQL); keep per-replica limiter as a first line | P1 | 1–2 weeks |
| E2 | **Tenant quotas** (memories, bytes, requests/day) | Multi-tenant fairness and cost control | Counters maintained in the mutation transaction; `429 quota_exceeded`; admin API to set limits; audited | P1 | 2 weeks |
| E3 | **Audit export / SIEM sink** | Security teams require logs in their SIEM | Paged `/v1/audit` export in JSONL + an outbox-based pusher (OTLP logs / HTTP) run as a separate job; content-free by invariant 5 | P1 | 2 weeks |
| E4 | **Studio SSO** | Humans currently paste an agent key into Studio | OIDC login in the Studio proxy mapped to agent bindings (no new identity source; invariant 29) | P1 | 2–3 weeks |
| E5 | **Finer access control**: groups/teams, per-namespace or per-metadata ACLs | Departments inside one tenant (today: one tenant per department, see `examples/use-cases/enterprise_knowledge.py`) | Group principals + visibility `group:<id>`; enforced in RLS and filters, with negative tests | P2 | 4–6 weeks |
| E6 | **Terraform examples** (EKS + RDS + ESO + chart) | Buyers want IaC they can review | `deploy/terraform/aws-eks` module, `terraform validate` + `tflint` in CI; never applied by CI (no paid infra) | P2 | 2 weeks |
| E7 | **EKS validation** | The EKS guide is unexecuted | Run once on a maintainer-owned account (cost-reviewed), record evidence | P2 | 3 days + cost |
| E8 | **Legal hold** | Retention vs litigation | Hold flag that blocks expiry/purge for tagged memories; audited | P2 | 1–2 weeks |
| E9 | **Full-fidelity export** (versions, relations, audit) | Portability and exit | Versioned archive format; restore into a fresh tenant | P2 | 2–3 weeks |
| E10 | **Application-level / field encryption** | Some buyers require customer-managed keys per tenant | Envelope encryption of `content` with KMS; trade-off: kills keyword search on encrypted fields. Decide only with design-partner demand | P3 | 4+ weeks |
| E11 | **Cross-region DR exercise** | RTO/RPO claims need evidence | Scripted restore into another region from PITR; timed | P2 | 1 week + cost |
| E12 | **SCIM / directory sync** | Agent lifecycle tied to IdP | Only if partners ask; agents are not humans | P3 | 3 weeks |
| E13 | **External security assessment** | Required by most enterprise buyers | Paid third-party pentest when a design partner funds or requires it | P1 (commercial) | external |
| E14 | **Compliance programme** (SOC 2 readiness) | Required for hosted offers | Only with Persistora Cloud; not for a self-hosted alpha | P3 | months |

## 4. Enterprise evaluation checklist (what a buyer can verify today)

- [ ] Install with Helm from the signed chart; verify signatures and provenance (RELEASE_CHECKLIST.md §5).
- [ ] Confirm the app role is not a superuser (`deploy/sql/roles.sql`) and RLS is on.
- [ ] Create two tenants; confirm cross-tenant reads return 404 (`examples/use-cases/enterprise_knowledge.py`).
- [ ] Bind an OIDC subject from your IdP to an agent; confirm unbound subjects are refused and audited.
- [ ] Confirm audit events contain no content (`examples/use-cases/cybersecurity_ir.py` step 5).
- [ ] Run a logical backup and restore into a fresh database (docs/operations/BACKUP_RESTORE.md).
- [ ] Upgrade a running install and roll back the API tier (docs/operations/UPGRADES.md).
- [ ] Scrape `/metrics` and import the Grafana dashboard.
- [ ] Export a tenant's memories to JSONL and import them elsewhere.
- [ ] Note the gaps that apply to you from §3, especially E1–E4.
