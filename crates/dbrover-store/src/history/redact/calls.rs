//! Functions that take a secret as an argument with nothing beside it to say so: ClickHouse's
//! table functions and engines, and MongoDB's.

/// Where each function takes a secret, counted from 0.
///
/// ClickHouse tells `s3(url, key, secret, format)` from `s3(url, format, structure)` by the names
/// of its formats. Here the position alone decides, so the second loses its structure rather
/// than the first keeping its secret.
const SECRET_ARGUMENTS: [(&[&str], &[usize]); 7] = [
    // The secret key, then a session token where one is given.
    (
        &[
            "s3",
            "gcs",
            "oss",
            "cosn",
            "s3queue",
            "deltalake",
            "deltalakes3",
            "hudi",
            "iceberg",
            "icebergs3",
        ],
        &[2, 3],
    ),
    // The same after the cluster's name.
    (
        &[
            "s3cluster",
            "deltalakecluster",
            "hudicluster",
            "icebergcluster",
            "icebergs3cluster",
        ],
        &[3, 4],
    ),
    // `mysql(address, database, table, user, password)`, and one argument less where the table is
    // `database.table` or, for an engine, a whole database.
    (
        &[
            "remote",
            "remotesecure",
            "mysql",
            "postgresql",
            "materializedpostgresql",
            "mongodb",
        ],
        &[3, 4],
    ),
    // `Redis(address, database, password)`, an engine, and
    // `redis(address, key, structure, database, password)`.
    (&["redis"], &[2, 4]),
    (
        &[
            "azureblobstorage",
            "azurequeue",
            "deltalakeazure",
            "icebergazure",
        ],
        &[4],
    ),
    (&["azureblobstoragecluster"], &[5]),
    // MongoDB's `db.auth(user, password)` and `db.changeUserPassword(user, password)`.
    (&["auth", "changeuserpassword"], &[1]),
];

/// The arguments of `function` that are secrets, if any are.
pub(super) fn secret_arguments(function: &str) -> Option<&'static [usize]> {
    SECRET_ARGUMENTS
        .iter()
        .find(|(names, _)| names.iter().any(|name| name.eq_ignore_ascii_case(function)))
        .map(|(_, arguments)| *arguments)
}

/// A call the scanner is in, of a function that takes a secret.
#[derive(Debug)]
pub(super) struct Call {
    /// The parenthesis depth of its arguments.
    pub(super) depth: usize,
    /// The argument the scanner is at.
    pub(super) argument: usize,
    pub(super) secrets: &'static [usize],
}

impl Call {
    /// Whether a string at `depth` is one of the call's secrets.
    pub(super) fn is_at_secret(&self, depth: usize) -> bool {
        self.depth == depth && self.secrets.contains(&self.argument)
    }
}
