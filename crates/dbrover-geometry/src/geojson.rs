//! GeoJSON (RFC 7946), read from a geometry, a `Feature` or a `FeatureCollection`, and written
//! from any geometry. GeoJSON's coordinates are WGS 84 longitude and latitude by definition.

use serde_json::{Map, Value, json};

use crate::cursor::{MAX_DEPTH, NotThisForm, Read};
use crate::model::{Coord, Form, Geometry, Line, Spatial, WGS_84};

/// `text` as GeoJSON, if it is a geometry, a `Feature` or a `FeatureCollection`.
pub(crate) fn read(text: &str) -> Read<Spatial> {
    let trimmed = text.trim_start();
    if !trimmed.starts_with('{') {
        return Err(NotThisForm);
    }
    let value: Value = serde_json::from_str(trimmed).map_err(|_| NotThisForm)?;
    Ok(Spatial {
        srid: Some(WGS_84),
        ..Spatial::new(geometry_of(&value, 0)?, Form::GeoJson)
    })
}

/// A JSON object read as GeoJSON, for a document's field that holds one (MongoDB's, a search
/// engine's `geo_shape`).
pub fn from_json(value: &Value) -> Option<Spatial> {
    let geometry = geometry_of(value, 0).ok()?;
    let spatial = Spatial {
        srid: Some(WGS_84),
        ..Spatial::new(geometry, Form::GeoJson)
    };
    spatial.is_drawable().then_some(spatial)
}

fn geometry_of(value: &Value, depth: usize) -> Read<Geometry> {
    if depth > MAX_DEPTH {
        return Err(NotThisForm);
    }
    let nested = |value| geometry_of(value, depth + 1);
    let object = value.as_object().ok_or(NotThisForm)?;
    let kind = object
        .get("type")
        .and_then(Value::as_str)
        .ok_or(NotThisForm)?;
    let coordinates = || object.get("coordinates").ok_or(NotThisForm);
    Ok(match kind {
        "Point" => Geometry::Point(position(coordinates()?)?),
        "LineString" => Geometry::LineString(line(coordinates()?)?),
        "Polygon" => Geometry::Polygon(lines(coordinates()?)?),
        "MultiPoint" => Geometry::MultiPoint(line(coordinates()?)?),
        "MultiLineString" => Geometry::MultiLineString(lines(coordinates()?)?),
        "MultiPolygon" => Geometry::MultiPolygon(
            array(coordinates()?)?
                .iter()
                .map(lines)
                .collect::<Read<_>>()?,
        ),
        "GeometryCollection" => Geometry::Collection(
            array(object.get("geometries").ok_or(NotThisForm)?)?
                .iter()
                .map(nested)
                .collect::<Read<_>>()?,
        ),
        "Feature" => match object.get("geometry").ok_or(NotThisForm)? {
            Value::Null => Geometry::Collection(Vec::new()),
            geometry => nested(geometry)?,
        },
        "FeatureCollection" => Geometry::Collection(
            array(object.get("features").ok_or(NotThisForm)?)?
                .iter()
                .map(nested)
                .collect::<Read<_>>()?,
        ),
        _ => return Err(NotThisForm),
    })
}

fn array(value: &Value) -> Read<&Vec<Value>> {
    value.as_array().ok_or(NotThisForm)
}

/// `[x, y]` or `[x, y, z]`; an empty array is an empty point.
fn position(value: &Value) -> Read<Option<Coord>> {
    let numbers = array(value)?;
    if numbers.is_empty() {
        return Ok(None);
    }
    let number = |index: usize| numbers.get(index).and_then(Value::as_f64);
    if numbers.len() > 4 {
        return Err(NotThisForm);
    }
    Ok(Some(Coord {
        x: number(0).ok_or(NotThisForm)?,
        y: number(1).ok_or(NotThisForm)?,
        z: number(2),
        m: None,
    }))
}

fn line(value: &Value) -> Read<Line> {
    array(value)?
        .iter()
        .map(|item| position(item)?.ok_or(NotThisForm))
        .collect()
}

fn lines(value: &Value) -> Read<Vec<Line>> {
    array(value)?.iter().map(line).collect()
}

/// `geometry` as GeoJSON, pretty-printed for the value panel. M values have no place in
/// GeoJSON and are left out.
pub fn to_geojson(geometry: &Geometry) -> String {
    serde_json::to_string_pretty(&geometry_value(geometry)).unwrap_or_default()
}

fn geometry_value(geometry: &Geometry) -> Value {
    let positions = |points: &[Coord]| Value::Array(points.iter().map(position_value).collect());
    let lines = |lines: &[Line]| Value::Array(lines.iter().map(|line| positions(line)).collect());
    let (kind, coordinates) = match geometry {
        Geometry::Point(point) => (
            "Point",
            point.as_ref().map_or_else(|| json!([]), position_value),
        ),
        Geometry::LineString(points) => ("LineString", positions(points)),
        Geometry::Polygon(rings) => ("Polygon", lines(rings)),
        Geometry::MultiPoint(points) => ("MultiPoint", positions(points)),
        Geometry::MultiLineString(parts) => ("MultiLineString", lines(parts)),
        Geometry::MultiPolygon(polygons) => (
            "MultiPolygon",
            Value::Array(polygons.iter().map(|rings| lines(rings)).collect()),
        ),
        Geometry::Collection(parts) => {
            let mut object = Map::new();
            object.insert("type".to_owned(), json!("GeometryCollection"));
            object.insert(
                "geometries".to_owned(),
                Value::Array(parts.iter().map(geometry_value).collect()),
            );
            return Value::Object(object);
        }
    };
    json!({ "type": kind, "coordinates": coordinates })
}

fn position_value(coord: &Coord) -> Value {
    match coord.z {
        Some(z) => json!([coord.x, coord.y, z]),
        None => json!([coord.x, coord.y]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_geometries_features_and_collections() {
        let point = read(r#"{"type": "Point", "coordinates": [2.35, 48.85]}"#).unwrap();
        assert_eq!(point.srid, Some(WGS_84));
        assert_eq!(
            point.geometry,
            Geometry::Point(Some(Coord::xy(2.35, 48.85)))
        );

        let feature = read(
            r#"{"type": "Feature", "properties": {"name": "depot"},
                "geometry": {"type": "LineString", "coordinates": [[0, 0], [1, 1]]}}"#,
        )
        .unwrap();
        assert_eq!(
            feature.geometry,
            Geometry::LineString(vec![Coord::xy(0.0, 0.0), Coord::xy(1.0, 1.0)])
        );
        let collection = read(
            r#"{"type": "FeatureCollection", "features": [
                {"type": "Feature", "geometry": {"type": "Point", "coordinates": [1, 2]}}]}"#,
        )
        .unwrap();
        assert!(matches!(collection.geometry, Geometry::Collection(parts) if parts.len() == 1));
    }

    #[test]
    fn writes_geojson_that_reads_back() {
        let polygon = Geometry::MultiPolygon(vec![vec![vec![
            Coord::xy(0.0, 0.0),
            Coord::xy(1.0, 0.0),
            Coord::xy(1.0, 1.0),
            Coord::xy(0.0, 0.0),
        ]]]);
        assert_eq!(read(&to_geojson(&polygon)).unwrap().geometry, polygon);
    }

    #[test]
    fn takes_other_json_for_json() {
        for text in [
            r#"{"type": "user", "name": "ada"}"#,
            r#"{"type": "Point"}"#,
            r#"{"type": "Point", "coordinates": ["a", "b"]}"#,
            "[1, 2]",
            "not json",
        ] {
            assert_eq!(read(text), Err(NotThisForm), "{text}");
        }
    }
}
