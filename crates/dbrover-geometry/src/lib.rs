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

/// `bytes` as a geometry, if one of the binary forms reads them to their end. `None` if a
/// position in it is infinite or absurdly far, as for the other readers here.
pub fn from_bytes(bytes: &[u8], from: BytesFrom) -> Option<Spatial> {
    let read = match from {
        BytesFrom::SqlServer { geography } => sqlserver::read(bytes, geography),
        BytesFrom::Any => headers::geopackage(bytes)
            .or_else(|_| spatialite::read(bytes))
            .or_else(|_| from_wkb(bytes))
            .or_else(|_| headers::mysql(bytes)),
    };
    read.ok().filter(Spatial::is_drawable)
}

/// `text` as a geometry: PostGIS's hex EWKB, as its `geometry` and `geography` columns are
/// written as text, WKT or EWKT, or GeoJSON.
pub fn from_text(text: &str) -> Option<Spatial> {
    let trimmed = text.trim();
    hex_ewkb(trimmed)
        .or_else(|_| text::read(trimmed))
        .or_else(|_| geojson::read(trimmed))
        .ok()
        .filter(Spatial::is_drawable)
}

/// `text` as `shape`, as ClickHouse writes its geo types.
pub fn from_clickhouse(text: &str, shape: ClickHouseShape) -> Option<Spatial> {
    clickhouse::read(text, shape)
        .ok()
        .filter(Spatial::is_drawable)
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

    /// Collections inside each other around a point, as each form writes them.
    mod nested {
        const XY: [f64; 2] = [1.0, 2.0];

        fn point() -> Vec<u8> {
            XY.iter().flat_map(|number| number.to_le_bytes()).collect()
        }

        pub fn wkb(levels: usize) -> Vec<u8> {
            let collection_of_one = [1_u8, 7, 0, 0, 0, 1, 0, 0, 0];
            [
                collection_of_one.repeat(levels),
                vec![1, 1, 0, 0, 0],
                point(),
            ]
            .concat()
        }

        pub fn spatialite(levels: usize) -> Vec<u8> {
            let entity_of_one = [0x69_u8, 7, 0, 0, 0, 1, 0, 0, 0];
            let mut blob = vec![0_u8, 1];
            blob.extend(4326_i32.to_le_bytes());
            blob.extend([0; 32]);
            blob.push(0x7C);
            // The outermost has a class but no entity marker.
            blob.extend(&entity_of_one.repeat(levels)[1..]);
            blob.extend([0x69, 1, 0, 0, 0]);
            blob.extend(point());
            blob.push(0xFE);
            blob
        }

        pub fn sql_server(levels: usize) -> Vec<u8> {
            let count = |count: usize| u32::try_from(count).unwrap().to_le_bytes();
            let mut value = 4326_i32.to_le_bytes().to_vec();
            value.extend([1, 4]);
            value.extend(count(1));
            value.extend(point());
            value.extend(count(1));
            value.push(1);
            value.extend(count(0));
            value.extend(count(levels + 1));
            for shape in 0..=levels {
                let parent = i32::try_from(shape).unwrap() - 1;
                value.extend(parent.to_le_bytes());
                value.extend(0_i32.to_le_bytes());
                value.push(if shape == levels { 1 } else { 7 });
            }
            value
        }

        pub fn wkt(levels: usize) -> String {
            let open = "GEOMETRYCOLLECTION(".repeat(levels);
            format!("{open}POINT(1 2){}", ")".repeat(levels))
        }

        pub fn geojson(levels: usize) -> serde_json::Value {
            let point = serde_json::json!({"type": "Point", "coordinates": XY});
            (0..levels).fold(
                point,
                |inner, _| serde_json::json!({"type": "GeometryCollection", "geometries": [inner]}),
            )
        }
    }

    /// The readers call themselves for each level, so one with no limit uses up the stack.
    #[test]
    fn reads_collections_in_collections_to_a_limit() {
        let sql_server = BytesFrom::SqlServer { geography: false };
        let is_read = |levels: usize| {
            [
                from_bytes(&nested::wkb(levels), BytesFrom::Any).is_some(),
                from_bytes(&nested::spatialite(levels), BytesFrom::Any).is_some(),
                from_bytes(&nested::sql_server(levels), sql_server).is_some(),
                from_text(&nested::wkt(levels)).is_some(),
            ]
        };
        assert_eq!(is_read(3), [true; 4]);
        assert_eq!(is_read(cursor::MAX_DEPTH), [true; 4]);
        assert_eq!(is_read(cursor::MAX_DEPTH + 1), [false; 4]);
        assert_eq!(is_read(50_000), [false; 4]);

        assert!(from_json(&nested::geojson(cursor::MAX_DEPTH)).is_some());
        assert_eq!(from_json(&nested::geojson(cursor::MAX_DEPTH + 1)), None);

        let brackets = "[".repeat(100_000);
        assert_eq!(from_clickhouse(&brackets, ClickHouseShape::Polygon), None);
    }

    #[test]
    fn a_position_that_cant_be_drawn_is_no_geometry() {
        for text in [
            "POLYGON((1e999 0, 1e999 1, 1e999 2, 1e999 0))",
            "POLYGON((1.7976931348623157e308 0, 1.7976931348623157e308 1, 1.7976931348623157e308 0))",
            "LINESTRING(0 0, 1 -1e999)",
            "GEOMETRYCOLLECTION(POINT(1 2), POINT(1e999 0))",
        ] {
            assert_eq!(from_text(text), None, "{text}");
        }
        let wkb = |x: f64| {
            [
                &[1_u8, 2, 0, 0, 0, 1, 0, 0, 0][..],
                &x.to_le_bytes(),
                &2.0_f64.to_le_bytes(),
            ]
            .concat()
        };
        assert!(from_bytes(&wkb(1.0), BytesFrom::Any).is_some());
        for x in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(from_bytes(&wkb(x), BytesFrom::Any), None, "{x}");
        }
        assert_eq!(from_clickhouse("(1e999,0)", ClickHouseShape::Point), None);
    }
}
