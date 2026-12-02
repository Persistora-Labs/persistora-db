use crate::audit::{self, AuditEvent};
use crate::{Ctx, Result, Store, StoreError};
use chrono::{DateTime, Utc};
use cognivex_auth::ApiKey;
use cognivex_core::{Agent, Principal, Role};
use serde_json::json;
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;

const DEFAULT_RATE_LIMIT: u32 = 600;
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
