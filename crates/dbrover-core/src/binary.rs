//! Binary values in a result's cells, which are text (ADR 0004): each engine's spelling of
//! bytes, written and read back, and how much of a value a cell keeps (`docs/value-viewers.md`,
//! W19b).
//!
//! A value up to the limit is kept whole in the engine's spelling, so the value panel can
//! decode it back to bytes. A longer one is written as a placeholder that says what it is and
//! how long, `<PNG image, 2.3 MB>`, and the panel reads it again by the row's key when shown.

use std::fmt;

use base64::Engine as _;
use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig};
use base64::engine::{DecodePaddingMode, general_purpose};

use crate::content::Format;
use crate::cost::ByteCount;

/// How an engine writes a binary value as text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinarySpelling {
    /// `\x89504e47`: PostgreSQL's `bytea_output = hex`, which Redshift shares.
    BackslashX,
    /// `0x89504e47` (MySQL, MariaDB, Cassandra) or `0x89504E47` (SQL Server).
    ZeroX(HexCase),
    /// `x'89504e47'`: SQLite's blob literal.
    QuotedX,
    /// `89504E47`: Snowflake's `BINARY_OUTPUT_FORMAT = HEX`, its default.
    PlainHex(HexCase),
    /// `\x89\x50\x4E\x47`: DuckDB's text of a blob, which writes printable bytes as themselves.
    EscapedBytes,
    /// `iVBORw==`: BigQuery's `BYTES`, and the binary of MongoDB's and DynamoDB's documents.
    Base64,
}

/// The case of hexadecimal digits, as each engine's own client writes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HexCase {
    Lower,
    Upper,
}

impl BinarySpelling {
    /// `bytes` whole, as the engine writes them.
    pub fn write(self, bytes: &[u8]) -> String {
        match self {
            Self::BackslashX => format!("\\x{}", hex(bytes, HexCase::Lower)),
            Self::ZeroX(case) => format!("0x{}", hex(bytes, case)),
            Self::QuotedX => format!("x'{}'", hex(bytes, HexCase::Lower)),
            Self::PlainHex(case) => hex(bytes, case),
            Self::EscapedBytes => bytes.iter().map(|byte| format!("\\x{byte:02X}")).collect(),
            Self::Base64 => general_purpose::STANDARD.encode(bytes),
        }
    }

    /// `bytes` as a cell keeps them: whole up to `kept`, else a [`NotKept`] placeholder.
    pub fn cell(self, bytes: &[u8], kept: KeptInGrid) -> String {
        if bytes.len() <= kept.bytes() {
            self.write(bytes)
        } else {
            NotKept::of(bytes).to_string()
        }
    }

    /// The bytes `text` spells, if it is written this way. Hex digits are read in either case,
    /// as each engine accepts them back.
    pub fn read(self, text: &str) -> Option<Vec<u8>> {
        match self {
            Self::BackslashX => unhex(text.strip_prefix("\\x")?),
            Self::ZeroX(_) => unhex(
                text.strip_prefix("0x")
                    .or_else(|| text.strip_prefix("0X"))?,
            ),
            Self::QuotedX => unhex(
                text.strip_prefix("x'")
                    .or_else(|| text.strip_prefix("X'"))?
                    .strip_suffix('\'')?,
            ),
            Self::PlainHex(_) => unhex(text),
            Self::EscapedBytes => unescape(text),
            Self::Base64 => LENIENT_BASE64.decode(text.trim()).ok(),
        }
    }
}

/// Base64 with or without its padding, as engines and people write it.
const LENIENT_BASE64: GeneralPurpose = GeneralPurpose::new(
    &base64::alphabet::STANDARD,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

fn hex(bytes: &[u8], case: HexCase) -> String {
    bytes
        .iter()
        .map(|byte| match case {
            HexCase::Lower => format!("{byte:02x}"),
            HexCase::Upper => format!("{byte:02X}"),
        })
        .collect()
}

/// Pairs of hexadecimal digits as bytes; `None` for an odd count or anything else.
fn unhex(digits: &str) -> Option<Vec<u8>> {
    let (pairs, odd) = digits.as_bytes().as_chunks::<2>();
    if !odd.is_empty() {
        return None;
    }
    pairs
        .iter()
        .map(|&[high, low]| Some(hex_digit(high)? << 4 | hex_digit(low)?))
        .collect()
}

fn hex_digit(digit: u8) -> Option<u8> {
    char::from(digit)
        .to_digit(16)
        .and_then(|value| u8::try_from(value).ok())
}

/// DuckDB's text of a blob: `\xHH` for a byte, `\\` for a backslash, and any other ASCII
/// character for itself. `None` for anything past ASCII, which DuckDB always escapes.
fn unescape(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len() / 4);
    let mut rest = text.as_bytes();
    while let Some((&first, after)) = rest.split_first() {
        if !first.is_ascii() {
            return None;
        }
        match (first, after) {
            (b'\\', [b'x' | b'X', high, low, after @ ..]) => {
                bytes.push(hex_digit(*high)? << 4 | hex_digit(*low)?);
                rest = after;
            }
            (b'\\', [b'\\', after @ ..]) => {
                bytes.push(b'\\');
                rest = after;
            }
            (b'\\', _) => return None,
            (byte, after) => {
                bytes.push(byte);
                rest = after;
            }
        }
    }
    Some(bytes)
}

/// How many bytes of a binary value a result's cell keeps (**Settings › Grid**). Past it, the
/// cell is a [`NotKept`] placeholder and the value panel reads the value again by the row's
/// key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct KeptInGrid(usize);

impl KeptInGrid {
    /// 64 KiB: whole for icons, avatars, thumbnails and nearly every geometry, while a page of
    /// 500 rows of large blobs costs at most 64 MiB of hex (`docs/value-viewers.md`, question 2).
    pub const DEFAULT: Self = Self(64 * 1024);

    pub const fn new(bytes: usize) -> Self {
        Self(bytes)
    }

    pub const fn bytes(self) -> usize {
        self.0
    }
}

impl Default for KeptInGrid {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// What a cell holds in place of a binary value too long to keep: what its first bytes say it
/// is, and how long it is. Written `<PNG image, 2.3 MB>`, or `<bytes, 2.3 MB>` when nothing is
/// recognised.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotKept {
    pub format: Option<Format>,
    pub length: ByteCount,
}

impl NotKept {
    /// The word for a value nothing recognises.
    const UNRECOGNISED: &str = "bytes";

    pub fn of(bytes: &[u8]) -> Self {
        Self {
            format: Format::recognise(bytes),
            length: ByteCount(u64::try_from(bytes.len()).unwrap_or(u64::MAX)),
        }
    }

    /// The placeholder `cell` holds, if it is one. The length comes back only as written, to
    /// a tenth of its unit, so [`NotKept::parse`] answers whether a cell is a placeholder and
    /// of what, not the exact length.
    pub fn parse(cell: &str) -> Option<NotKeptText<'_>> {
        let inner = cell.strip_prefix('<')?.strip_suffix('>')?;
        let (what, size) = inner.rsplit_once(", ")?;
        let format = match what {
            Self::UNRECOGNISED => None,
            name => Some(Format::named(name)?),
        };
        size.split_once(' ')
            .is_some_and(|(number, _)| number.parse::<f64>().is_ok())
            .then_some(NotKeptText { format, size })
    }
}

impl fmt::Display for NotKept {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = self.format.map_or(Self::UNRECOGNISED, Format::name);
        write!(f, "<{what}, {}>", self.length)
    }
}

/// A [`NotKept`] placeholder as read back from a cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotKeptText<'cell> {
    pub format: Option<Format>,
    /// The length as the cell writes it: `2.3 MB`.
    pub size: &'cell str,
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG_START: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

    #[test]
    fn writes_each_spelling_as_its_engine_does_and_reads_it_back() {
        let bytes = [0xde, 0xad, 0x00, b'A'];
        for (spelling, written) in [
            (BinarySpelling::BackslashX, "\\xdead0041"),
            (BinarySpelling::ZeroX(HexCase::Lower), "0xdead0041"),
            (BinarySpelling::ZeroX(HexCase::Upper), "0xDEAD0041"),
            (BinarySpelling::QuotedX, "x'dead0041'"),
            (BinarySpelling::PlainHex(HexCase::Upper), "DEAD0041"),
            (BinarySpelling::EscapedBytes, "\\xDE\\xAD\\x00\\x41"),
            (BinarySpelling::Base64, "3q0AQQ=="),
        ] {
            assert_eq!(spelling.write(&bytes), written, "{spelling:?}");
            assert_eq!(
                spelling.read(written).as_deref(),
                Some(&bytes[..]),
                "{spelling:?}"
            );
            assert_eq!(spelling.read(&spelling.write(&[])), Some(Vec::new()));
        }
    }

    #[test]
    fn reads_what_engines_and_people_write_besides_its_own_spelling() {
        for (spelling, text, bytes) in [
            (BinarySpelling::BackslashX, "\\xDEAD", vec![0xde, 0xad]),
            (
                BinarySpelling::ZeroX(HexCase::Upper),
                "0Xdead",
                vec![0xde, 0xad],
            ),
            (BinarySpelling::QuotedX, "X'DEAD'", vec![0xde, 0xad]),
            (
                BinarySpelling::EscapedBytes,
                "ab\\xFF\\\\",
                vec![b'a', b'b', 0xff, b'\\'],
            ),
            (
                BinarySpelling::Base64,
                "3q0AQQ",
                vec![0xde, 0xad, 0x00, b'A'],
            ),
        ] {
            assert_eq!(spelling.read(text), Some(bytes), "{text}");
        }
    }

    #[test]
    fn refuses_text_that_is_not_its_spelling() {
        for (spelling, text) in [
            (BinarySpelling::BackslashX, "dead"),
            (BinarySpelling::BackslashX, "\\xdea"),
            (BinarySpelling::BackslashX, "\\xzz"),
            (BinarySpelling::ZeroX(HexCase::Lower), "x'dead'"),
            (BinarySpelling::QuotedX, "x'dead"),
            (BinarySpelling::PlainHex(HexCase::Upper), "0xDEAD"),
            (BinarySpelling::EscapedBytes, "\\q"),
            (BinarySpelling::EscapedBytes, "\\xF"),
            (BinarySpelling::EscapedBytes, "é"),
            (BinarySpelling::Base64, "not base64!"),
        ] {
            assert_eq!(spelling.read(text), None, "{spelling:?} {text}");
        }
    }

    #[test]
    fn keeps_a_value_up_to_the_limit_and_names_a_longer_one() {
        let kept = KeptInGrid::new(8);
        let spelling = BinarySpelling::ZeroX(HexCase::Upper);
        assert_eq!(spelling.cell(&PNG_START, kept), "0x89504E470D0A1A0A");

        let mut png = PNG_START.to_vec();
        png.resize(2_345_678, 0);
        assert_eq!(spelling.cell(&png, kept), "<PNG image, 2.3 MB>");
        assert_eq!(spelling.cell(&[7; 9], kept), "<bytes, 9 bytes>");
    }

    #[test]
    fn reads_a_placeholder_back_and_nothing_else() {
        let mut png = PNG_START.to_vec();
        png.resize(49_371, 0);
        let written = NotKept::of(&png).to_string();
        assert_eq!(
            NotKept::parse(&written),
            Some(NotKeptText {
                format: Some(Format::Png),
                size: "49.4 KB",
            })
        );
        assert_eq!(
            NotKept::parse("<bytes, 900 bytes>").map(|text| text.format),
            Some(None)
        );
        for not_one in [
            "<PNG image>",
            "<a drawing, 2 MB>",
            "<bytes, many>",
            "PNG image, 2 MB",
            "0x89504E47",
        ] {
            assert_eq!(NotKept::parse(not_one), None, "{not_one}");
        }
    }
}
