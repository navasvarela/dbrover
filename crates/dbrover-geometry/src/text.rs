//! Well-Known Text, read through georust's `wkt` and written here, with PostGIS's `SRID=n;`
//! prefix (EWKT).

use std::fmt::Write as _;
use std::str::FromStr;

use wkt::Wkt;

use crate::cursor::{NotThisForm, Read};
use crate::model::{Coord, Form, Geometry, Line, Spatial};

/// The keywords a WKT value starts with, for telling one from other text before parsing.
const KEYWORDS: [&str; 7] = [
    "POINT",
    "LINESTRING",
    "POLYGON",
    "MULTIPOINT",
    "MULTILINESTRING",
    "MULTIPOLYGON",
    "GEOMETRYCOLLECTION",
];

/// `text` as WKT or EWKT, if it is one whole. A text that only starts like one, such as
/// `POINT(1 2) is the depot`, isn't taken for a geometry.
pub(crate) fn read(text: &str) -> Read<Spatial> {
    let text = text.trim();
    let (srid, wkt_text) = match text.strip_prefix("SRID=") {
        Some(rest) => {
            let (srid, rest) = rest.split_once(';').ok_or(NotThisForm)?;
            (Some(srid.trim().parse().map_err(|_| NotThisForm)?), rest)
        }
        None => (None, text),
    };
    let upper = wkt_text.trim().to_ascii_uppercase();
    if !KEYWORDS.iter().any(|keyword| upper.starts_with(keyword)) || !ends_with_its_wkt(&upper) {
        return Err(NotThisForm);
    }
    let parsed = Wkt::<f64>::from_str(wkt_text).map_err(|_| NotThisForm)?;
    Ok(Spatial {
        srid,
        ..Spatial::new(
            geometry(&parsed),
            if srid.is_some() {
                Form::Ewkt
            } else {
                Form::Wkt
            },
        )
    })
}

/// Whether nothing follows the WKT in `text`: its outermost parenthesis closes at the end, or
/// it is `EMPTY`. The parser stops at the geometry's end and leaves the rest unread.
fn ends_with_its_wkt(text: &str) -> bool {
    let Some(open) = text.find('(') else {
        return text.ends_with("EMPTY");
    };
    let mut depth = 0_usize;
    for (index, byte) in text.bytes().enumerate().skip(open) {
        match byte {
            b'(' => depth += 1,
            b')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return index + 1 == text.len();
                }
            }
            _ => {}
        }
    }
    false
}

fn coord(coord: &wkt::types::Coord<f64>) -> Coord {
    Coord {
        x: coord.x,
        y: coord.y,
        z: coord.z,
        m: coord.m,
    }
}

fn line(line: &wkt::types::LineString<f64>) -> Line {
    line.coords().iter().map(coord).collect()
}

fn rings(polygon: &wkt::types::Polygon<f64>) -> Vec<Line> {
    polygon.rings().iter().map(line).collect()
}

fn geometry(parsed: &Wkt<f64>) -> Geometry {
    match parsed {
        Wkt::Point(point) => Geometry::Point(point.coord().map(coord)),
        Wkt::LineString(points) => Geometry::LineString(line(points)),
        Wkt::Polygon(polygon) => Geometry::Polygon(rings(polygon)),
        Wkt::MultiPoint(points) => Geometry::MultiPoint(
            points
                .points()
                .iter()
                .filter_map(|point| point.coord().map(coord))
                .collect(),
        ),
        Wkt::MultiLineString(lines) => {
            Geometry::MultiLineString(lines.line_strings().iter().map(line).collect())
        }
        Wkt::MultiPolygon(polygons) => {
            Geometry::MultiPolygon(polygons.polygons().iter().map(rings).collect())
        }
        Wkt::GeometryCollection(parts) => {
            Geometry::Collection(parts.geometries().iter().map(geometry).collect())
        }
    }
}

/// `spatial` as WKT, with `SRID=n;` before it where it has an SRID (EWKT).
pub fn ewkt(spatial: &Spatial) -> String {
    match spatial.srid {
        Some(srid) => format!("SRID={srid};{}", wkt(&spatial.geometry)),
        None => wkt(&spatial.geometry),
    }
}

/// `geometry` as WKT: `POLYGON Z ((0 0 1, …))`, `EMPTY` for an empty part.
pub fn wkt(geometry: &Geometry) -> String {
    let (z, m) = geometry.dimensions();
    let dimensions = match (z, m) {
        (false, false) => "",
        (true, false) => " Z",
        (false, true) => " M",
        (true, true) => " ZM",
    };
    let keyword = match geometry {
        Geometry::Point(_) => "POINT",
        Geometry::LineString(_) => "LINESTRING",
        Geometry::Polygon(_) => "POLYGON",
        Geometry::MultiPoint(_) => "MULTIPOINT",
        Geometry::MultiLineString(_) => "MULTILINESTRING",
        Geometry::MultiPolygon(_) => "MULTIPOLYGON",
        Geometry::Collection(_) => "GEOMETRYCOLLECTION",
    };
    format!("{keyword}{dimensions} {}", body(geometry))
}

fn body(geometry: &Geometry) -> String {
    match geometry {
        Geometry::Point(None) => "EMPTY".to_owned(),
        Geometry::Point(Some(point)) => format!("({})", position(point)),
        Geometry::LineString(points) => line_text(points),
        Geometry::Polygon(rings) => list(rings.iter().map(|ring| line_text(ring))),
        Geometry::MultiPoint(points) => {
            list(points.iter().map(|point| format!("({})", position(point))))
        }
        Geometry::MultiLineString(lines) => list(lines.iter().map(|line| line_text(line))),
        Geometry::MultiPolygon(polygons) => list(
            polygons
                .iter()
                .map(|rings| list(rings.iter().map(|ring| line_text(ring)))),
        ),
        Geometry::Collection(parts) => list(parts.iter().map(wkt)),
    }
}

fn line_text(points: &[Coord]) -> String {
    list(points.iter().map(position))
}

/// Parenthesised and comma-separated, or `EMPTY`.
fn list(items: impl Iterator<Item = String>) -> String {
    let items: Vec<String> = items.collect();
    if items.is_empty() {
        "EMPTY".to_owned()
    } else {
        format!("({})", items.join(", "))
    }
}

/// A position's numbers, each as short as reads back the same.
fn position(coord: &Coord) -> String {
    let mut text = format!("{} {}", coord.x, coord.y);
    for value in [coord.z, coord.m].into_iter().flatten() {
        let _ = write!(text, " {value}");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_wkt_and_ewkt_and_writes_them_back() {
        for text in [
            "POINT (1 2)",
            "SRID=4326;POLYGON ((0 0, 4 0, 4 4, 0 0), (1 1, 2 1, 2 2, 1 1))",
            "MULTIPOINT ((1 2), (3 4))",
            "LINESTRING Z (0 0 1, 1 1 2)",
            "GEOMETRYCOLLECTION (POINT (1 2), LINESTRING (0 0, 1 1))",
            "POINT EMPTY",
            "SRID=3857;MULTIPOLYGON (((0 0, 1 0, 1 1, 0 0)), ((2 2, 3 2, 3 3, 2 2)))",
        ] {
            let spatial = read(text).unwrap_or_else(|_| panic!("{text}"));
            assert_eq!(ewkt(&spatial), text);
        }
        assert_eq!(
            read("point(1.5 -2)").unwrap().geometry,
            Geometry::Point(Some(Coord::xy(1.5, -2.0)))
        );
    }

    #[test]
    fn takes_only_whole_wkt_for_a_geometry() {
        for text in [
            "POINT(1 2) is the depot",
            "Pointless",
            "SRID=x;POINT(1 2)",
            "LINESTRING(0 0, 1",
            "the POINT(1 2)",
        ] {
            assert_eq!(read(text), Err(NotThisForm), "{text}");
        }
    }
}
