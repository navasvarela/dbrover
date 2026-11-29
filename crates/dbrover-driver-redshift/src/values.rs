//! The Data API's typed values as the text the grid shows (C7f): a number, a boolean or a
//! string as written, `NULL` apart from empty text, and bytes as PostgreSQL writes `bytea`.
//! `DECIMAL`, dates, timestamps and `SUPER` arrive as strings already (*to check* live).

use aws_sdk_redshiftdata::types::Field;
use dbrover_core::DriverError;

/// `field` as text; `None` for `NULL`.
///
/// # Errors
///
/// [`DriverError::Connection`] for a kind of value this SDK doesn't know, which a newer API
/// sends: shown as `NULL`, it would look like data that isn't there.
pub(crate) fn text(field: &Field) -> Result<Option<String>, DriverError> {
    Ok(match field {
        Field::IsNull(true) => None,
        Field::IsNull(false) => Some(String::new()),
        Field::StringValue(text) => Some(text.clone()),
        Field::LongValue(number) => Some(number.to_string()),
        Field::DoubleValue(number) => Some(number.to_string()),
        Field::BooleanValue(value) => Some(value.to_string()),
        Field::BlobValue(blob) => Some(hex(blob.as_ref())),
        _ => {
            return Err(DriverError::Connection(
                "the Data API answered a kind of value DbRover can't read".into(),
            ));
        }
    })
}

/// `\x48656c6c6f`, as PostgreSQL's `bytea` output writes bytes.
fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(2 + bytes.len() * 2);
    text.push_str("\\x");
    for byte in bytes {
        text.push_str(&format!("{byte:02x}"));
    }
    text
}

#[cfg(test)]
mod tests {
    use aws_sdk_redshiftdata::primitives::Blob;

    use super::*;

    #[test]
    fn each_kind_of_value_reads_as_its_text_and_null_stays_apart_from_empty_text() {
        for (field, expected) in [
            (Field::IsNull(true), None),
            (Field::StringValue(String::new()), Some("")),
            (Field::StringValue("12.50".to_owned()), Some("12.50")),
            (Field::LongValue(-7), Some("-7")),
            (Field::DoubleValue(1.5), Some("1.5")),
            (Field::BooleanValue(true), Some("true")),
            (Field::BlobValue(Blob::new(b"Hi".to_vec())), Some("\\x4869")),
        ] {
            assert_eq!(text(&field).unwrap().as_deref(), expected, "{field:?}");
        }
    }
}
