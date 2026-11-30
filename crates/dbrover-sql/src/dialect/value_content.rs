//! What each database's type names hold, for the value panel to choose a viewer, and how
//! each writes bytes as text (`docs/value-viewers.md`, "How a value is recognised").

use dbrover_core::{BinarySpelling, HexCase, ValueContent};

use super::Dialect;
use super::value_kind::unwrap_clickhouse;

impl Dialect {
    /// What a column declared as `type_name` holds, as its driver names the type
    /// (`ColumnInfo::type_name`). [`ValueContent::Undeclared`] without a name, and
    /// [`ValueContent::Text`] for a type no other content describes.
    pub fn value_content(self, type_name: Option<&str>) -> ValueContent {
        let Some(type_name) = type_name else {
            return ValueContent::Undeclared;
        };
        let name = type_name.trim().to_lowercase();
        let name = match self {
            Self::ClickHouse => unwrap_clickhouse(&name),
            _ => &name,
        };
        // Parameters (`varbinary(16)`, `geometry(Point,4326)`) and element types don't change
        // what a value holds.
        let base = name.split(['(', '<']).next().unwrap_or(name).trim();
        if self.is_bytes(base) {
            ValueContent::Bytes
        } else if self.is_geometry(base) {
            ValueContent::Geometry
        } else if self.is_json(base) {
            ValueContent::Json
        } else if base == "xml" && matches!(self, Self::Postgres | Self::SqlServer) {
            ValueContent::Xml
        } else {
            ValueContent::Text
        }
    }

    /// How the dialect's driver writes a binary value in a cell, if it writes them in one
    /// known spelling. ClickHouse's `String` holds bytes as they are, and Databricks's are
    /// yet to be checked, so `None` there: their values are recognised by content only.
    pub fn binary_spelling(self) -> Option<BinarySpelling> {
        match self {
            Self::Postgres => Some(BinarySpelling::BackslashX),
            Self::Sqlite => Some(BinarySpelling::QuotedX),
            Self::Mysql | Self::Cassandra => Some(BinarySpelling::ZeroX(HexCase::Lower)),
            Self::SqlServer => Some(BinarySpelling::ZeroX(HexCase::Upper)),
            Self::DuckDb => Some(BinarySpelling::EscapedBytes),
            Self::Trino | Self::BigQuery => Some(BinarySpelling::Base64),
            Self::Snowflake => Some(BinarySpelling::PlainHex(HexCase::Upper)),
            Self::ClickHouse | Self::Databricks => None,
        }
    }

    /// `bytes` as a literal of the dialect's binary type, for **Copy as a literal** and for
    /// setting a column to a file's bytes. Each is the form the engine's documentation gives.
    pub fn binary_literal(self, bytes: &[u8]) -> String {
        let upper = BinarySpelling::PlainHex(HexCase::Upper).write(bytes);
        let lower = BinarySpelling::PlainHex(HexCase::Lower).write(bytes);
        match self {
            Self::Postgres => format!("'\\x{lower}'"),
            Self::Sqlite | Self::Trino | Self::Databricks => format!("X'{upper}'"),
            Self::Mysql | Self::SqlServer => format!("0x{upper}"),
            Self::Cassandra => format!("0x{lower}"),
            Self::DuckDb => format!("'{}'::BLOB", BinarySpelling::EscapedBytes.write(bytes)),
            Self::ClickHouse => format!("unhex('{upper}')"),
            Self::BigQuery => format!("FROM_HEX('{lower}')"),
            Self::Snowflake => format!("TO_BINARY('{upper}', 'HEX')"),
        }
    }

    fn is_bytes(self, base: &str) -> bool {
        match self {
            Self::Postgres => base == "bytea",
            Self::Mysql => matches!(
                base,
                "binary" | "varbinary" | "tinyblob" | "blob" | "mediumblob" | "longblob" | "bit"
            ),
            Self::Sqlite | Self::Cassandra => base == "blob",
            Self::DuckDb => matches!(base, "blob" | "bytea" | "binary" | "varbinary"),
            Self::SqlServer => matches!(base, "binary" | "varbinary" | "image"),
            Self::ClickHouse => base == "fixedstring",
            Self::Trino => base == "varbinary",
            Self::BigQuery => base == "bytes",
            Self::Snowflake => matches!(base, "binary" | "varbinary"),
            Self::Databricks => base == "binary",
        }
    }

    fn is_geometry(self, base: &str) -> bool {
        const OGC_TYPES: [&str; 9] = [
            "geometry",
            "point",
            "linestring",
            "polygon",
            "multipoint",
            "multilinestring",
            "multipolygon",
            "geometrycollection",
            "geomcollection",
        ];
        match self {
            Self::Postgres | Self::SqlServer | Self::Snowflake | Self::Databricks => {
                matches!(base, "geometry" | "geography")
            }
            // GeoPackage and SpatiaLite declare their columns with the OGC names.
            Self::Mysql | Self::Sqlite => OGC_TYPES.contains(&base),
            Self::DuckDb => base == "geometry",
            Self::ClickHouse => matches!(
                base,
                "point" | "ring" | "linestring" | "multilinestring" | "polygon" | "multipolygon"
            ),
            Self::Trino => matches!(base, "geometry" | "sphericalgeography"),
            Self::BigQuery => base == "geography",
            Self::Cassandra => false,
        }
    }

    fn is_json(self, base: &str) -> bool {
        match self {
            Self::Postgres => matches!(base, "json" | "jsonb"),
            Self::Mysql | Self::DuckDb | Self::ClickHouse | Self::Trino | Self::BigQuery => {
                base == "json"
            }
            Self::Snowflake => matches!(base, "variant" | "object" | "array"),
            Self::Databricks => base == "variant",
            Self::Sqlite | Self::SqlServer | Self::Cassandra => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_each_dialects_types_hold() {
        use ValueContent::{Bytes, Geometry, Json, Text, Undeclared, Xml};
        for (dialect, type_name, content) in [
            (Dialect::Postgres, Some("bytea"), Bytes),
            (Dialect::Postgres, Some("geometry(Point,4326)"), Geometry),
            (Dialect::Postgres, Some("geography"), Geometry),
            (Dialect::Postgres, Some("jsonb"), Json),
            (Dialect::Postgres, Some("xml"), Xml),
            (Dialect::Postgres, Some("text"), Text),
            (Dialect::Postgres, None, Undeclared),
            (Dialect::Mysql, Some("LONGBLOB"), Bytes),
            (Dialect::Mysql, Some("varbinary(16)"), Bytes),
            (Dialect::Mysql, Some("POLYGON"), Geometry),
            (Dialect::Mysql, Some("geomcollection"), Geometry),
            (Dialect::Mysql, Some("json"), Json),
            (Dialect::Sqlite, Some("BLOB"), Bytes),
            (Dialect::Sqlite, Some("POINT"), Geometry),
            (Dialect::Sqlite, Some("xml"), Text),
            (Dialect::DuckDb, Some("BLOB"), Bytes),
            (Dialect::DuckDb, Some("GEOMETRY"), Geometry),
            (Dialect::SqlServer, Some("varbinary(max)"), Bytes),
            (Dialect::SqlServer, Some("image"), Bytes),
            (Dialect::SqlServer, Some("geography"), Geometry),
            (Dialect::SqlServer, Some("xml"), Xml),
            (
                Dialect::ClickHouse,
                Some("Nullable(FixedString(16))"),
                Bytes,
            ),
            (Dialect::ClickHouse, Some("MultiPolygon"), Geometry),
            (Dialect::ClickHouse, Some("String"), Text),
            (Dialect::Cassandra, Some("blob"), Bytes),
            (Dialect::Trino, Some("varbinary"), Bytes),
            (Dialect::Trino, Some("SphericalGeography"), Geometry),
            (Dialect::BigQuery, Some("BYTES"), Bytes),
            (Dialect::BigQuery, Some("GEOGRAPHY"), Geometry),
            (Dialect::Snowflake, Some("BINARY(8388608)"), Bytes),
            (Dialect::Snowflake, Some("VARIANT"), Json),
            (Dialect::Databricks, Some("binary"), Bytes),
            (Dialect::Databricks, Some("array<string>"), Text),
        ] {
            assert_eq!(
                dialect.value_content(type_name),
                content,
                "{dialect:?} {type_name:?}"
            );
        }
    }

    /// Each spelling as the engine's documentation writes the bytes `DE AD`.
    #[test]
    fn reads_each_dialects_spelling_of_bytes() {
        for (dialect, written) in [
            (Dialect::Postgres, "\\xdead"),
            (Dialect::Sqlite, "x'dead'"),
            (Dialect::Mysql, "0xdead"),
            (Dialect::Cassandra, "0xdead"),
            (Dialect::SqlServer, "0xDEAD"),
            (Dialect::DuckDb, "\\xDE\\xAD"),
            (Dialect::Trino, "3q0="),
            (Dialect::BigQuery, "3q0="),
            (Dialect::Snowflake, "DEAD"),
        ] {
            let spelling = dialect.binary_spelling();
            assert_eq!(
                spelling.and_then(|spelling| spelling.read(written)),
                Some(vec![0xde, 0xad]),
                "{dialect:?}"
            );
            assert_eq!(
                spelling
                    .map(|spelling| spelling.write(&[0xde, 0xad]))
                    .as_deref(),
                Some(written),
                "{dialect:?}"
            );
        }
        assert_eq!(Dialect::ClickHouse.binary_spelling(), None);
    }

    #[test]
    fn writes_each_dialects_binary_literal() {
        for (dialect, literal) in [
            (Dialect::Postgres, "'\\x1f8b'"),
            (Dialect::Sqlite, "X'1F8B'"),
            (Dialect::Mysql, "0x1F8B"),
            (Dialect::SqlServer, "0x1F8B"),
            (Dialect::Cassandra, "0x1f8b"),
            (Dialect::DuckDb, "'\\x1F\\x8B'::BLOB"),
            (Dialect::ClickHouse, "unhex('1F8B')"),
            (Dialect::Trino, "X'1F8B'"),
            (Dialect::BigQuery, "FROM_HEX('1f8b')"),
            (Dialect::Snowflake, "TO_BINARY('1F8B', 'HEX')"),
            (Dialect::Databricks, "X'1F8B'"),
        ] {
            assert_eq!(
                dialect.binary_literal(&[0x1f, 0x8b]),
                literal,
                "{dialect:?}"
            );
        }
    }
}
