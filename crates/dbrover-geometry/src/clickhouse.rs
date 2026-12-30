//! ClickHouse's geo types (ClickHouse's documentation, "Geo Data Types"): a `Point` is a tuple
//! of two numbers, a `Ring` or `LineString` an array of points, a `Polygon` or
//! `MultiLineString` an array of those, a `MultiPolygon` an array of polygons. The text alone
//! can't tell a ring from a line or a polygon from lines, so the column's type says which.

use crate::cursor::{MAX_DEPTH, NotThisForm, Read};
use crate::model::{Coord, Form, Geometry, Line, Spatial};

/// A ClickHouse geo type, by the column's declared type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClickHouseShape {
    Point,
    Ring,
    LineString,
    MultiLineString,
    Polygon,
    MultiPolygon,
}

impl ClickHouseShape {
    /// The shape a column declared as `type_name` holds: `Polygon`, or one inside `Nullable(…)`
    /// or `LowCardinality(…)`.
    pub fn of_type(type_name: &str) -> Option<Self> {
        let mut name = type_name.trim();
        for wrapper in ["Nullable(", "LowCardinality("] {
            if let Some(inner) = name
                .strip_prefix(wrapper)
                .and_then(|rest| rest.strip_suffix(')'))
            {
                name = inner.trim();
            }
        }
        Some(match name {
            "Point" => Self::Point,
            "Ring" => Self::Ring,
            "LineString" => Self::LineString,
            "MultiLineString" => Self::MultiLineString,
            "Polygon" => Self::Polygon,
            "MultiPolygon" => Self::MultiPolygon,
            _ => return None,
        })
    }
}

/// `text` as `shape`, written with tuples or arrays: `(1.5,2.5)`, `[[(0,0),(1,0)]]`, or the
/// JSON a driver may give, `[[0,0],[1,0]]`.
pub fn read(text: &str, shape: ClickHouseShape) -> Read<Spatial> {
    let mut parser = Parser {
        text: text.as_bytes(),
        at: 0,
    };
    let nested = parser.nested(0)?;
    parser.skip_space();
    if parser.at != parser.text.len() {
        return Err(NotThisForm);
    }
    let geometry = match shape {
        ClickHouseShape::Point => Geometry::Point(Some(point(&nested)?)),
        ClickHouseShape::Ring | ClickHouseShape::LineString => Geometry::LineString(line(&nested)?),
        ClickHouseShape::MultiLineString => Geometry::MultiLineString(lines(&nested)?),
        ClickHouseShape::Polygon => Geometry::Polygon(lines(&nested)?),
        ClickHouseShape::MultiPolygon => {
            Geometry::MultiPolygon(items(&nested)?.iter().map(lines).collect::<Read<_>>()?)
        }
    };
    Ok(Spatial::new(geometry, Form::ClickHouse))
}

/// A number, or a tuple or array of them, nested.
#[derive(Debug, Clone, PartialEq)]
enum Nested {
    Number(f64),
    List(Vec<Nested>),
}

fn items(nested: &Nested) -> Read<&[Nested]> {
    match nested {
        Nested::List(items) => Ok(items),
        Nested::Number(_) => Err(NotThisForm),
    }
}

fn point(nested: &Nested) -> Read<Coord> {
    match items(nested)? {
        [Nested::Number(x), Nested::Number(y)] => Ok(Coord::xy(*x, *y)),
        _ => Err(NotThisForm),
    }
}

fn line(nested: &Nested) -> Read<Line> {
    items(nested)?.iter().map(point).collect()
}

fn lines(nested: &Nested) -> Read<Vec<Line>> {
    items(nested)?.iter().map(line).collect()
}

struct Parser<'a> {
    text: &'a [u8],
    at: usize,
}

impl Parser<'_> {
    fn skip_space(&mut self) {
        while self.text.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
    }

    fn nested(&mut self, depth: usize) -> Read<Nested> {
        if depth > MAX_DEPTH {
            return Err(NotThisForm);
        }
        self.skip_space();
        let close = match self.text.get(self.at) {
            Some(b'(') => b')',
            Some(b'[') => b']',
            Some(_) => return self.number(),
            None => return Err(NotThisForm),
        };
        self.at += 1;
        let mut items = Vec::new();
        loop {
            self.skip_space();
            if self.text.get(self.at) == Some(&close) {
                self.at += 1;
                return Ok(Nested::List(items));
            }
            if !items.is_empty() {
                if self.text.get(self.at) != Some(&b',') {
                    return Err(NotThisForm);
                }
                self.at += 1;
            }
            items.push(self.nested(depth + 1)?);
        }
    }

    fn number(&mut self) -> Read<Nested> {
        let start = self.at;
        while self
            .text
            .get(self.at)
            .is_some_and(|byte| byte.is_ascii_digit() || b"+-.eE".contains(byte))
        {
            self.at += 1;
        }
        let digits = std::str::from_utf8(&self.text[start..self.at]).map_err(|_| NotThisForm)?;
        digits.parse().map(Nested::Number).map_err(|_| NotThisForm)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As ClickHouse 25.8 wrote them, recorded on 2026-11-29, and as JSON arrays.
    #[test]
    fn reads_each_shape_by_its_type() {
        assert_eq!(
            read("(1.5,2.5)", ClickHouseShape::Point).unwrap().geometry,
            Geometry::Point(Some(Coord::xy(1.5, 2.5)))
        );
        let square = vec![
            Coord::xy(0.0, 0.0),
            Coord::xy(1.0, 0.0),
            Coord::xy(1.0, 1.0),
            Coord::xy(0.0, 0.0),
        ];
        assert_eq!(
            read("[[(0,0),(1,0),(1,1),(0,0)]]", ClickHouseShape::Polygon)
                .unwrap()
                .geometry,
            Geometry::Polygon(vec![square.clone()])
        );
        assert_eq!(
            read("[[0,0],[1,0],[1,1],[0,0]]", ClickHouseShape::Ring)
                .unwrap()
                .geometry,
            Geometry::LineString(square.clone())
        );
        assert_eq!(
            read(
                "[[[(0,0),(1,0),(1,1),(0,0)]]]",
                ClickHouseShape::MultiPolygon
            )
            .unwrap()
            .geometry,
            Geometry::MultiPolygon(vec![vec![square]])
        );
        assert_eq!(
            ClickHouseShape::of_type("Nullable(Polygon)"),
            Some(ClickHouseShape::Polygon)
        );
        assert_eq!(ClickHouseShape::of_type("String"), None);
    }

    #[test]
    fn refuses_text_of_another_shape() {
        for (text, shape) in [
            ("(1,2,3)", ClickHouseShape::Point),
            ("[(0,0)]", ClickHouseShape::Point),
            ("(1,2) and more", ClickHouseShape::Point),
            ("[(0,0),(1,", ClickHouseShape::LineString),
            ("words", ClickHouseShape::LineString),
        ] {
            assert_eq!(read(text, shape), Err(NotThisForm), "{text}");
        }
    }
}
