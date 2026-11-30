//! What a piece of SQL names, read with the dialect's lexer: deciding whether a constraint,
//! an index or a view names a column that was left out, and dropping a schema from names.

use std::collections::BTreeSet;

use crate::{Dialect, Token, TokenKind, tokenize};

/// The name an identifier token stands for: a quoted one without its quotes, a doubled
/// closing quote standing for one; a bare one as written. `None` for any other token.
pub(super) fn identifier(sql: &str, token: &Token, dialect: Dialect) -> Option<String> {
    let text = &sql[token.range.clone()];
    match token.kind {
        TokenKind::Word => Some(text.to_owned()),
        TokenKind::QuotedIdentifier => {
            let close = dialect.quoting().identifier_close;
            let mut chars = text.chars();
            chars.next();
            chars.next_back();
            Some(
                chars
                    .as_str()
                    .replace(&format!("{close}{close}"), &close.to_string()),
            )
        }
        _ => None,
    }
}

/// Every identifier in `sql`, lowercased, so that a column's name is found whatever case it
/// is written in. A keyword counts too: a column may be named like one, and an extra name
/// in the set only ever makes a check err towards "names it".
pub(super) fn identifiers(sql: &str, dialect: Dialect) -> BTreeSet<String> {
    tokenize(sql, dialect)
        .iter()
        .filter_map(|token| identifier(sql, token, dialect))
        .map(|name| name.to_lowercase())
        .collect()
}

/// The first of `columns` (lowercased) that `named` holds.
pub(super) fn first_named<'a>(
    named: &BTreeSet<String>,
    columns: impl IntoIterator<Item = &'a String>,
) -> Option<&'a String> {
    columns
        .into_iter()
        .find(|column| named.contains(&column.to_lowercase()))
}

/// `sql` without `schema.` before the names it qualifies, for DDL to run in another schema.
pub(super) fn unqualify(sql: &str, schema: &str, dialect: Dialect) -> String {
    let tokens = tokenize(sql, dialect);
    let mut out = String::with_capacity(sql.len());
    let mut index = 0;
    while let Some(token) = tokens.get(index) {
        let qualifies = identifier(sql, token, dialect).is_some_and(|name| name == schema)
            && tokens
                .get(index + 1)
                .is_some_and(|next| &sql[next.range.clone()] == ".");
        if qualifies {
            index += 2;
            continue;
        }
        out.push_str(&sql[token.range.clone()]);
        index += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_names_quoted_or_not() {
        let named = identifiers(
            "CHECK (\"Tenant\" > 0 AND total >= `sub`)",
            Dialect::Postgres,
        );
        assert!(named.contains("tenant"));
        assert!(named.contains("total"));
        let mysql = identifiers("KEY `idx` (`tenant_id`,`id`)", Dialect::Mysql);
        assert!(mysql.contains("tenant_id"));
        let sqlserver = identifiers("CHECK ([a]]b] > 0)", Dialect::SqlServer);
        assert!(sqlserver.contains("a]b"));
    }

    #[test]
    fn unqualifies_only_the_schema() {
        assert_eq!(
            unqualify(
                "ALTER TABLE public.orders ADD CONSTRAINT f FOREIGN KEY (c) REFERENCES public.customers(id)",
                "public",
                Dialect::Postgres
            ),
            "ALTER TABLE orders ADD CONSTRAINT f FOREIGN KEY (c) REFERENCES customers(id)"
        );
        assert_eq!(
            unqualify(
                "CREATE INDEX i ON [sales].[orders] (a)",
                "sales",
                Dialect::SqlServer
            ),
            "CREATE INDEX i ON [orders] (a)"
        );
        assert_eq!(
            unqualify(
                "SELECT other.public FROM other.t",
                "public",
                Dialect::Postgres
            ),
            "SELECT other.public FROM other.t"
        );
    }
}
