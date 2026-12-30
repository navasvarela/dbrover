//! The value panel's map (W19f, `docs/value-viewers.md`, "The map"): shapes drawn with egui's
//! painter on plain axes, fitted to their bounds, zoomed about the pointer and moved by hand.
//! Nothing is fetched: there is no basemap here.
//!
//! The steps, each frame: fit or keep the view; draw the axes' grid and labels; fill each
//! polygon from its triangles (worked out once, in the shapes' own coordinates), then outline
//! it, draw lines and points, each line simplified to what the screen shows; then answer the
//! pointer.

use dbrover_geometry::{Bounds, Coord, Form, Geometry, Line, Spatial};

use crate::map_tiles::{self, Basemap, TileView};
use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::{Color32, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};

/// The room left around the shapes when fitted, as a share of the view.
const FIT_MARGIN: f64 = 0.08;
/// A vertex closer than this to the last one kept is left out: the screen can't show it.
const SIMPLIFY_PIXELS: f32 = 0.5;
/// How near the pointer a point or line counts as under it.
const HOVER_PIXELS: f32 = 6.0;
/// The space a tick label wants, so ticks are spaced for it.
const TICK_SPACING_PIXELS: f32 = 80.0;
/// The most vertices drawn, past which the first shapes are drawn and the panel says so.
pub const MAX_VERTICES: usize = 5_000_000;
/// The room on the left and at the bottom for the axes' labels.
const LABEL_ROOM: Vec2 = vec2(52.0, 18.0);

/// One shape on the map, and whether it is the one selected.
pub struct MapShape<'a> {
    pub spatial: &'a Spatial,
    pub selected: bool,
}

/// The map's view, and what was worked out for its shapes.
#[derive(Default)]
pub struct MapState {
    canvas: Canvas,
    /// The shapes in Web Mercator, while they are drawn over tiles.
    projected: Vec<Spatial>,
    /// Whether the canvas was last laid out over tiles, so a change of background fits again.
    over_tiles: bool,
}

/// What a drawing keeps between frames: the view, and the shapes' triangles.
#[derive(Default)]
struct Canvas {
    /// `None` while fitted to the shapes.
    view: Option<View>,
    /// Each shape's polygons' triangles, by shape, then polygon.
    triangles: Vec<Vec<Vec<usize>>>,
}

impl MapState {
    /// Fits the view to the shapes again.
    pub fn fit(&mut self) {
        self.canvas.view = None;
    }
}

/// What the shapes are drawn over: plain axes, or a tile server's map in Web Mercator.
#[derive(Clone, Copy)]
enum Ground<'a> {
    Axes,
    Tiles(&'a Basemap),
}

/// What the map's pointer did: the shape clicked, by its place in the shapes given.
pub struct MapOutput {
    pub clicked: Option<usize>,
}

/// Where the world is on screen: the world position at the view's centre, and screen points
/// per unit, vertically and horizontally. A geographic view's horizontal scale is the vertical
/// one times the cosine of its middle latitude, so a degree of longitude is drawn as long as it
/// is there.
#[derive(Debug, Clone, Copy, PartialEq)]
struct View {
    center: (f64, f64),
    scale: f64,
    aspect: f64,
}

impl View {
    /// The view that shows `bounds` whole in `size`, with a margin.
    fn fitted(bounds: Bounds, size: Vec2, geographic: bool) -> Self {
        let center = (
            f64::midpoint(bounds.min.0, bounds.max.0),
            f64::midpoint(bounds.min.1, bounds.max.1),
        );
        let aspect = if geographic {
            center.1.to_radians().cos().clamp(0.05, 1.0)
        } else {
            1.0
        };
        let width = (bounds.max.0 - bounds.min.0) * aspect;
        let height = bounds.max.1 - bounds.min.1;
        let room = 1.0 - 2.0 * FIT_MARGIN;
        let fits = |span: f64, pixels: f32| (span > 0.0).then(|| f64::from(pixels) * room / span);
        // A single point, or a line along an axis, has no span to fit: a span of one unit
        // (a hundredth of a degree for geographic shapes) is shown around it.
        let fallback = if geographic { 0.01 } else { 1.0 };
        let scale = match (fits(width, size.x), fits(height, size.y)) {
            (Some(x), Some(y)) => x.min(y),
            (Some(scale), None) | (None, Some(scale)) => scale,
            (None, None) => f64::from(size.x.min(size.y)) * room / fallback,
        };
        Self {
            center,
            scale,
            aspect,
        }
    }

    // Screen coordinates are f32; a view far from the origin still lands within them.
    #[allow(clippy::cast_possible_truncation)]
    fn to_screen(self, rect: Rect, x: f64, y: f64) -> Pos2 {
        let center = rect.center();
        pos2(
            center.x + ((x - self.center.0) * self.scale * self.aspect) as f32,
            center.y - ((y - self.center.1) * self.scale) as f32,
        )
    }

    fn to_world(self, rect: Rect, point: Pos2) -> (f64, f64) {
        let center = rect.center();
        (
            self.center.0 + f64::from(point.x - center.x) / (self.scale * self.aspect),
            self.center.1 - f64::from(point.y - center.y) / self.scale,
        )
    }

    /// The view zoomed by `factor` about the screen point `about`, which stays put.
    fn zoomed(self, rect: Rect, about: Pos2, factor: f64) -> Self {
        let fixed = self.to_world(rect, about);
        let scale = self.scale * factor;
        let center = rect.center();
        Self {
            center: (
                fixed.0 - f64::from(about.x - center.x) / (scale * self.aspect),
                fixed.1 + f64::from(about.y - center.y) / scale,
            ),
            scale,
            ..self
        }
    }

    fn panned(self, delta: Vec2) -> Self {
        Self {
            center: (
                self.center.0 - f64::from(delta.x) / (self.scale * self.aspect),
                self.center.1 + f64::from(delta.y) / self.scale,
            ),
            ..self
        }
    }
}

/// A round step for ticks about `rough` apart: 1, 2 or 5 times a power of ten.
fn tick_step(rough: f64) -> f64 {
    if !rough.is_finite() || rough <= 0.0 {
        return 1.0;
    }
    let power = 10_f64.powf(rough.log10().floor());
    [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|factor| factor * power)
        .find(|step| *step >= rough)
        .unwrap_or(10.0 * power)
}

/// The ticks at multiples of `step` from `low` to `high`.
fn ticks(low: f64, high: f64, step: f64) -> impl Iterator<Item = f64> {
    let first = (low / step).ceil();
    let last = (high / step).floor();
    // A view never holds more ticks than pixels, so the count fits.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let count = if last >= first {
        (last - first) as usize + 1
    } else {
        0
    };
    (0..count.min(1_000)).map(move |index| (first + index as f64) * step)
}

/// A tick's label, with as many decimals as its step needs.
fn tick_label(value: f64, step: f64) -> String {
    // A step's decimals: 0.05 needs two.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let decimals = (-step.log10().floor()).max(0.0) as usize;
    format!("{value:.decimals$}")
}

/// `points` on screen, leaving out each within half a pixel of the last kept: a coastline of a
/// million points draws as fast as a square, and zooming in brings the detail back.
fn simplified(points: &[Coord], view: View, rect: Rect) -> Vec<Pos2> {
    let mut kept: Vec<Pos2> = Vec::new();
    let last_index = points.len().saturating_sub(1);
    for (index, point) in points.iter().enumerate() {
        let screen = view.to_screen(rect, point.x, point.y);
        let close = kept
            .last()
            .is_some_and(|last| last.distance(screen) < SIMPLIFY_PIXELS);
        if !close || index == last_index {
            kept.push(screen);
        }
    }
    kept
}

/// A polygon's triangles, as indices into its rings' points one after the other; empty if it
/// won't triangulate, and it is then only outlined.
fn triangulated(rings: &[Line]) -> Vec<usize> {
    let mut vertices = Vec::new();
    let mut holes = Vec::new();
    for (index, ring) in rings.iter().enumerate() {
        if index > 0 {
            holes.push(vertices.len() / 2);
        }
        for point in ring {
            vertices.extend([point.x, point.y]);
        }
    }
    earcutr::earcut(&vertices, &holes, 2).unwrap_or_default()
}

/// The polygons of a geometry, through its collections.
fn polygons(geometry: &Geometry) -> Vec<&[Line]> {
    match geometry {
        Geometry::Polygon(rings) => vec![rings],
        Geometry::MultiPolygon(polygons) => polygons.iter().map(Vec::as_slice).collect(),
        Geometry::Collection(parts) => parts.iter().flat_map(polygons).collect(),
        Geometry::Point(_)
        | Geometry::LineString(_)
        | Geometry::MultiPoint(_)
        | Geometry::MultiLineString(_) => Vec::new(),
    }
}

/// The lines a geometry is drawn with: its lines, and its polygons' rings.
fn lines(geometry: &Geometry) -> Vec<&Line> {
    match geometry {
        Geometry::LineString(line) => vec![line],
        Geometry::Polygon(lines) | Geometry::MultiLineString(lines) => lines.iter().collect(),
        Geometry::MultiPolygon(polygons) => polygons.iter().flatten().collect(),
        Geometry::Collection(parts) => parts.iter().flat_map(lines).collect(),
        Geometry::Point(_) | Geometry::MultiPoint(_) => Vec::new(),
    }
}

/// The points a geometry is drawn with as dots.
fn dots(geometry: &Geometry) -> Vec<&Coord> {
    match geometry {
        Geometry::Point(point) => point.iter().collect(),
        Geometry::MultiPoint(points) => points.iter().collect(),
        Geometry::Collection(parts) => parts.iter().flat_map(dots).collect(),
        Geometry::LineString(_)
        | Geometry::Polygon(_)
        | Geometry::MultiLineString(_)
        | Geometry::MultiPolygon(_) => Vec::new(),
    }
}

/// Whether `point` is inside the ring, by counting the edges a ray to the right crosses.
fn inside(ring: &[Coord], point: (f64, f64)) -> bool {
    let mut crossings = false;
    for edge in ring.windows(2) {
        let (a, b) = (edge[0], edge[1]);
        if (a.y > point.1) != (b.y > point.1)
            && point.0 < (b.x - a.x) * (point.1 - a.y) / (b.y - a.y) + a.x
        {
            crossings = !crossings;
        }
    }
    crossings
}

/// The distance from `point` to the segment from `a` to `b`, on screen.
fn distance_to_segment(point: Pos2, a: Pos2, b: Pos2) -> f32 {
    let along = b - a;
    let length = along.length_sq();
    if length == 0.0 {
        return point.distance(a);
    }
    let t = ((point - a).dot(along) / length).clamp(0.0, 1.0);
    point.distance(a + along * t)
}

/// Whether the shape is under the pointer: inside a polygon's exterior ring, or near a line or
/// a point.
fn hit(geometry: &Geometry, view: View, rect: Rect, pointer: Pos2) -> bool {
    let world = view.to_world(rect, pointer);
    let in_polygon = polygons(geometry)
        .iter()
        .any(|rings| rings.first().is_some_and(|ring| inside(ring, world)));
    let on_line = lines(geometry).iter().any(|line| {
        simplified(line, view, rect)
            .windows(2)
            .any(|segment| distance_to_segment(pointer, segment[0], segment[1]) < HOVER_PIXELS)
    });
    let on_dot = dots(geometry)
        .iter()
        .any(|dot| view.to_screen(rect, dot.x, dot.y).distance(pointer) < HOVER_PIXELS);
    in_polygon || on_line || on_dot
}

/// A position as the footer says it: a vertex's own, with Z and M, or the pointer's.
fn position_text(coord: &Coord) -> String {
    let mut text = format!("{}, {}", coord.x, coord.y);
    if let Some(z) = coord.z {
        text.push_str(&format!(", Z {z}"));
    }
    if let Some(m) = coord.m {
        text.push_str(&format!(", M {m}"));
    }
    text
}

/// What to say of geographic shapes with a latitude past ±90 whose longitudes would all be
/// latitudes: the classic mistake of writing latitude first.
pub fn swapped_hint(spatials: &[&Spatial]) -> Option<String> {
    let geographic: Vec<&Coord> = spatials
        .iter()
        .filter(|spatial| spatial.is_geographic())
        .flat_map(|spatial| spatial.geometry.coords())
        .collect();
    let past = geographic.iter().find(|coord| coord.y.abs() > 90.0)?;
    let could_swap = geographic.iter().all(|coord| coord.x.abs() <= 90.0);
    could_swap.then(|| {
        format!(
            "Latitude {}, longitude {}? The coordinates may be swapped.",
            past.y, past.x
        )
    })
}

/// Draws `shapes` and answers the pointer. `geographic` labels the axes as longitude and
/// latitude and corrects the horizontal scale.
/// Draws `shapes` and answers the pointer: over `basemap`'s tiles where every shape can be
/// placed on them, on plain axes otherwise.
pub fn show(
    ui: &mut Ui,
    shapes: &[MapShape<'_>],
    state: &mut MapState,
    basemap: Option<&Basemap>,
) -> MapOutput {
    let unplaced = shapes
        .iter()
        .find(|shape| !placeable(shape.spatial))
        .map(|shape| shape.spatial);
    let ground = match (basemap, unplaced) {
        (Some(basemap), None) => Ground::Tiles(basemap),
        (Some(_), Some(spatial)) => {
            ui.weak(unplaced_note(spatial));
            Ground::Axes
        }
        (None, _) => Ground::Axes,
    };
    let over_tiles = matches!(ground, Ground::Tiles(_));
    if over_tiles != state.over_tiles {
        state.canvas = Canvas::default();
        state.over_tiles = over_tiles;
    }
    match ground {
        Ground::Axes => draw_map(ui, shapes, &mut state.canvas, ground),
        Ground::Tiles(_) => {
            if state.projected.len() != shapes.len() {
                state.projected = shapes
                    .iter()
                    .map(|shape| projected(shape.spatial))
                    .collect();
                state.canvas = Canvas::default();
            }
            let on_tiles: Vec<MapShape<'_>> = state
                .projected
                .iter()
                .zip(shapes)
                .map(|(spatial, shape)| MapShape {
                    spatial,
                    selected: shape.selected,
                })
                .collect();
            draw_map(ui, &on_tiles, &mut state.canvas, ground)
        }
    }
}

/// Whether a shape is placed on tiles: WGS 84 and the systems close enough to it at a map's
/// scale (NAD83, ETRS89), Web Mercator, a `geography`, and GeoJSON, which is WGS 84.
fn placeable(spatial: &Spatial) -> bool {
    spatial.geography
        || spatial.form == Form::GeoJson
        || matches!(spatial.srid, Some(4326 | 4269 | 4258 | WEB_MERCATOR))
}

/// Why a shape stays on plain axes with a map background chosen.
fn unplaced_note(spatial: &Spatial) -> String {
    match spatial.srid {
        Some(srid) => format!(
            "SRID {srid} isn't placed on the map; DbRover converts only between WGS 84 and \
             Web Mercator."
        ),
        None => "A shape without an SRID isn't placed on the map.".to_owned(),
    }
}

/// Web Mercator's SRID, the tiles' own.
const WEB_MERCATOR: i32 = 3857;
/// The sphere Web Mercator is drawn on, in metres.
const EARTH_RADIUS: f64 = 6_378_137.0;
/// The latitude past which Web Mercator's square world ends.
const MAX_LATITUDE: f64 = 85.051_128_78;

fn to_mercator(longitude: f64, latitude: f64) -> (f64, f64) {
    let latitude = latitude.clamp(-MAX_LATITUDE, MAX_LATITUDE).to_radians();
    (
        EARTH_RADIUS * longitude.to_radians(),
        EARTH_RADIUS * (std::f64::consts::FRAC_PI_4 + latitude / 2.0).tan().ln(),
    )
}

fn from_mercator(x: f64, y: f64) -> (f64, f64) {
    (
        (x / EARTH_RADIUS).to_degrees(),
        (2.0 * (y / EARTH_RADIUS).exp().atan() - std::f64::consts::FRAC_PI_2).to_degrees(),
    )
}

/// A shape in Web Mercator's metres, as tiles are drawn.
fn projected(spatial: &Spatial) -> Spatial {
    let mut placed = spatial.clone();
    if spatial.srid != Some(WEB_MERCATOR) {
        for coord in coords_mut(&mut placed.geometry) {
            (coord.x, coord.y) = to_mercator(coord.x, coord.y);
        }
    }
    placed
}

fn coords_mut(geometry: &mut Geometry) -> Box<dyn Iterator<Item = &mut Coord> + '_> {
    match geometry {
        Geometry::Point(point) => Box::new(point.iter_mut()),
        Geometry::LineString(points) | Geometry::MultiPoint(points) => Box::new(points.iter_mut()),
        Geometry::Polygon(lines) | Geometry::MultiLineString(lines) => {
            Box::new(lines.iter_mut().flatten())
        }
        Geometry::MultiPolygon(polygons) => Box::new(polygons.iter_mut().flatten().flatten()),
        Geometry::Collection(parts) => Box::new(parts.iter_mut().flat_map(coords_mut)),
    }
}

/// The tiles under `rect` at the zoom that draws them nearest their own size, at most
/// [`MAX_TILES`] of them: their zoom, column, row, and where each goes on screen.
fn tiles_on_screen(view: View, rect: Rect) -> Vec<(u32, u32, u32, Rect)> {
    let world = 2.0 * std::f64::consts::PI * EARTH_RADIUS;
    // The zoom whose 256-pixel tiles are drawn at about 256 points.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let zoom = (view.scale * world / TILE_POINTS)
        .log2()
        .round()
        .clamp(0.0, MAX_ZOOM) as u32;
    let count = f64::from(1_u32 << zoom);
    let (left, top) = view.to_world(rect, rect.left_top());
    let (right, bottom) = view.to_world(rect, rect.right_bottom());
    let column = |x: f64| {
        ((x + world / 2.0) / world * count)
            .floor()
            .clamp(0.0, count - 1.0)
    };
    let row = |y: f64| {
        ((world / 2.0 - y) / world * count)
            .floor()
            .clamp(0.0, count - 1.0)
    };
    let mut tiles = Vec::new();
    // Whole tile numbers, within 2^19.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    for y in (row(top) as u32)..=(row(bottom) as u32) {
        for x in (column(left) as u32)..=(column(right) as u32) {
            let edge = |index: u32| f64::from(index) / count * world - world / 2.0;
            let corner = view.to_screen(rect, edge(x), -edge(y));
            let opposite = view.to_screen(rect, edge(x + 1), -edge(y + 1));
            tiles.push((zoom, x, y, Rect::from_two_pos(corner, opposite)));
            if tiles.len() == MAX_TILES {
                return tiles;
            }
        }
    }
    tiles
}

/// A tile's size in pixels, which a tile server's tiles all have.
const TILE_POINTS: f64 = 256.0;
/// OpenStreetMap's deepest zoom.
const MAX_ZOOM: f64 = 19.0;
/// The most tiles one view asks for: a large panel at any zoom holds fewer.
const MAX_TILES: usize = 64;

/// Draws the shapes over `ground` and answers the pointer.
fn draw_map(
    ui: &mut Ui,
    shapes: &[MapShape<'_>],
    canvas: &mut Canvas,
    ground: Ground<'_>,
) -> MapOutput {
    let (area, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, true, "Map"));
    let rect = match ground {
        Ground::Axes => Rect::from_min_max(
            area.min + vec2(LABEL_ROOM.x, 0.0),
            area.max - vec2(0.0, LABEL_ROOM.y),
        ),
        Ground::Tiles(_) => area,
    };
    let geographic =
        matches!(ground, Ground::Axes) && shapes.iter().all(|shape| shape.spatial.is_geographic());
    let bounds = shapes
        .iter()
        .filter_map(|shape| shape.spatial.geometry.bounds())
        .reduce(|a, b| Bounds {
            min: (a.min.0.min(b.min.0), a.min.1.min(b.min.1)),
            max: (a.max.0.max(b.max.0), a.max.1.max(b.max.1)),
        });
    let Some(bounds) = bounds else {
        ui.painter().text(
            area.center(),
            egui::Align2::CENTER_CENTER,
            "Nothing to draw: the shapes are empty",
            egui::TextStyle::Body.resolve(ui.style()),
            ui.visuals().weak_text_color(),
        );
        return MapOutput { clicked: None };
    };
    if canvas.triangles.len() != shapes.len() {
        canvas.triangles = shapes
            .iter()
            .map(|shape| {
                polygons(&shape.spatial.geometry)
                    .into_iter()
                    .map(triangulated)
                    .collect()
            })
            .collect();
    }
    let mut view = canvas
        .view
        .unwrap_or_else(|| View::fitted(bounds, rect.size(), geographic));
    view = interact(ui, &response, rect, view, canvas);
    match ground {
        Ground::Axes => axes(ui, &ui.painter_at(area), rect, view, geographic),
        Ground::Tiles(basemap) => tiles(ui, &ui.painter_at(rect), rect, view, basemap),
    }
    let painter = ui.painter_at(rect);
    for (index, shape) in shapes.iter().enumerate() {
        draw(ui, &painter, shape, &canvas.triangles[index], view, rect);
    }
    let pointer = response
        .hover_pos()
        .filter(|pointer| rect.contains(*pointer));
    if let Some(pointer) = pointer {
        let text = match ground {
            Ground::Axes => hovered(shapes, view, rect, pointer),
            Ground::Tiles(_) => {
                let (x, y) = view.to_world(rect, pointer);
                let (longitude, latitude) = from_mercator(x, y);
                format!("{longitude:.4}, {latitude:.4}")
            }
        };
        position_label(ui, &painter, rect, &text);
    }
    MapOutput {
        clicked: response
            .clicked()
            .then_some(pointer)
            .flatten()
            .and_then(|pointer| {
                shapes
                    .iter()
                    .position(|shape| hit(&shape.spatial.geometry, view, rect, pointer))
            }),
    }
}

/// The tiles under the view, grey where one hasn't come, with the server's attribution in the
/// lower left corner, as tile servers' terms ask.
fn tiles(ui: &mut Ui, painter: &egui::Painter, rect: Rect, view: View, basemap: &Basemap) {
    let missing = ui.visuals().faint_bg_color;
    for (zoom, x, y, on_screen) in tiles_on_screen(view, rect) {
        match map_tiles::tile(ui.ctx(), &basemap.tile_url(zoom, x, y)) {
            TileView::Ready(texture) => {
                painter.image(
                    texture,
                    on_screen,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            TileView::Pending | TileView::Missing => {
                painter.rect_filled(on_screen, 0.0, missing);
            }
        }
    }
    let attribution = egui::Label::new(egui::RichText::new(&basemap.attribution).small());
    let corner = Rect::from_min_size(
        rect.left_bottom() - vec2(-4.0, 18.0),
        vec2(rect.width(), 16.0),
    );
    ui.put(corner, attribution);
}

/// The coordinates under the pointer, in the map's lower right corner.
fn position_label(ui: &Ui, painter: &egui::Painter, rect: Rect, text: &str) {
    let galley = painter.layout_no_wrap(
        text.to_owned(),
        egui::TextStyle::Small.resolve(ui.style()),
        ui.visuals().text_color(),
    );
    let at = rect.right_bottom() - galley.size() - vec2(6.0, 4.0);
    let background = Rect::from_min_size(at, galley.size()).expand(3.0);
    painter.rect_filled(
        background,
        3.0,
        ui.visuals().extreme_bg_color.gamma_multiply(0.9),
    );
    painter.galley(at, galley, ui.visuals().text_color());
}

/// Moves and zooms the view from the pointer: a drag pans, scroll or a pinch zooms about the
/// pointer, a double-click fits again.
fn interact(
    ui: &Ui,
    response: &egui::Response,
    rect: Rect,
    view: View,
    canvas: &mut Canvas,
) -> View {
    if response.double_clicked() {
        canvas.view = None;
        return view;
    }
    let mut moved = view;
    if response.dragged() {
        moved = moved.panned(response.drag_delta());
    }
    if let Some(pointer) = response.hover_pos() {
        let (scroll, pinch) = ui.input(|input| (input.smooth_scroll_delta.y, input.zoom_delta()));
        let factor = f64::from(pinch) * (f64::from(scroll) / 200.0).exp();
        if (factor - 1.0).abs() > f64::EPSILON {
            moved = moved.zoomed(rect, pointer, factor);
        }
    }
    if moved != view {
        canvas.view = Some(moved);
    }
    moved
}

/// The grid and its labels, in the theme's colours: longitude and latitude for geographic
/// shapes.
fn axes(ui: &Ui, painter: &egui::Painter, rect: Rect, view: View, geographic: bool) {
    let grid = Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color);
    let text = ui.visuals().weak_text_color();
    let font = egui::TextStyle::Small.resolve(ui.style());
    let (low_x, high_y) = view.to_world(rect, rect.left_top());
    let (high_x, low_y) = view.to_world(rect, rect.right_bottom());
    let step_x = tick_step((high_x - low_x) * f64::from(TICK_SPACING_PIXELS / rect.width()));
    let step_y = tick_step((high_y - low_y) * f64::from(TICK_SPACING_PIXELS / rect.height()));
    for x in ticks(low_x, high_x, step_x) {
        let at = view.to_screen(rect, x, low_y).x;
        painter.line_segment([pos2(at, rect.top()), pos2(at, rect.bottom())], grid);
        painter.text(
            pos2(at, rect.bottom() + 2.0),
            egui::Align2::CENTER_TOP,
            tick_label(x, step_x),
            font.clone(),
            text,
        );
    }
    for y in ticks(low_y, high_y, step_y) {
        let at = view.to_screen(rect, low_x, y).y;
        painter.line_segment([pos2(rect.left(), at), pos2(rect.right(), at)], grid);
        painter.text(
            pos2(rect.left() - 4.0, at),
            egui::Align2::RIGHT_CENTER,
            tick_label(y, step_y),
            font.clone(),
            text,
        );
    }
    if geographic {
        painter.text(
            rect.right_bottom() + vec2(0.0, 2.0),
            egui::Align2::RIGHT_TOP,
            "longitude",
            font.clone(),
            text,
        );
        painter.text(
            rect.left_top() + vec2(-4.0, 0.0),
            egui::Align2::RIGHT_TOP,
            "latitude",
            font,
            text,
        );
    }
}

/// One shape: polygons filled lightly and outlined, lines stroked, points as dots; the
/// selected one in the accent colour.
fn draw(
    ui: &Ui,
    painter: &egui::Painter,
    shape: &MapShape<'_>,
    triangles: &[Vec<usize>],
    view: View,
    rect: Rect,
) {
    let colour = if shape.selected {
        ui.visuals().selection.stroke.color
    } else {
        ui.visuals().widgets.active.fg_stroke.color
    };
    let fill = colour.gamma_multiply(if shape.selected { 0.35 } else { 0.18 });
    let stroke = Stroke::new(if shape.selected { 2.0 } else { 1.2 }, colour);
    let geometry = &shape.spatial.geometry;
    for (rings, triangles) in polygons(geometry).into_iter().zip(triangles) {
        let mut mesh = Mesh::default();
        for point in rings.iter().flatten() {
            mesh.vertices.push(Vertex {
                pos: view.to_screen(rect, point.x, point.y),
                uv: WHITE_UV,
                color: fill,
            });
        }
        for &index in triangles {
            // Indices into a polygon's points, far below u32's range.
            #[allow(clippy::cast_possible_truncation)]
            mesh.indices.push(index as u32);
        }
        if !mesh.indices.is_empty() {
            painter.add(Shape::mesh(mesh));
        }
    }
    for line in lines(geometry) {
        painter.add(Shape::line(simplified(line, view, rect), stroke));
    }
    for dot in dots(geometry) {
        painter.circle(
            view.to_screen(rect, dot.x, dot.y),
            3.5,
            colour,
            Stroke::new(1.0, Color32::WHITE),
        );
    }
}

/// What the footer says of the pointer: the nearest vertex's coordinates, or the pointer's.
fn hovered(shapes: &[MapShape<'_>], view: View, rect: Rect, pointer: Pos2) -> String {
    let vertex = shapes
        .iter()
        .flat_map(|shape| shape.spatial.geometry.coords())
        .map(|coord| {
            (
                coord,
                view.to_screen(rect, coord.x, coord.y).distance(pointer),
            )
        })
        .filter(|(_, distance)| *distance < HOVER_PIXELS)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    match vertex {
        Some((coord, _)) => position_text(coord),
        None => {
            let (x, y) = view.to_world(rect, pointer);
            // Four decimals of a degree are about ten metres: enough to place a pointer by.
            format!("{x:.4}, {y:.4}")
        }
    }
}

#[cfg(test)]
mod tests {
    use dbrover_geometry::Form;

    use super::*;

    fn rect() -> Rect {
        Rect::from_min_size(Pos2::ZERO, vec2(200.0, 100.0))
    }

    #[test]
    fn picks_round_ticks() {
        assert_eq!(tick_step(0.013), 0.02);
        assert_eq!(tick_step(3.0), 5.0);
        assert_eq!(tick_step(70.0), 100.0);
        let x: Vec<f64> = ticks(-0.3, 1.1, 0.5).collect();
        assert_eq!(x, [0.0, 0.5, 1.0]);
        assert_eq!(tick_label(48.85, 0.01), "48.85");
        assert_eq!(tick_label(200.0, 100.0), "200");
    }

    #[test]
    fn fits_bounds_and_keeps_a_point_under_the_pointer_while_zooming() {
        let bounds = Bounds {
            min: (0.0, 0.0),
            max: (10.0, 10.0),
        };
        let view = View::fitted(bounds, rect().size(), false);
        assert_eq!(view.center, (5.0, 5.0));
        // The height decides: 100 points, less the margins, for 10 units.
        assert!((view.scale - 8.4).abs() < 1e-9);
        let pointer = pos2(150.0, 20.0);
        let before = view.to_world(rect(), pointer);
        let after = view.zoomed(rect(), pointer, 2.0).to_world(rect(), pointer);
        assert!((before.0 - after.0).abs() < 1e-9 && (before.1 - after.1).abs() < 1e-9);
    }

    #[test]
    fn narrows_longitude_by_the_middle_latitude() {
        let paris = Bounds {
            min: (2.3, 48.8),
            max: (2.4, 48.9),
        };
        let view = View::fitted(paris, rect().size(), true);
        assert!((view.aspect - 48.85_f64.to_radians().cos()).abs() < 1e-9);
    }

    #[test]
    fn simplifies_to_the_pixel_and_keeps_the_ends() {
        let view = View {
            center: (0.0, 0.0),
            scale: 1.0,
            aspect: 1.0,
        };
        let crowded: Vec<Coord> = (0..1_000)
            .map(|step| Coord::xy(f64::from(step) * 0.01, 0.0))
            .collect();
        let kept = simplified(&crowded, view, rect());
        assert!(kept.len() < 30, "{}", kept.len());
        assert_eq!(kept.last(), Some(&view.to_screen(rect(), 9.99, 0.0)));
    }

    #[test]
    fn triangulates_a_polygon_around_its_hole() {
        let square = |at: f64, size: f64| {
            vec![
                Coord::xy(at, at),
                Coord::xy(at + size, at),
                Coord::xy(at + size, at + size),
                Coord::xy(at, at + size),
            ]
        };
        let triangles = triangulated(&[square(0.0, 4.0), square(1.0, 1.0)]);
        assert_eq!(triangles.len(), 8 * 3);
        assert!(inside(&square(0.0, 4.0), (0.5, 0.5)));
        assert!(!inside(&square(0.0, 4.0), (5.0, 0.5)));
    }

    /// Whatever `dbrover_geometry` takes for a geometry, the map has to draw: a panic here
    /// closes the window.
    #[test]
    fn draws_the_oddest_shapes_a_value_may_hold() {
        const ODD: [&str; 8] = ["0", "-0", "1", "1e100", "-1e100", "5e-324", "2e-16", "90"];
        let ring = |seed: usize, points: usize| {
            let points: Vec<String> = (0..points)
                .map(|at| {
                    let pick = seed * 31 + at * at * 7 + at;
                    format!("{} {}", ODD[pick % 8], ODD[(pick / 8 + at) % 8])
                })
                .collect();
            format!("({})", points.join(","))
        };
        let far = "(1e100 0,1e100 1,1e100 2,1e100 0)".to_owned();
        let mut polygons = vec![format!("POLYGON({far})"), format!("POLYGON({far},{far})")];
        for seed in 0..300 {
            for points in [1, 2, 3, 5, 90] {
                let hole = ring(seed + 1, points / 2 + 1);
                polygons.push(format!("POLYGON({},{hole})", ring(seed, points)));
            }
        }
        let osm = Basemap::from_setting(&dbrover_store::MapBackground::OpenStreetMap).unwrap();
        let ctx = egui::Context::default();
        for polygon in polygons {
            for srid in ["", "SRID=4326;"] {
                let spatial = dbrover_geometry::from_text(&format!("{srid}{polygon}"))
                    .unwrap_or_else(|| panic!("{polygon} reads"));
                for basemap in [None, Some(&osm)] {
                    let mut frame = ctx.run_ui(egui::RawInput::default(), |ui| {
                        let shape = MapShape {
                            spatial: &spatial,
                            selected: true,
                        };
                        show(ui, &[shape], &mut MapState::default(), basemap);
                    });
                    frame.textures_delta.clear();
                    let _ = ctx.tessellate(frame.shapes, frame.pixels_per_point);
                }
            }
        }
    }

    #[test]
    fn finds_the_shape_under_the_pointer() {
        let view = View {
            center: (0.0, 0.0),
            scale: 10.0,
            aspect: 1.0,
        };
        let polygon = dbrover_geometry::from_text("POLYGON((0 0, 4 0, 4 4, 0 0))").unwrap();
        let point = dbrover_geometry::from_text("POINT(-3 -3)").unwrap();
        let screen = |x, y| view.to_screen(rect(), x, y);
        assert!(hit(&polygon.geometry, view, rect(), screen(3.0, 1.0)));
        assert!(!hit(&polygon.geometry, view, rect(), screen(1.0, 3.0)));
        assert!(hit(&point.geometry, view, rect(), screen(-3.0, -3.2)));
        assert!(!hit(&point.geometry, view, rect(), screen(-2.0, -3.0)));
    }

    #[test]
    fn projects_to_web_mercator_and_back() {
        let (x, y) = to_mercator(2.35, 48.85);
        assert!(
            (x - 261_600.8).abs() < 1.0 && (y - 6_249_447.8).abs() < 1.0,
            "{x} {y}"
        );
        let (longitude, latitude) = from_mercator(x, y);
        assert!((longitude - 2.35).abs() < 1e-9 && (latitude - 48.85).abs() < 1e-9);
        let pole = to_mercator(0.0, 90.0);
        assert!(pole.1.is_finite());
    }

    #[test]
    fn places_only_shapes_in_wgs_84_or_web_mercator() {
        let srid = |srid| Spatial {
            srid,
            ..dbrover_geometry::from_text("POINT(1 2)").unwrap()
        };
        assert!(placeable(&srid(Some(4326))));
        assert!(placeable(&srid(Some(3857))));
        assert!(!placeable(&srid(Some(27_700))));
        assert!(!placeable(&srid(None)));
        assert!(placeable(
            &dbrover_geometry::from_text(r#"{"type":"Point","coordinates":[1,2]}"#).unwrap()
        ));
        assert_eq!(
            unplaced_note(&srid(Some(27_700))),
            "SRID 27700 isn't placed on the map; DbRover converts only between WGS 84 and Web \
             Mercator."
        );
    }

    #[test]
    fn asks_for_the_tiles_under_the_view_at_their_own_size() {
        // The whole world, 256 points wide: zoom 0, one tile.
        let world = 2.0 * std::f64::consts::PI * EARTH_RADIUS;
        let whole = View {
            center: (0.0, 0.0),
            scale: 256.0 / world,
            aspect: 1.0,
        };
        let square = Rect::from_min_size(Pos2::ZERO, vec2(256.0, 256.0));
        let tiles = tiles_on_screen(whole, square);
        assert_eq!(tiles.len(), 1);
        assert_eq!((tiles[0].0, tiles[0].1, tiles[0].2), (0, 0, 0));
        assert!((tiles[0].3.width() - 256.0).abs() < 0.01);
        // Paris at zoom 12: the tile OpenStreetMap numbers 2074, 1408 is among those drawn.
        let paris = to_mercator(2.35, 48.85);
        let close = View {
            center: paris,
            scale: 256.0 * 4096.0 / world,
            aspect: 1.0,
        };
        let tiles = tiles_on_screen(close, square);
        assert!(tiles.iter().all(|tile| tile.0 == 12));
        assert!(
            tiles.iter().any(|tile| (tile.1, tile.2) == (2074, 1408)),
            "{tiles:?}"
        );
    }

    #[test]
    fn says_when_latitude_and_longitude_may_be_swapped() {
        let point = |x: f64, y: f64, srid| Spatial {
            srid,
            ..dbrover_geometry::from_text(&format!("POINT({x} {y})")).unwrap()
        };
        let swapped = point(48.85, 2.35, Some(4326));
        let flipped = Spatial {
            geometry: Geometry::Point(Some(Coord::xy(2.35, 148.85))),
            ..swapped.clone()
        };
        assert_eq!(
            swapped_hint(&[&flipped]).as_deref(),
            Some("Latitude 148.85, longitude 2.35? The coordinates may be swapped.")
        );
        assert_eq!(swapped_hint(&[&swapped]), None);
        let projected = Spatial {
            form: Form::Wkt,
            ..point(500_000.0, 4_000_000.0, Some(27_700))
        };
        assert_eq!(swapped_hint(&[&projected]), None);
    }
}
