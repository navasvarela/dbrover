//! The value panel beside a console's results, showing the selected cell's whole value. It
//! follows the grid's selection. JSON objects and arrays show as a tree, or as text
//! pretty-printed, and XML (SQL Server's plans and `FOR XML` results) is indented. Bytes show
//! in a hex view, or as text (W19c, `docs/value-viewers.md`); a value the grid didn't keep
//! whole is read again by its row's key.

use std::collections::HashMap;

use dbrover_core::{BinarySpelling, ByteCount, HexCase, ValueAddress};
use dbrover_document::Value;
use dbrover_engine::{RunId, ValueBytes};
use dbrover_sql::Dialect;
use egui::{Id, RichText, ScrollArea, TextEdit};

use super::cell_content::{CellContent, ImageText};
use super::image_view::{self, ImageSource};
use super::map_view::{self, MapShape};
use super::{CellAt, ViewedCell, hex_view};
use crate::icons;
use crate::json_tree::JsonTree;
use crate::widgets::IconButton;

/// The value panel: shut, or open on the cell it shows, if any yet.
#[derive(Default)]
pub enum ValuePanel {
    #[default]
    Closed,
    Open(Box<OpenPanel>),
}

/// The open panel: the cell it shows, and the viewer chosen for each column of a result.
#[derive(Default)]
pub struct OpenPanel {
    shown: Option<ViewedCell>,
    /// **Show as**, kept for a column of a result so the arrow keys move down a column without
    /// switching back.
    chosen: HashMap<ColumnAt, Viewer>,
    /// **Map of column**: a column's geometries in the loaded rows, on one map.
    column_map: Option<ColumnMap>,
}

/// A column's geometries, each with its row's place in the grid, for **Map of column**.
pub struct ColumnMap {
    column: ColumnAt,
    shapes: Vec<(usize, dbrover_geometry::Spatial)>,
    /// Rows past the limit were left out.
    cut: bool,
    map: map_view::MapState,
}

impl ColumnMap {
    pub fn new(at: CellAt, shapes: Vec<(usize, dbrover_geometry::Spatial)>, cut: bool) -> Self {
        Self {
            column: column_at(at),
            shapes,
            cut,
            map: map_view::MapState::default(),
        }
    }
}

/// A column of one statement's result in one run.
type ColumnAt = (RunId, usize, usize);

fn column_at(at: CellAt) -> ColumnAt {
    (at.run, at.statement, at.cell.column)
}

impl ValuePanel {
    pub fn is_open(&self) -> bool {
        matches!(self, Self::Open(_))
    }

    /// The grid toolbar's switch: opens the panel empty, until a cell is selected, or shuts it.
    /// Shutting it stops a read in flight, whose id it returns.
    pub fn toggle(&mut self) -> Option<RunId> {
        let reading = self.reading();
        *self = match self {
            Self::Closed => Self::Open(Box::default()),
            Self::Open(_) => Self::Closed,
        };
        reading
    }

    /// Shows `cell`, opening the panel if it is shut, with the viewer chosen for its column.
    /// Returns the read in flight for the cell it replaces, to stop.
    pub fn view(&mut self, mut cell: ViewedCell) -> Option<RunId> {
        let reading = self.reading();
        if let Self::Closed = self {
            *self = Self::Open(Box::default());
        }
        let Self::Open(open) = self else {
            return reading;
        };
        if let Some(&viewer) = open.chosen.get(&column_at(cell.at))
            && cell.viewers().contains(&viewer)
        {
            cell.shown_as = viewer;
        }
        open.shown = Some(cell);
        reading
    }

    /// Whether the open panel should show the cell at `at`, the grid's selection, instead of
    /// the one it shows.
    pub fn follows_to(&self, at: CellAt) -> bool {
        match self {
            Self::Closed => false,
            Self::Open(open) => open.shown.as_ref().is_none_or(|shown| shown.at != at),
        }
    }

    fn shown_mut(&mut self) -> Option<&mut ViewedCell> {
        match self {
            Self::Closed => None,
            Self::Open(open) => open.shown.as_mut(),
        }
    }

    /// The read the shown cell waits for.
    fn reading(&mut self) -> Option<RunId> {
        match self.shown_mut()?.whole {
            Whole::Reading(read) => Some(read),
            _ => None,
        }
    }

    /// Shows `map`, a column's geometries, while cells of that column are shown.
    pub fn show_column_map(&mut self, map: ColumnMap) {
        if let Self::Open(open) = self {
            open.column_map = Some(map);
        }
    }

    /// The shown cell's value is being read as `read`.
    pub fn reading_as(&mut self, read: RunId) {
        if let Some(shown) = self.shown_mut()
            && shown.whole == Whole::Asking
        {
            shown.whole = Whole::Reading(read);
        }
    }

    /// The answer to the read `read`, if the shown cell still waits for it.
    pub fn read(&mut self, read: RunId, result: &Result<ValueBytes, String>) {
        if let Some(shown) = self.shown_mut()
            && shown.whole == Whole::Reading(read)
        {
            shown.whole = match result {
                Ok(bytes) => Whole::Read(bytes.clone()),
                Err(error) => Whole::Failed(error.clone()),
            };
        }
    }
}

/// How a value is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Viewer {
    Image,
    Map,
    Geometry,
    Tree,
    Text,
    Hex,
}

impl Viewer {
    fn label(self) -> &'static str {
        match self {
            Self::Image => "Image",
            Self::Map => "Map",
            Self::Geometry => "Geometry",
            Self::Tree => "Tree",
            Self::Text => "Text",
            Self::Hex => "Hex",
        }
    }
}

/// A value the cell didn't keep whole, read again by its row's key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Whole {
    /// The cell holds the whole value, or the value isn't bytes.
    InCell,
    /// The rows don't come from one table with a primary key, so the value can't be read
    /// again.
    Unreadable,
    /// To be read: the panel asks, and the console gives the read an id.
    Wanted,
    Asking,
    Reading(RunId),
    Read(ValueBytes),
    Failed(String),
    Cancelled,
}

impl Whole {
    /// What is known of a value recognised as `content`, which can be read again if
    /// `addressed`.
    pub fn of(content: &CellContent, addressed: bool) -> Self {
        match (content, addressed) {
            (CellContent::NotKept { .. }, true) => Self::Wanted,
            (CellContent::NotKept { .. }, false) => Self::Unreadable,
            (
                CellContent::Bytes { .. }
                | CellContent::Geometry { .. }
                | CellContent::ImageText(_)
                | CellContent::Text,
                _,
            ) => Self::InCell,
        }
    }
}

impl ViewedCell {
    /// The viewers that can read the value, the one chosen by itself first.
    pub fn viewers(&self) -> Vec<Viewer> {
        if self.value.is_none() {
            return vec![Viewer::Text];
        }
        match (&self.content, &self.tree) {
            (CellContent::Bytes { .. } | CellContent::NotKept { .. }, _) => {
                match self.format().and_then(image_view::drawn) {
                    Some(_) => vec![Viewer::Image, Viewer::Hex, Viewer::Text],
                    None => vec![Viewer::Hex, Viewer::Text],
                }
            }
            (CellContent::Geometry { bytes, .. }, tree) => {
                let mut viewers = vec![Viewer::Map, Viewer::Geometry];
                if bytes.is_some() {
                    viewers.push(Viewer::Hex);
                }
                if tree.is_some() {
                    viewers.push(Viewer::Tree);
                }
                viewers.push(Viewer::Text);
                viewers
            }
            (CellContent::ImageText(_), _) => vec![Viewer::Image, Viewer::Text],
            (CellContent::Text, Some(_)) => vec![Viewer::Tree, Viewer::Text],
            (CellContent::Text, None) => vec![Viewer::Text],
        }
    }

    /// The value's bytes as far as they are known: kept in the cell, read again, or an image
    /// decoded from Base64.
    fn bytes(&self) -> Option<&[u8]> {
        bytes(&self.content, &self.whole)
    }

    /// What the value's first bytes say it is.
    fn format(&self) -> Option<dbrover_core::Format> {
        match &self.content {
            CellContent::Bytes { format, .. } | CellContent::NotKept { format, .. } => *format,
            CellContent::ImageText(ImageText::Encoded { format, .. }) => Some(*format),
            CellContent::Geometry { .. }
            | CellContent::ImageText(ImageText::Svg)
            | CellContent::Text => None,
        }
    }

    /// The name **Save…** suggests: the column, the row's key where it is one value, and the
    /// extension of what was recognised.
    fn file_name(&self) -> String {
        let extension = match &self.content {
            CellContent::ImageText(ImageText::Svg) => "svg",
            _ => self.format().map_or("bin", dbrover_core::Format::extension),
        };
        let key = match self.address.as_ref().map(|address| address.key.as_slice()) {
            Some([(_, Some(key))]) => format!("-{key}"),
            _ => String::new(),
        };
        let name: String = format!("{}{key}", self.column)
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || "-_.".contains(c) {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        format!("{name}.{extension}")
    }
}

/// What the panel asks of the console.
pub enum PanelAction {
    /// Read the value at the address again, whole.
    Read(ValueAddress),
    /// Stop the read in flight.
    CancelRead(RunId),
    /// Write the value's bytes to a file the user picks.
    Save { file_name: String, bytes: Vec<u8> },
    /// Draw the column of the cell at `at`, in every loaded row, on one map.
    MapColumn(CellAt),
    /// Select the cell at `at` in the grid: a shape on the column's map was clicked.
    Select(CellAt),
    /// Set the cell at `at` to the bytes of a file the user picks.
    Load(CellAt),
}

/// What the panel draws with besides the cell.
#[derive(Debug, Clone, Copy)]
pub struct PanelContext<'a> {
    pub console: u64,
    /// The console's dialect, for **Copy as a literal**.
    pub dialect: Option<Dialect>,
    /// The tile server the map draws over, if the user chose one (W19g).
    pub basemap: Option<&'a crate::map_tiles::Basemap>,
}

/// Draws the open panel's contents: the cell's column, **Show as** and **Close**, what the
/// value is, then the value.
pub fn show(
    ui: &mut egui::Ui,
    panel: &mut ValuePanel,
    context: PanelContext<'_>,
) -> Option<PanelAction> {
    let ValuePanel::Open(open) = panel else {
        return None;
    };
    let mut close = false;
    ui.horizontal(|ui| {
        let title = open.shown.as_ref().map_or_else(
            || "Value".to_owned(),
            |viewed| format!("Value of {}", viewed.column),
        );
        ui.strong(title);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            close = IconButton::new(icons::X, "Close the value panel")
                .show(ui)
                .clicked();
            if let Some(viewed) = open.shown.as_mut()
                && show_as(ui, viewed)
            {
                open.chosen.insert(column_at(viewed.at), viewed.shown_as);
            }
        });
    });
    let action = match open.shown.as_mut() {
        Some(viewed) => {
            if let Some(summary) = viewed.content.summary() {
                ui.weak(summary);
            }
            let column_map = open
                .column_map
                .as_mut()
                .filter(|map| map.column == column_at(viewed.at));
            contents(ui, viewed, column_map, context)
        }
        None => {
            ui.weak("Select a cell to see its whole value here.");
            None
        }
    };
    if close {
        let reading = panel.reading();
        *panel = ValuePanel::Closed;
        return reading.map(PanelAction::CancelRead);
    }
    action
}

/// **Show as**, when more than one viewer can read the value. Whether the choice changed.
fn show_as(ui: &mut egui::Ui, viewed: &mut ViewedCell) -> bool {
    let viewers = viewed.viewers();
    if viewers.len() < 2 {
        return false;
    }
    let before = viewed.shown_as;
    egui::ComboBox::from_id_salt(("show_as", viewed.at.run.0))
        .selected_text(format!("Show as {}", viewed.shown_as.label()))
        .show_ui(ui, |ui| {
            for viewer in viewers {
                ui.selectable_value(&mut viewed.shown_as, viewer, viewer.label());
            }
        });
    viewed.shown_as != before
}

/// `text` read as JSON, if it is an object or an array: a scalar has nothing to unfold.
pub fn json_tree(text: &str) -> Option<Value> {
    if !text.trim_start().starts_with(['{', '[']) {
        return None;
    }
    Value::parse(text)
        .ok()
        .filter(|value| matches!(value, Value::Object(_) | Value::Array(_)))
}

fn contents(
    ui: &mut egui::Ui,
    viewed: &mut ViewedCell,
    column_map: Option<&mut ColumnMap>,
    context: PanelContext<'_>,
) -> Option<PanelAction> {
    if viewed.value.is_none() {
        ui.label(RichText::new("NULL").italics().weak());
        return None;
    }
    if let Some(action) = whole_value(ui, viewed) {
        return Some(action);
    }
    match viewed.shown_as {
        Viewer::Tree => {
            tree_view(ui, viewed, context.console, context.basemap);
            None
        }
        Viewer::Text => {
            match viewed.bytes() {
                Some(bytes) => bytes_as_text(ui, bytes),
                None => copyable_text_view(ui, viewed.value.as_deref().unwrap_or_default()),
            }
            None
        }
        Viewer::Hex => hex_viewer(ui, viewed, context.dialect),
        Viewer::Image => image_viewer(ui, viewed, context.dialect),
        Viewer::Map => map_viewer(ui, viewed, column_map, context.basemap),
        Viewer::Geometry => {
            geometry_viewer(ui, viewed);
            None
        }
    }
}

/// The shape on plain axes, or, after **Map of column**, the column's shapes with this one
/// selected; a click on another selects its row.
fn map_viewer(
    ui: &mut egui::Ui,
    viewed: &mut ViewedCell,
    column_map: Option<&mut ColumnMap>,
    basemap: Option<&crate::map_tiles::Basemap>,
) -> Option<PanelAction> {
    let CellContent::Geometry { spatial, .. } = &viewed.content else {
        return None;
    };
    let mut fit = false;
    let mut map_column = false;
    ui.horizontal(|ui| {
        fit = ui
            .button("Fit")
            .on_hover_text("Show every shape again")
            .clicked();
        match &column_map {
            Some(map) => {
                let rows = map.shapes.len();
                let plural = if rows == 1 { "row" } else { "rows" };
                let cut = if map.cut { ", the first ones" } else { "" };
                ui.weak(format!(
                    "The column's shapes in {rows} loaded {plural}{cut}"
                ));
            }
            None => {
                map_column = ui
                    .button("Map of column")
                    .on_hover_text(
                        "Every loaded row's shape on one map; click one to select its row",
                    )
                    .clicked();
            }
        }
    });
    let action = map_column.then_some(PanelAction::MapColumn(viewed.at));
    match column_map {
        Some(map) => {
            if fit {
                map.map.fit();
            }
            let row = viewed.at.cell.row;
            let shapes: Vec<MapShape<'_>> = map
                .shapes
                .iter()
                .map(|(shape_row, spatial)| MapShape {
                    spatial,
                    selected: *shape_row == row,
                })
                .collect();
            let hint = map_view::swapped_hint(
                &shapes.iter().map(|shape| shape.spatial).collect::<Vec<_>>(),
            );
            if let Some(hint) = hint {
                ui.colored_label(ui.visuals().warn_fg_color, hint);
            }
            let output = map_view::show(ui, &shapes, &mut map.map, basemap);
            let clicked = output.clicked.and_then(|index| map.shapes.get(index));
            let select = clicked.map(|(row, _)| {
                let mut at = viewed.at;
                at.cell.row = *row;
                PanelAction::Select(at)
            });
            return select.or(action);
        }
        None => {
            if fit {
                viewed.map.fit();
            }
            if let Some(hint) = map_view::swapped_hint(&[spatial]) {
                ui.colored_label(ui.visuals().warn_fg_color, hint);
            }
            let shape = MapShape {
                spatial,
                selected: false,
            };
            map_view::show(ui, std::slice::from_ref(&shape), &mut viewed.map, basemap);
        }
    }
    action
}

/// How the Geometry viewer writes the shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GeometryText {
    #[default]
    Wkt,
    GeoJson,
}

/// The shape as WKT (EWKT where it has an SRID) or GeoJSON, with Copy.
fn geometry_viewer(ui: &mut egui::Ui, viewed: &mut ViewedCell) {
    let CellContent::Geometry { spatial, .. } = &viewed.content else {
        return;
    };
    let written = match viewed.geometry_text {
        GeometryText::Wkt => dbrover_geometry::ewkt(spatial),
        GeometryText::GeoJson => dbrover_geometry::to_geojson(&spatial.geometry),
    };
    ui.horizontal(|ui| {
        let wkt = if spatial.srid.is_some() {
            "EWKT"
        } else {
            "WKT"
        };
        ui.selectable_value(&mut viewed.geometry_text, GeometryText::Wkt, wkt);
        ui.selectable_value(&mut viewed.geometry_text, GeometryText::GeoJson, "GeoJSON");
        if ui.button("Copy").clicked() {
            ui.ctx().copy_text(written.clone());
        }
        ui.weak(format!("Read from {}", spatial.form.name()));
    });
    read_only_text(ui, &written);
}

/// The bytes `content` holds, or the value read again.
fn bytes<'a>(content: &'a CellContent, whole: &'a Whole) -> Option<&'a [u8]> {
    match (content, whole) {
        (
            CellContent::Geometry {
                bytes: Some(bytes), ..
            },
            _,
        )
        | (CellContent::Bytes { bytes, .. }, _)
        | (CellContent::ImageText(ImageText::Encoded { bytes, .. }), _) => Some(bytes),
        (_, Whole::Read(read)) => Some(&read.bytes),
        _ => None,
    }
}

/// What the image view draws, for a value it can draw.
fn image_source(viewed: &ViewedCell) -> Option<ImageSource> {
    match &viewed.content {
        CellContent::ImageText(ImageText::Svg) => viewed.value.clone().map(ImageSource::Svg),
        _ => {
            let format = viewed
                .format()
                .filter(|format| image_view::drawn(*format).is_some())?;
            Some(ImageSource::Raster {
                bytes: viewed.bytes()?.to_vec(),
                format,
            })
        }
    }
}

/// The image, with the bar of what can be done with its bytes above it.
fn image_viewer(
    ui: &mut egui::Ui,
    viewed: &mut ViewedCell,
    dialect: Option<Dialect>,
) -> Option<PanelAction> {
    let bytes = match &viewed.content {
        CellContent::ImageText(ImageText::Svg) => viewed.value.clone()?.into_bytes(),
        _ => viewed.bytes()?.to_vec(),
    };
    let action = bytes_bar(ui, viewed, &bytes, dialect);
    let source = image_source(viewed);
    match source {
        Some(source) => image_view::show(ui, || source, &mut viewed.image),
        None => {
            ui.weak("Not an image DbRover draws.");
        }
    }
    action
}

/// What is known of a value the cell didn't keep whole: being read, read in part, or why it
/// can't be. Asks for it to be read when it is wanted.
fn whole_value(ui: &mut egui::Ui, viewed: &mut ViewedCell) -> Option<PanelAction> {
    let size = match &viewed.content {
        CellContent::NotKept { size, .. } => size.clone(),
        CellContent::Bytes { .. }
        | CellContent::Geometry { .. }
        | CellContent::ImageText(_)
        | CellContent::Text => return None,
    };
    match &viewed.whole {
        Whole::InCell => None,
        Whole::Wanted => {
            viewed.whole = Whole::Asking;
            viewed.address.clone().map(PanelAction::Read)
        }
        Whole::Asking => {
            ui.weak(format!("Reading {size}…"));
            None
        }
        Whole::Reading(read) => {
            let read = *read;
            let cancel = ui
                .horizontal(|ui| {
                    ui.spinner();
                    ui.label(format!("Reading {size}…"));
                    ui.button("Cancel").clicked()
                })
                .inner;
            cancel.then(|| {
                viewed.whole = Whole::Cancelled;
                PanelAction::CancelRead(read)
            })
        }
        Whole::Read(read) => {
            let shown = read.bytes.len() as u64;
            if shown < read.length {
                ui.weak(format!(
                    "Shows the first {} of {}: the panel reads up to Settings › Grid's limit, and \
                     Save… saves only what was read.",
                    ByteCount(shown),
                    ByteCount(read.length)
                ));
            }
            None
        }
        Whole::Unreadable => {
            ui.label(
                "The grid didn't keep this value whole, and these rows don't come from one table \
                 with a primary key, so it can't be read again. Settings › Grid keeps more of \
                 each value from the next run.",
            );
            None
        }
        Whole::Failed(error) => {
            let error = error.clone();
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("Couldn't read it: {error}"),
            );
            read_again(ui, viewed);
            None
        }
        Whole::Cancelled => {
            ui.weak("Reading was cancelled.");
            read_again(ui, viewed);
            None
        }
    }
}

fn read_again(ui: &mut egui::Ui, viewed: &mut ViewedCell) {
    if ui.button("Read again").clicked() {
        viewed.whole = Whole::Wanted;
    }
}

/// The bytes in the hex view, with **Copy as** and **Save…**, and the bytes as a UUID where
/// there are 16 of them.
fn hex_viewer(
    ui: &mut egui::Ui,
    viewed: &mut ViewedCell,
    dialect: Option<Dialect>,
) -> Option<PanelAction> {
    let bytes = viewed.bytes()?.to_vec();
    let selected = viewed
        .hex
        .selected()
        .and_then(|range| bytes.get(range))
        .unwrap_or(&bytes)
        .to_vec();
    let action = bytes_bar(ui, viewed, &selected, dialect);
    if let Some(uuid) = as_uuid(&bytes) {
        ui.horizontal(|ui| {
            ui.label(format!("As a UUID: {uuid}"));
            if ui.small_button("Copy").clicked() {
                ui.ctx().copy_text(uuid);
            }
        });
    }
    hex_view::show(ui, &bytes, &mut viewed.hex);
    action
}

/// **Copy as**, **Save…** and, where the cell can be edited, **Load from file…**. `copied` is
/// what Copy copies: the hex view's selection, or the whole value.
fn bytes_bar(
    ui: &mut egui::Ui,
    viewed: &ViewedCell,
    copied: &[u8],
    dialect: Option<Dialect>,
) -> Option<PanelAction> {
    ui.horizontal(|ui| {
        copy_menu(ui, copied, viewed.image.image(), dialect);
        if ui.button("Save…").clicked() {
            return Some(PanelAction::Save {
                file_name: viewed.file_name(),
                bytes: viewed.bytes().unwrap_or(copied).to_vec(),
            });
        }
        let loads = viewed.editable
            && matches!(
                viewed.content,
                CellContent::Bytes { .. } | CellContent::NotKept { .. }
            );
        let load = ui
            .add_enabled(loads, egui::Button::new("Load from file…"))
            .on_hover_text("Sets the cell to a file's bytes, up to 16 MiB; Submit writes it.")
            .on_disabled_hover_text(
                "Only a cell of a table's binary column, in rows the grid can edit",
            );
        load.clicked().then_some(PanelAction::Load(viewed.at))
    })
    .inner
}

/// **Copy as**: the selected bytes, or the whole value with none selected, four ways, and the
/// image itself once it is drawn.
fn copy_menu(
    ui: &mut egui::Ui,
    bytes: &[u8],
    image: Option<&egui::ColorImage>,
    dialect: Option<Dialect>,
) {
    ui.menu_button("Copy as", |ui| {
        if let Some(image) = image
            && ui.button("As an image").clicked()
        {
            ui.ctx().copy_image(image.clone());
        }
        if ui.button("As hex").clicked() {
            ui.ctx().copy_text(spaced_hex(bytes));
        }
        if let Some(dialect) = dialect
            && ui.button("As a literal").clicked()
        {
            ui.ctx().copy_text(dialect.binary_literal(bytes));
        }
        if ui.button("As Base64").clicked() {
            ui.ctx().copy_text(BinarySpelling::Base64.write(bytes));
        }
        if ui.button("As text").clicked() {
            ui.ctx()
                .copy_text(String::from_utf8_lossy(bytes).into_owned());
        }
    });
}

/// `1F 8B 08 00`, as the hex view shows bytes.
fn spaced_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Sixteen bytes as a UUID, as many schemas keep one in a `BINARY(16)`: 8, 4, 4, 4 and 12
/// hex digits, in the bytes' order.
fn as_uuid(bytes: &[u8]) -> Option<String> {
    if bytes.len() != 16 {
        return None;
    }
    let hex = |range: std::ops::Range<usize>| {
        BinarySpelling::PlainHex(HexCase::Lower).write(bytes.get(range).unwrap_or_default())
    };
    Some(format!(
        "{}-{}-{}-{}-{}",
        hex(0..4),
        hex(4..6),
        hex(6..8),
        hex(8..10),
        hex(10..16)
    ))
}

/// Bytes decoded as UTF-8, saying how many weren't valid.
fn bytes_as_text(ui: &mut egui::Ui, bytes: &[u8]) {
    let invalid: usize = bytes.utf8_chunks().map(|chunk| chunk.invalid().len()).sum();
    let text = String::from_utf8_lossy(bytes);
    if invalid > 0 {
        let plural = if invalid == 1 {
            "byte isn't"
        } else {
            "bytes aren't"
        };
        ui.weak(format!(
            "{invalid} {plural} valid UTF-8, shown as \u{fffd}."
        ));
    }
    copyable_text_view(ui, &text);
}

/// A JSON value as a tree, with **Copy** for it as stored.
/// A field's GeoJSON shown on a map from the tree, until **Back to the tree**.
pub struct TreeMap {
    spatial: dbrover_geometry::Spatial,
    map: map_view::MapState,
}

fn tree_view(
    ui: &mut egui::Ui,
    viewed: &mut ViewedCell,
    console: u64,
    basemap: Option<&crate::map_tiles::Basemap>,
) {
    if let Some(shown) = &mut viewed.tree_map {
        let back = ui.button("Back to the tree").clicked();
        let shape = MapShape {
            spatial: &shown.spatial,
            selected: false,
        };
        map_view::show(ui, std::slice::from_ref(&shape), &mut shown.map, basemap);
        if back {
            viewed.tree_map = None;
        }
        return;
    }
    let (Some(stored), Some(value)) = (&viewed.value, &viewed.tree) else {
        return;
    };
    ui.horizontal(|ui| {
        if ui.button("Copy").clicked() {
            ui.ctx().copy_text(stored.to_owned());
        }
        ui.weak("Right-click a field to copy it or its path, or a GeoJSON one to map it.");
    });
    let on_map = ScrollArea::both()
        .auto_shrink(false)
        .show(ui, |ui| {
            JsonTree {
                id: Id::new(("cell_viewer_tree", console)),
                root: &viewed.column,
                value,
                syntax: viewed.syntax,
                maps: true,
            }
            .show(ui)
        })
        .inner;
    if let Some(spatial) = on_map {
        viewed.tree_map = Some(TreeMap {
            spatial,
            map: map_view::MapState::default(),
        });
    }
}

/// A [`text_view`] with **Copy** for the value as stored above it.
fn copyable_text_view(ui: &mut egui::Ui, value: &str) {
    if ui.button("Copy").clicked() {
        ui.ctx().copy_text(value.to_owned());
    }
    text_view(ui, value);
}

/// Long text laid out for reading, JSON and XML indented. The cell viewer's, and a command
/// action's output's.
pub fn text_view(ui: &mut egui::Ui, value: &str) {
    let pretty = pretty(value);
    if let Some((structure, _)) = &pretty {
        ui.weak(structure.note());
    }
    read_only_text(ui, pretty.as_ref().map_or(value, |(_, text)| text.as_str()));
}

/// Text to read, select and copy from, but not to change, filling the space left.
pub fn read_only_text(ui: &mut egui::Ui, mut shown: &str) {
    ScrollArea::both().auto_shrink(false).show(ui, |ui| {
        // A `&str` buffer makes the editor read-only but still selectable.
        ui.add(
            TextEdit::multiline(&mut shown)
                .code_editor()
                .desired_width(f32::INFINITY),
        );
    });
}

/// A value the viewer lays out for reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Structure {
    Json,
    Xml,
}

impl Structure {
    fn note(self) -> &'static str {
        match self {
            Self::Json => "JSON, formatted for reading; Copy copies it as stored.",
            Self::Xml => "XML, indented for reading; Copy copies it as stored.",
        }
    }
}

fn pretty(value: &str) -> Option<(Structure, String)> {
    pretty_json(value)
        .map(|text| (Structure::Json, text))
        .or_else(|| pretty_xml(value).map(|text| (Structure::Xml, text)))
}

/// Spaces per level of nesting in indented XML, as JSON gets.
const XML_INDENT: usize = 2;

/// `value` with one tag per line, indented by how deeply it nests, if it is XML: SQL Server's
/// `SHOWPLAN_XML` and `FOR XML` give one long line. Text inside an element stays on its
/// line (`<a>text</a>`). `None` if the tags don't nest, so anything else is shown as stored.
fn pretty_xml(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if !trimmed.starts_with('<') || !trimmed.ends_with('>') {
        return None;
    }
    let mut lines = Vec::new();
    let mut depth: usize = 0;
    let mut rest = trimmed;
    while !rest.is_empty() {
        if !rest.starts_with('<') {
            let text_end = rest.find('<').unwrap_or(rest.len());
            let text = rest[..text_end].trim();
            if !text.is_empty() {
                lines.push((depth, text.to_owned()));
            }
            rest = &rest[text_end..];
            continue;
        }
        let end = tag_end(rest)?;
        let tag = &rest[..end];
        rest = &rest[end..];
        if tag.starts_with("</") {
            depth = depth.checked_sub(1)?;
            lines.push((depth, tag.to_owned()));
        } else if tag.ends_with("/>") || tag.starts_with("<?") || tag.starts_with("<!") {
            lines.push((depth, tag.to_owned()));
        } else {
            let text_end = rest.find('<').unwrap_or(rest.len());
            let (text, after) = rest.split_at(text_end);
            if !text.trim().is_empty() && after.starts_with("</") {
                let close = tag_end(after)?;
                lines.push((depth, format!("{tag}{}{}", text.trim(), &after[..close])));
                rest = &after[close..];
            } else {
                lines.push((depth, tag.to_owned()));
                depth += 1;
            }
        }
    }
    (depth == 0).then(|| {
        lines
            .iter()
            .map(|(depth, line)| format!("{}{line}", " ".repeat(depth * XML_INDENT)))
            .collect::<Vec<_>>()
            .join("\n")
    })
}

/// Where the tag `text` starts with ends: just past its `>`, which doesn't count inside a
/// quoted attribute value.
fn tag_end(text: &str) -> Option<usize> {
    let mut quote = None;
    for (index, c) in text.char_indices().skip(1) {
        match (quote, c) {
            (Some(open), c) if c == open => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '>') => return Some(index + 1),
            (None, _) => {}
        }
    }
    None
}

/// `value` indented, if it is a JSON object or array, with its numbers as written. Scalars are
/// left alone: a number or a quoted word looks the same either way.
fn pretty_json(value: &str) -> Option<String> {
    json_tree(value).map(|tree| tree.to_pretty_json())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pretty_prints_objects_and_arrays_keeping_key_order() {
        assert_eq!(
            pretty_json(r#"{"b":1.10,"a":[true,null]}"#).as_deref(),
            Some("{\n  \"b\": 1.10,\n  \"a\": [\n    true,\n    null\n  ]\n}")
        );
        for not_json in ["42", "\"word\"", "{not json", "plain text"] {
            assert_eq!(pretty_json(not_json), None, "{not_json}");
        }
    }

    #[test]
    fn indents_xml_keeping_text_with_its_element() {
        let plan = r#"<?xml version="1.0"?><ShowPlanXML Version="1.564"><Stmt Text="a > 1"><Op/><Name>scan</Name></Stmt></ShowPlanXML>"#;
        assert_eq!(
            pretty(plan),
            Some((
                Structure::Xml,
                "<?xml version=\"1.0\"?>\n<ShowPlanXML Version=\"1.564\">\n  <Stmt Text=\"a > 1\">\n    \
                 <Op/>\n    <Name>scan</Name>\n  </Stmt>\n</ShowPlanXML>"
                    .to_owned()
            ))
        );
        for not_xml in ["<a><b></a>", "<unclosed", "a < b and c > d", "</a>"] {
            assert_eq!(pretty_xml(not_xml), None, "{not_xml}");
        }
    }
}
