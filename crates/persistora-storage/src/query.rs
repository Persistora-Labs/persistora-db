//! Execution of checked SQL-interface plans (`POST /v1/query`).
//!
//! The SQL sent to PostgreSQL is assembled here from compile-time constant fragments
//! only: the table's FROM clause and authorization predicates below, and each
//! allowlisted column's expression from `persistora_core::query::schema`. Every value is
//! a bound parameter. Authorization is the same as the REST endpoints':
//!
//! | Table | Rows the caller sees |
//! |---|---|
//! | `memories` | live and readable (admin: tenant; others: own + tenant-visible) |
//! | `memory_versions` | `Principal::can_read_version`: admin/owner all; peers only versions tenant-visible when recorded, of memories tenant-visible now |
//! | `memory_relationships` | both endpoints live and readable |
//! | `memory_segments` | parent live and readable; current segments only |
//! | `agents` | admin: the tenant's agents; others: themselves |
//! | `audit_events` | admin: the tenant's events; others: their own |
//!
//! One `REPEATABLE READ` snapshot, one bound `now()`, the agent's statement timeout and
//! custom plans. Aggregates first check, in the same snapshot, that at most
//! [`MAX_AGGREGATE_ROWS`] rows match.

use crate::audit::{self, AuditEvent};
use crate::insights::push_live_readable;
use crate::{Ctx, Result, Store, StoreError, with_retry};
use chrono::{DateTime, Utc};
use persistora_core::Principal;
use persistora_core::query::{
    Aggregate, ColType, Filter, MAX_AGGREGATE_ROWS, OrderKey, Output, OutputColumn, Plan, Table,
    Value,
};
use serde_json::json;
use sqlx::postgres::PgRow;
use sqlx::{Postgres, QueryBuilder, Row};

/// Rows of one query, as JSON values in column order.
#[derive(Debug, Clone)]
pub struct QueryOutcome {
    pub rows: Vec<Vec<serde_json::Value>>,
    /// More rows match after this page.
    pub has_more: bool,
    /// The snapshot's reference time (what `NOW()` meant).
    pub snapshot_time: DateTime<Utc>,
}

impl Store {
    pub async fn run_query(&self, ctx: &Ctx, plan: &Plan) -> Result<QueryOutcome> {
        with_retry(|| self.run_query_once(ctx, plan)).await
    }

    async fn run_query_once(&self, ctx: &Ctx, plan: &Plan) -> Result<QueryOutcome> {
        let p = &ctx.principal;
        let (mut tx, now) = self.begin_read(p, true).await?;

        if plan.aggregate {
            let mut qb = QueryBuilder::<Postgres>::new("SELECT count(*) FROM (SELECT 1 ");
            push_from_where(&mut qb, plan, p, now);
            qb.push(" LIMIT ")
                .push_bind(i64::from(MAX_AGGREGATE_ROWS) + 1)
                .push(") s");
            let n: i64 = qb.build_query_scalar().fetch_one(&mut *tx).await?;
            if n > i64::from(MAX_AGGREGATE_ROWS) {
                return Err(StoreError::BadRequest {
                    code: "query_too_broad",
                    message: format!(
                        "aggregates run over at most {MAX_AGGREGATE_ROWS} matching rows; narrow the WHERE clause"
                    ),
                });
            }
        }

        let mut qb = QueryBuilder::<Postgres>::new("SELECT ");
        for (i, c) in plan.columns.iter().enumerate() {
            if i > 0 {
                qb.push(", ");
            }
            qb.push(projection(c)).push(format!(" AS c{i}"));
        }
        qb.push(" ");
        push_from_where(&mut qb, plan, p, now);
        if !plan.group_by.is_empty() {
            qb.push(" GROUP BY ");
            for (i, c) in plan.group_by.iter().enumerate() {
                if i > 0 {
                    qb.push(", ");
                }
                qb.push(c.sql);
            }
        }
        if !plan.order_by.is_empty() {
            qb.push(" ORDER BY ");
            for (i, (key, desc)) in plan.order_by.iter().enumerate() {
                if i > 0 {
                    qb.push(", ");
                }
                match key {
                    OrderKey::Output(k) => qb.push(format!("c{k}")),
                    OrderKey::Column(c) => qb.push(c.sql),
                };
                qb.push(if *desc { " DESC" } else { " ASC" });
            }
        }
        qb.push(" LIMIT ")
            .push_bind(i64::from(plan.limit) + 1)
            .push(" OFFSET ")
            .push_bind(i64::from(plan.offset));
        let rows = qb.build().fetch_all(&mut *tx).await?;
        let has_more = rows.len() > plan.limit as usize;
        let rows = rows
            .iter()
            .take(plan.limit as usize)
            .map(|r| decode_row(r, &plan.columns))
            .collect::<Result<Vec<_>>>()?;

        if self.audit_reads() {
            audit::write(
                &mut tx,
                &AuditEvent::success(ctx, "query.execute", None)
                    .resource("query")
                    .with_details(json!({
                        "table": plan.table.name(),
                        "columns": plan.columns.len(),
                        "aggregate": plan.aggregate,
                        "count": rows.len(),
                    })),
            )
            .await?;
        }
        tx.commit().await?;
        Ok(QueryOutcome {
            rows,
            has_more,
            snapshot_time: now,
        })
    }
}

/// `FROM … WHERE <authorization> [AND (<user filter>)]` for the plan's table.
fn push_from_where(
    qb: &mut QueryBuilder<Postgres>,
    plan: &Plan,
    p: &Principal,
    now: DateTime<Utc>,
) {
    match plan.table {
        Table::Memories => {
            qb.push("FROM memories m WHERE m.tenant_id = ")
                .push_bind(p.tenant_id);
            push_live_readable(qb, "m", p, now);
        }
        Table::MemoryVersions => {
            // Same rule as `GET /v1/memories/{id}/versions` (Principal::can_read_version).
            qb.push(
                "FROM memory_versions v JOIN memories m \
                 ON m.tenant_id = v.tenant_id AND m.id = v.memory_id WHERE v.tenant_id = ",
            )
            .push_bind(p.tenant_id)
            .push(" AND (")
            .push_bind(p.role.is_admin())
            .push(" OR m.agent_id = ")
            .push_bind(p.agent_id)
            .push(" OR (m.visibility = 'tenant' AND v.visibility = 'tenant'))");
        }
        Table::MemoryRelationships => {
            qb.push(
                "FROM memory_relations r \
                 JOIN memories s ON s.tenant_id = r.tenant_id AND s.id = r.source_id \
                 JOIN memories t ON t.tenant_id = r.tenant_id AND t.id = r.target_id \
                 WHERE r.tenant_id = ",
            )
            .push_bind(p.tenant_id);
            push_live_readable(qb, "s", p, now);
            push_live_readable(qb, "t", p, now);
        }
        Table::MemorySegments => {
            qb.push(
                "FROM memory_segments g JOIN memories m \
                 ON m.tenant_id = g.tenant_id AND m.id = g.memory_id \
                 WHERE g.parent_content_sha256 = m.content_sha256 AND g.tenant_id = ",
            )
            .push_bind(p.tenant_id);
            push_live_readable(qb, "m", p, now);
        }
        Table::Agents => {
            qb.push("FROM agents a WHERE a.tenant_id = ")
                .push_bind(p.tenant_id)
                .push(" AND (")
                .push_bind(p.role.is_admin())
                .push(" OR a.id = ")
                .push_bind(p.agent_id)
                .push(")");
        }
        Table::AuditEvents => {
            qb.push("FROM audit_events e WHERE e.tenant_id = ")
                .push_bind(p.tenant_id)
                .push(" AND (")
                .push_bind(p.role.is_admin())
                .push(" OR e.agent_id = ")
                .push_bind(p.agent_id)
                .push(")");
        }
    }
    if let Some(f) = &plan.filter {
        qb.push(" AND (");
        push_filter(qb, f, now);
        qb.push(")");
    }
}

fn push_filter(qb: &mut QueryBuilder<Postgres>, f: &Filter, now: DateTime<Utc>) {
    match f {
        Filter::And(a, b) | Filter::Or(a, b) => {
            qb.push("(");
            push_filter(qb, a, now);
            qb.push(if matches!(f, Filter::And(..)) {
                ") AND ("
            } else {
                ") OR ("
            });
            push_filter(qb, b, now);
            qb.push(")");
        }
        Filter::Not(a) => {
            qb.push("NOT (");
            push_filter(qb, a, now);
            qb.push(")");
        }
        Filter::Cmp { col, op, value } => {
            qb.push(col.sql).push(op.sql());
            push_value(qb, value, now);
        }
        Filter::In {
            col,
            values,
            negated,
        } => {
            qb.push(col.sql)
                .push(if *negated { " NOT IN (" } else { " IN (" });
            for (i, v) in values.iter().enumerate() {
                if i > 0 {
                    qb.push(", ");
                }
                push_value(qb, v, now);
            }
            qb.push(")");
        }
        Filter::IsNull { col, negated } => {
            qb.push(col.sql)
                .push(if *negated { " IS NOT NULL" } else { " IS NULL" });
        }
        Filter::Like {
            col,
            pattern,
            negated,
            case_insensitive,
        } => {
            qb.push(col.sql).push(match (negated, case_insensitive) {
                (false, false) => " LIKE ",
                (false, true) => " ILIKE ",
                (true, false) => " NOT LIKE ",
                (true, true) => " NOT ILIKE ",
            });
            qb.push_bind(pattern.clone());
        }
        Filter::Between {
            col,
            lo,
            hi,
            negated,
        } => {
            qb.push(col.sql).push(if *negated {
                " NOT BETWEEN "
            } else {
                " BETWEEN "
            });
            push_value(qb, lo, now);
            qb.push(" AND ");
            push_value(qb, hi, now);
        }
    }
}

fn push_value(qb: &mut QueryBuilder<Postgres>, v: &Value, now: DateTime<Utc>) {
    match v {
        Value::Uuid(u) => qb.push_bind(*u),
        Value::Text(s) => qb.push_bind(s.clone()),
        Value::Integer(i) => qb.push_bind(*i),
        Value::Float(f) => qb.push_bind(*f),
        Value::Boolean(b) => qb.push_bind(*b),
        Value::Timestamp(t) => qb.push_bind(*t),
        Value::Now => qb.push_bind(now),
    };
}

/// The SELECT expression of one result column, cast to the type it is decoded as:
/// integers as `int8`; floats through `text` so a `real` reads back as written
/// (0.9, not 0.8999999761581421).
fn projection(c: &OutputColumn) -> String {
    match c.expr {
        Output::Column(col) => match col.ty {
            ColType::Integer => format!("({})::int8", col.sql),
            ColType::Float => format!("({})::text::float8", col.sql),
            _ => col.sql.to_string(),
        },
        Output::Aggregate { func, col } => {
            let sql = col.map_or("", |c| c.sql);
            match func {
                Aggregate::CountAll => "count(*)".to_string(),
                Aggregate::Count => format!("count({sql})"),
                Aggregate::Avg => format!("avg({sql})::float8"),
                Aggregate::Sum | Aggregate::Min | Aggregate::Max => {
                    let f = match func {
                        Aggregate::Sum => "sum",
                        Aggregate::Min => "min",
                        _ => "max",
                    };
                    match c.ty {
                        ColType::Integer => format!("{f}({sql})::int8"),
                        ColType::Float => format!("{f}({sql})::text::float8"),
                        _ => format!("{f}({sql})"),
                    }
                }
            }
        }
    }
}

fn decode_row(r: &PgRow, cols: &[OutputColumn]) -> Result<Vec<serde_json::Value>> {
    cols.iter()
        .enumerate()
        .map(|(i, c)| {
            Ok(match c.ty {
                ColType::Uuid => json!(r.try_get::<Option<uuid::Uuid>, _>(i)?),
                ColType::Text => json!(r.try_get::<Option<String>, _>(i)?),
                ColType::Integer => json!(r.try_get::<Option<i64>, _>(i)?),
                ColType::Float => json!(r.try_get::<Option<f64>, _>(i)?),
                ColType::Boolean => json!(r.try_get::<Option<bool>, _>(i)?),
                ColType::Timestamp => json!(r.try_get::<Option<DateTime<Utc>>, _>(i)?),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use persistora_core::query::compile;
    use persistora_core::{Principal, Role};
    use sqlx::Execute;
    use uuid::Uuid;

    fn principal(role: Role) -> Principal {
        Principal {
            tenant_id: Uuid::nil(),
            agent_id: Uuid::nil(),
            agent_name: "t".into(),
            role,
            query_timeout_ms: 1000,
            rate_limit_per_minute: 60,
        }
    }

    /// The rendered SQL for a query, with `$n` placeholders.
    fn render(sql: &str, params: &[serde_json::Value]) -> String {
        let plan = compile(sql, params).expect("compile");
        let mut qb = QueryBuilder::<Postgres>::new("SELECT ");
        for (i, c) in plan.columns.iter().enumerate() {
            if i > 0 {
                qb.push(", ");
            }
            qb.push(projection(c)).push(format!(" AS c{i}"));
        }
        qb.push(" ");
        push_from_where(&mut qb, &plan, &principal(Role::Reader), Utc::now());
        qb.build().sql().as_str().to_string()
    }

    #[test]
    fn user_text_never_reaches_the_sql() {
        let evil = "x'); DROP TABLE memories; --";
        let sql = render(
            &format!(
                "SELECT content FROM memories WHERE content = '{}' OR entity = $1",
                evil.replace('\'', "''")
            ),
            &[json!(evil)],
        );
        assert!(!sql.contains("DROP"), "{sql}");
        assert!(sql.contains("m.content = $"), "{sql}");
        assert!(sql.contains("m.fact_entity = $"), "{sql}");
    }

    #[test]
    fn every_table_carries_its_authorization_predicates() {
        for (t, needles) in [
            (
                "memories",
                &[
                    "m.tenant_id = $",
                    "m.deleted_at IS NULL",
                    "m.visibility = 'tenant'",
                ][..],
            ),
            (
                "memory_versions",
                &[
                    "v.tenant_id = $",
                    "v.visibility = 'tenant'",
                    "m.visibility = 'tenant'",
                ][..],
            ),
            (
                "memory_relationships",
                &[
                    "r.tenant_id = $",
                    "s.deleted_at IS NULL",
                    "t.deleted_at IS NULL",
                ][..],
            ),
            (
                "memory_segments",
                &[
                    "g.tenant_id = $",
                    "g.parent_content_sha256 = m.content_sha256",
                    "m.deleted_at IS NULL",
                ][..],
            ),
            ("agents", &["a.tenant_id = $", "OR a.id = $"][..]),
            (
                "audit_events",
                &["e.tenant_id = $", "OR e.agent_id = $"][..],
            ),
        ] {
            let sql = render(
                &format!(
                    "SELECT * FROM {t} WHERE {} IS NOT NULL",
                    Table::from_name(t).unwrap().key()[0]
                ),
                &[],
            );
            for n in needles {
                assert!(sql.contains(n), "{t}: missing {n}: {sql}");
            }
            // The user's filter is parenthesized after the authorization predicates.
            assert!(sql.ends_with(" IS NOT NULL)"), "{sql}");
        }
    }

    #[test]
    fn projections_are_typed() {
        let sql = render(
            "SELECT confidence, version, count(*), avg(importance), max(confidence) FROM memories GROUP BY confidence, version",
            &[],
        );
        assert!(sql.contains("(m.confidence)::text::float8 AS c0"), "{sql}");
        assert!(sql.contains("(m.version)::int8 AS c1"), "{sql}");
        assert!(sql.contains("count(*) AS c2"), "{sql}");
        assert!(sql.contains("avg(m.importance)::float8 AS c3"), "{sql}");
        assert!(
            sql.contains("max(m.confidence)::text::float8 AS c4"),
            "{sql}"
        );
    }
}
