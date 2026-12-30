//! SQL Server's serialization of `geometry` and `geography` (Microsoft's "[MS-SSCLRT]
//! Microsoft SQL Server CLR Types Serialization Formats"): the SRID, a version, flags, then
//! either one point or one segment, or the points, the figures that group them into lines and
//! rings, and the shapes that group the figures. A `geography` stores latitude first.

use crate::cursor::{Cursor, MAX_DEPTH, NotThisForm, Order, Read};
use crate::model::{Coord, Form, Geometry, Line, Spatial};
use crate::wkb::linearised;

const HAS_Z: u8 = 0x01;
const HAS_M: u8 = 0x02;
const SINGLE_POINT: u8 = 0x08;
const SINGLE_LINE_SEGMENT: u8 = 0x10;
/// Version 2's "whole globe", a `geography` covering the earth, which no shape here draws.
const WHOLE_GLOBE: u8 = 0x20;
/// A figure of version 2's arcs, drawn as segments. In version 1 the same attribute is an
/// exterior ring.
const FIGURE_ARC: u8 = 2;
/// A version 2 figure made of segments of lines and arcs, which isn't read.
const FIGURE_COMPOSITE: u8 = 3;

/// Reads `bytes` as a `geography` if `geography`, else as a `geometry`. The serialization
/// doesn't say which; the column's type does, and without it a value is read as a
/// `geometry`.
pub(crate) fn read(bytes: &[u8], geography: bool) -> Read<Spatial> {
    let order = Order::Little;
    let mut cursor = Cursor::new(bytes);
    let srid = cursor.i32(order)?;
    let version = cursor.u8()?;
    if !matches!(version, 1 | 2) {
        return Err(NotThisForm);
    }
    let flags = cursor.u8()?;
    if flags & WHOLE_GLOBE != 0 {
        return Err(NotThisForm);
    }
    let points = Points {
        z: flags & HAS_Z != 0,
        m: flags & HAS_M != 0,
        geography,
    };
    let (geometry, curved) = if flags & SINGLE_POINT != 0 {
        let coords = points.read(&mut cursor, 1)?;
        (Geometry::Point(coords.into_iter().next()), false)
    } else if flags & SINGLE_LINE_SEGMENT != 0 {
        (Geometry::LineString(points.read(&mut cursor, 2)?), false)
    } else {
        Shapes::read(&mut cursor, &points, version)?.geometry()?
    };
    if !cursor.at_end() {
        return Err(NotThisForm);
    }
    Ok(Spatial {
        srid: Some(srid),
        geography,
        curved,
        ..Spatial::new(geometry, Form::SqlServer)
    })
}

struct Points {
    z: bool,
    m: bool,
    geography: bool,
}

impl Points {
    /// `count` points: every x and y, then every Z, then every M.
    fn read(&self, cursor: &mut Cursor<'_>, count: usize) -> Read<Vec<Coord>> {
        let order = Order::Little;
        let mut coords: Vec<Coord> = (0..count)
            .map(|_| {
                let (first, second) = (cursor.f64(order)?, cursor.f64(order)?);
                // A geography's points are latitude, then longitude.
                Ok(if self.geography {
                    Coord::xy(second, first)
                } else {
                    Coord::xy(first, second)
                })
            })
            .collect::<Read<_>>()?;
        if self.z {
            for coord in &mut coords {
                coord.z = Some(cursor.f64(order)?);
            }
        }
        if self.m {
            for coord in &mut coords {
                coord.m = Some(cursor.f64(order)?);
            }
        }
        Ok(coords)
    }

    fn bytes_each(&self) -> usize {
        8 * (2 + usize::from(self.z) + usize::from(self.m))
    }
}

struct Figure {
    attribute: u8,
    first_point: usize,
}

struct Shape {
    parent: Option<usize>,
    first_figure: Option<usize>,
    kind: u8,
}

/// The general form's points, figures and shapes.
struct Shapes {
    version: u8,
    coords: Vec<Coord>,
    figures: Vec<Figure>,
    shapes: Vec<Shape>,
}

/// An offset, where `-1` (all bits set) means none.
fn offset(value: i32) -> Read<Option<usize>> {
    match value {
        -1 => Ok(None),
        value => usize::try_from(value).map(Some).map_err(|_| NotThisForm),
    }
}

impl Shapes {
    fn read(cursor: &mut Cursor<'_>, points: &Points, version: u8) -> Read<Self> {
        let order = Order::Little;
        let count = cursor.count(order, points.bytes_each())?;
        let coords = points.read(cursor, count)?;
        let figure_count = cursor.count(order, 5)?;
        let figures = (0..figure_count)
            .map(|_| {
                let attribute = cursor.u8()?;
                let first_point = offset(cursor.i32(order)?)?.ok_or(NotThisForm)?;
                if first_point > coords.len() || attribute == FIGURE_COMPOSITE && version == 2 {
                    return Err(NotThisForm);
                }
                Ok(Figure {
                    attribute,
                    first_point,
                })
            })
            .collect::<Read<Vec<_>>>()?;
        let shape_count = cursor.count(order, 9)?;
        let shapes = (0..shape_count)
            .map(|_| {
                Ok(Shape {
                    parent: offset(cursor.i32(order)?)?,
                    first_figure: offset(cursor.i32(order)?)?,
                    kind: cursor.u8()?,
                })
            })
            .collect::<Read<Vec<_>>>()?;
        if version == 2 {
            // Segments describe composite curves only, which aren't read.
            let segments = cursor.count(order, 1)?;
            if segments > 0 {
                return Err(NotThisForm);
            }
        }
        Ok(Self {
            version,
            coords,
            figures,
            shapes,
        })
    }

    /// The first shape, which holds the others, and whether any of it was an arc.
    fn geometry(&self) -> Read<(Geometry, bool)> {
        if self
            .shapes
            .first()
            .is_none_or(|shape| shape.parent.is_some())
        {
            return Err(NotThisForm);
        }
        let mut curved = false;
        let geometry = self.shape(0, &mut curved)?;
        Ok((geometry, curved))
    }

    /// The figures of shape `index`: from its first to the next shape's first.
    fn figures_of(&self, index: usize) -> Read<std::ops::Range<usize>> {
        let Some(first) = self.shapes.get(index).ok_or(NotThisForm)?.first_figure else {
            return Ok(0..0);
        };
        let end = self.shapes[index + 1..]
            .iter()
            .find_map(|shape| shape.first_figure)
            .unwrap_or(self.figures.len());
        if first > end || end > self.figures.len() {
            return Err(NotThisForm);
        }
        Ok(first..end)
    }

    /// The points of figure `index`: from its first to the next figure's first.
    fn line(&self, index: usize, curved: &mut bool) -> Read<Line> {
        let figure = self.figures.get(index).ok_or(NotThisForm)?;
        let end = self
            .figures
            .get(index + 1)
            .map_or(self.coords.len(), |next| next.first_point);
        let points = self
            .coords
            .get(figure.first_point..end)
            .ok_or(NotThisForm)?;
        Ok(if self.version == 2 && figure.attribute == FIGURE_ARC {
            *curved = true;
            linearised(points)
        } else {
            points.to_vec()
        })
    }

    fn lines(&self, shape: usize, curved: &mut bool) -> Read<Vec<Line>> {
        self.figures_of(shape)?
            .map(|figure| self.line(figure, curved))
            .collect()
    }

    /// Whether `shape` is so deep in other shapes that nothing may be nested in it.
    fn is_deepest(&self, shape: usize) -> bool {
        let parent = |shape: &usize| self.shapes.get(*shape).and_then(|shape| shape.parent);
        std::iter::successors(Some(shape), parent)
            .nth(MAX_DEPTH)
            .is_some()
    }

    fn children(&self, shape: usize, curved: &mut bool) -> Read<Vec<Geometry>> {
        if self.is_deepest(shape) {
            return Err(NotThisForm);
        }
        (0..self.shapes.len())
            .filter(|&child| self.shapes[child].parent == Some(shape))
            .map(|child| self.shape(child, curved))
            .collect()
    }

    fn shape(&self, index: usize, curved: &mut bool) -> Read<Geometry> {
        let kind = self.shapes.get(index).ok_or(NotThisForm)?.kind;
        let single_line = |lines: Vec<Line>| lines.into_iter().next().unwrap_or_default();
        Ok(match kind {
            1 => Geometry::Point(
                self.lines(index, curved)?
                    .into_iter()
                    .next()
                    .and_then(|line| line.first().copied()),
            ),
            2 | 8 => Geometry::LineString(single_line(self.lines(index, curved)?)),
            3 | 10 => Geometry::Polygon(self.lines(index, curved)?),
            4 => Geometry::MultiPoint(
                self.children(index, curved)?
                    .iter()
                    .flat_map(Geometry::coords)
                    .copied()
                    .collect(),
            ),
            5 => Geometry::MultiLineString(
                self.children(index, curved)?
                    .into_iter()
                    .map(|child| match child {
                        Geometry::LineString(line) => Ok(line),
                        _ => Err(NotThisForm),
                    })
                    .collect::<Read<_>>()?,
            ),
            6 => Geometry::MultiPolygon(
                self.children(index, curved)?
                    .into_iter()
                    .map(|child| match child {
                        Geometry::Polygon(rings) => Ok(rings),
                        _ => Err(NotThisForm),
                    })
                    .collect::<Read<_>>()?,
            ),
            7 => Geometry::Collection(self.children(index, curved)?),
            _ => return Err(NotThisForm),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(text: &str) -> Vec<u8> {
        let text = text.trim_start_matches("0x");
        (0..text.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
            .collect()
    }

    fn square(size: f64, at: f64) -> Line {
        vec![
            Coord::xy(at, at),
            Coord::xy(at + size, at),
            Coord::xy(at + size, at + size),
            Coord::xy(at, at + size),
            Coord::xy(at, at),
        ]
    }

    /// Values SQL Server 2022 wrote for each WKT, `CAST(… AS varbinary(max))`, recorded from
    /// the compose server on 2026-11-30.
    #[test]
    fn reads_values_sql_server_wrote() {
        let geometry = |text: &str| read(&hex(text), false).unwrap();
        assert_eq!(
            geometry("0x00000000010C000000000000F03F0000000000000040").geometry,
            Geometry::Point(Some(Coord::xy(1.0, 2.0)))
        );
        assert_eq!(
            geometry("0x00000000010D000000000000F03F00000000000000400000000000000840").geometry,
            Geometry::Point(Some(Coord {
                x: 1.0,
                y: 2.0,
                z: Some(3.0),
                m: None
            }))
        );
        assert_eq!(
            geometry("0x000000000104000000000000000001000000FFFFFFFFFFFFFFFF01").geometry,
            Geometry::Point(None)
        );
        assert_eq!(
            geometry(
                "0x0000000001040300000000000000000000000000000000000000000000000000F03F000000000000F03F0000000000000040000000000000000001000000010000000001000000FFFFFFFF0000000002"
            )
            .geometry,
            Geometry::LineString(vec![
                Coord::xy(0.0, 0.0),
                Coord::xy(1.0, 1.0),
                Coord::xy(2.0, 0.0)
            ])
        );
        assert_eq!(
            geometry(
                "0x0000000001040A0000000000000000000000000000000000000000000000000010400000000000000000000000000000104000000000000010400000000000000000000000000000104000000000000000000000000000000000000000000000F03F000000000000F03F0000000000000040000000000000F03F00000000000000400000000000000040000000000000F03F0000000000000040000000000000F03F000000000000F03F020000000200000000000500000001000000FFFFFFFF0000000003"
            )
            .geometry,
            Geometry::Polygon(vec![
                vec![
                    Coord::xy(0.0, 0.0),
                    Coord::xy(4.0, 0.0),
                    Coord::xy(4.0, 4.0),
                    Coord::xy(0.0, 4.0),
                    Coord::xy(0.0, 0.0)
                ],
                square(1.0, 1.0)
            ])
        );
        assert_eq!(
            geometry(
                "0x00000000010402000000000000000000F03F000000000000004000000000000008400000000000001040020000000100000000010100000003000000FFFFFFFF0000000004000000000000000001000000000100000001"
            )
            .geometry,
            Geometry::MultiPoint(vec![Coord::xy(1.0, 2.0), Coord::xy(3.0, 4.0)])
        );
        assert_eq!(
            geometry(
                "0x00000000010403000000000000000000F03F000000000000004000000000000000000000000000000000000000000000F03F000000000000F03F020000000100000000010100000003000000FFFFFFFF0000000007000000000000000001000000000100000002"
            )
            .geometry,
            Geometry::Collection(vec![
                Geometry::Point(Some(Coord::xy(1.0, 2.0))),
                Geometry::LineString(vec![Coord::xy(0.0, 0.0), Coord::xy(1.0, 1.0)])
            ])
        );
        let multipolygon = geometry(
            "0x110F000001040800000000000000000000000000000000000000000000000000F03F0000000000000000000000000000F03F000000000000F03F0000000000000000000000000000000000000000000000400000000000000040000000000000084000000000000000400000000000000840000000000000084000000000000000400000000000000040020000000200000000020400000003000000FFFFFFFF0000000006000000000000000003000000000100000003",
        );
        assert_eq!(multipolygon.srid, Some(3857));
        let Geometry::MultiPolygon(polygons) = multipolygon.geometry else {
            panic!("a multipolygon");
        };
        assert_eq!(polygons.len(), 2);
    }

    #[test]
    fn reads_a_geography_latitude_first() {
        // `geography::Point(48.85, 2.35, 4326)`: latitude, then longitude.
        let point = read(&hex("0xE6100000010CCDCCCCCCCC6C4840CDCCCCCCCCCC0240"), true).unwrap();
        assert_eq!(point.srid, Some(4326));
        assert!(point.geography);
        assert_eq!(
            point.geometry,
            Geometry::Point(Some(Coord::xy(2.35, 48.85)))
        );
        // `LINESTRING(2.35 48.85, 2.36 48.86)` in 4326, one segment.
        let segment = read(
            &hex("0xE61000000114CDCCCCCCCC6C4840CDCCCCCCCCCC0240AE47E17A146E4840E17A14AE47E10240"),
            true,
        )
        .unwrap();
        assert_eq!(
            segment.geometry,
            Geometry::LineString(vec![Coord::xy(2.35, 48.85), Coord::xy(2.36, 48.86)])
        );
    }

    #[test]
    fn refuses_what_isnt_its_serialization() {
        let point = hex("0x00000000010C000000000000F03F0000000000000040");
        let mut wrong_version = point.clone();
        wrong_version[4] = 3;
        for broken in [
            wrong_version,
            point[..20].to_vec(),
            [point.as_slice(), &[0]].concat(),
            hex("0101000000000000000000F03F0000000000000040"),
        ] {
            assert_eq!(read(&broken, false), Err(NotThisForm), "{broken:?}");
        }
    }
}
