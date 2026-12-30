//! One model for every engine's spatial values: a geometry of points, lines and polygons, the
//! SRID its coordinates are in, and the form it was read from.

use std::fmt;

/// A position, with Z (height) and M (a measure) where the value has them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Coord {
    pub x: f64,
    pub y: f64,
    pub z: Option<f64>,
    pub m: Option<f64>,
}

impl Coord {
    pub const fn xy(x: f64, y: f64) -> Self {
        Self {
            x,
            y,
            z: None,
            m: None,
        }
    }
}

/// A line, or a polygon's ring, as its points in order.
pub type Line = Vec<Coord>;

/// A shape. Each may be empty: a point without a position, a line or polygon without points.
/// Curves are read as the segments that draw them, and [`Spatial::curved`] says so.
#[derive(Debug, Clone, PartialEq)]
pub enum Geometry {
    Point(Option<Coord>),
    LineString(Line),
    /// The exterior ring first, then its holes.
    Polygon(Vec<Line>),
    MultiPoint(Vec<Coord>),
    MultiLineString(Vec<Line>),
    MultiPolygon(Vec<Vec<Line>>),
    Collection(Vec<Geometry>),
}

impl Geometry {
    /// How its kind is said: `Polygon`, `Multi line string`.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Point(_) => "Point",
            Self::LineString(_) => "Line string",
            Self::Polygon(_) => "Polygon",
            Self::MultiPoint(_) => "Multi point",
            Self::MultiLineString(_) => "Multi line string",
            Self::MultiPolygon(_) => "Multi polygon",
            Self::Collection(_) => "Geometry collection",
        }
    }

    /// Every position, in order, through every part.
    pub fn coords(&self) -> Box<dyn Iterator<Item = &Coord> + '_> {
        match self {
            Self::Point(point) => Box::new(point.iter()),
            Self::LineString(points) | Self::MultiPoint(points) => Box::new(points.iter()),
            Self::Polygon(lines) | Self::MultiLineString(lines) => Box::new(lines.iter().flatten()),
            Self::MultiPolygon(polygons) => Box::new(polygons.iter().flatten().flatten()),
            Self::Collection(parts) => Box::new(parts.iter().flat_map(Self::coords)),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.coords().next().is_none()
    }

    /// Whether any position has a Z, or an M.
    pub fn dimensions(&self) -> (bool, bool) {
        self.coords().fold((false, false), |(z, m), coord| {
            (z || coord.z.is_some(), m || coord.m.is_some())
        })
    }

    /// The smallest and largest x and y, `None` for an empty geometry.
    pub fn bounds(&self) -> Option<Bounds> {
        self.coords().fold(None, |bounds, coord| {
            Some(match bounds {
                None => Bounds {
                    min: (coord.x, coord.y),
                    max: (coord.x, coord.y),
                },
                Some(bounds) => bounds.with(coord),
            })
        })
    }

    /// The parts a summary counts: polygons' rings, lines, points or parts.
    fn parts(&self) -> String {
        let counted = |count: usize, one: &str, many: &str| {
            format!("{count} {}", if count == 1 { one } else { many })
        };
        match self {
            Self::Point(_) | Self::LineString(_) => String::new(),
            Self::Polygon(rings) => counted(rings.len(), "ring", "rings"),
            Self::MultiPoint(points) => counted(points.len(), "point", "points"),
            Self::MultiLineString(lines) => counted(lines.len(), "line", "lines"),
            Self::MultiPolygon(polygons) => counted(polygons.len(), "polygon", "polygons"),
            Self::Collection(parts) => counted(parts.len(), "part", "parts"),
        }
    }
}

/// The rectangle a geometry fits in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub min: (f64, f64),
    pub max: (f64, f64),
}

impl Bounds {
    fn with(self, coord: &Coord) -> Self {
        Self {
            min: (self.min.0.min(coord.x), self.min.1.min(coord.y)),
            max: (self.max.0.max(coord.x), self.max.1.max(coord.y)),
        }
    }
}

/// How a value was written, which is how it is copied back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// OGC or ISO Well-Known Binary.
    Wkb,
    /// PostGIS's extended WKB, with its SRID and dimension flags, as bytes or as its hex text.
    Ewkb,
    /// MySQL's and MariaDB's stored form: a 4-byte SRID, then WKB.
    Mysql,
    /// A GeoPackage geometry blob.
    GeoPackage,
    /// A SpatiaLite geometry blob.
    SpatiaLite,
    /// SQL Server's serialization of `geometry` and `geography`.
    SqlServer,
    Wkt,
    /// WKT after `SRID=n;`, as PostGIS writes it.
    Ewkt,
    GeoJson,
    /// ClickHouse's nested tuples and arrays.
    ClickHouse,
}

impl Form {
    pub fn name(self) -> &'static str {
        match self {
            Self::Wkb => "WKB",
            Self::Ewkb => "EWKB",
            Self::Mysql => "MySQL geometry",
            Self::GeoPackage => "GeoPackage geometry",
            Self::SpatiaLite => "SpatiaLite geometry",
            Self::SqlServer => "SQL Server geometry",
            Self::Wkt => "WKT",
            Self::Ewkt => "EWKT",
            Self::GeoJson => "GeoJSON",
            Self::ClickHouse => "ClickHouse geometry",
        }
    }
}

/// A spatial value: its geometry, the reference system its coordinates are in, and what it was
/// read from.
#[derive(Debug, Clone, PartialEq)]
pub struct Spatial {
    pub geometry: Geometry,
    /// `None` where the value doesn't say (WKT, plain WKB, ClickHouse).
    pub srid: Option<i32>,
    /// A `geography`, whose coordinates are longitude and latitude on the globe.
    pub geography: bool,
    /// Some of it was a curve, drawn here as segments.
    pub curved: bool,
    pub form: Form,
}

/// The largest x or y of a value that is taken for a geometry. No reference system comes near
/// it. The map multiplies two differences of positions, which this keeps far from infinity, and
/// its triangulation panics on a ring whose every x is infinite, or the largest `f64` there is.
const FURTHEST_POSITION: f64 = 1e100;

/// WGS 84, the longitude and latitude of GPS and GeoJSON.
pub const WGS_84: i32 = 4326;

impl Spatial {
    pub(crate) fn new(geometry: Geometry, form: Form) -> Self {
        Self {
            geometry,
            srid: None,
            geography: false,
            curved: false,
            form,
        }
    }

    /// Whether every position can be drawn: none is infinite, NaN, or past
    /// [`FURTHEST_POSITION`].
    pub(crate) fn is_drawable(&self) -> bool {
        let is_near = |number: f64| number.abs() <= FURTHEST_POSITION;
        self.geometry
            .coords()
            .all(|coord| is_near(coord.x) && is_near(coord.y))
    }

    /// Whether its x and y are longitude and latitude: a geography, or a geographic SRID.
    pub fn is_geographic(&self) -> bool {
        self.geography || matches!(self.srid, Some(WGS_84 | 4269 | 4258))
    }
}

/// The line the value panel shows under the column's name: `Polygon, SRID 4326, 1 ring, 214
/// points`.
impl fmt::Display for Spatial {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.geometry.is_empty() {
            return write!(f, "Empty {}", self.geometry.kind().to_lowercase());
        }
        let mut parts = vec![self.geometry.kind().to_owned()];
        if self.geography {
            parts.push("geography".to_owned());
        }
        if let Some(srid) = self.srid {
            parts.push(format!("SRID {srid}"));
        }
        let shape_parts = self.geometry.parts();
        if !shape_parts.is_empty() {
            parts.push(shape_parts);
        }
        let points = self.geometry.coords().count();
        parts.push(format!(
            "{points} {}",
            if points == 1 { "point" } else { "points" }
        ));
        if self.curved {
            parts.push("curves drawn as segments".to_owned());
        }
        write!(f, "{}", parts.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_a_value_is() {
        let ring = vec![
            Coord::xy(0.0, 0.0),
            Coord::xy(1.0, 0.0),
            Coord::xy(1.0, 1.0),
            Coord::xy(0.0, 0.0),
        ];
        let mut polygon = Spatial::new(Geometry::Polygon(vec![ring]), Form::Ewkb);
        polygon.srid = Some(WGS_84);
        assert_eq!(polygon.to_string(), "Polygon, SRID 4326, 1 ring, 4 points");
        assert!(polygon.is_geographic());

        let empty = Spatial::new(Geometry::LineString(vec![]), Form::Wkt);
        assert_eq!(empty.to_string(), "Empty line string");
        assert_eq!(
            Spatial::new(Geometry::Point(Some(Coord::xy(1.0, 2.0))), Form::Wkt).to_string(),
            "Point, 1 point"
        );
    }

    #[test]
    fn finds_bounds_across_parts() {
        let geometry = Geometry::Collection(vec![
            Geometry::Point(Some(Coord::xy(-1.0, 5.0))),
            Geometry::LineString(vec![Coord::xy(2.0, 0.0), Coord::xy(3.0, 1.0)]),
        ]);
        assert_eq!(
            geometry.bounds(),
            Some(Bounds {
                min: (-1.0, 0.0),
                max: (3.0, 5.0)
            })
        );
        assert_eq!(Geometry::Point(None).bounds(), None);
    }
}
