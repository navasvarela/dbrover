//! Well-Known Binary: OGC's, ISO's with its Z and M codes in the thousands, and PostGIS's
//! extended form with its SRID and dimension flags (the PostGIS manual, "EWKB"). MySQL's,
//! GeoPackage's and DuckDB's values hold WKB after a header of their own.

use crate::cursor::{Cursor, NotThisForm, Order, Read};
use crate::model::{Coord, Geometry, Line};

/// EWKB's flags, in the type's high bits.
const EWKB_Z: u32 = 0x8000_0000;
const EWKB_M: u32 = 0x4000_0000;
const EWKB_SRID: u32 = 0x2000_0000;
const EWKB_FLAGS: u32 = EWKB_Z | EWKB_M | EWKB_SRID;

/// Segments an arc of a circular string is drawn with.
const SEGMENTS_PER_ARC: u32 = 32;

/// A geometry read from WKB, and what its header said.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Parsed {
    pub geometry: Geometry,
    pub srid: Option<i32>,
    /// The header used PostGIS's flags.
    pub extended: bool,
    /// Some of it was a curve.
    pub curved: bool,
}

/// One geometry, with its header, from `cursor`.
pub(crate) fn read(cursor: &mut Cursor<'_>) -> Read<Parsed> {
    let mut curved = false;
    let header = Header::read(cursor)?;
    let geometry = header.body(cursor, &mut curved)?;
    Ok(Parsed {
        geometry,
        srid: header.srid,
        extended: header.extended,
        curved,
    })
}

/// `bytes`, if they are one WKB geometry to their exact end.
pub(crate) fn read_whole(bytes: &[u8]) -> Read<Parsed> {
    let mut cursor = Cursor::new(bytes);
    let parsed = read(&mut cursor)?;
    if cursor.at_end() {
        Ok(parsed)
    } else {
        Err(NotThisForm)
    }
}

/// What a WKB header says: the byte order, the kind, the dimensions and an SRID.
struct Header {
    order: Order,
    kind: u32,
    z: bool,
    m: bool,
    srid: Option<i32>,
    extended: bool,
}

impl Header {
    fn read(cursor: &mut Cursor<'_>) -> Read<Self> {
        let order = Order::from_flag(cursor.u8()?).ok_or(NotThisForm)?;
        let raw = cursor.u32(order)?;
        let extended = raw & EWKB_FLAGS != 0;
        let iso = raw & !EWKB_FLAGS;
        let (kind, iso_dimensions) = (iso % 1000, iso / 1000);
        let (iso_z, iso_m) = match iso_dimensions {
            0 => (false, false),
            1 => (true, false),
            2 => (false, true),
            3 => (true, true),
            _ => return Err(NotThisForm),
        };
        if extended && iso_dimensions != 0 {
            return Err(NotThisForm);
        }
        let srid = if raw & EWKB_SRID != 0 {
            Some(cursor.i32(order)?)
        } else {
            None
        };
        Ok(Self {
            order,
            kind,
            z: iso_z || raw & EWKB_Z != 0,
            m: iso_m || raw & EWKB_M != 0,
            srid,
            extended,
        })
    }

    fn coord_bytes(&self) -> usize {
        8 * (2 + usize::from(self.z) + usize::from(self.m))
    }

    fn coord(&self, cursor: &mut Cursor<'_>) -> Read<Coord> {
        let x = cursor.f64(self.order)?;
        let y = cursor.f64(self.order)?;
        let z = self.z.then(|| cursor.f64(self.order)).transpose()?;
        let m = self.m.then(|| cursor.f64(self.order)).transpose()?;
        Ok(Coord { x, y, z, m })
    }

    fn line(&self, cursor: &mut Cursor<'_>) -> Read<Line> {
        let count = cursor.count(self.order, self.coord_bytes())?;
        (0..count).map(|_| self.coord(cursor)).collect()
    }

    fn rings(&self, cursor: &mut Cursor<'_>) -> Read<Vec<Line>> {
        let count = cursor.count(self.order, 4)?;
        (0..count).map(|_| self.line(cursor)).collect()
    }

    /// The parts of a multi-geometry, each a whole WKB geometry with its own header.
    fn parts(&self, cursor: &mut Cursor<'_>, curved: &mut bool) -> Read<Vec<Geometry>> {
        // A part is at least its byte order and type.
        let count = cursor.count(self.order, 5)?;
        (0..count)
            .map(|_| {
                let part = Self::read(cursor)?;
                cursor.nested(|cursor| part.body(cursor, curved))
            })
            .collect()
    }

    fn body(&self, cursor: &mut Cursor<'_>, curved: &mut bool) -> Read<Geometry> {
        Ok(match self.kind {
            1 => {
                let coord = self.coord(cursor)?;
                // An empty point is written with NaN coordinates.
                Geometry::Point((!coord.x.is_nan() || !coord.y.is_nan()).then_some(coord))
            }
            2 => Geometry::LineString(self.line(cursor)?),
            3 | 17 => Geometry::Polygon(self.rings(cursor)?),
            4 => Geometry::MultiPoint(
                self.parts(cursor, curved)?
                    .into_iter()
                    .map(|part| match part {
                        Geometry::Point(point) => Ok(point),
                        _ => Err(NotThisForm),
                    })
                    .collect::<Read<Vec<_>>>()?
                    .into_iter()
                    .flatten()
                    .collect(),
            ),
            5 | 11 => Geometry::MultiLineString(
                self.parts(cursor, curved)?
                    .into_iter()
                    .map(as_line)
                    .collect::<Read<_>>()?,
            ),
            6 | 12 | 15 | 16 => Geometry::MultiPolygon(
                self.parts(cursor, curved)?
                    .into_iter()
                    .map(|part| match part {
                        Geometry::Polygon(rings) => Ok(rings),
                        _ => Err(NotThisForm),
                    })
                    .collect::<Read<_>>()?,
            ),
            7 => Geometry::Collection(self.parts(cursor, curved)?),
            8 => {
                *curved = true;
                Geometry::LineString(linearised(&self.line(cursor)?))
            }
            9 => {
                *curved = true;
                let mut joined: Line = Vec::new();
                for part in self.parts(cursor, curved)? {
                    let line = as_line(part)?;
                    let continues = joined.last() == line.first();
                    joined.extend(line.into_iter().skip(usize::from(continues)));
                }
                Geometry::LineString(joined)
            }
            10 => {
                *curved = true;
                Geometry::Polygon(
                    self.parts(cursor, curved)?
                        .into_iter()
                        .map(as_line)
                        .collect::<Read<_>>()?,
                )
            }
            _ => return Err(NotThisForm),
        })
    }
}

fn as_line(part: Geometry) -> Read<Line> {
    match part {
        Geometry::LineString(line) => Ok(line),
        _ => Err(NotThisForm),
    }
}

/// A circular string's arcs as segments: each arc runs from a point through the next to the
/// one after, on the circle through all three, the last point of one arc starting the next.
pub(crate) fn linearised(points: &[Coord]) -> Line {
    let Some(first) = points.first() else {
        return Vec::new();
    };
    let mut line = vec![*first];
    for arc in points.windows(3).step_by(2) {
        line.extend(arc_points(arc[0], arc[1], arc[2]));
    }
    line
}

/// The points after `start` along the arc from `start` through `middle` to `end`, ending at
/// `end`. Three points in a line are a straight segment.
fn arc_points(start: Coord, middle: Coord, end: Coord) -> Vec<Coord> {
    let Some((center, radius)) = circle_through(start, middle, end) else {
        return vec![middle, end];
    };
    let angle = |point: Coord| (point.y - center.1).atan2(point.x - center.0);
    let (from, through, to) = (angle(start), angle(middle), angle(end));
    let turn = |from: f64, to: f64| (to - from).rem_euclid(std::f64::consts::TAU);
    // Counter-clockwise from start reaches the middle before the end, or the arc runs the
    // other way.
    let sweep = if turn(from, through) <= turn(from, to) {
        turn(from, to)
    } else {
        -turn(to, from)
    };
    let mut points: Vec<Coord> = (1..SEGMENTS_PER_ARC)
        .map(|step| {
            let angle = from + sweep * f64::from(step) / f64::from(SEGMENTS_PER_ARC);
            Coord::xy(
                center.0 + radius * angle.cos(),
                center.1 + radius * angle.sin(),
            )
        })
        .collect();
    points.push(end);
    points
}

/// The centre and radius of the circle through three points, `None` if they are in a line.
fn circle_through(a: Coord, b: Coord, c: Coord) -> Option<((f64, f64), f64)> {
    let d = 2.0 * (a.x * (b.y - c.y) + b.x * (c.y - a.y) + c.x * (a.y - b.y));
    if d.abs() < f64::EPSILON {
        return None;
    }
    let square = |p: Coord| p.x * p.x + p.y * p.y;
    let x = (square(a) * (b.y - c.y) + square(b) * (c.y - a.y) + square(c) * (a.y - b.y)) / d;
    let y = (square(a) * (c.x - b.x) + square(b) * (a.x - c.x) + square(c) * (b.x - a.x)) / d;
    Some(((x, y), ((a.x - x).powi(2) + (a.y - y).powi(2)).sqrt()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
            .collect()
    }

    /// What PostGIS 3.5 wrote for `SRID=4326;POINT(2.35 48.85)`, recorded on 2026-11-29.
    const POSTGIS_POINT: &str = "0101000020E6100000CDCCCCCCCCCC0240CDCCCCCCCC6C4840";

    #[test]
    fn reads_postgis_extended_wkb() {
        let parsed = read_whole(&hex(POSTGIS_POINT)).unwrap();
        assert_eq!(parsed.srid, Some(4326));
        assert!(parsed.extended);
        assert_eq!(
            parsed.geometry,
            Geometry::Point(Some(Coord::xy(2.35, 48.85)))
        );
    }

    #[test]
    fn reads_iso_and_ewkb_dimensions_in_either_order() {
        // POINT Z (1 2 3), big-endian ISO (1001), and the same as EWKB with its Z flag.
        let iso = hex("00000003E93FF000000000000040000000000000004008000000000000");
        let ewkb = hex("00800000013FF000000000000040000000000000004008000000000000");
        for bytes in [iso, ewkb] {
            assert_eq!(
                read_whole(&bytes).unwrap().geometry,
                Geometry::Point(Some(Coord {
                    x: 1.0,
                    y: 2.0,
                    z: Some(3.0),
                    m: None
                }))
            );
        }
    }

    #[test]
    fn reads_polygons_with_holes_and_collections() {
        // POLYGON((0 0, 4 0, 4 4, 0 0), (1 1, 2 1, 2 2, 1 1)), little-endian.
        let mut polygon = vec![1, 3, 0, 0, 0, 2, 0, 0, 0];
        for ring in [
            [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 0.0)],
            [(1.0, 1.0), (2.0, 1.0), (2.0, 2.0), (1.0, 1.0)],
        ] {
            polygon.extend(4_u32.to_le_bytes());
            for (x, y) in ring {
                polygon.extend(f64::to_le_bytes(x));
                polygon.extend(f64::to_le_bytes(y));
            }
        }
        let Geometry::Polygon(rings) = read_whole(&polygon).unwrap().geometry else {
            panic!("a polygon");
        };
        assert_eq!(rings.len(), 2);

        let mut collection = vec![1, 7, 0, 0, 0, 2, 0, 0, 0];
        collection.extend(&polygon);
        collection.extend(hex("0101000000000000000000F03F0000000000000040"));
        let Geometry::Collection(parts) = read_whole(&collection).unwrap().geometry else {
            panic!("a collection");
        };
        assert_eq!(parts.len(), 2);
    }

    #[test]
    fn reads_an_empty_point_and_refuses_what_isnt_wkb_to_its_end() {
        let empty = hex("0101000000000000000000F87F000000000000F87F");
        assert_eq!(read_whole(&empty).unwrap().geometry, Geometry::Point(None));
        let point = hex("0101000000000000000000F03F0000000000000040");
        for not_wkb in [
            &point[..20],
            &[point.as_slice(), &[0]].concat(),
            &[2, 1, 0, 0, 0],
            &hex("0163000000"),
            b"\x89PNG\r\n\x1a\n" as &[u8],
            &[1, 2, 0, 0, 0, 0xff, 0xff, 0xff, 0x7f],
        ] {
            assert_eq!(read_whole(not_wkb), Err(NotThisForm), "{not_wkb:?}");
        }
    }

    #[test]
    fn draws_a_circular_arc_as_segments_through_its_middle() {
        // A half circle from (−1, 0) through (0, 1) to (1, 0).
        let arc = linearised(&[
            Coord::xy(-1.0, 0.0),
            Coord::xy(0.0, 1.0),
            Coord::xy(1.0, 0.0),
        ]);
        assert_eq!(arc.len(), 1 + SEGMENTS_PER_ARC as usize);
        assert_eq!(arc.last(), Some(&Coord::xy(1.0, 0.0)));
        let top = arc[SEGMENTS_PER_ARC as usize / 2];
        assert!(
            (top.x).abs() < 1e-9 && (top.y - 1.0).abs() < 1e-9,
            "{top:?}"
        );
        // Three points in a line stay a line.
        let straight = linearised(&[
            Coord::xy(0.0, 0.0),
            Coord::xy(1.0, 1.0),
            Coord::xy(2.0, 2.0),
        ]);
        assert_eq!(straight.len(), 3);
    }
}
