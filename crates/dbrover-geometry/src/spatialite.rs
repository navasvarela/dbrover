//! SpatiaLite's geometry blob (SpatiaLite's documentation, "BLOB-Geometry"): a start byte,
//! the byte order, the SRID, the bounding rectangle, a class type and a body without WKB's
//! per-part headers, then an end byte. Read without `mod_spatialite` loaded.

use crate::cursor::{Cursor, NotThisForm, Order, Read};
use crate::model::{Coord, Form, Geometry, Line, Spatial};

const START: u8 = 0x00;
const MBR_END: u8 = 0x7C;
const ENTITY: u8 = 0x69;
const END: u8 = 0xFE;

pub(crate) fn read(bytes: &[u8]) -> Read<Spatial> {
    let (&end, body) = bytes.split_last().ok_or(NotThisForm)?;
    if end != END {
        return Err(NotThisForm);
    }
    let mut cursor = Cursor::new(body);
    if cursor.u8()? != START {
        return Err(NotThisForm);
    }
    let order = Order::from_flag(cursor.u8()?).ok_or(NotThisForm)?;
    let srid = cursor.i32(order)?;
    cursor.take(4 * 8)?;
    if cursor.u8()? != MBR_END {
        return Err(NotThisForm);
    }
    let class = Class::read(&mut cursor, order)?;
    let geometry = class.body(&mut cursor, order)?;
    if !cursor.at_end() {
        return Err(NotThisForm);
    }
    Ok(Spatial {
        srid: (srid > 0).then_some(srid),
        ..Spatial::new(geometry, Form::SpatiaLite)
    })
}

/// A class type: its kind, 1 to 7 as in WKB, and its dimensions, in the thousands as ISO's.
/// The compressed classes (a million and up) aren't read.
struct Class {
    kind: u32,
    z: bool,
    m: bool,
}

impl Class {
    fn read(cursor: &mut Cursor<'_>, order: Order) -> Read<Self> {
        let code = cursor.u32(order)?;
        let (z, m) = match code / 1000 {
            0 => (false, false),
            1 => (true, false),
            2 => (false, true),
            3 => (true, true),
            _ => return Err(NotThisForm),
        };
        Ok(Self {
            kind: code % 1000,
            z,
            m,
        })
    }

    fn coord(&self, cursor: &mut Cursor<'_>, order: Order) -> Read<Coord> {
        Ok(Coord {
            x: cursor.f64(order)?,
            y: cursor.f64(order)?,
            z: self.z.then(|| cursor.f64(order)).transpose()?,
            m: self.m.then(|| cursor.f64(order)).transpose()?,
        })
    }

    fn line(&self, cursor: &mut Cursor<'_>, order: Order) -> Read<Line> {
        let coord_bytes = 8 * (2 + usize::from(self.z) + usize::from(self.m));
        let count = cursor.count(order, coord_bytes)?;
        (0..count).map(|_| self.coord(cursor, order)).collect()
    }

    fn rings(&self, cursor: &mut Cursor<'_>, order: Order) -> Read<Vec<Line>> {
        let count = cursor.count(order, 4)?;
        (0..count).map(|_| self.line(cursor, order)).collect()
    }

    /// The parts of a multi-geometry, each after an entity marker and its own class.
    fn entities(&self, cursor: &mut Cursor<'_>, order: Order) -> Read<Vec<Geometry>> {
        let count = cursor.count(order, 5)?;
        (0..count)
            .map(|_| {
                if cursor.u8()? != ENTITY {
                    return Err(NotThisForm);
                }
                let class = Self::read(cursor, order)?;
                cursor.nested(|cursor| class.body(cursor, order))
            })
            .collect()
    }

    fn body(&self, cursor: &mut Cursor<'_>, order: Order) -> Read<Geometry> {
        let entities = |cursor: &mut Cursor<'_>| self.entities(cursor, order);
        Ok(match self.kind {
            1 => Geometry::Point(Some(self.coord(cursor, order)?)),
            2 => Geometry::LineString(self.line(cursor, order)?),
            3 => Geometry::Polygon(self.rings(cursor, order)?),
            4 => Geometry::MultiPoint(
                entities(cursor)?
                    .into_iter()
                    .map(|part| match part {
                        Geometry::Point(Some(coord)) => Ok(coord),
                        _ => Err(NotThisForm),
                    })
                    .collect::<Read<_>>()?,
            ),
            5 => Geometry::MultiLineString(
                entities(cursor)?
                    .into_iter()
                    .map(|part| match part {
                        Geometry::LineString(line) => Ok(line),
                        _ => Err(NotThisForm),
                    })
                    .collect::<Read<_>>()?,
            ),
            6 => Geometry::MultiPolygon(
                entities(cursor)?
                    .into_iter()
                    .map(|part| match part {
                        Geometry::Polygon(rings) => Ok(rings),
                        _ => Err(NotThisForm),
                    })
                    .collect::<Read<_>>()?,
            ),
            7 => Geometry::Collection(entities(cursor)?),
            _ => return Err(NotThisForm),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A SpatiaLite blob of `MULTIPOINT((1 2), (3 4))` in SRID 4326, as `ST_GeomFromText` in
    /// SpatiaLite 5 writes it, little-endian.
    fn multipoint() -> Vec<u8> {
        let mut blob = vec![START, 1];
        blob.extend(4326_i32.to_le_bytes());
        for bound in [1.0_f64, 2.0, 3.0, 4.0] {
            blob.extend(bound.to_le_bytes());
        }
        blob.push(MBR_END);
        blob.extend(4_u32.to_le_bytes());
        blob.extend(2_u32.to_le_bytes());
        for (x, y) in [(1.0_f64, 2.0_f64), (3.0, 4.0)] {
            blob.push(ENTITY);
            blob.extend(1_u32.to_le_bytes());
            blob.extend(x.to_le_bytes());
            blob.extend(y.to_le_bytes());
        }
        blob.push(END);
        blob
    }

    #[test]
    fn reads_a_blob_by_its_markers() {
        let spatial = read(&multipoint()).unwrap();
        assert_eq!(spatial.srid, Some(4326));
        assert_eq!(
            spatial.geometry,
            Geometry::MultiPoint(vec![Coord::xy(1.0, 2.0), Coord::xy(3.0, 4.0)])
        );
    }

    #[test]
    fn refuses_a_blob_with_a_marker_out_of_place() {
        let blob = multipoint();
        let mut no_end = blob.clone();
        *no_end.last_mut().unwrap() = 0;
        let mut no_entity = blob.clone();
        no_entity[47] = 0;
        let mut compressed = blob.clone();
        compressed[39..43].copy_from_slice(&1_000_004_u32.to_le_bytes());
        for broken in [no_end, no_entity, compressed, blob[..20].to_vec()] {
            assert_eq!(read(&broken), Err(NotThisForm));
        }
    }
}
