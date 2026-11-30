//! The forms that put a header of their own before WKB: MySQL's and MariaDB's stored
//! geometries, and GeoPackage's.

use crate::cursor::{Cursor, NotThisForm, Order, Read};
use crate::model::{Form, Spatial};
use crate::wkb;

/// MySQL's and MariaDB's stored form: the SRID as four little-endian bytes, then WKB (MySQL's
/// manual, "Internal Geometry Storage Format"). MySQL stores a geographic SRID's points
/// longitude first, whatever order its WKT and `ST_AsBinary` use, so the bytes are read as
/// they are.
pub(crate) fn mysql(bytes: &[u8]) -> Read<Spatial> {
    let mut cursor = Cursor::new(bytes);
    let srid = cursor.i32(Order::Little)?;
    let parsed = wkb::read(&mut cursor)?;
    if !cursor.at_end() || parsed.extended {
        return Err(NotThisForm);
    }
    Ok(Spatial {
        srid: Some(srid),
        curved: parsed.curved,
        ..Spatial::new(parsed.geometry, Form::Mysql)
    })
}

/// A GeoPackage geometry blob (the GeoPackage standard, 2.1.3): `GP`, a version, flags giving
/// the header's byte order and the envelope that follows, the SRID, then WKB.
pub(crate) fn geopackage(bytes: &[u8]) -> Read<Spatial> {
    let mut cursor = Cursor::new(bytes);
    if cursor.take(2)? != b"GP" || cursor.u8()? != 0 {
        return Err(NotThisForm);
    }
    let flags = cursor.u8()?;
    let order = if flags & 1 == 1 {
        Order::Little
    } else {
        Order::Big
    };
    let envelope_doubles = match (flags >> 1) & 0b111 {
        0 => 0,
        1 => 4,
        2 | 3 => 6,
        4 => 8,
        _ => return Err(NotThisForm),
    };
    let srid = cursor.i32(order)?;
    cursor.take(envelope_doubles * 8)?;
    let parsed = wkb::read(&mut cursor)?;
    if !cursor.at_end() {
        return Err(NotThisForm);
    }
    Ok(Spatial {
        // 0 is GeoPackage's "undefined geographic", -1 "undefined Cartesian".
        srid: (srid > 0).then_some(srid),
        curved: parsed.curved,
        ..Spatial::new(parsed.geometry, Form::GeoPackage)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Coord, Geometry};

    fn hex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn reads_mysqls_stored_form_longitude_first() {
        // MySQL 8.4's stored `ST_GeomFromText('POINT(48.85 2.35)', 4326)`, recorded on
        // 2026-11-29: longitude first, though the WKT gave latitude first.
        let spatial = mysql(&hex("E61000000101000000CDCCCCCCCCCC0240CDCCCCCCCC6C4840")).unwrap();
        assert_eq!(spatial.srid, Some(4326));
        assert_eq!(
            spatial.geometry,
            Geometry::Point(Some(Coord::xy(2.35, 48.85)))
        );
        // MariaDB 11.4's stored form of the same WKT, recorded on 2026-11-30, keeps the WKT's
        // order.
        let mariadb = mysql(&hex("E61000000101000000CDCCCCCCCC6C4840CDCCCCCCCCCC0240")).unwrap();
        assert_eq!(
            mariadb.geometry,
            Geometry::Point(Some(Coord::xy(48.85, 2.35)))
        );
    }

    #[test]
    fn reads_a_geopackage_blob_with_its_envelope() {
        let mut blob = b"GP\x00\x03".to_vec();
        blob.extend(4326_i32.to_le_bytes());
        for bound in [1.0_f64, 1.0, 2.0, 2.0] {
            blob.extend(bound.to_le_bytes());
        }
        blob.extend(hex("0101000000000000000000F03F0000000000000040"));
        let spatial = geopackage(&blob).unwrap();
        assert_eq!(spatial.srid, Some(4326));
        assert_eq!(spatial.geometry, Geometry::Point(Some(Coord::xy(1.0, 2.0))));
        assert_eq!(geopackage(&blob[..blob.len() - 1]), Err(NotThisForm));
    }
}
