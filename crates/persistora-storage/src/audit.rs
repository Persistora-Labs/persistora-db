use crate::{Ctx, Result, Store};
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

/// An audit record. `details` must never contain memory content, embeddings or secrets;
/// identifiers, counts and outcome codes only.
#[derive(Debug, Clone)]
pub struct AuditEvent {
    pub tenant_id: Option<Uuid>,
    pub agent_id: Option<Uuid>,
    pub action: &'static str,
    pub resource_type: Option<&'static str>,
    pub resource_id: Option<Uuid>,
    pub outcome: &'static str,
    pub request_id: Option<String>,
    pub details: Value,
}

impl AuditEvent {
    pub fn success(ctx: &Ctx, action: &'static str, resource_id: Option<Uuid>) -> Self {
        Self {
            tenant_id: Some(ctx.principal.tenant_id),
            agent_id: Some(ctx.principal.agent_id),
            action,
            resource_type: Some("memory"),
            resource_id,
            outcome: "success",
            request_id: ctx.request_id.clone(),
            details: Value::Object(Default::default()),
        }
    }

    pub fn with_details(mut self, details: Value) -> Self {
        self.details = details;
        self
    }

    pub fn resource(mut self, kind: &'static str) -> Self {
        self.resource_type = Some(kind);
        self
    }
}

pub(crate) async fn write(conn: &mut PgConnection, e: &AuditEvent) -> Result<()> {
    sqlx::query(
        "INSERT INTO audit_events (tenant_id, agent_id, action, resource_type, resource_id, \
         outcome, request_id, details) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(e.tenant_id)
    .bind(e.agent_id)
    .bind(e.action)
    .bind(e.resource_type)
    .bind(e.resource_id)
    .bind(e.outcome)
    .bind(&e.request_id)
    .bind(&e.details)
    .execute(conn)
    .await?;
    Ok(())
}

/// Writes `events` with one multi-row statement (in order). No-op when empty.
pub(crate) async fn write_many(conn: &mut PgConnection, events: &[AuditEvent]) -> Result<()> {
    if events.is_empty() {
        return Ok(());
    }
    let mut qb = sqlx::QueryBuilder::<sqlx::Postgres>::new(
        "INSERT INTO audit_events (tenant_id, agent_id, action, resource_type, resource_id,          outcome, request_id, details) ",
    );
    qb.push_values(events, |mut b, e| {
        b.push_bind(e.tenant_id)
            .push_bind(e.agent_id)
            .push_bind(e.action)
            .push_bind(e.resource_type)
            .push_bind(e.resource_id)
            .push_bind(e.outcome)
            .push_bind(e.request_id.clone())
            .push_bind(e.details.clone());
    });
    qb.build().persistent(false).execute(conn).await?;
    Ok(())
}

impl Store {
    /// Write a standalone audit event (e.g. authentication/authorization denials, reads).
    pub async fn audit(&self, e: &AuditEvent) -> Result<()> {
        let mut conn = self.pool.acquire().await?;
        write(&mut conn, e).await
    }

    pub(crate) fn audit_reads(&self) -> bool {
        self.cfg.audit_reads
    }
}
