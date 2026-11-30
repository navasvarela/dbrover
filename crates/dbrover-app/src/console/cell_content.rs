//! What a cell's value is, as the value panel says it under the column's name
//! (`docs/value-viewers.md`, "How a value is recognised"): bytes kept whole in the engine's
//! spelling, bytes the cell names but didn't keep, a geometry, an image held in text, or
//! anything else.

use dbrover_core::{BinarySpelling, ByteCount, Format, NotKept, ValueContent};
use dbrover_geometry::{BytesFrom, ClickHouseShape, Spatial};

/// What a column's values are, as far as the result and the dialect say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColumnContent {
    /// What the column's declared type holds.
    pub content: ValueContent,
    /// How the column's engine writes bytes, if in one known spelling.
    pub spelling: Option<BinarySpelling>,
    /// How a geometry in the column is written, where the engine's own form needs saying.
    pub geometry: GeometryHint,
}

/// What a column's engine and declared type say of how its geometries are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GeometryHint {
    /// Any of the binary and text forms, tried in turn.
    #[default]
    Any,
    /// SQL Server's serialization: a `geography` stores latitude first.
    SqlServer { geography: bool },
    /// ClickHouse's tuples and arrays, of the declared shape.
    ClickHouse(ClickHouseShape),
}

/// A cell's value as recognised. A geometry's coordinates are floats, hence no `Eq`.
#[derive(Debug, Clone, PartialEq)]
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
    /// A spatial value, read from the cell's bytes or its text.
    Geometry {
        spatial: Box<Spatial>,
        /// The bytes it was read from; `None` for a geometry written as text.
        bytes: Option<Vec<u8>>,
    },
    /// Text holding an image: an SVG, or an image file's bytes in Base64 or a `data:` URL.
    ImageText(ImageText),
    /// Anything else, shown as text.
    Text,
}

/// An image in a text value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageText {
    Svg,
    /// An image file's bytes, decoded from Base64.
    Encoded {
        bytes: Vec<u8>,
        format: Format,
    },
}

/// The shortest Base64 taken for an image: 16 characters are 12 bytes, enough for any
/// signature [`Format::recognise`] reads, and few words of text are that long without a space.
const MIN_BASE64_CHARS: usize = 16;

impl CellContent {
    pub fn of(value: &str, column: ColumnContent) -> Self {
        if let Some(not_kept) = NotKept::parse(value).filter(|_| column.may_hold_bytes()) {
            return Self::NotKept {
                format: not_kept.format,
                size: not_kept.size.to_owned(),
            };
        }
        if let Some(bytes) = column.bytes(value) {
            return Self::of_bytes(bytes, column.geometry);
        }
        if let Some(spatial) = column.text_geometry(value) {
            return Self::Geometry {
                spatial: Box::new(spatial),
                bytes: None,
            };
        }
        match column.content {
            ValueContent::Bytes | ValueContent::Geometry => Self::Text,
            ValueContent::Json
            | ValueContent::Xml
            | ValueContent::Text
            | ValueContent::Undeclared => image_text(value).map_or(Self::Text, Self::ImageText),
        }
    }

    /// Bytes, as a file format their first bytes name, a geometry one of the binary forms reads
    /// to the end, or neither.
    fn of_bytes(bytes: Vec<u8>, hint: GeometryHint) -> Self {
        let format = Format::recognise(&bytes);
        let from = match hint {
            GeometryHint::SqlServer { geography } => BytesFrom::SqlServer { geography },
            GeometryHint::Any | GeometryHint::ClickHouse(_) => BytesFrom::Any,
        };
        match format
            .is_none()
            .then(|| dbrover_geometry::from_bytes(&bytes, from))
            .flatten()
        {
            Some(spatial) => Self::Geometry {
                spatial: Box::new(spatial),
                bytes: Some(bytes),
            },
            None => Self::Bytes { bytes, format },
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
            Self::Geometry { spatial, .. } => return Some(spatial.to_string()),
            Self::ImageText(ImageText::Svg) => return Some("SVG image".to_owned()),
            Self::ImageText(ImageText::Encoded { bytes, format }) => {
                let length = ByteCount(u64::try_from(bytes.len()).unwrap_or(u64::MAX));
                return Some(format!("{} in Base64, {length}", format.name()));
            }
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

/// The image `text` holds, if any: an SVG document, a `data:image/…;base64,` URL, or Base64
/// whose first bytes are an image's. A link to an image is text: nothing is fetched.
fn image_text(text: &str) -> Option<ImageText> {
    let text = text.trim();
    if is_svg(text) {
        return Some(ImageText::Svg);
    }
    let encoded = match text.strip_prefix("data:image/") {
        Some(rest) => rest.split_once(";base64,")?.1,
        None => text,
    };
    let looks_like_base64 = encoded.len() >= MIN_BASE64_CHARS
        && encoded
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'='));
    if !looks_like_base64 {
        return None;
    }
    // Only the start is decoded until it says it is an image.
    let start = BinarySpelling::Base64.read(encoded.get(..MIN_BASE64_CHARS)?)?;
    let format =
        Format::recognise(&start).filter(|format| super::image_view::drawn(*format).is_some())?;
    let bytes = BinarySpelling::Base64.read(encoded)?;
    Some(ImageText::Encoded { bytes, format })
}

/// Whether `text` is an SVG document: `<svg` after any XML declaration, doctype and comments.
fn is_svg(text: &str) -> bool {
    let mut rest = text;
    loop {
        rest = rest.trim_start();
        let skipped = [("<?", "?>"), ("<!--", "-->"), ("<!DOCTYPE", ">")]
            .iter()
            .find_map(|(open, close)| {
                let after = rest.strip_prefix(open)?;
                Some(&after[after.find(close)? + close.len()..])
            });
        match skipped {
            Some(after) => rest = after,
            None => return rest.starts_with("<svg"),
        }
    }
}

impl ColumnContent {
    /// A geometry written as text: ClickHouse's shapes by the declared type, or PostGIS's hex,
    /// WKT, EWKT or GeoJSON in a column that may hold them.
    fn text_geometry(self, value: &str) -> Option<Spatial> {
        if let GeometryHint::ClickHouse(shape) = self.geometry {
            return dbrover_geometry::from_clickhouse(value, shape);
        }
        match self.content {
            ValueContent::Geometry
            | ValueContent::Json
            | ValueContent::Text
            | ValueContent::Undeclared => dbrover_geometry::from_text(value),
            ValueContent::Bytes | ValueContent::Xml => None,
        }
    }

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
            geometry: GeometryHint::Any,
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

    #[test]
    fn finds_images_held_in_text() {
        let text = column(ValueContent::Text, BinarySpelling::QuotedX);
        let png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];
        let base64 = BinarySpelling::Base64.write(&png);
        for value in [
            "<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
            "<?xml version=\"1.0\"?>\n<!-- drawn by hand -->\n<svg/>",
            &format!("data:image/png;base64,{base64}"),
            &base64,
        ] {
            assert!(
                matches!(CellContent::of(value, text), CellContent::ImageText(_)),
                "{value}"
            );
        }
        assert_eq!(
            CellContent::of(&base64, text).summary().as_deref(),
            Some("PNG image in Base64, 12 bytes")
        );
        for not_an_image in [
            "Supercalifragilistic",
            "https://example.com/a.png",
            "<html><svg/></html>",
            "data:text/plain;base64,aGVsbG8gd29ybGQgaGVsbG8=",
        ] {
            assert_eq!(
                CellContent::of(not_an_image, text),
                CellContent::Text,
                "{not_an_image}"
            );
        }
    }
}
