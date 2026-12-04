//! The Persistora SQL read interface (`POST /v1/query`): a documented subset of `SELECT`
//! over virtual, allowlisted tables (see [`schema`]).
//!
//! User SQL is **never** sent to PostgreSQL. It is tokenized and parsed here into a
//! small AST, then checked against the allowlist and typed into a [`Plan`]: tables and
//! columns become compile-time constant SQL fragments, and every value becomes a typed
//! bound parameter. The storage layer renders the plan and adds the table's
//! authorization predicates (tenant, visibility, liveness, historical visibility). There
//! is no syntax for joins, subqueries, functions (other than the five aggregates and
//! `NOW()`), casts, operators on columns, DDL, DML or session commands.
//!
//! Limits (all checked before any database work): query length, token count, nesting
//! depth, number of conditions, IN-list size, select-list size, ORDER BY / GROUP BY
//! terms, LIMIT and OFFSET, LIKE pattern length and parameter count.

mod lexer;
mod parser;
pub mod schema;

use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use parser::{AggFunc, CmpOp as PCmp, ColRef, Expr, Lit, Operand, OrderTarget, SelectItem};
pub use schema::{ColType, ColumnDef, TABLES, Table};
use std::fmt;
use uuid::Uuid;

pub const MAX_SQL_BYTES: usize = 8 * 1024;
pub const MAX_TOKENS: usize = 1024;
pub const MAX_DEPTH: usize = 16;
pub const MAX_PREDICATES: usize = 64;
pub const MAX_IN_LIST: usize = 100;
pub const MAX_SELECT_ITEMS: usize = 32;
pub const MAX_ORDER_BY: usize = 4;
pub const MAX_GROUP_BY: usize = 4;
pub const DEFAULT_LIMIT: u32 = 100;
pub const MAX_LIMIT: u32 = 1000;
pub const MAX_OFFSET: u32 = 10_000;
pub const MAX_PARAMS: usize = 32;
pub const MAX_LIKE_PATTERN: usize = 256;
/// Aggregates refuse to run over more matching rows than this (checked in the same
/// snapshot before aggregating): narrow the WHERE clause instead.
pub const MAX_AGGREGATE_ROWS: u32 = 100_000;

/// Why a query was refused before execution. `code` is stable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryError {
    /// `invalid_query` (syntax, names, types), `unsupported_query` (valid SQL outside the
    /// supported subset) or `query_too_complex` (a limit).
    pub code: &'static str,
    pub message: String,
    /// Byte offset in the query text, when the error has a position.
    pub position: Option<usize>,
}

impl QueryError {
    pub fn syntax(message: impl Into<String>, position: usize) -> Self {
        Self {
            code: "invalid_query",
            message: message.into(),
            position: Some(position),
        }
    }
    pub fn unsupported(message: impl Into<String>, position: usize) -> Self {
        Self {
            code: "unsupported_query",
            message: message.into(),
            position: Some(position),
        }
    }
    pub fn too_complex(message: impl Into<String>) -> Self {
        Self {
            code: "query_too_complex",
            message: message.into(),
            position: None,
        }
    }
    fn invalid(message: impl Into<String>, position: Option<usize>) -> Self {
        Self {
            code: "invalid_query",
            message: message.into(),
            position,
        }
    }
}

impl fmt::Display for QueryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.position {
            Some(p) => write!(f, "{} (at byte {p})", self.message),
            None => f.write_str(&self.message),
        }
    }
}

impl std::error::Error for QueryError {}

/// A typed value bound as a query parameter.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Uuid(Uuid),
    Text(String),
    Integer(i64),
    Float(f64),
    Boolean(bool),
    Timestamp(DateTime<Utc>),
    /// The snapshot's reference time (bound by storage, one value per query).
    Now,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cmp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl Cmp {
    pub fn sql(self) -> &'static str {
        match self {
            Self::Eq => " = ",
            Self::Ne => " <> ",
            Self::Lt => " < ",
            Self::Le => " <= ",
            Self::Gt => " > ",
            Self::Ge => " >= ",
        }
    }
}

/// A checked condition over allowlisted columns.
#[derive(Debug, Clone, PartialEq)]
pub enum Filter {
    And(Box<Filter>, Box<Filter>),
    Or(Box<Filter>, Box<Filter>),
    Not(Box<Filter>),
    Cmp {
        col: &'static ColumnDef,
        op: Cmp,
        value: Value,
    },
    In {
        col: &'static ColumnDef,
        values: Vec<Value>,
        negated: bool,
    },
    IsNull {
        col: &'static ColumnDef,
        negated: bool,
    },
    Like {
        col: &'static ColumnDef,
        pattern: String,
        negated: bool,
        case_insensitive: bool,
    },
    Between {
        col: &'static ColumnDef,
        lo: Value,
        hi: Value,
        negated: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aggregate {
    CountAll,
    Count,
    Min,
    Max,
    Sum,
    Avg,
}

/// One result column.
#[derive(Debug, Clone, PartialEq)]
pub enum Output {
    Column(&'static ColumnDef),
    Aggregate {
        func: Aggregate,
        col: Option<&'static ColumnDef>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct OutputColumn {
    pub name: String,
    pub ty: ColType,
    pub expr: Output,
}

#[derive(Debug, Clone, PartialEq)]
pub enum OrderKey {
    /// Index into `Plan::columns`.
    Output(usize),
    /// A table column that is not in the select list (non-aggregate queries only).
    Column(&'static ColumnDef),
}

/// A checked, typed query: everything storage needs, nothing from the user's text.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub table: Table,
    pub columns: Vec<OutputColumn>,
    pub filter: Option<Filter>,
    /// Non-empty only for aggregate queries.
    pub group_by: Vec<&'static ColumnDef>,
    pub aggregate: bool,
    /// Total order: the user's terms, then the table key (or the group columns).
    pub order_by: Vec<(OrderKey, bool)>,
    pub limit: u32,
    pub offset: u32,
}

/// Parse and check `sql` with positional `params` (`$1` is `params[0]`).
pub fn compile(sql: &str, params: &[serde_json::Value]) -> Result<Plan, QueryError> {
    if params.len() > MAX_PARAMS {
        return Err(QueryError::too_complex(format!(
            "at most {MAX_PARAMS} parameters"
        )));
    }
    let tokens = lexer::tokenize(sql)?;
    let q = parser::parse(&tokens, sql.len())?;
    let mut c = Checker {
        params,
        used: vec![false; params.len()],
        table: Table::Memories,
        names: Vec::new(),
    };
    let plan = c.check(q)?;
    if let Some(i) = c.used.iter().position(|u| !u) {
        return Err(QueryError::invalid(
            format!("parameter ${} is not used in the query", i + 1),
            None,
        ));
    }
    Ok(plan)
}

struct Checker<'a> {
    params: &'a [serde_json::Value],
    used: Vec<bool>,
    table: Table,
    /// Names a column may be qualified with (table name and alias).
    names: Vec<String>,
}

impl Checker<'_> {
    fn check(&mut self, q: parser::Query) -> Result<Plan, QueryError> {
        let table = Table::from_name(&q.table).ok_or_else(|| {
            QueryError::invalid(
                format!(
                    "unknown table `{}`; tables: {}",
                    q.table,
                    TABLES
                        .iter()
                        .map(|t| t.name())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                Some(q.table_pos),
            )
        })?;
        self.table = table;
        self.names = std::iter::once(q.table.clone())
            .chain(q.alias.clone())
            .collect();

        // Select list.
        let mut columns = Vec::new();
        let mut aggregate = false;
        for item in &q.items {
            match item {
                SelectItem::Star => {
                    for c in table.star() {
                        columns.push(OutputColumn {
                            name: c.name.to_string(),
                            ty: c.ty,
                            expr: Output::Column(c),
                        });
                    }
                }
                SelectItem::Column { col, alias } => {
                    let c = self.column(col)?;
                    columns.push(OutputColumn {
                        name: alias.clone().unwrap_or_else(|| c.name.to_string()),
                        ty: c.ty,
                        expr: Output::Column(c),
                    });
                }
                SelectItem::Agg {
                    func,
                    arg,
                    alias,
                    pos,
                } => {
                    aggregate = true;
                    let col = arg.as_ref().map(|a| self.column(a)).transpose()?;
                    let (agg, ty) = match (func, col) {
                        (AggFunc::Count, None) => (Aggregate::CountAll, ColType::Integer),
                        (AggFunc::Count, Some(_)) => (Aggregate::Count, ColType::Integer),
                        (AggFunc::Min | AggFunc::Max, Some(c)) => {
                            if matches!(c.ty, ColType::Uuid | ColType::Boolean) {
                                return Err(QueryError::invalid(
                                    format!(
                                        "{}() is not defined for `{}`",
                                        func.name().to_ascii_uppercase(),
                                        c.name
                                    ),
                                    Some(*pos),
                                ));
                            }
                            (
                                if *func == AggFunc::Min {
                                    Aggregate::Min
                                } else {
                                    Aggregate::Max
                                },
                                c.ty,
                            )
                        }
                        (AggFunc::Sum | AggFunc::Avg, Some(c)) => {
                            if !matches!(c.ty, ColType::Integer | ColType::Float) {
                                return Err(QueryError::invalid(
                                    format!(
                                        "{}() needs a numeric column; `{}` is {:?}",
                                        func.name().to_ascii_uppercase(),
                                        c.name,
                                        c.ty
                                    ),
                                    Some(*pos),
                                ));
                            }
                            match func {
                                AggFunc::Sum => (
                                    Aggregate::Sum,
                                    if c.ty == ColType::Integer {
                                        ColType::Integer
                                    } else {
                                        ColType::Float
                                    },
                                ),
                                _ => (Aggregate::Avg, ColType::Float),
                            }
                        }
                        (_, None) => unreachable!("the parser allows `*` only in COUNT"),
                    };
                    let default_name = match col {
                        None => "count".to_string(),
                        Some(c) => format!("{}_{}", func.name(), c.name),
                    };
                    columns.push(OutputColumn {
                        name: alias.clone().unwrap_or(default_name),
                        ty,
                        expr: Output::Aggregate { func: agg, col },
                    });
                }
            }
        }
        if columns.len() > MAX_SELECT_ITEMS {
            return Err(QueryError::too_complex(format!(
                "at most {MAX_SELECT_ITEMS} result columns"
            )));
        }

        // GROUP BY.
        if q.group_by.len() > MAX_GROUP_BY {
            return Err(QueryError::too_complex(format!(
                "at most {MAX_GROUP_BY} GROUP BY columns"
            )));
        }
        let mut group_by: Vec<&'static ColumnDef> = Vec::new();
        for g in &q.group_by {
            let c = self.column(g)?;
            if !group_by.iter().any(|x| std::ptr::eq(*x, c)) {
                group_by.push(c);
            }
        }
        if !group_by.is_empty() {
            aggregate = true;
        }
        if aggregate {
            for (item, out) in q.items.iter().zip(&columns) {
                if let SelectItem::Star = item {
                    return Err(QueryError::invalid(
                        "SELECT * cannot be combined with aggregates or GROUP BY",
                        None,
                    ));
                }
                if let Output::Column(c) = out.expr
                    && !group_by.iter().any(|g| std::ptr::eq(*g, c))
                {
                    return Err(QueryError::invalid(
                        format!(
                            "column `{}` must appear in GROUP BY or be inside an aggregate",
                            c.name
                        ),
                        None,
                    ));
                }
            }
        }

        // WHERE.
        let filter = q.filter.as_ref().map(|e| self.filter(e)).transpose()?;

        // ORDER BY, then a total order.
        if q.order_by.len() > MAX_ORDER_BY {
            return Err(QueryError::too_complex(format!(
                "at most {MAX_ORDER_BY} ORDER BY terms"
            )));
        }
        let mut order_by: Vec<(OrderKey, bool)> = Vec::new();
        for o in &q.order_by {
            let key = match &o.target {
                OrderTarget::Position(k, pos) => {
                    let k = *k as usize;
                    if k == 0 || k > columns.len() {
                        return Err(QueryError::invalid(
                            format!("ORDER BY position {k} is not in the select list"),
                            Some(*pos),
                        ));
                    }
                    OrderKey::Output(k - 1)
                }
                OrderTarget::Ref(r) => self.order_ref(r, &columns, aggregate)?,
            };
            order_by.push((key, o.desc));
        }
        let tiebreak: Vec<&'static ColumnDef> = if aggregate {
            group_by.clone()
        } else {
            table.key().iter().filter_map(|k| table.column(k)).collect()
        };
        for c in tiebreak {
            let already = order_by.iter().any(|(k, _)| match k {
                OrderKey::Column(x) => std::ptr::eq(*x, c),
                OrderKey::Output(i) => {
                    matches!(columns[*i].expr, Output::Column(x) if std::ptr::eq(x, c))
                }
            });
            if !already {
                // Aggregate queries order only by output columns (group columns are).
                let key = columns
                    .iter()
                    .position(|o| matches!(o.expr, Output::Column(x) if std::ptr::eq(x, c)))
                    .map_or(OrderKey::Column(c), OrderKey::Output);
                order_by.push((key, false));
            }
        }

        // LIMIT / OFFSET.
        let limit = match q.limit {
            None => DEFAULT_LIMIT,
            Some((n, pos)) => {
                if n == 0 || n > u64::from(MAX_LIMIT) {
                    return Err(QueryError::invalid(
                        format!("LIMIT must be 1..={MAX_LIMIT}"),
                        Some(pos),
                    ));
                }
                n as u32
            }
        };
        let offset = match q.offset {
            None => 0,
            Some((n, pos)) => {
                if n > u64::from(MAX_OFFSET) {
                    return Err(QueryError::invalid(
                        format!(
                            "OFFSET must be 0..={MAX_OFFSET} (narrow the WHERE clause to page further)"
                        ),
                        Some(pos),
                    ));
                }
                n as u32
            }
        };

        Ok(Plan {
            table,
            columns,
            filter,
            group_by,
            aggregate,
            order_by,
            limit,
            offset,
        })
    }

    fn column(&self, r: &ColRef) -> Result<&'static ColumnDef, QueryError> {
        if let Some(q) = &r.qualifier
            && !self.names.contains(q)
        {
            return Err(QueryError::invalid(
                format!("unknown table or alias `{q}` (only one table can be queried)"),
                Some(r.pos),
            ));
        }
        self.table.column(&r.name).ok_or_else(|| {
            QueryError::invalid(
                format!(
                    "unknown column `{}` in `{}`; columns: {}",
                    r.name,
                    self.table.name(),
                    self.table
                        .columns()
                        .iter()
                        .map(|c| c.name)
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                Some(r.pos),
            )
        })
    }

    fn order_ref(
        &self,
        r: &ColRef,
        columns: &[OutputColumn],
        aggregate: bool,
    ) -> Result<OrderKey, QueryError> {
        // An unqualified name may be a result column's alias.
        if r.qualifier.is_none()
            && let Some(i) = columns.iter().position(|c| c.name == r.name)
        {
            return Ok(OrderKey::Output(i));
        }
        let c = self.column(r)?;
        if let Some(i) = columns
            .iter()
            .position(|o| matches!(o.expr, Output::Column(x) if std::ptr::eq(x, c)))
        {
            return Ok(OrderKey::Output(i));
        }
        if aggregate {
            return Err(QueryError::invalid(
                format!(
                    "ORDER BY `{}` must name a result column of an aggregate query",
                    r.name
                ),
                Some(r.pos),
            ));
        }
        Ok(OrderKey::Column(c))
    }

    fn filter(&mut self, e: &Expr) -> Result<Filter, QueryError> {
        Ok(match e {
            Expr::And(a, b) => Filter::And(Box::new(self.filter(a)?), Box::new(self.filter(b)?)),
            Expr::Or(a, b) => Filter::Or(Box::new(self.filter(a)?), Box::new(self.filter(b)?)),
            Expr::Not(a) => Filter::Not(Box::new(self.filter(a)?)),
            Expr::Cmp { col, op, value } => {
                let c = self.column(col)?;
                let op = match op {
                    PCmp::Eq => Cmp::Eq,
                    PCmp::Ne => Cmp::Ne,
                    PCmp::Lt => Cmp::Lt,
                    PCmp::Le => Cmp::Le,
                    PCmp::Gt => Cmp::Gt,
                    PCmp::Ge => Cmp::Ge,
                };
                if !matches!(op, Cmp::Eq | Cmp::Ne) {
                    ordered(c, value.pos)?;
                }
                Filter::Cmp {
                    col: c,
                    op,
                    value: self.value(c, value)?,
                }
            }
            Expr::In {
                col,
                values,
                negated,
            } => {
                let c = self.column(col)?;
                let values = values
                    .iter()
                    .map(|v| self.value(c, v))
                    .collect::<Result<Vec<_>, _>>()?;
                Filter::In {
                    col: c,
                    values,
                    negated: *negated,
                }
            }
            Expr::IsNull { col, negated } => Filter::IsNull {
                col: self.column(col)?,
                negated: *negated,
            },
            Expr::Like {
                col,
                pattern,
                negated,
                case_insensitive,
            } => {
                let c = self.column(col)?;
                if c.ty != ColType::Text {
                    return Err(QueryError::invalid(
                        format!("LIKE needs a text column; `{}` is {:?}", c.name, c.ty),
                        Some(col.pos),
                    ));
                }
                let pattern = match self.value(c, pattern)? {
                    Value::Text(s) => s,
                    _ => {
                        return Err(QueryError::invalid(
                            "LIKE needs a string pattern",
                            Some(pattern.pos),
                        ));
                    }
                };
                if pattern.chars().count() > MAX_LIKE_PATTERN {
                    return Err(QueryError::too_complex(format!(
                        "LIKE patterns are at most {MAX_LIKE_PATTERN} characters"
                    )));
                }
                Filter::Like {
                    col: c,
                    pattern,
                    negated: *negated,
                    case_insensitive: *case_insensitive,
                }
            }
            Expr::Between {
                col,
                lo,
                hi,
                negated,
            } => {
                let c = self.column(col)?;
                ordered(c, col.pos)?;
                Filter::Between {
                    col: c,
                    lo: self.value(c, lo)?,
                    hi: self.value(c, hi)?,
                    negated: *negated,
                }
            }
        })
    }

    /// Type a literal or parameter for comparison with column `c`.
    fn value(&mut self, c: &'static ColumnDef, lit: &Lit) -> Result<Value, QueryError> {
        let pos = Some(lit.pos);
        let mismatch = |what: &str| {
            QueryError::invalid(
                format!(
                    "`{}` is {} and cannot be compared with {what}",
                    c.name,
                    ty_name(c.ty)
                ),
                pos,
            )
        };
        let v = match &lit.value {
            Operand::Null => {
                return Err(QueryError::invalid(
                    "comparisons with NULL are never true; use IS NULL / IS NOT NULL",
                    pos,
                ));
            }
            Operand::Now => {
                if c.ty != ColType::Timestamp {
                    return Err(mismatch("NOW()"));
                }
                Value::Now
            }
            Operand::Timestamp(s) => {
                if c.ty != ColType::Timestamp {
                    return Err(mismatch("a timestamp"));
                }
                Value::Timestamp(parse_timestamp(s).ok_or_else(|| {
                    QueryError::invalid(format!("invalid timestamp {s:?} (use RFC 3339)"), pos)
                })?)
            }
            Operand::Bool(b) => {
                if c.ty != ColType::Boolean {
                    return Err(mismatch("a boolean"));
                }
                Value::Boolean(*b)
            }
            Operand::Num { text, negative } => {
                let text = if *negative {
                    format!("-{text}")
                } else {
                    text.clone()
                };
                number(c, &text).ok_or_else(|| mismatch(&format!("the number {text}")))?
            }
            Operand::Str(s) => from_string(c, s, pos)?,
            Operand::Param(n) => {
                let i = (*n as usize).saturating_sub(1);
                let Some(p) = self.params.get(i) else {
                    return Err(QueryError::invalid(
                        format!(
                            "parameter ${n} is not supplied ({} given)",
                            self.params.len()
                        ),
                        pos,
                    ));
                };
                self.used[i] = true;
                match p {
                    serde_json::Value::String(s) => from_string(c, s, pos)?,
                    serde_json::Value::Number(num) => {
                        number(c, &num.to_string()).ok_or_else(|| mismatch(&format!("${n}")))?
                    }
                    serde_json::Value::Bool(b) if c.ty == ColType::Boolean => Value::Boolean(*b),
                    serde_json::Value::Null => {
                        return Err(QueryError::invalid(
                            format!("parameter ${n} is null; use IS NULL instead"),
                            pos,
                        ));
                    }
                    _ => return Err(mismatch(&format!("${n}"))),
                }
            }
        };
        Ok(v)
    }
}

fn ty_name(t: ColType) -> &'static str {
    match t {
        ColType::Uuid => "a UUID",
        ColType::Text => "text",
        ColType::Integer => "an integer",
        ColType::Float => "a number",
        ColType::Boolean => "a boolean",
        ColType::Timestamp => "a timestamp",
    }
}

fn ordered(c: &ColumnDef, pos: usize) -> Result<(), QueryError> {
    if matches!(c.ty, ColType::Uuid | ColType::Boolean) {
        return Err(QueryError::invalid(
            format!(
                "`{}` is {}: only = , <>, IN and IS NULL apply",
                c.name,
                ty_name(c.ty)
            ),
            Some(pos),
        ));
    }
    Ok(())
}

fn number(c: &ColumnDef, text: &str) -> Option<Value> {
    match c.ty {
        ColType::Integer => text.parse::<i64>().ok().map(Value::Integer),
        ColType::Float => text
            .parse::<f64>()
            .ok()
            .filter(|f| f.is_finite())
            .map(Value::Float),
        _ => None,
    }
}

fn from_string(c: &ColumnDef, s: &str, pos: Option<usize>) -> Result<Value, QueryError> {
    let bad =
        |what: &str| QueryError::invalid(format!("`{}` needs {what}, got {s:?}", c.name), pos);
    Ok(match c.ty {
        ColType::Text => {
            if s.contains('\0') {
                return Err(QueryError::invalid("strings must not contain NUL", pos));
            }
            if let Some(allowed) = c.values
                && !allowed.contains(&s)
            {
                return Err(QueryError::invalid(
                    format!("`{}` is one of {}; got {s:?}", c.name, allowed.join(", ")),
                    pos,
                ));
            }
            Value::Text(s.to_string())
        }
        ColType::Uuid => Value::Uuid(Uuid::parse_str(s).map_err(|_| bad("a UUID"))?),
        ColType::Timestamp => {
            Value::Timestamp(parse_timestamp(s).ok_or_else(|| bad("an RFC 3339 timestamp"))?)
        }
        ColType::Integer => s
            .trim()
            .parse::<i64>()
            .map(Value::Integer)
            .map_err(|_| bad("an integer"))?,
        ColType::Float => s
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|f| f.is_finite())
            .map(Value::Float)
            .ok_or_else(|| bad("a number"))?,
        ColType::Boolean => match s {
            "true" => Value::Boolean(true),
            "false" => Value::Boolean(false),
            _ => return Err(bad("true or false")),
        },
    })
}

/// RFC 3339, or a date / date-time without an offset (taken as UTC).
fn parse_timestamp(s: &str) -> Option<DateTime<Utc>> {
    let s = s.trim();
    if let Ok(t) = DateTime::parse_from_rfc3339(s) {
        return Some(t.with_timezone(&Utc));
    }
    for f in [
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%d %H:%M",
        "%Y-%m-%dT%H:%M",
    ] {
        if let Ok(t) = NaiveDateTime::parse_from_str(s, f) {
            return Some(t.and_utc());
        }
    }
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .ok()
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .map(|t| t.and_utc())
}

#[cfg(test)]
mod tests;
