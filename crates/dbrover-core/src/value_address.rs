//! Where one value of a table can be read again, for the value panel to read a value the
//! grid didn't keep whole (`docs/value-viewers.md`, "Size limits and lazy loading").

use crate::{Cell, TableName};

/// A table's column, in the row its primary key names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueAddress {
    pub table: TableName,
    pub column: String,
    /// The row's primary key, column by column in key order, as the grid loaded it.
    pub key: Vec<(String, Cell)>,
}
