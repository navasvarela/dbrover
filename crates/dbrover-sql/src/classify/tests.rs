//! The rules, a few cases each. The per-dialect corpus in `tests/classify/` holds many more.

use std::collections::BTreeSet;

use super::*;

use StatementKind::{Admin, Read, Schema, Write};

#[test]
fn refuses_to_guess() {
    for dialect in Dialect::ALL {
        assert_eq!(classify("", dialect), Err(Unclassified::Empty));
        assert_eq!(
            classify("  -- nothing\n", dialect),
            Err(Unclassified::Empty)
        );
        assert_eq!(
            classify("SELECT 1; DELETE FROM t", dialect),
            Err(Unclassified::Several(2))
        );
        assert!(matches!(
            classify("SELEC * FROM t", dialect),
            Err(Unclassified::Unparseable(_))
        ));
    }
}

#[test]
fn the_most_demanding_part_decides() {
    let cases = [
        (
            "WITH gone AS (DELETE FROM t RETURNING *) SELECT * FROM gone",
            Write,
        ),
        ("EXPLAIN ANALYZE CREATE TABLE t AS SELECT 1", Schema),
        ("SELECT pg_terminate_backend(42)", Admin),
        (
            "SELECT * FROM t WHERE x = set_config('a', 'b', true)",
            Admin,
        ),
        ("SELECT pg_catalog.PG_CANCEL_BACKEND(42)", Admin),
        ("SELECT \"set_config\"('a', 'b', true)", Admin),
        ("SELECT \"SET_CONFIG\"('a', 'b', true)", Read),
        ("CALL tidy_up()", Admin),
    ];
    for (sql, expected) in cases {
        assert_eq!(classify(sql, Dialect::Postgres), Ok(expected), "{sql}");
    }
}

/// Text a database could read as another statement than the one classified, for want of
/// agreement on where a comment or a string ends.
#[test]
fn refuses_text_that_can_be_read_two_ways() {
    let cases = [
        // A carriage return ends a line comment for some databases only.
        (Dialect::DuckDb, "SELECT 1 --\r; COPY t TO 'f'"),
        (
            Dialect::Cassandra,
            "--\rTRUNCATE t /*\nSELECT * FROM t -- */",
        ),
        // Block comments nest in DuckDB, and end at the first `*/` in Trino.
        (Dialect::DuckDb, "/* /* */ SELECT 1 -- */ COPY t TO 'f'"),
        (Dialect::Trino, "SELECT 1 /* /* */ , f() /* */ */"),
        // `E'\''` is one string in DuckDB.
        (Dialect::DuckDb, r"SELECT E'\'' ; COPY t TO $$f$$ --'"),
        // DuckDB reads a next-line character as part of a name, and so the `$$` after it.
        (
            Dialect::DuckDb,
            "SELECT 1 LIKE\u{85}$$b$; COPY t TO 'f'; SELECT 1 LIKE\u{85}$$b$",
        ),
        // A no-break space after the dashes doesn't make them a comment in MySQL.
        (Dialect::Mysql, "SELECT 1 --\u{a0}+ f()"),
        // MySQL and MariaDB run what is in these comments.
        (Dialect::Mysql, "SELECT 1 /*! + f() */"),
        (Dialect::Mysql, "/*!999999 SELECT 1 AS */ DELETE FROM t"),
        (Dialect::Mysql, "SELECT 1 /*M! ; DELETE FROM t */"),
        (Dialect::Mysql, "SELECT 1 /*m!100100 ; DELETE FROM t */"),
        // A backslash escapes the quote on Redshift, and on a PostgreSQL told so.
        (
            Dialect::Postgres,
            r"SELECT 'a\'' ; COMMIT; DELETE FROM t; --'",
        ),
    ];
    for (dialect, sql) in cases {
        let read = classify(sql, dialect);
        assert!(
            matches!(read, Err(Unclassified::Ambiguous(_))),
            "{dialect:?}: {sql:?} is {read:?}"
        );
    }
}

/// What looks like the cases above but can only be read one way.
#[test]
fn reads_comments_and_strings_every_reader_agrees_on() {
    let cases = [
        (Dialect::Postgres, "-- one\r\nSELECT 1 -- two\r\n"),
        (Dialect::DuckDb, "/* a */ SELECT 1 /* it's */ -- it's"),
        (Dialect::Postgres, "/* a /* b */ c */ SELECT 1"),
        (Dialect::DuckDb, "SELECT 'it''s', \"a\"\"b\", $$ -- $$"),
        (Dialect::Postgres, r"SELECT E'it\'s', 'C:\dir', $q$ '$q$"),
        (
            Dialect::Postgres,
            r"SELECT * FROM t WHERE a LIKE 'x\_' ESCAPE '\'",
        ),
        (
            Dialect::Postgres,
            r"SELECT * FROM t WHERE a LIKE 'x' ESCAPE '\' OR b LIKE 'y' ESCAPE '\'",
        ),
        (
            Dialect::Mysql,
            r#"SELECT 'O\'Brien', "a\"b", `c``d` FROM t # it's"#,
        ),
        (Dialect::Mysql, "SELECT /*+ MAX_EXECUTION_TIME(10) */ 1"),
        (Dialect::Mysql, "SELECT 1 AS $$, '$$ -- ' FROM t"),
        (
            Dialect::SqlServer,
            "SELECT [a]]b], N'it''s' /* a /* b */ c */ FROM t",
        ),
        (Dialect::BigQuery, r"SELECT '''it's''', r'\d' # it's"),
        (Dialect::Snowflake, "SELECT $$ it's $$ // it's"),
        (Dialect::ClickHouse, r"SELECT 'it\'s', `a b` FROM t"),
        (Dialect::Mysql, "SELECT 'a\u{a0}b' -- \u{a0}c"),
        (Dialect::DuckDb, "SELECT 'a\u{a0}b' --\u{a0}c"),
    ];
    for (dialect, sql) in cases {
        assert_eq!(classify(sql, dialect), Ok(Read), "{dialect:?}: {sql:?}");
    }
}

#[test]
fn finds_a_function_wherever_it_is_called() {
    let cases = [
        (
            "SELECT * FROM pg_stat_activity a, pg_terminate_backend(a.pid)",
            Admin,
        ),
        ("SELECT * FROM dblink_exec('c', 'DELETE FROM t')", Admin),
        ("SELECT dblink_send_query('c', 'DELETE FROM t')", Admin),
        ("SELECT * FROM t, LATERAL pg_read_file(t.name)", Admin),
        ("SELECT pg_ls_waldir()", Admin),
        ("SELECT pg_advisory_lock(1)", Admin),
        ("SELECT pg_stat_reset()", Admin),
        ("SELECT * FROM aws_lambda.invoke('f', '{}')", Admin),
        ("SELECT table_to_xml('other.t', true, false, '')", Admin),
        ("SELECT * FROM generate_series(1, 3)", Read),
        ("SELECT lo_get(1)", Read),
        ("SELECT dblinked FROM t", Read),
        ("SELECT app.invoke(1)", Read),
    ];
    for (sql, expected) in cases {
        assert_eq!(classify(sql, Dialect::Postgres), Ok(expected), "{sql}");
    }
}

/// Some functions run the SQL in their first argument, so what that does is what they do.
#[test]
fn reads_the_sql_a_function_runs() {
    let cases = [
        (
            "SELECT * FROM crosstab('SELECT a, b, c FROM t') AS x(a int, b int)",
            Read,
        ),
        ("SELECT query_to_xml('SELECT 1', true, false, '')", Read),
        (
            "SELECT query_to_xml('SELECT pg_terminate_backend(1)', true, false, '')",
            Admin,
        ),
        (
            "SELECT * FROM crosstab($$ SELECT set_config('a', 'b', true) $$) AS x(a int)",
            Admin,
        ),
        (
            "SELECT * FROM crosstab('SELECT a, b, c FROM t', 'SELECT DISTINCT b FROM t') AS x(a int)",
            Read,
        ),
        (
            "SELECT * FROM crosstab('SELECT a, b, c FROM t', 2) AS x(a int)",
            Read,
        ),
        (
            "SELECT * FROM crosstab('SELECT 1, 1, 1', 'SELECT pg_terminate_backend(1)') AS x(a int)",
            Admin,
        ),
        (
            "SELECT * FROM crosstab('SELECT 1, 1, 1', t.sql) AS x(a int)",
            Admin,
        ),
        (
            "SELECT ts_rewrite('a'::tsquery, 'SELECT pg_terminate_backend(1), 1')",
            Admin,
        ),
        (
            "SELECT * FROM connectby('(SELECT pg_terminate_backend(1) AS k, 1 AS p) t', 'k', 'p', '1', 0) AS x(k int)",
            Admin,
        ),
        ("SELECT * FROM ts_stat('DELETE FROM t')", Write),
        ("SELECT * FROM ts_stat('SELECT 1; DELETE FROM t')", Admin),
        ("SELECT query_to_xml(t.sql, true, false, '') FROM t", Admin),
    ];
    for (sql, expected) in cases {
        assert_eq!(classify(sql, Dialect::Postgres), Ok(expected), "{sql}");
    }
    assert_eq!(
        schemas(
            "SELECT query_to_xml('SELECT * FROM secret.users', true, false, '')",
            Dialect::Postgres
        ),
        known(&[("secret", false)], false)
    );
}

/// Each level is read on its own, so the parser's limit on nesting doesn't bound them together.
#[test]
fn stops_reading_sql_nested_in_sql() {
    let nested = |levels: usize| {
        (0..levels).fold("SELECT 1".to_owned(), |sql, level| {
            format!("SELECT query_to_xml($q{level}${sql}$q{level}$, true, false, '')")
        })
    };
    assert_eq!(classify(&nested(2), Dialect::Postgres), Ok(Read));
    assert_eq!(classify(&nested(3_000), Dialect::Postgres), Ok(Admin));
}

fn schemas(sql: &str, dialect: Dialect) -> NamedSchemas {
    analyze(sql, dialect)
        .unwrap_or_else(|error| panic!("{sql}: {error}"))
        .schemas
}

fn known(qualified: &[(&str, bool)], unqualified: bool) -> NamedSchemas {
    NamedSchemas::Known {
        qualified: qualified
            .iter()
            .map(|(value, quoted)| NamePart {
                value: (*value).to_owned(),
                quoted: *quoted,
            })
            .collect::<BTreeSet<_>>(),
        unqualified,
    }
}

#[test]
fn finds_the_schemas_a_statement_names() {
    let cases = [
        ("SELECT 1", known(&[], false)),
        ("SELECT count(*) FROM orders", known(&[], true)),
        (
            "SELECT * FROM shop.orders o JOIN \"Billing\".invoices i ON o.id = i.order_id",
            known(&[("shop", false), ("Billing", true)], false),
        ),
        (
            "SELECT * FROM shop.orders WHERE id IN (SELECT id FROM audit.log)",
            known(&[("shop", false), ("audit", false)], false),
        ),
        ("SELECT other.f(1)", known(&[("other", false)], false)),
        (
            "SELECT * FROM other.series(1, 3)",
            known(&[("other", false)], false),
        ),
        (
            "WITH recent AS (SELECT * FROM shop.orders) SELECT * FROM recent",
            known(&[("shop", false)], false),
        ),
        (
            "WITH gone AS (DELETE FROM shop.orders RETURNING *) SELECT * FROM gone",
            known(&[("shop", false)], false),
        ),
        (
            "INSERT INTO archive.orders SELECT * FROM shop.orders",
            known(&[("archive", false), ("shop", false)], false),
        ),
        (
            "UPDATE shop.orders SET x = 1",
            known(&[("shop", false)], false),
        ),
        (
            "CREATE TABLE shop.t (id int)",
            known(&[("shop", false)], false),
        ),
        ("ALTER TABLE t ADD COLUMN c int", known(&[], true)),
        (
            "DROP TABLE shop.t, archive.t",
            known(&[("shop", false), ("archive", false)], false),
        ),
        ("DROP SCHEMA shop", known(&[("shop", false)], false)),
        (
            "COMMENT ON COLUMN shop.t.c IS 'x'",
            known(&[("shop", false)], false),
        ),
        ("TRUNCATE shop.t", known(&[("shop", false)], false)),
        ("CREATE DATABASE other", NamedSchemas::Unknown),
        ("GRANT SELECT ON shop.t TO someone", NamedSchemas::Unknown),
        ("CALL shop.tidy_up()", NamedSchemas::Unknown),
    ];
    for (sql, expected) in cases {
        assert_eq!(schemas(sql, Dialect::Postgres), expected, "{sql}");
    }
}

#[test]
fn reads_each_dialects_qualified_names() {
    assert_eq!(
        schemas("SELECT * FROM `shop`.orders", Dialect::Mysql),
        known(&[("shop", true)], false)
    );
    assert_eq!(
        schemas("SELECT * FROM erp.[dbo].orders", Dialect::SqlServer),
        known(&[("dbo", true)], false)
    );
    assert_eq!(
        schemas("SELECT * FROM main.orders", Dialect::Sqlite),
        known(&[("main", false)], false)
    );
}
