# Threat Model (v0.2.0-alpha.1, v0.3 additions T27–T32)

Method: STRIDE over the assets and trust boundaries of a single-database deployment
(single node, Docker Compose, or several stateless API replicas on Kubernetes).
Status values: **Mitigated** (control implemented), **Partial**, **Accepted** (documented
residual risk), **Planned**.

## Assets

Memory content and metadata (may contain personal data), API keys, operator token,
audit trail, availability of the service.

## Trust boundaries

1. Network client → Persistora HTTP API.
2. LLM / MCP host → `persistora-mcp` (stdio) → HTTP API.
3. Persistora → PostgreSQL.
4. Persistora → external embedding provider (`openai` provider only).
5. Stored memory content → LLM prompt (data crossing back into a model).
6. Kubernetes: ingress/load balancer → pods; pods → PostgreSQL; Prometheus → metrics port;
   registry → nodes (image supply chain); Secrets → pod environment.

## Threats

| # | Threat (STRIDE) | Control | Status |
|---|---|---|---|
| T1 | Spoofing: forged or guessed API key | 256-bit random keys, SHA-256 lookup, revocation/disable checked per request | Mitigated |
| T2 | Spoofing: brute force of keys/admin token | Key space makes guessing infeasible; constant-time token compare; auth failures counted in metrics | Mitigated per replica — pre-auth limiter (per client IP, atomic per-attempt reservation, 429 before key lookup); forwarded client IPs trusted only from `PERSISTORA_TRUSTED_PROXIES`, so direct clients cannot rotate identities via headers; N replicas allow N × budget |
| T3 | Tampering: cross-tenant read/write via id guessing | Tenant filter in every query + FORCEd RLS; 404 for unreadable ids | Mitigated (DB tests in CI) |
| T4 | Tampering: lost or interleaved updates | Row locks, `expected_version`, transactional versioning | Mitigated (DB tests in CI) |
| T5 | Repudiation: agent denies an action | Audit events with agent id + request id, append-only trigger | Partial — superuser can alter |
| T6 | Information disclosure: secrets in logs | Keys never logged; audit excludes content; `include_embedding` opt-in | Mitigated |
| T7 | Information disclosure: existence oracle | 404 instead of 403 for unreadable memories | Mitigated |
| T7a | Information disclosure: version history of a memory whose visibility changed | Peers read a version only if it was `tenant` when recorded and the memory is `tenant` now; regression tests for both transitions | Mitigated |
| T8 | Information disclosure: content sent to third-party embedder | `openai` provider is opt-in; `none`/`hash` keep data local | Accepted (operator choice) |
| T9 | DoS: oversized payloads / deep JSON / huge vectors | Body limit, content/metadata/depth/dim limits | Mitigated |
| T10 | DoS: expensive queries | Per-agent statement timeout, limit ≤100, candidate cap 400 | Partial — `as_of` search scans history |
| T11 | DoS: request floods | Per-agent token bucket and pre-auth failure limiter (both per replica) | Partial — global limits need a gateway/WAF |
| T12 | Elevation: reader writes, writer modifies others' memories | Role and ownership checks in storage layer | Mitigated |
| T13 | Elevation: app DB role bypasses RLS | Server refuses superuser/BYPASSRLS roles; no session-flag bypass in policies; runtime role is DML-only and does not own tables (`deploy/sql/roles.sql`); CI tests that it cannot alter RLS | Mitigated (single-role dev setups only warned) |
| T14 | Prompt injection via stored memories | MCP results wrapped with untrusted-data notice; delete tool off by default | Partial — inherent to LLM use |
| T15 | Memory poisoning by a compromised agent writing `tenant` memories | Provenance/source fields, per-agent ownership, audit | Accepted — trust model is per tenant |
| T16 | Supply chain | `Cargo.lock` + `--locked`, cargo-deny, gitleaks, SHA-pinned CI actions, checksum-pinned CI tools, digest-pinned base images (Dependabot), SBOM, critical-CVE gate, provenance + attestations, cosign signatures | Partial — signatures are only as good as consumers' verification |
| T17 | Data remanence after deletion request | `purge=true` erases memory + versions | Partial — PostgreSQL backups/WAL retain data until rotated |
| T18 | Plaintext transport | Compose binds to localhost; TLS at ingress; `sslmode=verify-full` + CA mount to PostgreSQL; `tls` feature built in the image | Partial — HTTPS serving not covered by an automated test |
| T19 | Key compromise / staff departure | Key rotation with overlap, immediate revocation, agent disable, all audited; self-lockout guard | Mitigated |
| T20 | Mixed embedding spaces return meaningless or misleading neighbours | Vectors compared only within the same model, version and dimension; search embedding requires a model | Mitigated (DB test `embedding_spaces_are_never_mixed`) |
| T21 | Lateral movement inside the cluster to the database or API | NetworkPolicy (pods: ingress API/metrics only, egress DNS + PostgreSQL; demo DB accepts only Persistora pods); verified in Kind e2e | Partial — needs an enforcing CNI |
| T22 | Metrics leak operational data / scrape abuse | Separate metrics listener and ClusterIP Service, never routed by Ingress, optional token | Mitigated |
| T23 | Container breakout / privilege escalation | Non-root UID, read-only root FS, no capabilities, seccomp, no shell in image, no SA token; restricted PSS enforced in CI | Mitigated (defense in depth) |
| T24 | Secrets exposure via Helm/ConfigMaps/logs | Only Secret references; CI fails if a ConfigMap carries credential-like keys; env secrets hidden from `--help` | Mitigated |
| T25 | Runtime role abused for destructive SQL (tenant/agent deletion, migration table writes) | Migration 4 revokes DELETE/TRUNCATE on identity tables and writes on `_sqlx_migrations` | Mitigated (DB test) |
| T26 | Schema/version skew during rollout | Migration Job before rollout; init container and `/ready` require the exact schema; expand/contract policy | Mitigated |
| T27 | Memory poisoning: an agent writes a false fact to override a true one | Conflict detection flags the contradiction; supersession requires modify rights on the old memory (a writer cannot end another agent's memory); context compilation reports unresolved contradictions instead of hiding one side; history keeps both | Partial — a tenant admin or the owner can still supersede; trust is per tenant (T15) |
| T28 | Prompt injection makes a model "resolve" conflicts by deleting or superseding true memories | Decisions are deterministic rules over structured facts; models only propose; no endpoint trusts model output; MCP exposes supersede but not purge, delete only when enabled | Partial — an MCP host acting with a writer key can still supersede that agent's own memories |
| T29 | Cross-tenant or unauthorized graph edges / traversal leaks | Composite FKs (no cross-tenant edges), RLS, modify-source/read-target checks, per-hop readability in traversal, edges only between returned nodes | Mitigated (DB tests `relationships_are_authorized_idempotent_and_acyclic`, `traversal_checks_authorization_at_every_hop`) |
| T30 | DoS via deep or cyclic graphs, huge conflict sets, large context budgets | Acyclic types enforced; traversal depth ≤3, ≤200 nodes, ≤5000 walk rows; conflict candidates ≤500; `max_tokens` ≤32000, candidates ≤100; statement timeout | Mitigated |
| T31 | Lost or double supersession under concurrency | Advisory lock + row locks in id order, unique successor index, idempotent `already_applied` | Mitigated (DB test `concurrent_supersessions_have_exactly_one_winner`) |
| T32 | Revoked history disclosed through conflicts, context or graph | All three read current state through the standard read predicate; historical versions keep `can_read_version` | Mitigated |

## Out of scope

Malicious database administrators, host compromise, side channels, multi-region
attacks, compliance certifications.

## Review triggers

Revisit this document when adding: a new endpoint, a new principal type, network-facing
protocols (gRPC, PG wire), plugins/WASM, distributed replication, or new data egress.
