//! Spatial values as each database writes them, read into one model and written back as WKT,
//! EWKT and GeoJSON, for the value panel (W19e, `docs/value-viewers.md`, "Geometry").
//!
//! Pure, without I/O, GEOS or PROJ: nothing here computes on geometries. Each reader takes a
//! value only if it reads to its exact end, which is what keeps a blob that happens to start
//! like a point from being taken for one.

mod clickhouse;
mod cursor;
mod geojson;
mod headers;
mod model;
mod spatialite;
mod sqlserver;
mod text;
mod wkb;

pub use clickhouse::ClickHouseShape;
pub use geojson::{from_json, to_geojson};
pub use model::{Bounds, Coord, Form, Geometry, Line, Spatial, WGS_84};
pub use text::{ewkt, wkt};

use model::Form as SpatialForm;

/// Where a binary value came from, when it decides how the value is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BytesFrom {
    /// Any engine: GeoPackage, SpatiaLite, (E)WKB and MySQL's form are tried in turn.
    #[default]
    Any,
    /// A SQL Server `geometry` or `geography` column, whose serialization is its own and
    /// doesn't say which of the two it is.
    SqlServer { geography: bool },
}

/// `bytes` as a geometry, if one of the binary forms reads them to their end.
pub fn from_bytes(bytes: &[u8], from: BytesFrom) -> Option<Spatial> {
    if let BytesFrom::SqlServer { geography } = from {
        return sqlserver::read(bytes, geography).ok();
    }
    headers::geopackage(bytes)
        .or_else(|_| spatialite::read(bytes))
        .or_else(|_| from_wkb(bytes))
        .or_else(|_| headers::mysql(bytes))
        .ok()
}

/// `text` as a geometry: PostGIS's hex EWKB, as its `geometry` and `geography` columns are
/// written as text, WKT or EWKT, or GeoJSON.
pub fn from_text(text: &str) -> Option<Spatial> {
    let trimmed = text.trim();
    hex_ewkb(trimmed)
        .or_else(|_| text::read(trimmed))
        .or_else(|_| geojson::read(trimmed))
        .ok()
}

/// `text` as `shape`, as ClickHouse writes its geo types.
pub fn from_clickhouse(text: &str, shape: ClickHouseShape) -> Option<Spatial> {
    clickhouse::read(text, shape).ok()
}

fn from_wkb(bytes: &[u8]) -> cursor::Read<Spatial> {
    let parsed = wkb::read_whole(bytes)?;
    let form = if parsed.extended {
        SpatialForm::Ewkb
    } else {
        SpatialForm::Wkb
    };
    Ok(Spatial {
        srid: parsed.srid,
        curved: parsed.curved,
        ..Spatial::new(parsed.geometry, form)
    })
}

/// The shortest WKB, an empty point's byte order and type: 5 bytes, 10 hex digits.
const SHORTEST_WKB_HEX: usize = 10;

fn hex_ewkb(text: &str) -> cursor::Read<Spatial> {
    let digits = text.as_bytes();
    if digits.len() < SHORTEST_WKB_HEX || !digits.len().is_multiple_of(2) {
        return Err(cursor::NotThisForm);
    }
    let bytes = digits
        .chunks(2)
        .map(|pair| {
            std::str::from_utf8(pair)
                .ok()
                .and_then(|pair| u8::from_str_radix(pair, 16).ok())
                .ok_or(cursor::NotThisForm)
        })
        .collect::<cursor::Read<Vec<u8>>>()?;
    from_wkb(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_postgis_text_wkt_and_geojson() {
        let postgis = from_text("0101000020E6100000CDCCCCCCCCCC0240CDCCCCCCCC6C4840").unwrap();
        assert_eq!(postgis.form, Form::Ewkb);
        assert_eq!(ewkt(&postgis), "SRID=4326;POINT (2.35 48.85)");
        assert_eq!(from_text("POINT(1 2)").unwrap().form, Form::Wkt);
        assert_eq!(
            from_text(r#"{"type":"Point","coordinates":[1,2]}"#)
                .unwrap()
                .form,
            Form::GeoJson
        );
        for not_one in ["deadbeef", "plain text", "0101000000", "{}"] {
            assert_eq!(from_text(not_one), None, "{not_one}");
        }
    }

    #[test]
    fn tries_each_binary_form_in_turn() {
        let wkb = [
            &[1_u8, 1, 0, 0, 0][..],
            &1.0_f64.to_le_bytes(),
            &2.0_f64.to_le_bytes(),
        ]
        .concat();
        assert_eq!(from_bytes(&wkb, BytesFrom::Any).unwrap().form, Form::Wkb);
        let mysql = [&4326_i32.to_le_bytes()[..], &wkb].concat();
        assert_eq!(
            from_bytes(&mysql, BytesFrom::Any).unwrap().form,
            Form::Mysql
        );
        // A PNG's first bytes are no geometry.
        assert_eq!(
            from_bytes(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR", BytesFrom::Any),
            None
        );
        assert_eq!(
            from_bytes(&wkb, BytesFrom::SqlServer { geography: false }),
            None
        );
    }
}
