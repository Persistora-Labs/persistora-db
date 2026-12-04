use super::*;
use serde_json::json;

fn ok(sql: &str) -> Plan {
    compile(sql, &[]).unwrap_or_else(|e| panic!("{sql}: {e}"))
}

fn err(sql: &str) -> QueryError {
    compile(sql, &[]).expect_err(sql)
}

fn names(p: &Plan) -> Vec<&str> {
    p.columns.iter().map(|c| c.name.as_str()).collect()
}

#[test]
fn the_documented_example_compiles() {
    let p = ok("SELECT content, confidence, valid_from
                FROM memories
                WHERE entity = 'customer-123'
                  AND attribute = 'billing_preference'
                ORDER BY valid_from DESC
                LIMIT 10;");
    assert_eq!(p.table, Table::Memories);
    assert_eq!(names(&p), ["content", "confidence", "valid_from"]);
    assert_eq!(p.limit, 10);
    // valid_from DESC, then the key `id` for a total order.
    assert_eq!(p.order_by.len(), 2);
    assert!(matches!(p.order_by[0], (OrderKey::Output(2), true)));
    assert!(matches!(&p.order_by[1], (OrderKey::Column(c), false) if c.name == "id"));
    let Some(Filter::And(a, b)) = &p.filter else {
        panic!("{:?}", p.filter)
    };
    assert!(
        matches!(&**a, Filter::Cmp { col, op: Cmp::Eq, value: Value::Text(v) } if col.sql == "m.fact_entity" && v == "customer-123")
    );
    assert!(matches!(&**b, Filter::Cmp { col, .. } if col.sql == "m.fact_attribute"));
}

#[test]
fn star_aliases_qualifiers_and_defaults() {
    let p = ok("select * from memories");
    assert_eq!(p.columns.len(), Table::Memories.columns().len());
    assert_eq!(p.limit, DEFAULT_LIMIT);
    assert_eq!(p.offset, 0);
    let p = ok("SELECT m.id AS memory, m.content text_of FROM memories m WHERE m.version >= 2");
    assert_eq!(names(&p), ["memory", "text_of"]);
    let p = ok("SELECT \"content\" FROM \"memories\"");
    assert_eq!(names(&p), ["content"]);
    assert!(
        err("SELECT x.id FROM memories m")
            .message
            .contains("unknown table or alias")
    );
    // Quoted identifiers are case-sensitive and never keywords.
    assert!(
        err("SELECT \"Content\" FROM memories")
            .message
            .contains("unknown column")
    );
}

#[test]
fn every_table_is_queryable_and_keys_order_totally() {
    for t in TABLES {
        let p = ok(&format!("SELECT * FROM {}", t.name()));
        assert_eq!(p.table, *t);
        assert_eq!(p.order_by.len(), t.key().len(), "{}", t.name());
    }
}

#[test]
fn aggregates_and_group_by() {
    let p = ok(
        "SELECT memory_type, count(*) AS n, avg(confidence), max(created_at) FROM memories GROUP BY memory_type ORDER BY n DESC",
    );
    assert!(p.aggregate);
    assert_eq!(
        names(&p),
        ["memory_type", "n", "avg_confidence", "max_created_at"]
    );
    assert_eq!(p.columns[1].ty, ColType::Integer);
    assert_eq!(p.columns[2].ty, ColType::Float);
    assert_eq!(p.columns[3].ty, ColType::Timestamp);
    // ORDER BY n DESC, then the group column for a total order.
    assert_eq!(
        p.order_by,
        vec![(OrderKey::Output(1), true), (OrderKey::Output(0), false)]
    );
    let p = ok("SELECT count(*) FROM audit_events WHERE outcome = 'denied'");
    assert!(p.aggregate && p.group_by.is_empty() && p.order_by.is_empty());

    assert!(
        err("SELECT content, count(*) FROM memories")
            .message
            .contains("GROUP BY")
    );
    assert!(
        err("SELECT * FROM memories GROUP BY memory_type")
            .message
            .contains("SELECT *")
    );
    assert!(
        err("SELECT sum(content) FROM memories")
            .message
            .contains("numeric")
    );
    assert!(
        err("SELECT min(id) FROM memories")
            .message
            .contains("not defined")
    );
    assert_eq!(err("SELECT max(*) FROM memories").code, "invalid_query");
    assert!(
        err("SELECT memory_type, count(*) FROM memories GROUP BY memory_type ORDER BY content")
            .message
            .contains("result column")
    );
    assert_eq!(
        err("SELECT count(DISTINCT id) FROM memories").code,
        "unsupported_query"
    );
    assert_eq!(
        err("SELECT memory_type FROM memories GROUP BY memory_type HAVING count(*) > 1").code,
        "unsupported_query"
    );
}

#[test]
fn predicates_are_typed() {
    let p = ok(
        "SELECT id FROM memories WHERE memory_type IN ('semantic', 'episodic') AND NOT (confidence < 0.5 OR importance BETWEEN 0 AND 0.2) AND valid_to IS NULL AND content ILIKE '%invoice%' AND created_at > now() AND valid_from <= TIMESTAMP '2026-01-01' AND version <> -1",
    );
    assert!(p.filter.is_some());
    let p = ok("SELECT id FROM agents WHERE disabled = false AND role <> 'admin'");
    assert!(p.filter.is_some());

    for (sql, needle) in [
        (
            "SELECT id FROM memories WHERE confidence = 'high'",
            "number",
        ),
        ("SELECT id FROM memories WHERE version = 1.5", "integer"),
        ("SELECT id FROM memories WHERE id = 'not-a-uuid'", "UUID"),
        (
            "SELECT id FROM memories WHERE id > '00000000-0000-0000-0000-000000000000'",
            "only =",
        ),
        (
            "SELECT id FROM memories WHERE memory_type = 'semantik'",
            "one of",
        ),
        (
            "SELECT id FROM memories WHERE valid_from > 'yesterday'",
            "timestamp",
        ),
        ("SELECT id FROM memories WHERE content = NULL", "IS NULL"),
        (
            "SELECT id FROM memories WHERE version LIKE '1%'",
            "text column",
        ),
        ("SELECT id FROM memories WHERE content = now()", "NOW()"),
        ("SELECT id FROM agents WHERE disabled = 1", "boolean"),
    ] {
        let e = err(sql);
        assert_eq!(e.code, "invalid_query", "{sql}");
        assert!(e.message.contains(needle), "{sql}: {}", e.message);
    }
}

#[test]
fn parameters_are_bound_and_typed() {
    let id = "01938a55-0000-7000-8000-000000000001";
    let p = compile(
        "SELECT content FROM memories WHERE entity = $1 AND confidence >= $2 AND id <> $3 AND valid_from < $4",
        &[json!("customer-1'; DROP TABLE memories; --"), json!(0.7), json!(id), json!("2026-12-01T00:00:00Z")],
    )
    .expect("compile");
    let Some(Filter::And(left, _)) = &p.filter else {
        panic!()
    };
    let Filter::And(left, _) = &**left else {
        panic!()
    };
    let Filter::And(first, _) = &**left else {
        panic!()
    };
    // The injection attempt is an ordinary bound text value.
    assert!(
        matches!(&**first, Filter::Cmp { value: Value::Text(v), .. } if v.contains("DROP TABLE"))
    );

    let e =
        compile("SELECT id FROM memories WHERE entity = $2", &[json!("a")]).expect_err("missing");
    assert!(e.message.contains("$2"));
    let e = compile("SELECT id FROM memories", &[json!("unused")]).expect_err("unused");
    assert!(e.message.contains("not used"));
    let e = compile("SELECT id FROM memories WHERE entity = $1", &[json!(null)]).expect_err("null");
    assert!(e.message.contains("IS NULL"));
    let e = compile(
        "SELECT id FROM memories WHERE version = $1",
        &[json!({"a": 1})],
    )
    .expect_err("object");
    assert_eq!(e.code, "invalid_query");
    let many: Vec<_> = (0..=MAX_PARAMS).map(|i| json!(i)).collect();
    assert_eq!(
        compile("SELECT id FROM memories", &many)
            .expect_err("many")
            .code,
        "query_too_complex"
    );
}

#[test]
fn only_one_read_only_select_over_allowlisted_tables() {
    for (sql, code) in [
        ("DELETE FROM memories", "unsupported_query"),
        ("UPDATE memories SET content = 'x'", "unsupported_query"),
        ("INSERT INTO memories VALUES (1)", "unsupported_query"),
        ("DROP TABLE memories", "unsupported_query"),
        ("TRUNCATE memories", "unsupported_query"),
        ("SET ROLE postgres", "unsupported_query"),
        ("COPY memories TO '/tmp/x'", "unsupported_query"),
        ("WITH x AS (SELECT 1) SELECT * FROM x", "unsupported_query"),
        ("EXPLAIN SELECT * FROM memories", "unsupported_query"),
        (
            "SELECT * FROM memories; DELETE FROM memories",
            "invalid_query",
        ),
        (
            "SELECT * FROM memories; SELECT * FROM agents",
            "invalid_query",
        ),
        ("SELECT * FROM pg_catalog.pg_authid", "unsupported_query"),
        ("SELECT * FROM pg_authid", "invalid_query"),
        (
            "SELECT * FROM information_schema.tables",
            "unsupported_query",
        ),
        ("SELECT * FROM api_keys", "invalid_query"),
        ("SELECT * FROM tenants", "invalid_query"),
        ("SELECT * FROM memory_relations", "invalid_query"),
        (
            "SELECT * FROM memories m JOIN agents a ON a.id = m.agent_id",
            "unsupported_query",
        ),
        ("SELECT * FROM memories, agents", "unsupported_query"),
        (
            "SELECT * FROM (SELECT * FROM memories) s",
            "unsupported_query",
        ),
        (
            "SELECT * FROM memories WHERE id IN (SELECT id FROM memories)",
            "unsupported_query",
        ),
        (
            "SELECT * FROM memories UNION SELECT * FROM memories",
            "unsupported_query",
        ),
        ("SELECT * FROM memories FOR UPDATE", "unsupported_query"),
        ("SELECT pg_sleep(10) FROM memories", "unsupported_query"),
        (
            "SELECT id FROM memories WHERE content = pg_read_file('/etc/passwd')",
            "unsupported_query",
        ),
        (
            "SELECT id FROM memories WHERE lower(content) = 'x'",
            "unsupported_query",
        ),
        ("SELECT version()", "unsupported_query"),
        ("SELECT 1", "unsupported_query"),
        (
            "SELECT id FROM memories WHERE agent_id = id",
            "unsupported_query",
        ),
        ("SELECT id FROM memories WHERE 1 = 1", "unsupported_query"),
        (
            "SELECT DISTINCT memory_type FROM memories",
            "unsupported_query",
        ),
        (
            "SELECT id FROM memories ORDER BY id NULLS FIRST",
            "unsupported_query",
        ),
        (
            "SELECT id FROM memories WHERE content LIKE 'a' ESCAPE '!'",
            "unsupported_query",
        ),
        ("SELECT embedding FROM memories", "invalid_query"),
        ("SELECT tenant_id FROM memories", "invalid_query"),
        ("SELECT key_hash FROM agents", "invalid_query"),
        ("SELECT details FROM audit_events", "invalid_query"),
        ("SELECT metadata FROM memories", "invalid_query"),
        (
            "SELECT id FROM memories WHERE content = E'\\x00'",
            "invalid_query",
        ),
        (
            "SELECT id FROM memories WHERE content = $$x$$",
            "invalid_query",
        ),
        ("SELECT id::text FROM memories", "invalid_query"),
        ("", "invalid_query"),
    ] {
        let e = err(sql);
        assert_eq!(e.code, code, "{sql}: {e}");
    }
}

#[test]
fn limits() {
    assert_eq!(
        ok("SELECT id FROM memories LIMIT 1000 OFFSET 10000").limit,
        1000
    );
    for sql in [
        "SELECT id FROM memories LIMIT 0",
        "SELECT id FROM memories LIMIT 1001",
        "SELECT id FROM memories OFFSET 10001",
        "SELECT id FROM memories LIMIT -1",
    ] {
        assert_eq!(err(sql).code, "invalid_query", "{sql}");
    }
    let deep = format!(
        "SELECT id FROM memories WHERE {}version = 1{}",
        "(".repeat(40),
        ")".repeat(40)
    );
    assert_eq!(err(&deep).code, "query_too_complex");
    let nots = format!(
        "SELECT id FROM memories WHERE {}version = 1",
        "NOT ".repeat(40)
    );
    assert_eq!(err(&nots).code, "query_too_complex");
    let many = format!(
        "SELECT id FROM memories WHERE {}",
        vec!["version = 1"; MAX_PREDICATES + 1].join(" OR ")
    );
    assert_eq!(err(&many).code, "query_too_complex");
    let in_list = format!(
        "SELECT id FROM memories WHERE version IN ({})",
        (0..=MAX_IN_LIST)
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(",")
    );
    assert_eq!(err(&in_list).code, "query_too_complex");
    let cols = format!(
        "SELECT {} FROM memories",
        vec!["id"; MAX_SELECT_ITEMS + 1].join(",")
    );
    assert_eq!(err(&cols).code, "query_too_complex");
    let order = "SELECT id FROM memories ORDER BY id, content, version, source, user_id";
    assert_eq!(err(order).code, "query_too_complex");
    let like = format!(
        "SELECT id FROM memories WHERE content LIKE '{}'",
        "a".repeat(MAX_LIKE_PATTERN + 1)
    );
    assert_eq!(err(&like).code, "query_too_complex");
    assert_eq!(
        err(&format!(
            "SELECT id FROM memories WHERE content = '{}'",
            "a".repeat(MAX_SQL_BYTES)
        ))
        .code,
        "query_too_complex"
    );
}

#[test]
fn order_by_positions_aliases_and_hidden_columns() {
    let p = ok("SELECT content AS c, version FROM memories ORDER BY 2 DESC, c");
    assert_eq!(p.order_by[0], (OrderKey::Output(1), true));
    assert_eq!(p.order_by[1], (OrderKey::Output(0), false));
    let p = ok("SELECT content FROM memories ORDER BY created_at");
    assert!(matches!(&p.order_by[0], (OrderKey::Column(c), false) if c.name == "created_at"));
    // Key already present: no duplicate tie-breaker.
    let p = ok("SELECT id FROM memories ORDER BY id DESC");
    assert_eq!(p.order_by, vec![(OrderKey::Output(0), true)]);
    assert!(
        err("SELECT id FROM memories ORDER BY 3")
            .message
            .contains("position")
    );
}

#[test]
fn timestamps_accept_common_forms() {
    for s in [
        "2026-01-02T03:04:05Z",
        "2026-01-02T03:04:05+02:00",
        "2026-01-02 03:04:05",
        "2026-01-02",
    ] {
        ok(&format!("SELECT id FROM memories WHERE created_at > '{s}'"));
    }
}

#[test]
fn errors_carry_positions() {
    let e = err("SELECT id FROM memories WHERE nope = 1");
    assert_eq!(e.position, Some(30));
    let e = err("SELECT id FROM nowhere");
    assert_eq!(e.position, Some(15));
}

mod prop {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2000))]

        /// Arbitrary input never panics and never compiles to anything but a plan over
        /// an allowlisted table.
        #[test]
        fn arbitrary_text_never_panics(s in "\\PC{0,200}") {
            if let Ok(p) = compile(&s, &[]) {
                prop_assert!(TABLES.contains(&p.table));
            }
        }

        /// SQL-shaped noise (keywords, punctuation, literals) never panics.
        #[test]
        fn sql_shaped_noise_never_panics(parts in proptest::collection::vec(prop_oneof![
            Just("SELECT"), Just("FROM"), Just("WHERE"), Just("memories"), Just("agents"),
            Just("id"), Just("content"), Just("*"), Just(","), Just("("), Just(")"), Just("="),
            Just("'x'"), Just("1"), Just("$1"), Just("AND"), Just("OR"), Just("NOT"),
            Just("IN"), Just("IS"), Just("NULL"), Just("ORDER"), Just("BY"), Just("GROUP"),
            Just("count"), Just("LIMIT"), Just(";"), Just("--"), Just("now()"), Just("."),
        ], 0..40)) {
            let s = parts.join(" ");
            let _ = compile(&s, &[serde_json::json!("x")]);
        }

        /// Any string literal round-trips as a bound value, never as SQL.
        #[test]
        fn string_literals_are_values(v in "[^\\x00]{0,64}") {
            let quoted = v.replace('\'', "''");
            let p = compile(&format!("SELECT id FROM memories WHERE content = '{quoted}'"), &[]).unwrap();
            let bound = match p.filter {
                Some(Filter::Cmp { value: Value::Text(t), .. }) => Some(t),
                _ => None,
            };
            prop_assert_eq!(bound, Some(v));
        }
    }
}
