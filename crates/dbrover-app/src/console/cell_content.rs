//! What a cell's value is, as the value panel says it under the column's name
//! (`docs/value-viewers.md`, "How a value is recognised"): bytes kept whole in the engine's
//! spelling, bytes the cell names but didn't keep, or anything else.

use dbrover_core::{BinarySpelling, ByteCount, Format, NotKept, ValueContent};

/// What a column's values are, as far as the result and the dialect say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColumnContent {
    /// What the column's declared type holds.
    pub content: ValueContent,
    /// How the column's engine writes bytes, if in one known spelling.
    pub spelling: Option<BinarySpelling>,
}

/// A cell's value as recognised.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CellContent {
    /// Bytes the cell keeps whole, decoded from the engine's spelling.
    Bytes {
        bytes: Vec<u8>,
        format: Option<Format>,
    },
    /// Bytes too long for the cell, which names them and says how long they are.
    NotKept {
        format: Option<Format>,
        /// As the cell writes it: `2.3 MB`.
        size: String,
    },
    /// Anything else, shown as text.
    Text,
}

impl CellContent {
    pub fn of(value: &str, column: ColumnContent) -> Self {
        if let Some(not_kept) = NotKept::parse(value).filter(|_| column.may_hold_bytes()) {
            return Self::NotKept {
                format: not_kept.format,
                size: not_kept.size.to_owned(),
            };
        }
        match column.bytes(value) {
            Some(bytes) => Self::Bytes {
                format: Format::recognise(&bytes),
                bytes,
            },
            None => Self::Text,
        }
    }

    /// The line under the column's name: `PNG image, 48.2 KB`. `None` for text, which needs
    /// none.
    pub fn summary(&self) -> Option<String> {
        let (format, size, kept) = match self {
            Self::Bytes { bytes, format } => {
                let length = ByteCount(u64::try_from(bytes.len()).unwrap_or(u64::MAX));
                (*format, length.to_string(), true)
            }
            Self::NotKept { format, size } => (*format, size.clone(), false),
            Self::Text => return None,
        };
        let what = format.map_or("Bytes", Format::name);
        let not_kept = if kept {
            ""
        } else {
            ", longer than the grid keeps"
        };
        Some(format!("{what}, {size}{not_kept}"))
    }
}

impl ColumnContent {
    /// Whether a value of the column can be bytes: declared so, or declared as nothing.
    fn may_hold_bytes(self) -> bool {
        matches!(
            self.content,
            ValueContent::Bytes | ValueContent::Geometry | ValueContent::Undeclared
        )
    }

    /// `value`'s bytes, if the column holds bytes and `value` is written in its engine's
    /// spelling. A column whose type isn't known is read only in a spelling ordinary text
    /// rarely takes, PostgreSQL's `\x…` or SQLite's `x'…'`: a column of hex text isn't bytes.
    fn bytes(self, value: &str) -> Option<Vec<u8>> {
        let spelling = self.spelling?;
        let read = match self.content {
            ValueContent::Bytes | ValueContent::Geometry => true,
            ValueContent::Undeclared => matches!(
                spelling,
                BinarySpelling::BackslashX | BinarySpelling::QuotedX
            ),
            ValueContent::Json | ValueContent::Xml | ValueContent::Text => false,
        };
        read.then(|| spelling.read(value)).flatten()
    }
}

#[cfg(test)]
mod tests {
    use dbrover_core::HexCase;

    use super::*;

    const fn column(content: ValueContent, spelling: BinarySpelling) -> ColumnContent {
        ColumnContent {
            content,
            spelling: Some(spelling),
        }
    }

    #[test]
    fn recognises_bytes_in_a_column_that_holds_them_or_isnt_declared() {
        let blob = column(ValueContent::Bytes, BinarySpelling::ZeroX(HexCase::Upper));
        let content = CellContent::of("0x89504E470D0A1A0A", blob);
        assert_eq!(
            content.summary().as_deref(),
            Some("PNG image, 8 bytes"),
            "{content:?}"
        );
        assert_eq!(
            CellContent::of("0x0102", blob).summary().as_deref(),
            Some("Bytes, 2 bytes")
        );

        let console = column(ValueContent::Undeclared, BinarySpelling::BackslashX);
        assert!(matches!(
            CellContent::of("\\xdead", console),
            CellContent::Bytes { .. }
        ));
        let sqlite = column(ValueContent::Undeclared, BinarySpelling::QuotedX);
        assert!(matches!(
            CellContent::of("x'dead'", sqlite),
            CellContent::Bytes { .. }
        ));
    }

    #[test]
    fn says_a_value_was_too_long_to_keep() {
        let blob = column(ValueContent::Bytes, BinarySpelling::QuotedX);
        assert_eq!(
            CellContent::of("<JPEG image, 2.3 MB>", blob)
                .summary()
                .as_deref(),
            Some("JPEG image, 2.3 MB, longer than the grid keeps")
        );
    }

    #[test]
    fn takes_text_for_text() {
        for (value, content, spelling) in [
            (
                "0xdead",
                ValueContent::Text,
                BinarySpelling::ZeroX(HexCase::Lower),
            ),
            // Hex in a column of unknown type, on an engine that writes bytes as `0x…`.
            (
                "0xdead",
                ValueContent::Undeclared,
                BinarySpelling::ZeroX(HexCase::Lower),
            ),
            (
                "<PNG image, 2 MB>",
                ValueContent::Text,
                BinarySpelling::QuotedX,
            ),
            ("not hex", ValueContent::Bytes, BinarySpelling::BackslashX),
        ] {
            assert_eq!(
                CellContent::of(value, column(content, spelling)),
                CellContent::Text,
                "{value} {content:?}"
            );
        }
        assert_eq!(CellContent::Text.summary(), None);
    }
}
