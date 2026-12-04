//! Recursive-descent parser for the supported subset:
//!
//! ```text
//! query   := SELECT items FROM table [[AS] alias] [WHERE expr]
//!            [GROUP BY ref {, ref}] [ORDER BY order {, order}]
//!            [LIMIT int] [OFFSET int] [;]
//! items   := * | item {, item}
//! item    := ref [[AS] alias] | agg ( * | ref ) [[AS] alias]
//! agg     := COUNT | MIN | MAX | SUM | AVG
//! expr    := term {OR term};  term := factor {AND factor};  factor := NOT factor | ( expr ) | pred
//! pred    := ref cmp operand | ref [NOT] IN ( operand {, operand} )
//!          | ref IS [NOT] NULL | ref [NOT] (LIKE | ILIKE) operand
//!          | ref [NOT] BETWEEN operand AND operand
//! operand := 'string' | [-]number | TRUE | FALSE | NULL | $n | NOW() | TIMESTAMP 'string'
//! ref     := column | qualifier . column
//! ```
//!
//! Anything else is an error with the byte position of the offending token.

use super::lexer::{Tok, Token};
use super::{MAX_DEPTH, MAX_IN_LIST, QueryError};

#[derive(Debug, Clone, PartialEq)]
pub struct ColRef {
    pub qualifier: Option<String>,
    pub name: String,
    pub pos: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AggFunc {
    Count,
    Min,
    Max,
    Sum,
    Avg,
}

impl AggFunc {
    pub fn name(self) -> &'static str {
        match self {
            Self::Count => "count",
            Self::Min => "min",
            Self::Max => "max",
            Self::Sum => "sum",
            Self::Avg => "avg",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum SelectItem {
    Star,
    Column {
        col: ColRef,
        alias: Option<String>,
    },
    Agg {
        func: AggFunc,
        /// `None` for `COUNT(*)`.
        arg: Option<ColRef>,
        alias: Option<String>,
        pos: usize,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CmpOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Operand {
    Str(String),
    Num { text: String, negative: bool },
    Bool(bool),
    Null,
    Param(u32),
    Now,
    Timestamp(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Lit {
    pub value: Operand,
    pub pos: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    And(Box<Expr>, Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
    Not(Box<Expr>),
    Cmp {
        col: ColRef,
        op: CmpOp,
        value: Lit,
    },
    In {
        col: ColRef,
        values: Vec<Lit>,
        negated: bool,
    },
    IsNull {
        col: ColRef,
        negated: bool,
    },
    Like {
        col: ColRef,
        pattern: Lit,
        negated: bool,
        case_insensitive: bool,
    },
    Between {
        col: ColRef,
        lo: Lit,
        hi: Lit,
        negated: bool,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum OrderTarget {
    Ref(ColRef),
    /// 1-based position in the select list.
    Position(u32, usize),
}

#[derive(Debug, Clone, PartialEq)]
pub struct OrderItem {
    pub target: OrderTarget,
    pub desc: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Query {
    pub items: Vec<SelectItem>,
    pub table: String,
    pub table_pos: usize,
    pub alias: Option<String>,
    pub filter: Option<Expr>,
    pub group_by: Vec<ColRef>,
    pub order_by: Vec<OrderItem>,
    pub limit: Option<(u64, usize)>,
    pub offset: Option<(u64, usize)>,
}

/// Words that end a clause or have a meaning of their own; never taken as an alias.
const RESERVED: &[&str] = &[
    "select",
    "from",
    "where",
    "and",
    "or",
    "not",
    "in",
    "is",
    "null",
    "like",
    "ilike",
    "between",
    "group",
    "by",
    "order",
    "asc",
    "desc",
    "limit",
    "offset",
    "as",
    "true",
    "false",
    "join",
    "inner",
    "left",
    "right",
    "full",
    "cross",
    "natural",
    "on",
    "using",
    "union",
    "intersect",
    "except",
    "with",
    "having",
    "distinct",
    "all",
    "nulls",
    "fetch",
    "for",
    "window",
    "returning",
    "into",
    "lateral",
    "tablesample",
    "only",
];

/// Statements and clauses that are recognised only to explain that they are not allowed.
const FORBIDDEN_STATEMENTS: &[&str] = &[
    "insert",
    "update",
    "delete",
    "merge",
    "upsert",
    "create",
    "drop",
    "alter",
    "truncate",
    "grant",
    "revoke",
    "copy",
    "call",
    "do",
    "execute",
    "prepare",
    "deallocate",
    "set",
    "reset",
    "show",
    "begin",
    "start",
    "commit",
    "rollback",
    "savepoint",
    "release",
    "lock",
    "vacuum",
    "analyze",
    "explain",
    "listen",
    "notify",
    "unlisten",
    "load",
    "discard",
    "cluster",
    "reindex",
    "refresh",
    "comment",
    "security",
    "import",
    "values",
    "table",
    "with",
];

pub fn parse(tokens: &[Token], sql_len: usize) -> Result<Query, QueryError> {
    let mut p = Parser {
        t: tokens,
        i: 0,
        end: sql_len,
        depth: 0,
        predicates: 0,
    };
    let q = p.query()?;
    if p.peek_is(&Tok::Semicolon) {
        p.i += 1;
    }
    if let Some(t) = p.t.get(p.i) {
        return Err(QueryError::syntax(
            if t.tok == Tok::Semicolon {
                "only one statement is allowed".to_string()
            } else {
                format!("unexpected {} after the end of the query", describe(&t.tok))
            },
            t.pos,
        ));
    }
    Ok(q)
}

struct Parser<'a> {
    t: &'a [Token],
    i: usize,
    end: usize,
    depth: usize,
    predicates: usize,
}

fn describe(t: &Tok) -> String {
    match t {
        Tok::Ident { name, .. } => format!("`{name}`"),
        Tok::Str(_) => "a string literal".into(),
        Tok::Num(n) => format!("number {n}"),
        Tok::Param(n) => format!("${n}"),
        Tok::LParen => "`(`".into(),
        Tok::RParen => "`)`".into(),
        Tok::Comma => "`,`".into(),
        Tok::Star => "`*`".into(),
        Tok::Semicolon => "`;`".into(),
        Tok::Dot => "`.`".into(),
        Tok::Minus => "`-`".into(),
        Tok::Eq => "`=`".into(),
        Tok::Ne => "`<>`".into(),
        Tok::Lt => "`<`".into(),
        Tok::Le => "`<=`".into(),
        Tok::Gt => "`>`".into(),
        Tok::Ge => "`>=`".into(),
    }
}

impl<'a> Parser<'a> {
    fn pos(&self) -> usize {
        self.t.get(self.i).map_or(self.end, |t| t.pos)
    }

    fn peek(&self) -> Option<&'a Tok> {
        self.t.get(self.i).map(|t| &t.tok)
    }

    fn peek_is(&self, tok: &Tok) -> bool {
        self.peek() == Some(tok)
    }

    /// The next token is the (unquoted) keyword `kw`.
    fn peek_kw(&self, kw: &str) -> bool {
        self.peek_kw_at(0, kw)
    }

    fn peek_kw_at(&self, ahead: usize, kw: &str) -> bool {
        matches!(self.t.get(self.i + ahead).map(|t| &t.tok), Some(Tok::Ident { name, quoted: false }) if name == kw)
    }

    fn eat_kw(&mut self, kw: &str) -> bool {
        if self.peek_kw(kw) {
            self.i += 1;
            true
        } else {
            false
        }
    }

    fn expect_kw(&mut self, kw: &str) -> Result<(), QueryError> {
        if self.eat_kw(kw) {
            Ok(())
        } else {
            Err(self.unexpected(&format!("`{}`", kw.to_ascii_uppercase())))
        }
    }

    fn expect(&mut self, tok: Tok, what: &str) -> Result<(), QueryError> {
        if self.peek_is(&tok) {
            self.i += 1;
            Ok(())
        } else {
            Err(self.unexpected(what))
        }
    }

    fn unexpected(&self, wanted: &str) -> QueryError {
        match self.peek() {
            Some(t) => QueryError::syntax(
                format!("expected {wanted}, found {}", describe(t)),
                self.pos(),
            ),
            None => QueryError::syntax(
                format!("expected {wanted}, found the end of the query"),
                self.end,
            ),
        }
    }

    fn query(&mut self) -> Result<Query, QueryError> {
        if !self.peek_kw("select") {
            if let Some(Tok::Ident {
                name,
                quoted: false,
            }) = self.peek()
                && FORBIDDEN_STATEMENTS.contains(&name.as_str())
            {
                return Err(QueryError::unsupported(
                    format!(
                        "only read-only SELECT queries are supported (`{}` is not allowed)",
                        name.to_ascii_uppercase()
                    ),
                    self.pos(),
                ));
            }
            return Err(self.unexpected("`SELECT`"));
        }
        self.i += 1;
        if self.peek_kw("distinct") || self.peek_kw("all") {
            return Err(QueryError::unsupported(
                "SELECT DISTINCT / ALL is not supported (use GROUP BY)",
                self.pos(),
            ));
        }
        let items = self.select_items()?;
        if !self.eat_kw("from") {
            return Err(if self.peek().is_none() {
                QueryError::unsupported("a FROM clause naming one table is required", self.end)
            } else {
                self.unexpected("`FROM`")
            });
        }
        if self.peek_is(&Tok::LParen) {
            return Err(QueryError::unsupported(
                "subqueries are not supported; query one table",
                self.pos(),
            ));
        }
        let (table, table_pos) = self.ident("a table name")?;
        if self.peek_is(&Tok::Dot) {
            return Err(QueryError::unsupported(
                "schema-qualified names are not supported; use one of the Persistora tables",
                self.pos(),
            ));
        }
        let alias = self.alias()?;
        if self.peek_is(&Tok::Comma)
            || ["join", "inner", "left", "right", "full", "cross", "natural"]
                .iter()
                .any(|k| self.peek_kw(k))
        {
            return Err(QueryError::unsupported(
                "joins are not supported; query one table",
                self.pos(),
            ));
        }
        let filter = if self.eat_kw("where") {
            Some(self.expr()?)
        } else {
            None
        };
        let mut group_by = Vec::new();
        if self.eat_kw("group") {
            self.expect_kw("by")?;
            loop {
                group_by.push(self.col_ref()?);
                if !self.eat(&Tok::Comma) {
                    break;
                }
            }
        }
        if self.peek_kw("having") {
            return Err(QueryError::unsupported(
                "HAVING is not supported",
                self.pos(),
            ));
        }
        let mut order_by = Vec::new();
        if self.eat_kw("order") {
            self.expect_kw("by")?;
            loop {
                let target = if let Some(Tok::Num(n)) = self.peek() {
                    let pos = self.pos();
                    let k: u32 = n.parse().map_err(|_| {
                        QueryError::syntax("ORDER BY position must be an integer", pos)
                    })?;
                    self.i += 1;
                    OrderTarget::Position(k, pos)
                } else {
                    OrderTarget::Ref(self.col_ref()?)
                };
                let desc = if self.eat_kw("desc") {
                    true
                } else {
                    self.eat_kw("asc");
                    false
                };
                if self.peek_kw("nulls") {
                    return Err(QueryError::unsupported(
                        "NULLS FIRST/LAST is not supported (NULLs sort last ascending, first descending)",
                        self.pos(),
                    ));
                }
                order_by.push(OrderItem { target, desc });
                if !self.eat(&Tok::Comma) {
                    break;
                }
            }
        }
        let limit = if self.eat_kw("limit") {
            Some(self.uint("LIMIT")?)
        } else {
            None
        };
        let offset = if self.eat_kw("offset") {
            Some(self.uint("OFFSET")?)
        } else {
            None
        };
        if self.peek_kw("for") || self.peek_kw("fetch") || self.peek_kw("union") {
            return Err(QueryError::unsupported(
                format!(
                    "{} is not supported",
                    describe(self.peek().unwrap_or(&Tok::Dot))
                ),
                self.pos(),
            ));
        }
        Ok(Query {
            items,
            table,
            table_pos,
            alias,
            filter,
            group_by,
            order_by,
            limit,
            offset,
        })
    }

    fn eat(&mut self, tok: &Tok) -> bool {
        if self.peek_is(tok) {
            self.i += 1;
            true
        } else {
            false
        }
    }

    fn uint(&mut self, what: &str) -> Result<(u64, usize), QueryError> {
        let pos = self.pos();
        match self.peek() {
            Some(Tok::Num(n)) => {
                let v = n.parse::<u64>().map_err(|_| {
                    QueryError::syntax(format!("{what} must be a non-negative integer"), pos)
                })?;
                self.i += 1;
                Ok((v, pos))
            }
            _ => Err(self.unexpected(&format!("an integer after {what}"))),
        }
    }

    fn ident(&mut self, what: &str) -> Result<(String, usize), QueryError> {
        let pos = self.pos();
        match self.peek() {
            Some(Tok::Ident { name, quoted }) => {
                if !quoted && RESERVED.contains(&name.as_str()) {
                    return Err(self.unexpected(what));
                }
                self.i += 1;
                Ok((name.clone(), pos))
            }
            _ => Err(self.unexpected(what)),
        }
    }

    /// `[AS] alias`: a bare alias must be a non-reserved identifier.
    fn alias(&mut self) -> Result<Option<String>, QueryError> {
        if self.eat_kw("as") {
            return Ok(Some(self.ident("an alias")?.0));
        }
        match self.peek() {
            Some(Tok::Ident { name, quoted }) if *quoted || !RESERVED.contains(&name.as_str()) => {
                let n = name.clone();
                self.i += 1;
                Ok(Some(n))
            }
            _ => Ok(None),
        }
    }

    fn col_ref(&mut self) -> Result<ColRef, QueryError> {
        let (first, pos) = self.ident("a column name")?;
        if self.peek_is(&Tok::LParen) {
            return Err(QueryError::unsupported(
                format!("function `{first}` is not allowed here"),
                pos,
            ));
        }
        if self.eat(&Tok::Dot) {
            let (name, _) = self.ident("a column name")?;
            return Ok(ColRef {
                qualifier: Some(first),
                name,
                pos,
            });
        }
        Ok(ColRef {
            qualifier: None,
            name: first,
            pos,
        })
    }

    fn select_items(&mut self) -> Result<Vec<SelectItem>, QueryError> {
        let mut items = Vec::new();
        loop {
            if self.eat(&Tok::Star) {
                items.push(SelectItem::Star);
            } else {
                items.push(self.select_item()?);
            }
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        Ok(items)
    }

    fn select_item(&mut self) -> Result<SelectItem, QueryError> {
        let pos = self.pos();
        let func = match self.peek() {
            Some(Tok::Ident {
                name,
                quoted: false,
            }) if self.t.get(self.i + 1).map(|t| &t.tok) == Some(&Tok::LParen) => {
                Some(match name.as_str() {
                    "count" => AggFunc::Count,
                    "min" => AggFunc::Min,
                    "max" => AggFunc::Max,
                    "sum" => AggFunc::Sum,
                    "avg" => AggFunc::Avg,
                    other => {
                        return Err(QueryError::unsupported(
                            format!(
                                "function `{other}` is not allowed (allowed: COUNT, MIN, MAX, SUM, AVG; NOW() in conditions)"
                            ),
                            pos,
                        ));
                    }
                })
            }
            _ => None,
        };
        if let Some(func) = func {
            self.i += 2; // name, (
            if self.peek_kw("distinct") {
                return Err(QueryError::unsupported(
                    "DISTINCT inside aggregates is not supported",
                    self.pos(),
                ));
            }
            let arg = if self.eat(&Tok::Star) {
                if func != AggFunc::Count {
                    return Err(QueryError::syntax(
                        format!(
                            "{}(*) is not valid; name a column",
                            func.name().to_ascii_uppercase()
                        ),
                        pos,
                    ));
                }
                None
            } else {
                Some(self.col_ref()?)
            };
            self.expect(Tok::RParen, "`)`")?;
            let alias = self.alias()?;
            return Ok(SelectItem::Agg {
                func,
                arg,
                alias,
                pos,
            });
        }
        if matches!(
            self.peek(),
            Some(Tok::Str(_) | Tok::Num(_) | Tok::Param(_) | Tok::LParen)
        ) {
            return Err(QueryError::unsupported(
                "select list items must be columns or aggregates",
                pos,
            ));
        }
        let col = self.col_ref()?;
        let alias = self.alias()?;
        Ok(SelectItem::Column { col, alias })
    }

    fn enter(&mut self) -> Result<(), QueryError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(QueryError::too_complex(format!(
                "conditions are nested more than {MAX_DEPTH} levels deep"
            )));
        }
        Ok(())
    }

    fn expr(&mut self) -> Result<Expr, QueryError> {
        self.enter()?;
        let mut e = self.term()?;
        while self.eat_kw("or") {
            let r = self.term()?;
            e = Expr::Or(Box::new(e), Box::new(r));
        }
        self.depth -= 1;
        Ok(e)
    }

    fn term(&mut self) -> Result<Expr, QueryError> {
        let mut e = self.factor()?;
        while self.eat_kw("and") {
            let r = self.factor()?;
            e = Expr::And(Box::new(e), Box::new(r));
        }
        Ok(e)
    }

    fn factor(&mut self) -> Result<Expr, QueryError> {
        if self.eat_kw("not") {
            self.enter()?;
            let e = self.factor()?;
            self.depth -= 1;
            return Ok(Expr::Not(Box::new(e)));
        }
        if self.eat(&Tok::LParen) {
            if self.peek_kw("select") {
                return Err(QueryError::unsupported(
                    "subqueries are not supported",
                    self.pos(),
                ));
            }
            let e = self.expr()?;
            self.expect(Tok::RParen, "`)`")?;
            return Ok(e);
        }
        self.predicate()
    }

    fn predicate(&mut self) -> Result<Expr, QueryError> {
        if matches!(self.peek(), Some(Tok::Str(_) | Tok::Num(_) | Tok::Param(_)))
            || self.peek_kw("true")
            || self.peek_kw("false")
        {
            return Err(QueryError::unsupported(
                "a condition must start with a column (column <op> value)",
                self.pos(),
            ));
        }
        let col = self.col_ref()?;
        self.predicates += 1;
        if self.predicates > super::MAX_PREDICATES {
            return Err(QueryError::too_complex(format!(
                "more than {} conditions",
                super::MAX_PREDICATES
            )));
        }
        let op = match self.peek() {
            Some(Tok::Eq) => Some(CmpOp::Eq),
            Some(Tok::Ne) => Some(CmpOp::Ne),
            Some(Tok::Lt) => Some(CmpOp::Lt),
            Some(Tok::Le) => Some(CmpOp::Le),
            Some(Tok::Gt) => Some(CmpOp::Gt),
            Some(Tok::Ge) => Some(CmpOp::Ge),
            _ => None,
        };
        if let Some(op) = op {
            self.i += 1;
            let value = self.operand()?;
            return Ok(Expr::Cmp { col, op, value });
        }
        if self.eat_kw("is") {
            let negated = self.eat_kw("not");
            self.expect_kw("null")?;
            return Ok(Expr::IsNull { col, negated });
        }
        let negated = self.eat_kw("not");
        if self.eat_kw("in") {
            self.expect(Tok::LParen, "`(`")?;
            if self.peek_kw("select") {
                return Err(QueryError::unsupported(
                    "subqueries are not supported",
                    self.pos(),
                ));
            }
            let mut values = Vec::new();
            loop {
                values.push(self.operand()?);
                if values.len() > MAX_IN_LIST {
                    return Err(QueryError::too_complex(format!(
                        "IN lists hold at most {MAX_IN_LIST} values"
                    )));
                }
                if !self.eat(&Tok::Comma) {
                    break;
                }
            }
            self.expect(Tok::RParen, "`)`")?;
            return Ok(Expr::In {
                col,
                values,
                negated,
            });
        }
        let ci = self.peek_kw("ilike");
        if self.eat_kw("like") || self.eat_kw("ilike") {
            let pattern = self.operand()?;
            if self.peek_kw("escape") {
                return Err(QueryError::unsupported(
                    "LIKE … ESCAPE is not supported (the escape character is the backslash)",
                    self.pos(),
                ));
            }
            return Ok(Expr::Like {
                col,
                pattern,
                negated,
                case_insensitive: ci,
            });
        }
        if self.eat_kw("between") {
            let lo = self.operand()?;
            self.expect_kw("and")?;
            let hi = self.operand()?;
            return Ok(Expr::Between {
                col,
                lo,
                hi,
                negated,
            });
        }
        Err(self.unexpected(if negated {
            "IN, LIKE, ILIKE or BETWEEN after NOT"
        } else {
            "a comparison (=, <>, <, <=, >, >=, IN, IS NULL, LIKE, ILIKE, BETWEEN)"
        }))
    }

    fn operand(&mut self) -> Result<Lit, QueryError> {
        let pos = self.pos();
        let value = match self.peek() {
            Some(Tok::Str(s)) => {
                let v = Operand::Str(s.clone());
                self.i += 1;
                v
            }
            Some(Tok::Num(n)) => {
                let v = Operand::Num {
                    text: n.clone(),
                    negative: false,
                };
                self.i += 1;
                v
            }
            Some(Tok::Minus) => {
                self.i += 1;
                match self.peek() {
                    Some(Tok::Num(n)) => {
                        let v = Operand::Num {
                            text: n.clone(),
                            negative: true,
                        };
                        self.i += 1;
                        v
                    }
                    _ => return Err(self.unexpected("a number after `-`")),
                }
            }
            Some(Tok::Param(n)) => {
                let v = Operand::Param(*n);
                self.i += 1;
                v
            }
            Some(Tok::Ident {
                name,
                quoted: false,
            }) => match name.as_str() {
                "true" => {
                    self.i += 1;
                    Operand::Bool(true)
                }
                "false" => {
                    self.i += 1;
                    Operand::Bool(false)
                }
                "null" => {
                    self.i += 1;
                    Operand::Null
                }
                "now" if self.t.get(self.i + 1).map(|t| &t.tok) == Some(&Tok::LParen) => {
                    self.i += 2;
                    self.expect(Tok::RParen, "`)`")?;
                    Operand::Now
                }
                "current_timestamp" => {
                    self.i += 1;
                    Operand::Now
                }
                "timestamp" | "timestamptz" => {
                    self.i += 1;
                    match self.peek() {
                        Some(Tok::Str(s)) => {
                            let v = Operand::Timestamp(s.clone());
                            self.i += 1;
                            v
                        }
                        _ => return Err(self.unexpected("a quoted timestamp after TIMESTAMP")),
                    }
                }
                other if self.t.get(self.i + 1).map(|t| &t.tok) == Some(&Tok::LParen) => {
                    return Err(QueryError::unsupported(
                        format!("function `{other}` is not allowed (only NOW())"),
                        pos,
                    ));
                }
                _ => {
                    return Err(QueryError::unsupported(
                        "the right-hand side must be a value or a $n parameter, not a column",
                        pos,
                    ));
                }
            },
            Some(Tok::LParen) => {
                return Err(QueryError::unsupported(
                    "subqueries and expressions are not supported as values",
                    pos,
                ));
            }
            _ => return Err(self.unexpected("a value")),
        };
        Ok(Lit { value, pos })
    }
}
