# Pilot readiness: bounded, self-hosted customer staging pilot

| | |
|---|---|
| Decision date | 2026-12-05 (Phase 5 readiness review, branch `codex/phase5-pilot-readiness`, PR [#57](https://github.com/Persistora-Labs/persistora-db/pull/57)) |
| Reviewer | AI agent acting as engineering reviewer. Not an independent evaluator, not a penetration test, not a security certification |
| Assessed candidate | `420ae9c914a0d6242f3567dc84b4c82c3a4288f7` (`main`, merge of PR #56), tree `a87905edd1e977addfe7f384cef24fdfeea0ad36`, version `0.4.0-alpha.1` (untagged, unpublished) |
| Decision | **GO — supervised self-hosted staging pilot**, inside the envelope of §5, once the prerequisites of §9 are met |

**What this decision is not.** It is not production readiness, not a security
certification, not a release authorization (nothing is tagged or published; tagging is
the maintainer's, RELEASE_CHECKLIST.md), and not approval to accept customer data:
the pilot uses synthetic or appropriately anonymized data only. It assesses one existing
build and one operating configuration, not a future product.

## 1. Candidate build

**Assessed build: `420ae9c`** (tree `a87905ed…`). A customer installs it with
`git clone`, `git checkout 420ae9c914a0d6242f3567dc84b4c82c3a4288f7` and
`bash scripts/quickstart.sh`, which builds the images locally from that commit and labels
them with it (`persistora:local`, `persistora-studio:local`; not signed, not published).
The server logs the commit at startup.

| Evidence on exactly this tree | Run | Result |
|---|---|---|
| `main` push CI on `420ae9c` | [47562013971](https://github.com/Persistora-Labs/persistora-db/actions/runs/47562013971) | **21/21 jobs success** |
| PR #56 CI on `c6ae0b7` (tree `a87905ed…`, identical) | [47543024933](https://github.com/Persistora-Labs/persistora-db/actions/runs/47543024933) | **21/21 jobs success** |
| Release dry run on `c6ae0b7` (identical tree) | [47543025000](https://github.com/Persistora-Labs/persistora-db/actions/runs/47543025000) | **7/7 success** (both architectures, chart package, Kind e2e of the packaged chart) |

`c6ae0b7` contains `7e10414` (main at the time), so the PR run tested the same tree as
the merge. `git rev-parse 420ae9c^{tree} c6ae0b7^{tree}` both give `a87905ed…`.

**Evidence transfer from earlier phases.** Every CI job re-ran on the candidate tree
(above), so CI evidence does not need to transfer. What changed since each phase's
evidence commit (`git diff --stat <commit> 420ae9c` over `crates`, `migrations`,
`Cargo.lock`, `deploy`, `docker-compose.yml`, `studio/src`, `sdk`, `integrations`):

| Phase evidence commit | Changed since, up to the candidate | Transfer |
|---|---|---|
| Release candidate `168b6ce` | No migration (13 then and now), no `Cargo.lock` or Compose change; `deploy/sql/reset-event-feed.sql` added (Phase 3) | Schema and dependency set are the same as the release candidate's |
| Phase 1 `04abcfe` | Server crates changed in Phase 2 (governance lock, lifecycle lock, MCP cache, JWKS, embedding URL) | Re-executed: the 135 DB tests, including the Phase 1 workflow test, passed on the candidate (integration job of run 47562013971) |
| Phase 2 `2bd5d8c` | **No server, storage, MCP or SDK code**; Phase 3 changed scripts and docs; Phase 4 changed Studio (`ui.tsx`, `Conflicts.tsx`, `Memories.tsx`, tests) and SDK/adapter READMEs | Server-side findings and tests apply unchanged; Studio re-tested by the `studio`, `live clients` and `onboarding` jobs on the candidate |
| Phase 3 `948ce16` | Studio only (above), onboarding scripts, CI | Drills re-ran on the candidate (§3, rows 7–10) |
| Phase 4 `c6ae0b7` | Nothing (identical tree) | Direct |

One-off evidence that CI does not repeat (Phase 1's D4 "before" run, Phase 2's red
checks before each fix, Phase 4's "before" rehearsal of the published docs) is
historical proof that each fix was needed; it does not need re-execution.

**PR #57 (this change) is not the assessed candidate.** It fixes two invariant
deviations found in the candidate (§4, both category C) and adds a Compose backup and
exit drill. Its own CI is recorded in §10. If the maintainer merges it, the merge commit
becomes the preferred pilot build **only after its `main` CI passes** (§11, trigger R1);
until then, `420ae9c` is the build this record assesses. Which commit to pin is the
maintainer's decision (§9).

## 2. Intended use and exclusions

**In scope:** one customer-controlled deployment of the Compose stack on one Linux
x86_64 host; synthetic or appropriately anonymized evaluation data; one integration
(Python SDK with the framework adapters, or MCP over stdio); several agents of **one
team** in **one tenant** sharing structured customer facts; conflict detection on those
facts and explicit, authorized resolution (supersession); verification of history,
access control, compiled context, audit, backup and restore; a named Persistora
engineer supervising (§9).

**Excluded:** production use, any uptime, response-time or recovery commitment, real
personal or customer data, more than one API replica, Kubernetes as the pilot path,
network exposure beyond the host's loopback interface (§5.4), agents of different
trust domains in one tenant (§4, P2-9), MCP over HTTP shared across trust domains,
OIDC, Experimental features as acceptance criteria, unsupervised evaluation (§7),
macOS and Windows hosts (untested), capacity or performance claims.

## 3. Acceptance and evidence matrix

Status vocabulary: **Implemented** (code exists) · **Tested locally** · **Tested in CI**
· **Documented only** · **Independently evaluated** · **Not tested**. Documentation alone
is never counted as executed evidence. "Candidate CI" means runs 47562013971 (`main`,
`420ae9c`) and 47543024933 (identical tree). **Nothing in this matrix has been
independently evaluated.**

| # | Requirement | Implementation / test | Commit / tree | Executed evidence | Status | Result | Remaining limitation |
|---|---|---|---|---|---|---|---|
| 1 | Supported PostgreSQL / pgvector | `persistora-storage::pgvector_compat`; `scripts/drills/pgvector-compat.sh`; `integration::health_ready_metrics_openapi`; `compose-ops.sh` identity step | `a87905ed…` | Candidate CI job `pgvector compatibility` (0.7.4 → `/ready` 503 with remedy, 0.8.0 → 200); Compose: PostgreSQL 18.7 + pgvector 0.8.7 from the pinned digest `sha256:38681dc6…` | Tested in CI | Pass | Supported for the pilot = PostgreSQL 18 + pgvector 0.8.7 as pinned. PostgreSQL 17 runs only in the compatibility drill (readiness and approximate search, pgvector 0.8.0); 15 and 16 are documented as supported but no CI job runs them |
| 2 | Complete memory workflow (fact, retrieval, conflict, authorized supersession, current state, context, history, audit, restart) | `tests/workflow/customer_conflict.rs` (20 criteria, Phase 1 matrix); QUICKSTART §4 terminal walkthrough | `a87905ed…` | 135/135 DB tests pass in the candidate's `integration` job (0 ignored), including `workflow::two_agents_conflict_operator_resolves_and_history_audit_and_restart_hold`; `onboarding` job runs the guide's walkthrough and checks every expected output | Tested in CI | Pass | Conflicts only on structured facts writers supply; plain search without `valid_at` still returns superseded memories (documented); one synthetic workflow, no load |
| 3 | Authentication and tenant isolation | Key hash lookup per request; `security`, `governance`, `regression` suites; Phase 2's four new tests | `a87905ed…` | DB suites in candidate CI (135 passed); Phase 2 surface matrix (DEVELOPMENT_STATUS.md) | Tested in CI | Pass, with **P2-9 open** (§4) | No SSO for Studio; per-replica limits; P2-13 deviation fixed only on PR #57 |
| 4 | Historical and Experimental read surfaces (`as_of`, versions, SQL subset, change feed, snapshots, branches) | `can_read_version` everywhere; `query`, `events`, `snapshots`, `branches` suites | `a87905ed…` | Candidate CI DB suites | Tested in CI | Pass, with P2-9 and P2-10 (§4) | Experimental surfaces cannot be switched off (§5.7) |
| 5 | Safe mutations and approval boundaries | Supersede authorization (owner or admin, 403/404); lifecycle dry run and policy row lock; token-checked branch merge; MCP opt-ins (`delete`, `lifecycle_apply`, `branch_merge`) | `a87905ed…` | `intelligence`, `lifecycle`, `branches` suites; `persistora-mcp` unit tests; MCP smoke in the `integration` job's e2e step | Tested in CI | Pass | `delete_branch` did not re-open the snapshot (invariant 28, category C; fixed on PR #57) |
| 6 | Secret handling and Studio sessions | Key in React state only; ESLint bans; `check-bundle.mjs`; idle lock; lock on any 401; one-time key display; generated `.env` (mode 600) | `a87905ed…` | Candidate CI `studio` job (lint, unit, bundle check), `live clients` (Playwright `security.spec.ts`), `compose-ops.sh` secrets step (no secret or key in any container log); Phase 2 and 4 local runs | Tested in CI, tested locally (Phases 2, 4) | Pass | Studio signs in with an agent key (no SSO/MFA); Playwright traces keep headers on failure (P2-14) |
| 7 | Installation and restart persistence | `scripts/quickstart.sh`; one-shot `migrate`; `compose-ops.sh`; workflow §20 | `a87905ed…` | Candidate CI `quickstart` (ready in 265 s cold, run 47562013971) and `onboarding` (ready in 284 s cold; warm restart 9 s); API SIGKILL: 25 acknowledged writes intact; graceful stop: exit 0, data intact | Tested in CI | Pass | Linux x86_64 only; agent-run, not a person; times are CI conditions, not commitments |
| 8 | Backup and restore across current durable state | `deploy/sql/backup-role.sql`, `reset-event-feed.sql`; release drill 5; **new** `scripts/drills/compose-backup.sh` (PR #57) | Drill 5: `a87905ed…`; Compose drill: PR #57 head (§10) | Drill 5 in candidate CI: 17 tables (4 819 rows) and 479 schema objects equal after restore into a fresh cluster, change-feed reset, API views and access rules re-verified. Compose drill on the PR head (run 47563727776): 17 tables (482 rows) and 479 schema objects equal after restore into a disposable database, feed reset, `schema-status` ready as the runtime role | Tested in CI | Pass (drill 5 on the candidate; Compose drill on PR #57's head, not on the candidate) | Logical backups only; PITR, physical backups and managed snapshots not exercised; a full Compose recovery into a new volume is documented, not executed; timings are not an RTO |
| 9 | Upgrade and rollback compatibility | Expand/contract migrations; readiness checksums; drills 1, 2, 5; Kind `helm upgrade`/`rollback` | `a87905ed…` | Candidate CI drills: v0.2 (`de75741`) → `420ae9c`, migrations 4 → 13, 150 memories intact; v0.2 serves the 13-migration schema; Kind e2e | Tested in CI | Pass | Only v0.2 as an older binary (no other tagged release exists); no migration between `420ae9c` and PR #57 |
| 10 | Dependency failures and recovery | Pool recovery; `/ready` vs `/health`; idempotent retry | `a87905ed…` | `compose-ops.sh`: PostgreSQL stopped → `/ready` 503, `/health` 200, write refused (5xx), recovery without API restart, retry creates once; PostgreSQL SIGKILL → WAL recovery, 50 acknowledged writes intact. Drill 5: drain, API crash. Kind: database outage | Tested in CI | Pass | Not tested: disk full, network partition, OOM, slow storage; no external embedding provider in the envelope |
| 11 | SDK / MCP integration | Python SDK, adapters (LangGraph, LangChain, OpenAI Agents), TypeScript SDK, MCP stdio and HTTP | `a87905ed…` | Candidate CI: `onboarding` (LangGraph example from a fresh venv: passed), `framework integrations`, `live clients` (TypeScript SDK against a server), `integration` e2e (Python SDK live, MCP smoke) | Tested in CI | Pass | Packages are not on PyPI/npm (install from the checkout; same-name public packages are not ours); P2-8 for MCP HTTP |
| 12 | Onboarding, responsive UI, accessibility | `docs/QUICKSTART.md` executed verbatim; `onboarding.spec.ts`, `a11y.spec.ts` (axe, light and dark), `responsive.spec.ts` (390 px) | `a87905ed…` | Candidate CI `onboarding` and `live clients` jobs | Tested in CI | Pass (agent-run) | **Not independently evaluated**: no first-time human evaluator (§7) |

**Phase 3 record, reconstructed.** Phase 3 (PR #55) never wrote its acceptance matrix.
Rows 7–10 are its scope, rebuilt from the drill output of the candidate's CI. The
criteria are inferred from PR #55's description and the drills' own checks; the Phase 3
author did not state them. DEVELOPMENT_STATUS.md, Phase 5, keeps the drill lines.

## 4. Security findings re-review

Every unresolved Phase 2 finding and restriction was checked against the candidate's
code. Classification: **A** blocks any external staging pilot · **B** blocks particular
configurations or customer requirements · **C** can be deferred within the pilot scope.
Documenting a finding is not what makes it acceptable: each C below is bounded by an
enforced setting or has no exposure path, as stated.

| ID | Still present in `420ae9c`? | Exposure, prerequisites, impact | AGENTS.md invariant | Class | Pilot handling |
|---|---|---|---|---|---|
| **P2-9** private-successor id | **Yes**: `crates/persistora-storage/src/intelligence.rs` writes `superseded by <id>` into the superseded memory's version reason (line 532) and names the successor in `409 already_superseded` (line 491) | Prerequisite: the owner or an admin supersedes a tenant-visible memory with a **private** one (or an admin links another agent's private memory). Then every agent that can read the superseded memory's history (versions, `as_of`, SQL `memory_versions`, snapshot and branch items) learns the successor's id, and with UUIDv7 its creation time. Never its content (reading it is 404). Same tenant only | **6** (no existence leaks across visibility): **violated** on this path | **B** | **Gate blocked pending an owner decision** (§9, D1). The pilot avoids the affected configuration with restriction R1 (one trust domain per tenant), which the operator enforces: only the operator token creates tenants and only tenant admins create agents |
| **P2-13** tenant-filter deviations | **Yes** in the candidate: the four places Phase 2 named (the two statements of every mutation's version snapshot, a sub-select of snapshot items, the join of branch change counts) plus four more `memory_versions` joins of snapshot items that the new guard found, eight references without their own tenant predicate; **fixed on PR #57** (`b9073e1`) with a static guard test | No exposure path found: each one keys on ids, or joins rows, that the same statement or transaction already checked against the tenant, and RLS applies to the runtime role. Would matter only if an application bug and an RLS failure coincided | **2**: deviated (defense in depth) | **C** | Accept in the candidate; take the fix with PR #57 |
| P2-13 `delete_branch` | **Yes** in the candidate; **fixed on PR #57** (`215321d`, DB test) | A branch creator who can no longer open the snapshot (for example an admin demoted to writer) could still delete its own branch. No read, no other agent's data | **28**: deviated | **C** | As above |
| P2-13 query structs ignore unknown parameters | Yes | Phase 2 test proves no query parameter or header selects identity | 1 concerns request bodies (all `deny_unknown_fields`) | C | None needed |
| **P2-8** MCP HTTP shared failure budget | Yes | All users of one `persistora-mcp --http` adapter share the API's pre-authentication failure budget (one client sending bad keys → `429` for the others for up to a minute). Without OAuth mode, `initialize` and `tools/list` answer any bearer (no data). Availability only | 16, 17 | **B** | R3: MCP over stdio (one process per agent, its own key), or HTTP on loopback for one trust domain. Enforced by default: the binary refuses a non-loopback bind unless `PERSISTORA_MCP_ALLOW_NON_LOOPBACK=true` |
| **P2-10** event-stream revocation | Yes: `REAUTH_EVERY = 10 s` (`crates/persistora-server/src/routes/events.rs:23`) | After a key is revoked or an agent disabled or demoted, an open SSE stream can keep delivering **content-free** events authorized for the previous principal for up to about 10 s. REST requests are refused at once | 25 | **C** | Stated in the exit procedure (§7): stream revocation takes effect within about 10 s |
| Per-replica limits | Yes (by design) | Rate limits, pre-authentication limits and stream caps are per API process | 16 (documented as per-replica) | **C** in the envelope, **B** beyond | One API replica (the Compose stack has one `persistora` service), so the limits are exact. Scaling the API is outside the envelope |
| Studio API-key authentication | Yes (by design) | Anyone holding an agent key acts as that agent in Studio; the key lives in page memory; a compromised browser or extension can read it; no SSO or MFA | 1 (identity from credentials only, holds) | **C** in the envelope, **B** for SSO/MFA or remote console requirements | R4: Studio on 127.0.0.1 only (the Compose file binds it so); least-privilege keys for routine use; the admin key only for governance |
| Runtime database trust (P2-11, SECURITY_MODEL §8) | Yes (by design) | RLS trusts the session's tenant setting; the runtime role can UPDATE/DELETE `memory_versions`; `audit_events` and identity tables have no RLS; the owner can alter audit. Anyone with the runtime DB password or code execution in the API container can read or alter every tenant | 2, 4, 8 (hold for application code, not against arbitrary SQL) | **C** in the envelope, **B** for tamper-evident audit or DB-enforced append-only history | R5: PostgreSQL is not published to the host (no `ports` in the Compose file); `.env` mode 600 (checked by `compose-ops.sh`); single-user host |
| P2-7, P2-12, P2-14 | Hardened / no defect / documented | Information only | — | C | — |

**P2-9 alternatives for the owner decision (D1).**
1. **Refuse a less visible successor.** `/supersede` returns 409 when the successor is
   not readable by everyone who can read the superseded memory (successor private while
   the superseded memory is tenant-visible, or private to another agent). Needs a rule for
   later visibility changes of either memory (refuse them, or accept the leak then). A
   new error code; existing rows keep their reasons.
2. **Redact.** Stop writing the successor id into the version reason (the `supersedes`
   relation already records it and is shown only to agents that can read both ends) and
   name the successor in the 409 only if the caller can read it. Existing rows need a
   read-time redaction on every version read path (versions, `as_of`, SQL, snapshot and
   branch items). Changes a stored text format that clients may parse.
3. **Accept and amend invariant 6** to allow intra-tenant id disclosure. Owner-only;
   SECURITY_MODEL.md and AGENTS.md change together.

Recommendation: 2, because it closes every path without refusing a legitimate workflow.
Follow-up task FT1 (§8) describes it.

## 5. Supported pilot envelope

### 5.1 Software and build

| Component | Version | Source |
|---|---|---|
| Persistora server, CLI, MCP adapter | `0.4.0-alpha.1` at `420ae9c` | Built locally from the commit (`persistora:local`) |
| Studio | same commit | `persistora-studio:local` |
| PostgreSQL + pgvector | 18.7 + 0.8.7 | `pgvector/pgvector:0.8.7-pg18-bookworm@sha256:38681dc6eaf55308e2a4c6de392d131652dcfac70e1263e35cd9b5ea3fe39782` (pinned in `docker-compose.yml`) |
| Embeddings | `hash` (the Compose default) | In-process; no external AI service |
| Python SDK and adapters | from the checkout (`pip install -e sdk/python -e integrations/python` in a venv) | Not on PyPI |
| Framework pins | `integrations/python/requirements-ci.txt` | As tested |
| Host | Linux x86_64, Docker Engine with Compose v2 | Tested on GitHub-hosted Ubuntu 26.04 runners (4 vCPU, 15–16 GB RAM, Docker 29, Compose 5) |

### 5.2 Topology and network exposure

One host, one Compose project: PostgreSQL (not published to the host), the one-shot
`migrate` service, **one** API replica on `127.0.0.1:8080`, Studio on `127.0.0.1:3000`.
Agents and the SDK/MCP integration run on the same host. Nothing listens on a
non-loopback address. Read-only root filesystems, no capabilities, `no-new-privileges`
(Compose file).

### 5.3 Database and migration roles

| Role | Used for | Attributes (checked by `compose-ops.sh` / drill) |
|---|---|---|
| `postgres` (superuser) | Container init, creating the backup role, restores | Inside the container only; never used by the API |
| `cognivex_owner` | Migrations, by the one-shot `migrate` service before the API starts | NOSUPERUSER NOBYPASSRLS; owns every table |
| `cognivex` | The API's runtime connections | NOSUPERUSER NOBYPASSRLS, DML only, cannot CREATE; the server refuses to start as a superuser or BYPASSRLS role |
| `cognivex_backup` | `pg_dump` only, created once (BACKUP_RESTORE.md, Compose section) | NOSUPERUSER BYPASSRLS NOCREATEROLE NOCREATEDB, `pg_read_all_data`; writes refused |

### 5.4 TLS and ingress

None inside the envelope: everything is on loopback. Any access from another host (agents
elsewhere, a shared Studio) needs TLS termination by the customer's own proxy in front of
`127.0.0.1:8080` and `:3000`, with request-rate limits. That configuration is **not
tested** by us on the Compose path (server-side HTTPS is tested in release drill 4 but
the Compose file does not wire it), so it is category **B**: outside this decision.

### 5.5 API and MCP access

- Agents use **agent keys** only, one key per agent, least privilege (`reader`,
  `writer`; `admin` only for governance and supersession on others' memories).
- The operator token stays in `.env`; it is used only to create the pilot tenant.
- MCP over **stdio** per agent; or `persistora-mcp --http 127.0.0.1:<port>` for agents of
  one trust domain. Operator opt-ins stay **off**: `PERSISTORA_MCP_ALLOW_DELETE`,
  `PERSISTORA_MCP_ALLOW_LIFECYCLE_APPLY`, `PERSISTORA_MCP_ALLOW_BRANCH_MERGE`,
  `PERSISTORA_MCP_ALLOW_NON_LOOPBACK`.
- `/metrics` is on the API port without a token (loopback only); set
  `PERSISTORA_METRICS_TOKEN` in `.env` if other local users exist.

### 5.6 Credentials: issuance, rotation, revocation, recovery

| Step | How | Evidence |
|---|---|---|
| Issue | Operator: `POST /v1/admin/tenants` (token from `.env`) → first admin key, shown once. Admin: one agent per role (`POST /v1/agents`), key shown once. Keys go to a password manager, never into shell history (QUICKSTART §2) | `onboarding` job |
| Rotate | `POST /v1/agents/{id}/keys` with `revoke_existing: false` for overlap; Studio → Agents → Rotate (self-rotation locks and shows the new key once) | DB tests; `session.test.tsx` |
| Revoke | `DELETE /v1/agents/{id}/keys/{key_id}` or `PATCH /v1/agents/{id}` `{"disabled": true}`: refused on the next request, every replica; open event streams within about 10 s (P2-10) | `governance` suite; `drill.py pilot-exit` (PR #57, §10) |
| Last admin | The API refuses to revoke the tenant's last usable admin key or disable the last admin (`409 self_lockout` / `last_admin`) | `governance` suite; `drill.py pilot-exit` |
| Recover a lost key | Another admin issues a new key. All admin keys lost: the tenant is unreachable through the API; `scripts/quickstart.sh` seeds a **new** tenant; break-glass SQL (RUNBOOK §7, not audited) | Documented only (break-glass) |
| Operator token | Change it in `.env`, then `docker compose up -d persistora` (recreates the API with the new value) | Not tested |

### 5.7 Experimental features

The SQL subset, change feed, lifecycle, snapshots and writable branches are reachable by
every agent key, within its role, and **cannot be switched off by configuration** (only
the number of event streams is configurable, and the Compose file does not pass that
variable through). They were inside the Phase 2 review scope and their DB suites pass on
the candidate, but they are Experimental: they are not acceptance criteria of this pilot
and must not be presented as stable. OIDC is off (no `PERSISTORA_OIDC_CONFIG`).
Opt-ins required for anything destructive through MCP stay off (§5.5).

### 5.8 Backup frequency and tested restore procedure

- **Procedure:** BACKUP_RESTORE.md, "Compose pilot stack": backup role once,
  `pg_dump -Fc` as `cognivex_backup`, a restore check into a disposable database. The
  commands run in CI (PR #57, §10); the underlying procedure is release drill 5's.
- **Frequency:** the customer's choice. Data written after the last dump is lost if the
  volume is lost; no RPO or RTO is promised. A dump before and after each evaluation
  session is a sensible minimum for a pilot, not a guarantee.
- **Retention and cleanup:** the customer's; dumps contain all memory content; delete
  them at the end (§7).
- **Not a backup:** the `pgdata` volume, and the JSONL export (§6).

### 5.9 Resource limits and how they are enforced

| Limit | Default | Enforced by |
|---|---|---|
| Requests per agent | 600 per minute (`rate_limit_per_minute`, per agent) | Token bucket in the API process (exact with one replica) |
| Statement time per agent | 5 s (`query_timeout_ms`, capped at 30 s) | PostgreSQL `statement_timeout` per transaction |
| Whole request | 30 s (`PERSISTORA_REQUEST_TIMEOUT_MS`) | Server deadline → 503 |
| Body size | 1 MiB; batch route 16 MiB and 500 items | Server → 413 / 400 |
| Failed authentications | 120 per minute per client address | Pre-authentication limiter (per replica) |
| Database connections | 20 (`PERSISTORA_DB_MAX_CONNECTIONS`) | sqlx pool |
| Event streams | 100 per replica, 300 s each | Server |
| Snapshots, branches | Server defaults (`PERSISTORA_MAX_SNAPSHOTS_PER_TENANT` …) | Server quotas |
| CPU, memory, disk | **None set** by the Compose file | The host |

Per-agent limits are changed with `PATCH /v1/agents/{id}`. Other variables are not passed
through by the Compose file; editing it leaves the tested configuration. **No capacity
is claimed.** CI exercised thousands of rows (drill 5: 4 819 rows, 16 MB database) and
smoke benchmarks only (BENCHMARKS.md).

### 5.10 Supported workload assumptions

A small synthetic or anonymized data set, a handful of agents of one team, interactive
evaluation sessions, no load testing against the pilot stack, no availability
requirement. Anything beyond that is outside the evidence.

### 5.11 Support owner and escalation

**Unknown: administrative prerequisite P1** (§9). No support owner, supervising
engineer, customer contact or escalation path is named in the repository, and none is
invented here. What exists: vulnerabilities go through GitHub private vulnerability
reporting (SECURITY.md); maintenance is best-effort with no SLA and no guaranteed
response time. Request ids (`x-request-id`) and `docker compose logs persistora` are the
diagnostic inputs (QUICKSTART §7, operations/TROUBLESHOOTING.md).

## 6. Backup, restore and rollback references

- [operations/BACKUP_RESTORE.md](operations/BACKUP_RESTORE.md): the one restore
  procedure; the Compose pilot stack section (backup, restore check, recovery steps,
  retention); change-feed reset after a logical restore.
- [operations/UPGRADES.md](operations/UPGRADES.md): what is and is not tested for
  upgrades and rollback.
- **JSONL export is not a backup.** `persistora memory export` writes only the current,
  readable memories of the exporting agent (an admin gets the tenant): no ids, version
  history, owners, relations, segments, embeddings, agents, keys, audit, snapshots or
  branches ([IMPORT_EXPORT.md](IMPORT_EXPORT.md)). It is useful at exit to hand the
  customer their current facts; it cannot restore the pilot.
- **Rollback during the pilot.** The pilot starts on an empty database. Moving the
  pilot to a later commit: take a dump first. No migration exists between `420ae9c` and
  PR #57, so either build runs on the other's schema; older binaries than `420ae9c` are
  tested only from v0.2.

## 7. Onboarding and exit

**Onboarding evidence.** Agent-run only: CI's `onboarding` job clones the commit, runs
every marked block of [QUICKSTART.md](QUICKSTART.md) verbatim and checks every expected
output, then runs the Studio first-run journey and the LangGraph example (candidate CI:
ready in 284 s cold, every step passed). Troubleshooting: QUICKSTART §7 and
operations/TROUBLESHOOTING.md.

**No independent first-time evaluator has completed onboarding.** That blocks an
**unsupervised** pilot: nobody has shown that a person outside the project finds the
keys, understands the operator token versus agent keys, or recovers from a failure using
the docs alone. A **supervised** pilot is supported: the supervising engineer is present
for installation, the first workflow, the first backup and restore check, and the exit,
and records the evaluator checklist of DEVELOPMENT_STATUS.md (Phase 4) as the first
independent evidence.

**Exit procedure (pilot end).**

1. Optional: hand the customer their current facts with `persistora memory export` (an
   admin key; limitations in §6), and a final dump if they want one.
2. Revoke every non-admin agent's keys or disable those agents (§5.6). Each is refused
   at once; open event streams within about 10 s.
3. The last admin key cannot be revoked through the API. End all access by stopping the
   API (`docker compose stop persistora studio`): no key is usable while it is stopped.
4. Delete the data: `docker compose down -v` (irreversible), then `.env` (which holds
   the operator token and the database passwords), `.venv`,
   `.persistora-demo-state.json` if present, every dump in `backups/`, the password
   manager entries, and the terminal scrollback that showed keys.

Step 2 and the `409` of step 3 run in CI (`drill.py pilot-exit` on PR #57's head, §10);
step 4 is the QUICKSTART §6 command and is not separately verified.

## 8. Blockers and follow-up tasks

**A. Blocks any external staging pilot:** none found in the candidate, provided the
prerequisites of §9 are met. The prerequisites are administrative, not technical, but
the pilot does not start without them.

**A for unsupervised use only:** no independent first-time evaluator (§7). Therefore
no unsupervised GO.

**B. Blocks particular configurations or customer requirements:**

| Configuration or requirement | Why | What would lift it |
|---|---|---|
| Agents of different trust domains in one tenant, or private memories as a confidentiality boundary between agents | P2-9 (invariant 6 violated) | Owner decision D1 and FT1 |
| Access from other hosts (agents, shared Studio) | No TLS on the Compose path; not tested | FT3 |
| MCP over HTTP shared across trust domains | P2-8 | Per-client addresses through a trusted proxy, or one adapter per trust domain |
| More than one API replica, Kubernetes as the pilot path | Per-replica limits; Helm path tested in Kind but not as a pilot | A separate review of the chart path |
| SSO/MFA for the console | Studio uses agent keys | Not planned |
| Tamper-evident audit, DB-enforced append-only history | Runtime-role trust boundary | External audit sink; tighter grants |
| Experimental surfaces disabled | No configuration switch | A gateway path filter, or a server switch |
| PITR or a stated RPO/RTO | Logical backups only | Customer-operated WAL archiving, tested by them |
| Real customer or personal data | Excluded by scope | A separate data-protection decision |

**C. Deferred within the pilot scope:** P2-13 and the `delete_branch` deviation (fixed on
PR #57), P2-10 stream revocation latency, per-replica limits with one replica, Studio
agent keys on loopback, runtime database trust on a single-user host, query structs
ignoring unknown parameters, Compose full recovery not executed (the supervising engineer
runs drill 5's procedure; FT2).

**Follow-up tasks** (not started; each is its own change):

- **FT1, P2-9 redaction (after decision D1, alternative 2).**
  Reproduction: tenant with writer W, reader R and admin A; W creates a tenant-visible
  fact m1; A creates a private m2 and supersedes m1 with m2; R calls
  `GET /v1/memories/{m1}/versions` and sees `change_reason: "superseded by <m2>"`; W
  calls `/supersede` on m1 with another memory and gets `409 already_superseded` naming
  m2. Expected: neither R nor W learns m2's id. Files:
  `crates/persistora-storage/src/intelligence.rs` (reason and 409), the version read
  paths in `memories.rs`, `query.rs`, `snapshots.rs`, `branches.rs`. Approach: write
  `superseded` (plus the caller's reason) without the id; redact `superseded by <uuid>`
  in reasons at read time when the caller cannot read that id; name the successor in the
  409 only when readable. Acceptance: no read path returns an id the caller cannot read;
  owners and admins still see the successor through the relation. Tests: a DB test over
  every version read path for R, W, A and another tenant; the workflow test updated;
  SECURITY_MODEL §8 and the API reference updated.
- **FT2, Compose full recovery drill.** Reproduction: none today (documented, not
  executed). Expected: BACKUP_RESTORE.md "Recover the stack" works verbatim. Files:
  `scripts/drills/compose-backup.sh`, `.github/workflows/ci.yml`. Approach: after the
  restore check, `docker compose down`, start `-p persistora-recovered`, restore, reset
  the feed, start, run `drill.py acked`/`verify` against it, then remove that project and
  restart the original. Acceptance: the recovered stack serves every acknowledged write,
  rejects a revoked key, hides a private memory. Tests: the drill in the `quickstart`
  job.
- **FT3, remote access envelope (only if a customer needs it).** Reproduction: agents on
  another host cannot reach `127.0.0.1:8080`. Expected: a documented, tested TLS front
  for the Compose stack. Files: `docker-compose.yml` (an optional proxy profile or the
  server's own TLS variables), QUICKSTART, the Compose drills. Acceptance and tests: as
  release drill 4 (trusted CA accepted; no CA, wrong CA, host mismatch, plaintext
  refused) on the Compose path, plus forwarded-address handling through
  `PERSISTORA_TRUSTED_PROXIES`.
- **FT4, independent first-time evaluation.** Administrative: one person outside the
  project follows QUICKSTART.md on their own machine with the DEVELOPMENT_STATUS.md
  checklist; record the answers. Lifts the unsupervised blocker if it passes.

## 9. Prerequisites and required owner decisions

Before the pilot starts (administrative prerequisites, owner: maintainer):

| # | Prerequisite | Status |
|---|---|---|
| P1 | Name the supervising engineer and support owner, the customer's technical contact, and the escalation path (including SECURITY.md for vulnerabilities) | **Unknown** |
| P2 | Customer confirms synthetic or appropriately anonymized data only, on a single-user Linux host they control | Not started |
| P3 | Customer accepts the envelope (§5) and restrictions R1–R5 below | Not started |
| P4 | Pin the build: `420ae9c`, or the merge of PR #57 after its `main` CI passes (D2) | Maintainer |

Restrictions that come with this GO:

- **R1** one trust domain per tenant: every agent key in the pilot tenant belongs to the
  evaluating team; private visibility is not used as a boundary between distrusting
  agents (P2-9).
- **R2** one API replica, the Compose stack as shipped (no edited compose file).
- **R3** MCP over stdio, or HTTP on loopback for one trust domain; MCP opt-ins off.
- **R4** API and Studio on loopback only; least-privilege keys for routine use.
- **R5** PostgreSQL not published; `.env` and dumps readable by the operator only.

Owner decisions:

- **D1** P2-9: alternative 1, 2 or 3 of §4. Until decided, the gate "no existence leak
  across visibility within a tenant" is **blocked**, and R1 applies.
- **D2** which commit to pin (P4), and whether and when to merge PR #57 (maintainer only).
- **D3** whether a first independent evaluator (FT4) runs before or during the pilot.

## 10. Changes in PR #57 and their evidence

| Commit | Change | Evidence |
|---|---|---|
| `b9073e1` | Explicit tenant filters on `memory_versions` statements (invariant 2, P2-13); `tenant_filter_guard` static test | Local: the guard **fails on the previous code** at 8 statements and passes now; fmt, clippy `-D warnings`, `cargo test --workspace` (195 passed, 0 failed, 136 ignored DB tests). CI: both guard tests pass in `fmt / clippy / unit tests`; the 136 DB tests pass in `integration` (0 failed, 0 ignored) |
| `215321d` | `delete_branch` re-opens the snapshot (invariant 28) | CI: `deleting_a_branch_rechecks_its_snapshot ... ok` in `integration` (no local PostgreSQL) |
| `3313a23` | `scripts/drills/compose-backup.sh` in the `quickstart` job; `drill.py pilot-exit`; BACKUP_RESTORE.md Compose section; RUNBOOK §9 | CI, `quickstart` job (no local Docker); output below |

CI on the PR head `3313a23`: run
[47563727776](https://github.com/Persistora-Labs/persistora-db/actions/runs/47563727776)
(`pull_request`): **21/21 jobs success**, DB tests 136 passed, 0 failed, 0 ignored
(details in DEVELOPMENT_STATUS.md, Phase 5). The Compose drill
printed, against the Compose stack (PostgreSQL 18.7 + pgvector 0.8.7, pinned digest):

```text
PASS: backup role: NOSUPERUSER BYPASSRLS NOCREATEROLE NOCREATEDB; reads all 4 tenants; UPDATE, DELETE, INSERT and CREATE refused
PASS: backup: 17 tables, 482 rows, dump 120K in 0.2 s; API ready again
PASS: restore check: 17 tables (counts and checksums of all rows) and 479 schema objects equal the source; feed reset; schema-status as the runtime role: ready; restored in 0.4 s
PASS: cleanup: persistora_restore_check dropped, dump deleted, the pilot database untouched
PASS: exit: revoked key and disabled agent refused (401) at once; the last admin cannot revoke its own last key or disable itself (409)
ALL COMPOSE BACKUP AND EXIT CHECKS PASSED
```

What this shows and what it does not: the backup was taken with the API stopped, from a
small data set (482 rows), and restored into a disposable database **of the same
cluster**, not into a new volume or host (FT2). Sizes and times describe this run only;
they are not an RPO or RTO. The last admin's `409` was `self_lockout`; its key keeps
working until the API is stopped (§7, step 3).

## 11. Conditions that invalidate this decision, and revalidation triggers

The decision no longer holds if any of these is true:

- The pilot runs a commit other than the pinned one, or a modified compose file, image
  or `.env` layout.
- The deployment leaves the envelope: non-loopback exposure, more than one API replica,
  agents of different trust domains in one tenant, MCP over HTTP across trust domains,
  real customer or personal data, unsupervised operation.
- A critical or high security finding affects the pinned commit, or `cargo deny`
  reports an advisory for its dependency set.
- CI on the pinned commit fails, or a drill result in §3 cannot be reproduced.
- Decision D1 changes the meaning of invariant 6.

Revalidation triggers (what to re-run before relying on this record again):

| Trigger | Re-run |
|---|---|
| R1: any change to `crates/`, `migrations/`, `Cargo.lock` | Full CI (DB suites, drills, `quickstart`, `onboarding`), release dry run; update §1 and §3 |
| R2: a new migration | The above, plus UPGRADES.md's mixed-version reasoning and drill 2/5 rollback on the new schema |
| R3: `docker-compose.yml`, `scripts/quickstart.sh`, `deploy/` | `quickstart` (with `compose-ops.sh`, `compose-backup.sh`), `onboarding`, release drills |
| R4: `studio/` | `studio`, `live clients`, `onboarding` jobs |
| R5: the PostgreSQL/pgvector image digest | `pgvector compatibility`, `integration`, release drills, `quickstart` |
| R6: docs only | Link and command consistency; `check-sync` |
| R7: a decision on P2-9 or any finding in §4 | §4, §8, SECURITY_MODEL §8 and AGENTS.md together |

## 12. Superseded recommendations

- [FINAL_STATUS_2026-12-05.md](FINAL_STATUS_2026-12-05.md) and
  [E2E_TEST_REPORT_2026-12-04.md](E2E_TEST_REPORT_2026-12-04.md) assess the **release
  candidate `168b6ce`** for tagging. They remain the record for that decision. For a
  pilot, this record supersedes them: `168b6ce` predates the Phase 1–4 fixes (D4
  readiness on old pgvector, segment context, governance re-check, Studio key handling,
  lifecycle lock, MCP cache, JWKS ranges, Compose commit labels, Studio first-run
  errors).
- DEVELOPMENT_STATUS.md Phase 4 said the progression gate was not satisfied because
  Phase 3's record was missing. Phase 5 reconstructs that record (§3, rows 7–10); the
  Phase 4 text stays as written.
