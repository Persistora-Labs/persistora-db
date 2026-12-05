use crate::audit::{self, AuditEvent};
use crate::{Ctx, Result, Store, StoreError};
use chrono::{DateTime, Utc};
use persistora_auth::ApiKey;
use persistora_core::api::{AgentIdentity, ApiKeyInfo, UpdateAgentRequest};
use persistora_core::{Agent, Principal, Role};
use serde_json::json;
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;

const DEFAULT_RATE_LIMIT: u32 = 600;
/// Upper bound on simultaneously active keys per agent (rollover needs two).
pub const MAX_ACTIVE_KEYS_PER_AGENT: i64 = 5;
const DEFAULT_QUERY_TIMEOUT_MS: u32 = 5_000;

fn agent_from_row(row: &PgRow) -> Result<Agent> {
    let role: String = row.try_get("role")?;
    let rl: i32 = row.try_get("rate_limit_per_minute")?;
    let qt: i32 = row.try_get("query_timeout_ms")?;
    let created_at: DateTime<Utc> = row.try_get("created_at")?;
    Ok(Agent {
        id: row.try_get("id")?,
        tenant_id: row.try_get("tenant_id")?,
        name: row.try_get("name")?,
        role: role
            .parse()
            .map_err(|e: String| StoreError::Database(sqlx::Error::Decode(e.into())))?,
        rate_limit_per_minute: u32::try_from(rl).unwrap_or(1),
        query_timeout_ms: u32::try_from(qt).unwrap_or(10),
        disabled: row.try_get("disabled")?,
        created_at,
    })
}

const AGENT_COLS: &str =
    "id, tenant_id, name, role, rate_limit_per_minute, query_timeout_ms, disabled, created_at";

/// Parameters for creating an agent.
#[derive(Debug, Clone)]
pub struct NewAgent {
    pub name: String,
    pub role: Role,
    pub rate_limit_per_minute: Option<u32>,
    pub query_timeout_ms: Option<u32>,
}

fn to_i32(v: u32) -> i32 {
    i32::try_from(v).unwrap_or(i32::MAX)
}

async fn insert_agent_and_key(
    conn: &mut sqlx::PgConnection,
    tenant_id: Uuid,
    created_by: Option<Uuid>,
    a: &NewAgent,
    key: &ApiKey,
) -> Result<Agent> {
    let agent_id = Uuid::now_v7();
    let row = sqlx::query(sql!(
        "INSERT INTO agents (id, tenant_id, name, role, rate_limit_per_minute, query_timeout_ms, \
         created_by) VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING {AGENT_COLS}"
    ))
    .bind(agent_id)
    .bind(tenant_id)
    .bind(&a.name)
    .bind(a.role.as_str())
    .bind(to_i32(
        a.rate_limit_per_minute.unwrap_or(DEFAULT_RATE_LIMIT),
    ))
    .bind(to_i32(
        a.query_timeout_ms.unwrap_or(DEFAULT_QUERY_TIMEOUT_MS),
    ))
    .bind(created_by)
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| match StoreError::from(e) {
        StoreError::Conflict { .. } => StoreError::Conflict {
            code: "conflict",
            message: "an agent with this name already exists in the tenant".into(),
        },
        other => other,
    })?;
    sqlx::query(
        "INSERT INTO api_keys (id, tenant_id, agent_id, key_prefix, key_hash) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(Uuid::now_v7())
    .bind(tenant_id)
    .bind(agent_id)
    .bind(&key.display_prefix)
    .bind(&key.hash)
    .execute(&mut *conn)
    .await?;
    agent_from_row(&row)
}

impl Store {
    /// Operator action: create a tenant with an initial admin agent.
    pub async fn create_tenant(
        &self,
        name: &str,
        admin_name: &str,
        key: &ApiKey,
        request_id: Option<String>,
    ) -> Result<(Uuid, Agent)> {
        let mut tx = self.pool.begin().await?;
        let tenant_id = Uuid::now_v7();
        sqlx::query("INSERT INTO tenants (id, name) VALUES ($1, $2)")
            .bind(tenant_id)
            .bind(name)
            .execute(&mut *tx)
            .await
            .map_err(|e| match StoreError::from(e) {
                StoreError::Conflict { .. } => StoreError::Conflict {
                    code: "conflict",
                    message: "a tenant with this name already exists".into(),
                },
                other => other,
            })?;
        let agent = insert_agent_and_key(
            &mut tx,
            tenant_id,
            None,
            &NewAgent {
                name: admin_name.to_string(),
                role: Role::Admin,
                rate_limit_per_minute: None,
                query_timeout_ms: None,
            },
            key,
        )
        .await?;
        audit::write(
            &mut tx,
            &AuditEvent {
                tenant_id: Some(tenant_id),
                agent_id: None,
                action: "tenant.create",
                resource_type: Some("tenant"),
                resource_id: Some(tenant_id),
                outcome: "success",
                request_id,
                details: json!({ "admin_agent_id": agent.id, "key_prefix": key.display_prefix }),
            },
        )
        .await?;
        tx.commit().await?;
        Ok((tenant_id, agent))
    }

    /// Tenant-admin action: create an agent identity in the caller's tenant.
    pub async fn create_agent(&self, ctx: &Ctx, a: &NewAgent, key: &ApiKey) -> Result<Agent> {
        let p = &ctx.principal;
        if !p.role.is_admin() {
            return Err(StoreError::Forbidden(
                "creating agents requires the admin role".into(),
            ));
        }
        let mut tx = self.begin_scoped(p).await?;
        // A governance mutation: re-check the caller under the admin lock.
        lock_admins(&mut tx, p).await?;
        let agent = insert_agent_and_key(&mut tx, p.tenant_id, Some(p.agent_id), a, key).await?;
        audit::write(
            &mut tx,
            &AuditEvent::success(ctx, "agent.create", Some(agent.id))
                .resource("agent")
                .with_details(json!({ "role": a.role.as_str(), "key_prefix": key.display_prefix })),
        )
        .await?;
        tx.commit().await?;
        Ok(agent)
    }

    pub async fn get_agent(&self, p: &Principal) -> Result<Agent> {
        let row = sqlx::query(sql!(
            "SELECT {AGENT_COLS} FROM agents WHERE id = $1 AND tenant_id = $2"
        ))
        .bind(p.agent_id)
        .bind(p.tenant_id)
        .fetch_optional(&self.pool)
        .await?
        .ok_or(StoreError::NotFound)?;
        agent_from_row(&row)
    }

    /// Resolve an API key hash to an active principal. Revoked keys and disabled agents
    /// resolve to `None`.
    pub async fn principal_for_key_hash(&self, hash: &[u8]) -> Result<Option<Principal>> {
        let row = sqlx::query(
            "SELECT a.id, a.tenant_id, a.name, a.role, a.rate_limit_per_minute, \
                    a.query_timeout_ms \
             FROM api_keys k JOIN agents a ON a.id = k.agent_id AND a.tenant_id = k.tenant_id \
             WHERE k.key_hash = $1 AND k.revoked_at IS NULL AND NOT a.disabled",
        )
        .bind(hash)
        .fetch_optional(&self.pool)
        .await?;
        let Some(row) = row else { return Ok(None) };
        let role: String = row.try_get("role")?;
        let rl: i32 = row.try_get("rate_limit_per_minute")?;
        let qt: i32 = row.try_get("query_timeout_ms")?;
        Ok(Some(Principal {
            tenant_id: row.try_get("tenant_id")?,
            agent_id: row.try_get("id")?,
            agent_name: row.try_get("name")?,
            role: role
                .parse()
                .map_err(|e: String| StoreError::Database(sqlx::Error::Decode(e.into())))?,
            rate_limit_per_minute: u32::try_from(rl).unwrap_or(1),
            query_timeout_ms: u32::try_from(qt).unwrap_or(10),
        }))
    }
}

const KEY_COLS: &str = "id, agent_id, key_prefix, created_at, revoked_at";
const IDENTITY_COLS: &str = "id, agent_id, issuer, subject, created_at, revoked_at";

fn identity_from_row(row: &PgRow) -> Result<AgentIdentity> {
    Ok(AgentIdentity {
        id: row.try_get("id")?,
        agent_id: row.try_get("agent_id")?,
        issuer: row.try_get("issuer")?,
        subject: row.try_get("subject")?,
        created_at: row.try_get("created_at")?,
        revoked_at: row.try_get("revoked_at")?,
    })
}

/// An OIDC identity that resolved to an agent, before the agent's state is checked.
#[derive(Debug, Clone)]
pub struct IdentityMatch {
    pub identity_id: Uuid,
    /// `None` when the bound agent is disabled.
    pub principal: Option<Principal>,
    pub tenant_id: Uuid,
    pub agent_id: Uuid,
}

impl Store {
    /// Resolve an OIDC `(issuer, subject)` through its active binding. Authentication
    /// only (no tenant is known yet); the tenant comes from the bound agent.
    pub async fn principal_for_identity(
        &self,
        issuer: &str,
        subject: &str,
    ) -> Result<Option<IdentityMatch>> {
        let row = sqlx::query(
            "SELECT i.id AS identity_id, a.id, a.tenant_id, a.name, a.role, \
                    a.rate_limit_per_minute, a.query_timeout_ms, a.disabled \
             FROM agent_identities i \
             JOIN agents a ON a.id = i.agent_id AND a.tenant_id = i.tenant_id \
             WHERE i.issuer = $1 AND i.subject = $2 AND i.revoked_at IS NULL",
        )
        .bind(issuer)
        .bind(subject)
        .fetch_optional(&self.pool)
        .await?;
        let Some(row) = row else { return Ok(None) };
        let disabled: bool = row.try_get("disabled")?;
        let role: String = row.try_get("role")?;
        let rl: i32 = row.try_get("rate_limit_per_minute")?;
        let qt: i32 = row.try_get("query_timeout_ms")?;
        let tenant_id: Uuid = row.try_get("tenant_id")?;
        let agent_id: Uuid = row.try_get("id")?;
        let principal = (!disabled)
            .then(|| -> Result<Principal> {
                Ok(Principal {
                    tenant_id,
                    agent_id,
                    agent_name: row.try_get("name")?,
                    role: role
                        .parse()
                        .map_err(|e: String| StoreError::Database(sqlx::Error::Decode(e.into())))?,
                    rate_limit_per_minute: u32::try_from(rl).unwrap_or(1),
                    query_timeout_ms: u32::try_from(qt).unwrap_or(10),
                })
            })
            .transpose()?;
        Ok(Some(IdentityMatch {
            identity_id: row.try_get("identity_id")?,
            principal,
            tenant_id,
            agent_id,
        }))
    }

    /// Bind an OIDC identity to an agent of the caller's tenant (admin). The caller
    /// checks that the issuer is trusted. `409 identity_taken` if the identity is
    /// already bound (in any tenant: the message does not say which).
    pub async fn create_agent_identity(
        &self,
        ctx: &Ctx,
        agent_id: Uuid,
        issuer: &str,
        subject: &str,
    ) -> Result<AgentIdentity> {
        let p = &ctx.principal;
        require_admin(p, "binding identities")?;
        let mut tx = self.begin_scoped(p).await?;
        lock_admins(&mut tx, p).await?;
        lock_agent(&mut tx, p, agent_id).await?;
        let row = sqlx::query(sql!(
            "INSERT INTO agent_identities (id, tenant_id, agent_id, issuer, subject, created_by) \
             VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT DO NOTHING RETURNING {IDENTITY_COLS}"
        ))
        .bind(Uuid::now_v7())
        .bind(p.tenant_id)
        .bind(agent_id)
        .bind(issuer)
        .bind(subject)
        .bind(p.agent_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| StoreError::Conflict {
            code: "identity_taken",
            message: "this issuer and subject are already bound to an agent".into(),
        })?;
        let identity = identity_from_row(&row)?;
        audit::write(
            &mut tx,
            &AuditEvent::success(ctx, "agent.identity.create", Some(agent_id))
                .resource("agent")
                .with_details(json!({ "identity_id": identity.id, "issuer": identity.issuer })),
        )
        .await?;
        tx.commit().await?;
        Ok(identity)
    }

    /// An agent's identity bindings, active and revoked (admin).
    pub async fn list_agent_identities(
        &self,
        ctx: &Ctx,
        agent_id: Uuid,
    ) -> Result<Vec<AgentIdentity>> {
        let p = &ctx.principal;
        require_admin(p, "listing identities")?;
        let mut tx = self.begin_scoped(p).await?;
        lock_agent(&mut tx, p, agent_id).await?;
        let rows = sqlx::query(sql!(
            "SELECT {IDENTITY_COLS} FROM agent_identities \
             WHERE tenant_id = $1 AND agent_id = $2 ORDER BY created_at, id"
        ))
        .bind(p.tenant_id)
        .bind(agent_id)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        rows.iter().map(identity_from_row).collect()
    }

    /// Revoke a binding (admin, idempotent). Tokens for it stop working at once.
    pub async fn revoke_agent_identity(
        &self,
        ctx: &Ctx,
        agent_id: Uuid,
        identity_id: Uuid,
    ) -> Result<AgentIdentity> {
        let p = &ctx.principal;
        require_admin(p, "revoking identities")?;
        let mut tx = self.begin_scoped(p).await?;
        lock_admins(&mut tx, p).await?;
        lock_agent(&mut tx, p, agent_id).await?;
        let row = sqlx::query(sql!(
            "UPDATE agent_identities SET revoked_at = COALESCE(revoked_at, clock_timestamp()) \
             WHERE id = $1 AND agent_id = $2 AND tenant_id = $3 RETURNING {IDENTITY_COLS}"
        ))
        .bind(identity_id)
        .bind(agent_id)
        .bind(p.tenant_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(StoreError::NotFound)?;
        let identity = identity_from_row(&row)?;
        audit::write(
            &mut tx,
            &AuditEvent::success(ctx, "agent.identity.revoke", Some(agent_id))
                .resource("agent")
                .with_details(json!({ "identity_id": identity.id, "issuer": identity.issuer })),
        )
        .await?;
        tx.commit().await?;
        Ok(identity)
    }
}

fn key_from_row(row: &PgRow) -> Result<ApiKeyInfo> {
    Ok(ApiKeyInfo {
        id: row.try_get("id")?,
        agent_id: row.try_get("agent_id")?,
        key_prefix: row.try_get("key_prefix")?,
        created_at: row.try_get("created_at")?,
        revoked_at: row.try_get("revoked_at")?,
    })
}

fn require_admin(p: &Principal, what: &str) -> Result<()> {
    if p.role.is_admin() {
        Ok(())
    } else {
        Err(StoreError::Forbidden(format!(
            "{what} requires the admin role"
        )))
    }
}

/// Lock and load an agent of the caller's tenant (404 for other tenants).
async fn lock_agent(conn: &mut sqlx::PgConnection, p: &Principal, id: Uuid) -> Result<Agent> {
    let row = sqlx::query(sql!(
        "SELECT {AGENT_COLS} FROM agents WHERE id = $1 AND tenant_id = $2 FOR UPDATE"
    ))
    .bind(id)
    .bind(p.tenant_id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or(StoreError::NotFound)?;
    agent_from_row(&row)
}

/// Lock the tenant's enabled admins, in id order so that concurrent governance
/// transactions serialize without deadlocks, and check that the caller is still one of
/// them. A request authenticated just before its agent was disabled or demoted thus
/// cannot complete a governance change afterwards. Every governance mutation (agent
/// create/update, key rotate/revoke, identity bind/revoke) calls this first, before
/// locking any target agent.
async fn lock_admins(conn: &mut sqlx::PgConnection, p: &Principal) -> Result<()> {
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM agents WHERE tenant_id = $1 AND role = $2 AND NOT disabled          ORDER BY id FOR UPDATE",
    )
    .bind(p.tenant_id)
    .bind(Role::Admin.as_str())
    .fetch_all(&mut *conn)
    .await?;
    if !ids.contains(&p.agent_id) {
        return Err(StoreError::Forbidden(
            "the calling agent is no longer an enabled admin".into(),
        ));
    }
    Ok(())
}

/// Enabled admins other than `except` that can still authenticate (hold an active
/// key). Run after `lock_admins`, as a separate statement, so it sees the state
/// committed by any governance transaction it waited for.
async fn other_usable_admins(
    conn: &mut sqlx::PgConnection,
    p: &Principal,
    except: Uuid,
) -> Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM agents a WHERE a.tenant_id = $1 AND a.role = $2          AND NOT a.disabled AND a.id <> $3 AND EXISTS (SELECT 1 FROM api_keys k          WHERE k.agent_id = a.id AND k.tenant_id = a.tenant_id AND k.revoked_at IS NULL)",
    )
    .bind(p.tenant_id)
    .bind(Role::Admin.as_str())
    .bind(except)
    .fetch_one(&mut *conn)
    .await?)
}

fn last_admin() -> StoreError {
    StoreError::Conflict {
        code: "last_admin",
        message: "this would leave the tenant without an enabled admin that can                   authenticate; promote or re-key another admin first"
            .into(),
    }
}

impl Store {
    /// Admin: list the tenant's agents ordered by id (cursor pagination).
    pub async fn list_agents(
        &self,
        ctx: &Ctx,
        limit: u32,
        after: Option<Uuid>,
    ) -> Result<(Vec<Agent>, Option<Uuid>)> {
        let p = &ctx.principal;
        require_admin(p, "listing agents")?;
        let limit = limit.clamp(1, 100);
        let mut tx = self.begin_scoped(p).await?;
        let rows = sqlx::query(sql!(
            "SELECT {AGENT_COLS} FROM agents WHERE tenant_id = $1 \
             AND ($2::uuid IS NULL OR id > $2) ORDER BY id LIMIT $3"
        ))
        .bind(p.tenant_id)
        .bind(after)
        .bind(i64::from(limit) + 1)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        let mut agents = rows
            .iter()
            .map(agent_from_row)
            .collect::<Result<Vec<_>>>()?;
        let next = if agents.len() > limit as usize {
            agents.truncate(limit as usize);
            agents.last().map(|a| a.id)
        } else {
            None
        };
        Ok((agents, next))
    }

    /// An agent of the caller's tenant. Non-admins may only read themselves; any other
    /// id is reported as not found (no existence leak).
    pub async fn get_agent_by_id(&self, ctx: &Ctx, id: Uuid) -> Result<Agent> {
        let p = &ctx.principal;
        if !p.role.is_admin() && id != p.agent_id {
            return Err(StoreError::NotFound);
        }
        let mut tx = self.begin_scoped(p).await?;
        let row = sqlx::query(sql!(
            "SELECT {AGENT_COLS} FROM agents WHERE id = $1 AND tenant_id = $2"
        ))
        .bind(id)
        .bind(p.tenant_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(StoreError::NotFound)?;
        tx.commit().await?;
        agent_from_row(&row)
    }

    /// Admin: change role, limits or enabled state. An admin cannot disable or demote
    /// itself, and no change may leave the tenant without an enabled admin holding an
    /// active key (also under concurrent changes: admins are locked first).
    pub async fn update_agent(
        &self,
        ctx: &Ctx,
        id: Uuid,
        patch: &UpdateAgentRequest,
    ) -> Result<Agent> {
        let p = &ctx.principal;
        require_admin(p, "updating agents")?;
        let mut tx = self.begin_scoped(p).await?;
        lock_admins(&mut tx, p).await?;
        let cur = lock_agent(&mut tx, p, id).await?;
        if id == p.agent_id
            && (patch.disabled == Some(true) || patch.role.is_some_and(|r| r != Role::Admin))
        {
            return Err(StoreError::Conflict {
                code: "self_lockout",
                message: "an admin cannot disable or demote itself; use another admin".into(),
            });
        }
        let role = patch.role.unwrap_or(cur.role);
        let rate = patch
            .rate_limit_per_minute
            .unwrap_or(cur.rate_limit_per_minute);
        let timeout = patch.query_timeout_ms.unwrap_or(cur.query_timeout_ms);
        let disabled = patch.disabled.unwrap_or(cur.disabled);
        let was_admin = cur.role == Role::Admin && !cur.disabled;
        let stays_admin = role == Role::Admin && !disabled;
        if was_admin && !stays_admin && other_usable_admins(&mut tx, p, id).await? == 0 {
            return Err(last_admin());
        }
        let row = sqlx::query(sql!(
            "UPDATE agents SET role = $3, rate_limit_per_minute = $4, query_timeout_ms = $5, \
             disabled = $6 WHERE id = $1 AND tenant_id = $2 RETURNING {AGENT_COLS}"
        ))
        .bind(id)
        .bind(p.tenant_id)
        .bind(role.as_str())
        .bind(to_i32(rate))
        .bind(to_i32(timeout))
        .bind(disabled)
        .fetch_one(&mut *tx)
        .await?;
        let updated = agent_from_row(&row)?;
        let action = match (cur.disabled, updated.disabled) {
            (false, true) => "agent.disable",
            (true, false) => "agent.enable",
            _ => "agent.update",
        };
        audit::write(
            &mut tx,
            &AuditEvent::success(ctx, action, Some(id))
                .resource("agent")
                .with_details(json!({
                    "role": { "from": cur.role.as_str(), "to": updated.role.as_str() },
                    "rate_limit_per_minute": { "from": cur.rate_limit_per_minute, "to": updated.rate_limit_per_minute },
                    "query_timeout_ms": { "from": cur.query_timeout_ms, "to": updated.query_timeout_ms },
                    "disabled": { "from": cur.disabled, "to": updated.disabled },
                })),
        )
        .await?;
        tx.commit().await?;
        Ok(updated)
    }

    /// Admin: key metadata of an agent (never the key material or its hash).
    pub async fn list_api_keys(&self, ctx: &Ctx, agent_id: Uuid) -> Result<Vec<ApiKeyInfo>> {
        let p = &ctx.principal;
        require_admin(p, "listing API keys")?;
        let mut tx = self.begin_scoped(p).await?;
        let exists: Option<Uuid> =
            sqlx::query_scalar("SELECT id FROM agents WHERE id = $1 AND tenant_id = $2")
                .bind(agent_id)
                .bind(p.tenant_id)
                .fetch_optional(&mut *tx)
                .await?;
        if exists.is_none() {
            return Err(StoreError::NotFound);
        }
        let rows = sqlx::query(sql!(
            "SELECT {KEY_COLS} FROM api_keys WHERE agent_id = $1 AND tenant_id = $2 \
             ORDER BY created_at, id"
        ))
        .bind(agent_id)
        .bind(p.tenant_id)
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        rows.iter().map(key_from_row).collect()
    }

    /// Admin: issue a new key for an agent, optionally revoking all its other active
    /// keys in the same transaction. Returns the new key's metadata and the number of
    /// keys revoked. The plaintext is in `key` and is returned to the caller once.
    pub async fn rotate_api_key(
        &self,
        ctx: &Ctx,
        agent_id: Uuid,
        key: &ApiKey,
        revoke_existing: bool,
    ) -> Result<(ApiKeyInfo, u32)> {
        let p = &ctx.principal;
        require_admin(p, "rotating API keys")?;
        let mut tx = self.begin_scoped(p).await?;
        lock_admins(&mut tx, p).await?;
        // Row lock on the agent serializes concurrent rotations of the same agent.
        lock_agent(&mut tx, p, agent_id).await?;
        let mut revoked = 0u32;
        if revoke_existing {
            revoked = sqlx::query(
                "UPDATE api_keys SET revoked_at = clock_timestamp() \
                 WHERE agent_id = $1 AND tenant_id = $2 AND revoked_at IS NULL",
            )
            .bind(agent_id)
            .bind(p.tenant_id)
            .execute(&mut *tx)
            .await?
            .rows_affected() as u32;
        } else {
            let active: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM api_keys WHERE agent_id = $1 AND tenant_id = $2 \
                 AND revoked_at IS NULL",
            )
            .bind(agent_id)
            .bind(p.tenant_id)
            .fetch_one(&mut *tx)
            .await?;
            if active >= MAX_ACTIVE_KEYS_PER_AGENT {
                return Err(StoreError::Conflict {
                    code: "too_many_keys",
                    message: format!(
                        "an agent may have at most {MAX_ACTIVE_KEYS_PER_AGENT} active keys; \
                         revoke one first"
                    ),
                });
            }
        }
        let row = sqlx::query(sql!(
            "INSERT INTO api_keys (id, tenant_id, agent_id, key_prefix, key_hash) \
             VALUES ($1, $2, $3, $4, $5) RETURNING {KEY_COLS}"
        ))
        .bind(Uuid::now_v7())
        .bind(p.tenant_id)
        .bind(agent_id)
        .bind(&key.display_prefix)
        .bind(&key.hash)
        .fetch_one(&mut *tx)
        .await?;
        let info = key_from_row(&row)?;
        audit::write(
            &mut tx,
            &AuditEvent::success(ctx, "agent.key.rotate", Some(agent_id))
                .resource("agent")
                .with_details(json!({
                    "key_id": info.id,
                    "key_prefix": info.key_prefix,
                    "revoked_keys": revoked,
                })),
        )
        .await?;
        tx.commit().await?;
        Ok((info, revoked))
    }

    /// Admin: revoke one key. Idempotent: revoking a revoked key returns it unchanged.
    /// Takes effect on the next request on every replica.
    pub async fn revoke_api_key(
        &self,
        ctx: &Ctx,
        agent_id: Uuid,
        key_id: Uuid,
    ) -> Result<ApiKeyInfo> {
        let p = &ctx.principal;
        require_admin(p, "revoking API keys")?;
        let mut tx = self.begin_scoped(p).await?;
        lock_admins(&mut tx, p).await?;
        let target = lock_agent(&mut tx, p, agent_id).await?;
        if agent_id == p.agent_id {
            let others: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM api_keys WHERE agent_id = $1 AND tenant_id = $2 \
                 AND revoked_at IS NULL AND id <> $3",
            )
            .bind(agent_id)
            .bind(p.tenant_id)
            .bind(key_id)
            .fetch_one(&mut *tx)
            .await?;
            if others == 0 {
                return Err(StoreError::Conflict {
                    code: "self_lockout",
                    message: "this is your last active key; rotate instead of revoking".into(),
                });
            }
        }
        if target.role == Role::Admin && !target.disabled {
            let remaining: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM api_keys WHERE agent_id = $1 AND tenant_id = $2                  AND revoked_at IS NULL AND id <> $3",
            )
            .bind(agent_id)
            .bind(p.tenant_id)
            .bind(key_id)
            .fetch_one(&mut *tx)
            .await?;
            if remaining == 0 && other_usable_admins(&mut tx, p, agent_id).await? == 0 {
                return Err(last_admin());
            }
        }
        let row = sqlx::query(sql!(
            "UPDATE api_keys SET revoked_at = COALESCE(revoked_at, clock_timestamp()) \
             WHERE id = $1 AND agent_id = $2 AND tenant_id = $3 RETURNING {KEY_COLS}"
        ))
        .bind(key_id)
        .bind(agent_id)
        .bind(p.tenant_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(StoreError::NotFound)?;
        let info = key_from_row(&row)?;
        audit::write(
            &mut tx,
            &AuditEvent::success(ctx, "agent.key.revoke", Some(agent_id))
                .resource("agent")
                .with_details(json!({ "key_id": info.id, "key_prefix": info.key_prefix })),
        )
        .await?;
        tx.commit().await?;
        Ok(info)
    }
}
