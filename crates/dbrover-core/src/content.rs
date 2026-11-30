//! What a value holds, for the value panel to choose how to show it (`docs/value-viewers.md`,
//! "How a value is recognised"): from the column's declared type ([`ValueContent`]), or from a
//! binary value's first bytes ([`Format`]).

/// What a column's declared type says its values are, as `Dialect::value_content` reads the
/// type's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ValueContent {
    /// Bytes, which the cell holds in the engine's [`crate::BinarySpelling`].
    Bytes,
    /// A spatial value: PostGIS's `geometry`, MySQL's `POLYGON`, ClickHouse's `Point`.
    Geometry,
    Json,
    Xml,
    /// Text, or any type none of the others describes: a text that looks like hex is text.
    Text,
    /// The driver reported no type, as PostgreSQL's simple query protocol doesn't: the value
    /// itself is looked at instead.
    Undeclared,
}

/// A kind of file a binary value's first bytes identify, as `file(1)` would.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Format {
    Png,
    Jpeg,
    Gif,
    WebP,
    Bmp,
    Ico,
    Avif,
    Heic,
    Tiff,
    Pdf,
    Gzip,
    Zstd,
    Zip,
    Bzip2,
    Xz,
    Parquet,
    SqliteDatabase,
}

/// What the start of each format looks like. A signature with a `None` byte matches anything
/// there (RIFF's length, ISO BMFF's box size).
struct Signature {
    format: Format,
    bytes: &'static [Option<u8>],
}

/// Writes a signature's bytes, `_` for a byte that may be anything.
macro_rules! signature {
    ($format:ident: $($byte:tt)*) => {
        Signature { format: Format::$format, bytes: &[$(signature!(@byte $byte)),*] }
    };
    (@byte _) => { None };
    (@byte $byte:literal) => { Some($byte) };
}

/// Each format's magic bytes, from the formats' specifications. BMP and ICO are checked apart,
/// in [`Format::recognise`], since two bytes alone say too little.
const SIGNATURES: &[Signature] = &[
    signature!(Png: 0x89 0x50 0x4E 0x47 0x0D 0x0A 0x1A 0x0A),
    signature!(Jpeg: 0xFF 0xD8 0xFF),
    signature!(Gif: 0x47 0x49 0x46 0x38 0x37 0x61),
    signature!(Gif: 0x47 0x49 0x46 0x38 0x39 0x61),
    signature!(WebP: 0x52 0x49 0x46 0x46 _ _ _ _ 0x57 0x45 0x42 0x50),
    signature!(Avif: _ _ _ _ 0x66 0x74 0x79 0x70 0x61 0x76 0x69 0x66),
    signature!(Avif: _ _ _ _ 0x66 0x74 0x79 0x70 0x61 0x76 0x69 0x73),
    signature!(Heic: _ _ _ _ 0x66 0x74 0x79 0x70 0x68 0x65 0x69 0x63),
    signature!(Heic: _ _ _ _ 0x66 0x74 0x79 0x70 0x68 0x65 0x69 0x78),
    signature!(Heic: _ _ _ _ 0x66 0x74 0x79 0x70 0x6D 0x69 0x66 0x31),
    signature!(Tiff: 0x49 0x49 0x2A 0x00),
    signature!(Tiff: 0x4D 0x4D 0x00 0x2A),
    signature!(Pdf: 0x25 0x50 0x44 0x46 0x2D),
    signature!(Gzip: 0x1F 0x8B),
    signature!(Zstd: 0x28 0xB5 0x2F 0xFD),
    signature!(Zip: 0x50 0x4B 0x03 0x04),
    signature!(Bzip2: 0x42 0x5A 0x68),
    signature!(Xz: 0xFD 0x37 0x7A 0x58 0x5A 0x00),
    signature!(Parquet: 0x50 0x41 0x52 0x31),
    signature!(SqliteDatabase: 0x53 0x51 0x4C 0x69 0x74 0x65 0x20 0x66 0x6F 0x72 0x6D 0x61 0x74 0x20 0x33 0x00),
];

impl Format {
    const ALL: [Self; 17] = [
        Self::Png,
        Self::Jpeg,
        Self::Gif,
        Self::WebP,
        Self::Bmp,
        Self::Ico,
        Self::Avif,
        Self::Heic,
        Self::Tiff,
        Self::Pdf,
        Self::Gzip,
        Self::Zstd,
        Self::Zip,
        Self::Bzip2,
        Self::Xz,
        Self::Parquet,
        Self::SqliteDatabase,
    ];

    /// What `bytes` start like, if anything known. Only the first few bytes are read.
    pub fn recognise(bytes: &[u8]) -> Option<Self> {
        SIGNATURES
            .iter()
            .find(|signature| starts_like(bytes, signature.bytes))
            .map(|signature| signature.format)
            .or_else(|| is_bmp(bytes).then_some(Self::Bmp))
            .or_else(|| is_ico(bytes).then_some(Self::Ico))
    }

    /// How the value panel and a cell's placeholder name it: `PNG image`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Png => "PNG image",
            Self::Jpeg => "JPEG image",
            Self::Gif => "GIF image",
            Self::WebP => "WebP image",
            Self::Bmp => "BMP image",
            Self::Ico => "ICO image",
            Self::Avif => "AVIF image",
            Self::Heic => "HEIC image",
            Self::Tiff => "TIFF image",
            Self::Pdf => "PDF document",
            Self::Gzip => "gzip data",
            Self::Zstd => "Zstandard data",
            Self::Zip => "zip archive",
            Self::Bzip2 => "bzip2 data",
            Self::Xz => "xz data",
            Self::Parquet => "Parquet file",
            Self::SqliteDatabase => "SQLite database",
        }
    }

    /// The format [`Format::name`] names.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|format| format.name() == name)
    }

    /// The extension a saved value gets: `png`.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Gif => "gif",
            Self::WebP => "webp",
            Self::Bmp => "bmp",
            Self::Ico => "ico",
            Self::Avif => "avif",
            Self::Heic => "heic",
            Self::Tiff => "tiff",
            Self::Pdf => "pdf",
            Self::Gzip => "gz",
            Self::Zstd => "zst",
            Self::Zip => "zip",
            Self::Bzip2 => "bz2",
            Self::Xz => "xz",
            Self::Parquet => "parquet",
            Self::SqliteDatabase => "sqlite",
        }
    }
}

fn starts_like(bytes: &[u8], signature: &[Option<u8>]) -> bool {
    bytes.len() >= signature.len()
        && signature
            .iter()
            .zip(bytes)
            .all(|(expected, byte)| expected.is_none_or(|expected| expected == *byte))
}

/// Bytes `0`–`1` are `BM`, `2`–`5` the file's size and `14`–`17` the size of the header that
/// follows, which is one of the six sizes Windows and OS/2 defined. A value shorter than the
/// file's size is still taken as one (a cell keeps only the start), but `BM` with any other
/// header isn't.
fn is_bmp(bytes: &[u8]) -> bool {
    const HEADER_SIZES: [u32; 6] = [12, 40, 52, 56, 108, 124];
    const FILE_HEADER_LEN: u32 = 14;
    let (Some(file_size), Some(header_size)) = (le_u32(bytes, 2), le_u32(bytes, 14)) else {
        return false;
    };
    bytes.starts_with(b"BM")
        && HEADER_SIZES.contains(&header_size)
        && file_size >= FILE_HEADER_LEN + header_size
}

/// `00 00 01 00` and a count of images from 1 to 255, whose first entry's reserved byte is 0.
fn is_ico(bytes: &[u8]) -> bool {
    const RESERVED_IN_ENTRY: usize = 6 + 3;
    bytes.starts_with(&[0, 0, 1, 0])
        && bytes
            .get(4..6)
            .is_some_and(|count| count[1] == 0 && count[0] > 0)
        && bytes.get(RESERVED_IN_ENTRY) == Some(&0)
}

fn le_u32(bytes: &[u8], at: usize) -> Option<u32> {
    let word: [u8; 4] = bytes.get(at..at + 4)?.try_into().ok()?;
    Some(u32::from_le_bytes(word))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn padded(start: &[u8]) -> Vec<u8> {
        let mut bytes = start.to_vec();
        bytes.resize(64, 0xAA);
        bytes
    }

    #[test]
    fn recognises_each_format_by_its_first_bytes() {
        let bmp = [
            b"BM".as_slice(),
            &70_u32.to_le_bytes(),
            &[0; 8],
            &40_u32.to_le_bytes(),
        ]
        .concat();
        let ico = [0, 0, 1, 0, 1, 0, 16, 16, 0, 0];
        for (start, format) in [
            (b"\x89PNG\r\n\x1a\n".as_slice(), Format::Png),
            (b"\xFF\xD8\xFF\xE0", Format::Jpeg),
            (b"GIF87a", Format::Gif),
            (b"GIF89a", Format::Gif),
            (b"RIFF\x24\x00\x00\x00WEBPVP8 ", Format::WebP),
            (&bmp, Format::Bmp),
            (&ico, Format::Ico),
            (b"\x00\x00\x00\x1cftypavif", Format::Avif),
            (b"\x00\x00\x00\x18ftypheic", Format::Heic),
            (b"\x00\x00\x00\x18ftypmif1", Format::Heic),
            (b"II*\x00", Format::Tiff),
            (b"MM\x00*", Format::Tiff),
            (b"%PDF-1.7", Format::Pdf),
            (b"\x1f\x8b\x08", Format::Gzip),
            (b"\x28\xb5\x2f\xfd", Format::Zstd),
            (b"PK\x03\x04", Format::Zip),
            (b"BZh9", Format::Bzip2),
            (b"\xfd7zXZ\x00", Format::Xz),
            (b"PAR1", Format::Parquet),
            (b"SQLite format 3\x00", Format::SqliteDatabase),
        ] {
            assert_eq!(
                Format::recognise(&padded(start)),
                Some(format),
                "{format:?}"
            );
            assert_eq!(Format::named(format.name()), Some(format));
        }
    }

    #[test]
    fn takes_near_misses_for_nothing() {
        let bmp_with_a_wrong_header = [
            b"BM".as_slice(),
            &70_u32.to_le_bytes(),
            &[0; 8],
            &41_u32.to_le_bytes(),
        ]
        .concat();
        let ico_without_images = [0, 0, 1, 0, 0, 0, 16, 16, 0, 0];
        for near_miss in [
            b"\x89PNG\r\n".as_slice(),
            b"GIF88a",
            b"RIFF\x24\x00\x00\x00WAVEfmt ",
            b"BM",
            &bmp_with_a_wrong_header,
            &ico_without_images,
            b"\x00\x00\x00\x18ftypisom",
            b"%PDF",
            b"",
            b"plain text",
        ] {
            assert_eq!(Format::recognise(near_miss), None, "{near_miss:?}");
        }
    }

    #[test]
    fn names_nothing_unknown() {
        assert_eq!(Format::named("bytes"), None);
        assert_eq!(Format::named("png image"), None);
    }
}
