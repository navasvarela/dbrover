//! The names that say a secret follows them.

/// Words after which every string, to the end of the clause, is a secret: the passwords of roles
/// and logins, and the credentials of DuckDB's `CREATE SECRET` and of foreign servers' options.
/// MySQL's and ClickHouse's `IDENTIFIED` is one more, [`Introduces::Identified`].
const CLAUSE_WORDS: [&str; 8] = [
    "password",
    "secret",
    "token",
    "session_token",
    "key_id",
    "client_secret",
    "account_key",
    "connection_string",
];

/// How a longer name ends when the value given to it is a secret: `MASTER_PASSWORD`,
/// `s3_secret_access_key`, `motherduck_token`.
///
/// Endings, since a name that only holds one is often a column (`password_hint`, `token_count`),
/// and not every `_key`, which is how warehouses name the columns they join by (`date_key`).
const SECRET_ENDINGS: [&str; 12] = [
    "password",
    "passwd",
    "passphrase",
    "secret",
    "token",
    "access_key",
    "account_key",
    "api_key",
    "encryption_key",
    "master_key",
    "private_key",
    "secret_key",
];

/// What of the text after a name is a secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Introduces {
    /// Every string to the end of its clause.
    Clause,
    /// The same, after `IDENTIFIED`, whose value follows `BY`, `AS` or `USING`.
    Identified,
    /// The same, in `SET PASSWORD FOR "user"@"host" = …`, whose value follows `=`.
    Assignment,
    /// The one value given to it.
    Value,
}

/// What `word` says of the text after it, whatever its case.
pub(super) fn introduced_by(word: &str) -> Option<Introduces> {
    if word.eq_ignore_ascii_case("identified") {
        Some(Introduces::Identified)
    } else if CLAUSE_WORDS
        .iter()
        .any(|secret| secret.eq_ignore_ascii_case(word))
    {
        Some(Introduces::Clause)
    } else if ends_as_a_secret(word) {
        Some(Introduces::Value)
    } else {
        None
    }
}

fn ends_as_a_secret(word: &str) -> bool {
    SECRET_ENDINGS.iter().any(|ending| {
        word.len()
            .checked_sub(ending.len())
            .and_then(|start| word.get(start..))
            .is_some_and(|end| end.eq_ignore_ascii_case(ending))
    })
}

/// Whether `key` names a secret in a document: MongoDB's `pwd`, or a name that ends as one.
pub(super) fn is_secret_field(key: &str) -> bool {
    key.eq_ignore_ascii_case("pwd") || ends_as_a_secret(key)
}

/// Whether `key` names a secret in a connection string, as libpq, ODBC and Azure write them.
pub(super) fn is_secret_option(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    key == "pwd"
        || [
            "password",
            "passwd",
            "secret",
            "token",
            "accountkey",
            "accesskey",
        ]
        .iter()
        .any(|word| key.contains(word))
}
