//! Keeping secrets out of the history: the passwords in DDL, in connection strings, in the
//! arguments of functions that take one, in documents and in Redis's commands.
//!
//! The history is a plain file that outlives the statements in it, so a secret must never be
//! written there, whoever sends the statement. The scanner doesn't parse SQL, nor does it know
//! which database a statement is for; it finds strings, quoted names and comments well enough to
//! know which strings follow a word that introduces a secret, and errs on the side of hiding: a
//! string it can't be sure of is redacted.

mod calls;
mod fields;
mod finder;
mod names;
mod redis;
mod scanner;
mod text;

use std::borrow::Cow;
use std::ops::Range;

use finder::find_secrets;

/// What a secret is replaced with, inside its quotes. Not valid as a password anywhere it
/// matters: a statement put back from the history with it fails, or sets a password nobody
/// knows, rather than the old one.
const REDACTED: &str = "<redacted>";

/// The statement with its secrets replaced by `<redacted>`; borrowed when there are none.
pub fn redact_secrets(sql: &str) -> Cow<'_, str> {
    let mut secrets = Vec::new();
    find_secrets(sql, 0, &mut secrets);
    secrets.extend(fields::secret_fields(sql));
    secrets.extend(redis::secrets_in_command(sql));
    if secrets.is_empty() {
        return Cow::Borrowed(sql);
    }
    let mut redacted = String::with_capacity(sql.len());
    let mut copied = 0;
    for secret in merged(secrets) {
        redacted.push_str(&sql[copied..secret.start]);
        redacted.push_str(REDACTED);
        copied = secret.end;
    }
    redacted.push_str(&sql[copied..]);
    Cow::Owned(redacted)
}

/// `ranges` in order, those that overlap as one: a secret may be found in more than one way, such
/// as a field of a document that is itself in a string.
fn merged(mut ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
    ranges.sort_by_key(|range| range.start);
    let mut merged: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
    for range in ranges {
        match merged.last_mut() {
            Some(last) if range.start < last.end || range == *last => {
                last.end = last.end.max(range.end);
            }
            _ => merged.push(range),
        }
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_passwords_in_ddl() {
        let cases = [
            // PostgreSQL roles, with the clause's other options kept.
            (
                "CREATE ROLE app WITH LOGIN PASSWORD 's3cret' VALID UNTIL 'infinity'",
                "CREATE ROLE app WITH LOGIN PASSWORD '<redacted>' VALID UNTIL '<redacted>'",
            ),
            (
                "alter role app password 'it''s s3cret'",
                "alter role app password '<redacted>'",
            ),
            // SQL Server logins: the clause ends at the comma.
            (
                "CREATE LOGIN app WITH PASSWORD = N's3cret', CHECK_POLICY = OFF, DEFAULT_DATABASE = 'shop'",
                "CREATE LOGIN app WITH PASSWORD = N'<redacted>', CHECK_POLICY = OFF, DEFAULT_DATABASE = 'shop'",
            ),
            // MySQL and MariaDB, where a backslash escapes a quote.
            (
                "CREATE LOGIN [app] WITH PASSWORD = 0x0200A1B2C3D4FF HASHED, CHECK_POLICY = OFF",
                "CREATE LOGIN [app] WITH PASSWORD = 0x<redacted> HASHED, CHECK_POLICY = OFF",
            ),
            (
                "ALTER LOGIN [app] WITH PASSWORD = 0x0200a1 HASHED UNLOCK",
                "ALTER LOGIN [app] WITH PASSWORD = 0x<redacted> HASHED UNLOCK",
            ),
            (
                "EXEC [shop].sys.sp_executesql N'ALTER USER [c] WITH PASSWORD = N''it''''s s3cret'''",
                "EXEC [shop].sys.sp_executesql N'ALTER USER [c] WITH PASSWORD = N''<redacted>'''",
            ),
            (
                "CREATE USER `app`@`%` IDENTIFIED WITH caching_sha2_password AS '$A$005$abc' ACCOUNT LOCK",
                "CREATE USER `app`@`%` IDENTIFIED WITH caching_sha2_password AS '<redacted>' ACCOUNT LOCK",
            ),
            (
                "EXEC [shop].sys.sp_executesql N'CREATE USER [c] WITH PASSWORD = N''s3cret'', DEFAULT_SCHEMA = [s]'",
                "EXEC [shop].sys.sp_executesql N'CREATE USER [c] WITH PASSWORD = N''<redacted>'', DEFAULT_SCHEMA = [s]'",
            ),
            (
                "CREATE USER 'app'@'%' IDENTIFIED BY 'it\\'s s3cret'",
                "CREATE USER 'app'@'%' IDENTIFIED BY '<redacted>'",
            ),
            (
                "SET PASSWORD FOR 'app'@'%' = 's3cret'",
                "SET PASSWORD FOR '<redacted>'@'<redacted>' = '<redacted>'",
            ),
            // ClickHouse.
            (
                "CREATE USER app IDENTIFIED WITH sha256_password BY 's3cret'",
                "CREATE USER app IDENTIFIED WITH sha256_password BY '<redacted>'",
            ),
            // Strings in double quotes, as MySQL also writes them, beside names in them.
            (
                r#"CREATE USER "app"@"%" IDENTIFIED BY "s3cret" COMMENT "kept""#,
                r#"CREATE USER "app"@"%" IDENTIFIED BY "<redacted>" COMMENT "kept""#,
            ),
            (
                r#"ALTER USER app IDENTIFIED WITH caching_sha2_password BY "it\"s s3cret" REPLACE "0ld""#,
                r#"ALTER USER app IDENTIFIED WITH caching_sha2_password BY "<redacted>" REPLACE "<redacted>""#,
            ),
            (
                r#"SET PASSWORD FOR "app"@"%" = "s3cret""#,
                r#"SET PASSWORD FOR "app"@"%" = "<redacted>""#,
            ),
            (
                r#"ALTER ROLE "app" IN DATABASE "shop" PASSWORD 's3cret'"#,
                r#"ALTER ROLE "app" IN DATABASE "shop" PASSWORD '<redacted>'"#,
            ),
            // Dollar quotes, which PostgreSQL takes for any string.
            (
                "ALTER ROLE app PASSWORD $$s3cret$$",
                "ALTER ROLE app PASSWORD $$<redacted>$$",
            ),
            (
                "ALTER ROLE app PASSWORD $pw$s3cret$pw$ LOGIN",
                "ALTER ROLE app PASSWORD $pw$<redacted>$pw$ LOGIN",
            ),
            // DuckDB secrets and foreign servers' user mappings.
            (
                "CREATE SECRET s3 (TYPE s3, KEY_ID 'AKIA', SECRET 's3cret', REGION 'eu')",
                "CREATE SECRET s3 (TYPE s3, KEY_ID '<redacted>', SECRET '<redacted>', REGION '<redacted>')",
            ),
            (
                "CREATE USER MAPPING FOR app SERVER crm OPTIONS (user 'app', password 's3cret')",
                "CREATE USER MAPPING FOR app SERVER crm OPTIONS (user 'app', password '<redacted>')",
            ),
            // A function body is SQL too.
            (
                "DO $body$ BEGIN EXECUTE 'ALTER ROLE app PASSWORD ''s3cret'''; END $body$",
                "DO $body$ BEGIN EXECUTE '<redacted>'; END $body$",
            ),
        ];
        for (sql, expected) in cases {
            assert_eq!(redact_secrets(sql), expected, "{sql}");
        }
    }

    /// Names that end as a secret's does hide the one value given to them.
    #[test]
    fn redacts_the_value_of_a_secret_setting() {
        let cases = [
            // MySQL and MariaDB replication.
            (
                "CHANGE MASTER TO MASTER_HOST='db', MASTER_PASSWORD='s3cret', MASTER_PORT=3306",
                "CHANGE MASTER TO MASTER_HOST='db', MASTER_PASSWORD='<redacted>', MASTER_PORT=3306",
            ),
            (
                r#"CHANGE REPLICATION SOURCE TO SOURCE_PASSWORD = "s3cret", SOURCE_HOST = "db""#,
                r#"CHANGE REPLICATION SOURCE TO SOURCE_PASSWORD = "<redacted>", SOURCE_HOST = "db""#,
            ),
            // Redshift.
            (
                "COPY t FROM 's3://b/k' ACCESS_KEY_ID 'AKIA' SECRET_ACCESS_KEY 's3cret' REGION 'eu'",
                "COPY t FROM 's3://b/k' ACCESS_KEY_ID 'AKIA' SECRET_ACCESS_KEY '<redacted>' REGION 'eu'",
            ),
            // Snowflake.
            (
                "CREATE STAGE s CREDENTIALS=(AWS_KEY_ID='AKIA' AWS_SECRET_KEY='s3cret') COMMENT='kept'",
                "CREATE STAGE s CREDENTIALS=(AWS_KEY_ID='AKIA' AWS_SECRET_KEY='<redacted>') COMMENT='kept'",
            ),
            // DuckDB.
            (
                "SET s3_secret_access_key='s3cret'; SET s3_region='eu'",
                "SET s3_secret_access_key='<redacted>'; SET s3_region='eu'",
            ),
            (
                "SET GLOBAL motherduck_token TO \"s3cret\"",
                "SET GLOBAL motherduck_token TO \"<redacted>\"",
            ),
            (
                "ATTACH 'a.duckdb' AS a (ENCRYPTION_KEY 's3cret', TYPE duckdb)",
                "ATTACH 'a.duckdb' AS a (ENCRYPTION_KEY '<redacted>', TYPE duckdb)",
            ),
            (
                "SELECT * FROM f(api_key := 's3cret', client_secret => \"s3cret\", name => 'kept')",
                "SELECT * FROM f(api_key := '<redacted>', client_secret => \"<redacted>\", name => 'kept')",
            ),
            // A comparison holds the secret as an assignment does.
            (
                "SELECT id FROM users WHERE api_token <> 's3cret' AND name = 'kept'",
                "SELECT id FROM users WHERE api_token <> '<redacted>' AND name = 'kept'",
            ),
            (
                "EXEC sp_addlinkedsrvlogin @rmtuser = 'app', @rmtpassword = N's3cret'",
                "EXEC sp_addlinkedsrvlogin @rmtuser = 'app', @rmtpassword = N'<redacted>'",
            ),
        ];
        for (sql, expected) in cases {
            assert_eq!(redact_secrets(sql), expected, "{sql}");
        }
    }

    /// Functions whose secrets are known by their place alone.
    #[test]
    fn redacts_secret_arguments() {
        let cases = [
            (
                "SELECT * FROM s3('https://b/k.csv', 'AKIA', 's3cret') WHERE a = 'kept'",
                "SELECT * FROM s3('https://b/k.csv', 'AKIA', '<redacted>') WHERE a = 'kept'",
            ),
            (
                "INSERT INTO FUNCTION s3Cluster('c', concat('https://b/', 'k'), 'AKIA', 's3cret', 't0ken', 'CSV')",
                "INSERT INTO FUNCTION s3Cluster('c', concat('https://b/', 'k'), 'AKIA', '<redacted>', '<redacted>', 'CSV')",
            ),
            (
                "CREATE TABLE t (a Int8) ENGINE = MySQL('db:3306', 'shop', 'orders', 'app', 's3cret')",
                "CREATE TABLE t (a Int8) ENGINE = MySQL('db:3306', 'shop', 'orders', '<redacted>', '<redacted>')",
            ),
            (
                "CREATE DATABASE d ENGINE = PostgreSQL('db:5432', 'shop', 'app', 's3cret')",
                "CREATE DATABASE d ENGINE = PostgreSQL('db:5432', 'shop', 'app', '<redacted>')",
            ),
            (
                "SELECT * FROM remoteSecure('db', shop.orders, 'app', 's3cret')",
                "SELECT * FROM remoteSecure('db', shop.orders, 'app', '<redacted>')",
            ),
            (
                "CREATE TABLE t (k String) ENGINE = Redis('db:6379', 0, 's3cret') PRIMARY KEY (k)",
                "CREATE TABLE t (k String) ENGINE = Redis('db:6379', 0, '<redacted>') PRIMARY KEY (k)",
            ),
            (
                "SELECT * FROM azureBlobStorage('https://b', 'c', 'k.csv', 'account', 's3cret', 'CSV')",
                "SELECT * FROM azureBlobStorage('https://b', 'c', 'k.csv', 'account', '<redacted>', 'CSV')",
            ),
            (
                r#"db.changeUserPassword("app", "s3cret")"#,
                r#"db.changeUserPassword("app", "<redacted>")"#,
            ),
            (
                r#"db.getSiblingDB("admin").auth("app", 's3cret')"#,
                r#"db.getSiblingDB("admin").auth("app", '<redacted>')"#,
            ),
        ];
        for (sql, expected) in cases {
            assert_eq!(redact_secrets(sql), expected, "{sql}");
        }
    }

    /// MongoDB's commands, and JSON as a request's body or in a statement.
    #[test]
    fn redacts_secret_fields() {
        let cases = [
            (
                r#"db.createUser({user: "app", pwd: "it\"s s3cret", roles: ["read"]})"#,
                r#"db.createUser({user: "app", pwd: "<redacted>", roles: ["read"]})"#,
            ),
            (
                r#"db.runCommand({ updateUser: 'app', "pwd" : 's3cret' })"#,
                r#"db.runCommand({ updateUser: 'app', "pwd" : '<redacted>' })"#,
            ),
            (
                "PUT /_security/user/app\n{\"password\": \"s3cret\", \"roles\": [\"read\"]}",
                "PUT /_security/user/app\n{\"password\": \"<redacted>\", \"roles\": [\"read\"]}",
            ),
            (
                r#"INSERT INTO settings VALUES ('{"smtp_password": "s3cret", "port": 25}')"#,
                r#"INSERT INTO settings VALUES ('{"smtp_password": "<redacted>", "port": 25}')"#,
            ),
            // With a quote in it, the string may be a statement of its own, and all of it goes.
            (
                r#"INSERT INTO settings VALUES ('{"smtp_password": "it''s s3cret"}', 'kept')"#,
                "INSERT INTO settings VALUES ('<redacted>', 'kept')",
            ),
            (
                "SELECT {'api_key': 's3cret', 'name': 'kept'}",
                "SELECT {'api_key': '<redacted>', 'name': 'kept'}",
            ),
        ];
        for (sql, expected) in cases {
            assert_eq!(redact_secrets(sql), expected, "{sql}");
        }
    }

    #[test]
    fn redacts_passwords_in_redis_commands() {
        let cases = [
            ("AUTH s3cret", "AUTH <redacted>"),
            ("auth app \"s3 cret\"", "auth app <redacted>"),
            (
                "ACL SETUSER app on >s3cret <0ld #5e884898 ~cached:* +get",
                "ACL SETUSER app on ><redacted> <<redacted> #<redacted> ~cached:* +get",
            ),
            (
                "ACL SETUSER app \">s3 cret\" allkeys",
                "ACL SETUSER app \"><redacted>\" allkeys",
            ),
            (
                "CONFIG SET maxmemory 1gb requirepass s3cret",
                "CONFIG SET maxmemory 1gb requirepass <redacted>",
            ),
            (
                "SENTINEL SET main auth-pass s3cret",
                "SENTINEL SET main auth-pass <redacted>",
            ),
            (
                "HELLO 3 AUTH app s3cret SETNAME console",
                "HELLO 3 AUTH app <redacted> SETNAME console",
            ),
            (
                "MIGRATE db 6379 k 0 5000 AUTH s3cret",
                "MIGRATE db 6379 k 0 5000 AUTH <redacted>",
            ),
            (
                "MIGRATE db 6379 k 0 5000 AUTH2 app s3cret",
                "MIGRATE db 6379 k 0 5000 AUTH2 app <redacted>",
            ),
        ];
        for (command, expected) in cases {
            assert_eq!(redact_secrets(command), expected, "{command}");
        }
    }

    #[test]
    fn redacts_passwords_in_connection_strings() {
        let cases = [
            (
                "SELECT * FROM dblink('host=db user=app password=s3cret dbname=crm', 'SELECT 1')",
                "SELECT * FROM dblink('host=db user=app password=<redacted> dbname=crm', 'SELECT 1')",
            ),
            (
                "ATTACH 'host=db password = ''s3 cret''' AS crm (TYPE postgres)",
                "ATTACH 'host=db password = ''<redacted>''' AS crm (TYPE postgres)",
            ),
            (
                "SELECT 'Driver={SQL Server};Server=db;Uid=app;Pwd=s3cret;'",
                "SELECT 'Driver={SQL Server};Server=db;Uid=app;Pwd=<redacted>;'",
            ),
            (
                "ATTACH 'postgresql://app:s3cret@db:5432/crm?sslpassword=k3y&x=1' AS crm",
                "ATTACH 'postgresql://app:<redacted>@db:5432/crm?sslpassword=<redacted>&x=1' AS crm",
            ),
            (
                "SELECT * FROM azureBlobStorage('AccountName=a;AccountKey=s3cret==;', 'c', 'k.csv')",
                "SELECT * FROM azureBlobStorage('AccountName=a;AccountKey=<redacted>;', 'c', 'k.csv')",
            ),
        ];
        for (sql, expected) in cases {
            assert_eq!(redact_secrets(sql), expected, "{sql}");
        }
    }

    /// Names, comments and other literals that only look like secrets are left alone, and so
    /// is a statement without any.
    #[test]
    fn leaves_everything_else_as_it_is() {
        for sql in [
            "SELECT * FROM orders WHERE note = 'password reset'",
            "UPDATE \"users\" SET \"password\" = 'hash' WHERE \"id\" = '1'",
            "SELECT [password] FROM [users] WHERE id = '1'",
            "SELECT 1 -- password 'not a literal'\n, 'kept'",
            "/* secret */ SELECT 'kept', $1, a[1] FROM t",
            "SELECT 'https://example.com/path@v2', 'naïve' FROM t",
            "SELECT * FROM users WHERE password_hint = 'pet' AND token_count = '3'",
            "SELECT \"password_hint\", access_key FROM \"users\" WHERE date_key = '20261230'",
            "SELECT api_token FROM \"users\" WHERE name = 'app'",
            "SELECT s3, 'kept' FROM f('a', 'b', 'c')",
            "db.users.find({password_hint: \"pet\", tokens: \"3\"}, {pwd: 1})",
            "{\"token_count\": \"3\", \"passwordDigestor\": \"server\"}",
            "SET auth:app 'kept'",
            "ACL SETUSER app on nopass ~cached:* +get",
            "CONFIG SET maxmemory 1gb",
        ] {
            assert!(
                matches!(redact_secrets(sql), Cow::Borrowed(_)),
                "{sql} became {}",
                redact_secrets(sql)
            );
        }
    }

    /// Text the scanner can't make sense of still never panics, and an unclosed literal after
    /// a password word is hidden to the end.
    #[test]
    fn copes_with_broken_statements() {
        assert_eq!(
            redact_secrets("ALTER ROLE app PASSWORD 'never closed"),
            "ALTER ROLE app PASSWORD '<redacted>"
        );
        let statements = [
            "CREATE ROLE é PASSWORD E'pa\\'ss' VALID UNTIL 'ñ'; SELECT 'é=1 ü:pw@h'",
            "SELECT $é$ password 'x' $é$, $$ $$, $1, [n] FROM \"t\" -- é\n/* ü */ `a` 'pwd=é;'",
            "ATTACH 'postgres://é:ü@h/d?password=ñ' AS x, 'naïve=1 ñpassword=2'",
            "SET ñ_token = \"é\\\"ü\", s3('é', \"ü\", 'ñ'); {\"épwd\": \"ñ\\\\é\", 'pwd' : 'ü",
            "ACL SETUSER é >ñ \">ü é\" \"<\" > \"",
            "HELLO 3 AUTH é \"ñ ü",
            "CONFIG SET requirepass é masterauth",
        ];
        // Every prefix, cut at every character, so each construct is also seen unfinished.
        for sql in statements {
            for (end, _) in sql.char_indices() {
                let _ = redact_secrets(&sql[..end]);
            }
        }
    }
}
