//! The chart tab beside the grid (W12): a chart of the loaded rows' columns, in the grid's
//! order and through its filter, drawn from what `dbrover_chart` lays out, and exported as
//! SVG or PNG from the same layout. A statement with a chart block above it opens on its chart,
//! and **Save to query** writes the toolbar's choice into the block (CH1d).

pub mod block;

use std::sync::Arc;

use dbrover_chart::{
    Anchor, BAR_ROUNDING, ChartData, ChartKind, Choice, Column, Drawing, LayoutOptions, MAX_POINTS,
    Mark, Paint, ROUNDED_BAR_WIDTH, Resolved, Role, SERIES_DARK, SERIES_LIGHT, SavedChoice, Size,
    TextMeasure, series_colour,
};
use dbrover_core::{ColumnInfo, Row, ValueKind};
use dbrover_engine::Picture;
use dbrover_picture::Rgb;
use dbrover_sql::{BUCKET_COUNTS, Dialect, Summary};
use egui::{Align2, Color32, FontId, Galley, Painter, Pos2, Sense, Stroke, TextStyle, Ui, Vec2};

use self::block::QuerySpec;
use crate::picture::PictureFormat;
use crate::theme::Palette;
use crate::widgets;

/// Whether the chart is shown in place of the grid, and the chart itself once it has been.
#[derive(Default)]
pub struct ChartTab {
    shown: bool,
    /// The chart of the console's previous run, kept for this one if its columns are the same.
    carried: Option<Remembered>,
    /// The chart block above the statement, as it was when the statement ran.
    spec: Option<QuerySpec>,
    view: Option<ChartView>,
    /// Why **Save to query** wrote nothing, until it is tried again.
    save_error: Option<String>,
    /// **Summarise** puts its statement on the clipboard rather than in the text, for anyone
    /// who would rather their file wasn't touched.
    summarise_copies: bool,
}

/// A chart's columns and choice, kept from one run of a console to the next.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Remembered {
    columns: Vec<String>,
    choice: Choice,
    /// The text of the block the choice was made under, if the statement had one.
    spec: Option<String>,
}

/// What the toolbar asks of the console, beyond the chart itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChartAction {
    Export(PictureFormat),
    SaveToQuery,
    /// Writes a summary of `column` as a statement below the one that ran (CH5f).
    Summarise {
        summary: Summary,
        column: String,
    },
}

impl ChartTab {
    /// The tab a statement of the console's next run starts with: shown if this one was, with
    /// this chart's choice for a result with the same columns.
    pub fn carried_over(&self) -> Self {
        let remembered = self.view.as_ref().and_then(ChartView::remembered);
        let remembered = remembered.map(|remembered| Remembered {
            spec: self.spec.as_ref().map(|spec| spec.text().to_owned()),
            ..remembered
        });
        Self {
            shown: self.shown,
            carried: remembered.or_else(|| self.carried.clone()),
            spec: None,
            view: None,
            save_error: None,
            summarise_copies: self.summarise_copies,
        }
    }

    /// The tab for a statement with `spec`, its block, above it. A block opens the result on
    /// **Chart**, drawn as it says, unless the previous run's chart was made under the same
    /// block's text: a choice changed in the toolbar lasts until the block is edited.
    pub fn with_spec(mut self, spec: Option<QuerySpec>) -> Self {
        let Some(spec) = spec else {
            return self;
        };
        let unchanged = self
            .carried
            .as_ref()
            .is_some_and(|carried| carried.spec.as_deref() == Some(spec.text()));
        if !unchanged {
            self.carried = None;
            self.shown = true;
        }
        self.spec = Some(spec);
        self
    }

    /// The toolbar's choice, by the columns' names, for **Save to query**.
    pub fn saved_choice(&self) -> Option<SavedChoice> {
        let view = self.view.as_ref()?;
        let choice = view.choice.as_ref()?;
        Some(SavedChoice {
            kind: choice.kind,
            x: column_name(&view.columns, choice.x).to_owned(),
            y: choice
                .ys
                .iter()
                .map(|&y| column_name(&view.columns, y).to_owned())
                .collect(),
            series: choice
                .series
                .map(|series| column_name(&view.columns, series).to_owned()),
            stack: choice.stacked(),
        })
    }

    /// The block's text, as the statement ran with it.
    pub fn spec_text(&self) -> Option<&str> {
        self.spec.as_ref().map(QuerySpec::text)
    }

    /// **Save to query** wrote `spec` above the statement: the chart is the block's now.
    pub fn saved_to_query(&mut self, spec: QuerySpec) {
        if let Some(view) = &mut self.view {
            view.spec = SpecState::of(Some(&spec), &view.columns, &view.roles);
        }
        self.spec = Some(spec);
        self.save_error = None;
    }

    pub fn save_failed(&mut self, error: String) {
        self.save_error = Some(error);
    }

    /// The chart as a report's `[[chart]]`, for **Copy for a report**: the block's keys with
    /// the toolbar's choice written in, and a file named as **Export ›** names it.
    pub fn report_text(&self) -> Option<String> {
        let saved = self.saved_choice()?;
        let spec = dbrover_chart::write_back(self.spec_text(), &saved).ok()?;
        let file = format!("{}.svg", self.file_name());
        dbrover_chart::for_report(&spec, &file).ok()
    }

    pub fn is_shown(&self) -> bool {
        self.shown
    }

    pub fn set_shown(&mut self, shown: bool) {
        self.shown = shown;
    }

    #[cfg(test)]
    pub fn choice(&self) -> Option<&Choice> {
        self.view.as_ref()?.choice.as_ref()
    }

    /// The chart as last laid out.
    #[cfg(test)]
    pub fn drawing(&self) -> Option<&Drawing> {
        self.laid_out().map(|laid_out| &*laid_out.drawing)
    }

    fn laid_out(&self) -> Option<&LaidOut> {
        self.view.as_ref()?.laid_out.as_ref()
    }

    /// The chart as it was last drawn, as `format`; `None` until it has been drawn.
    pub fn picture(&self, format: PictureFormat) -> Option<Picture> {
        let laid_out = self.laid_out()?;
        let svg = dbrover_chart::svg(&laid_out.drawing, laid_out.text_size, &laid_out.colours);
        Some(match format {
            PictureFormat::Svg => Picture::Svg(svg),
            PictureFormat::Png { scale } => Picture::Png {
                svg,
                scale: f32::from(scale),
                fonts: dbrover_picture::Fonts::bundled(),
            },
        })
    }

    /// A name for the chart's file: its first series by its X column, `total by month`.
    pub fn file_name(&self) -> String {
        let named = self.view.as_ref().and_then(|view| {
            let choice = view.choice.as_ref()?;
            let y = column_name(&view.columns, *choice.ys.first()?);
            Some(format!("{y} by {}", column_name(&view.columns, choice.x)))
        });
        named.unwrap_or_else(|| "chart".to_owned())
    }
}

/// The result a chart is drawn from.
pub struct Source<'a> {
    pub columns: &'a [ColumnInfo],
    pub rows: &'a [Row],
    /// The statement that returned the rows, which **Summarise** reads every row of by
    /// wrapping it.
    pub sql: &'a str,
    /// The grid's order: indexes into `rows`, sorted and filtered.
    pub order: &'a [usize],
    /// The language's SQL dialect, which names its types' kinds; `None` reads every column's
    /// role from its values.
    pub dialect: Option<Dialect>,
}

struct ChartView {
    columns: Vec<Column>,
    roles: Vec<Role>,
    /// How many rows `roles` were read from: more rows may show a column isn't all numbers.
    roles_from: usize,
    /// `None` when there is no column of numbers to chart.
    choice: Option<Choice>,
    spec: SpecState,
    data: Option<Charted>,
    laid_out: Option<LaidOut>,
}

/// The statement's block, as this result's columns read it.
enum SpecState {
    /// The statement has no block.
    None,
    /// The block's keys have problems: they are shown in place of the chart.
    Unread(Vec<String>),
    /// The block names columns this result doesn't have as it says: the problems are shown
    /// over the chart the tab would start with.
    Unresolved(Vec<String>),
    Resolved(Resolved),
}

impl SpecState {
    fn of(spec: Option<&QuerySpec>, columns: &[Column], roles: &[Role]) -> Self {
        let Some(spec) = spec else {
            return Self::None;
        };
        match spec.read() {
            Err(problems) => Self::Unread(problems.to_vec()),
            Ok(spec) => match spec.resolve(columns, roles) {
                Ok(resolved) => Self::Resolved(resolved),
                Err(problems) => {
                    Self::Unresolved(problems.iter().map(ToString::to_string).collect())
                }
            },
        }
    }

    fn resolved(&self) -> Option<&Resolved> {
        match self {
            Self::Resolved(resolved) => Some(resolved),
            Self::None | Self::Unread(_) | Self::Unresolved(_) => None,
        }
    }

    fn options(&self) -> LayoutOptions {
        self.resolved()
            .map(|resolved| resolved.options.clone())
            .unwrap_or_default()
    }
}

/// The chart as last laid out, and what it was laid out for.
struct LaidOut {
    size: Size,
    /// The size of the text it measured, which an export writes its text at.
    text_size: f32,
    /// The colours the spec named, which an export writes in the palette's place.
    colours: Vec<Rgb>,
    drawing: Arc<Drawing>,
}

/// The points of a choice, and what they were read from.
struct Charted {
    choice: Choice,
    /// The grid's order the points were read in.
    from: Vec<usize>,
    /// The rows charted, as indexes into the result's: the grid's order, sorted and cut as the
    /// block says.
    order: Vec<usize>,
    data: ChartData,
}

impl ChartView {
    fn new(source: &Source<'_>, carried: Option<&Remembered>, spec: Option<&QuerySpec>) -> Self {
        let columns = chart_columns(source.columns, source.dialect);
        let roles = roles(&columns, source.rows);
        let names: Vec<String> = columns.iter().map(|column| column.name.clone()).collect();
        let spec = SpecState::of(spec, &columns, &roles);
        let choice = match carried {
            Some(remembered) if remembered.columns == names => Some(remembered.choice.clone()),
            _ => spec
                .resolved()
                .map(|resolved| resolved.choice.clone())
                .or_else(|| Choice::starting(&roles)),
        };
        Self {
            columns,
            roles,
            roles_from: source.rows.len(),
            choice,
            spec,
            data: None,
            laid_out: None,
        }
    }

    fn remembered(&self) -> Option<Remembered> {
        Some(Remembered {
            columns: self.names(),
            choice: self.choice.clone()?,
            spec: None,
        })
    }

    /// Whether the chart is the one the block says: `false` without a block, or once the
    /// toolbar has changed it.
    fn in_query(&self) -> bool {
        self.spec
            .resolved()
            .is_some_and(|resolved| Some(&resolved.choice) == self.choice.as_ref())
    }

    fn names(&self) -> Vec<String> {
        self.columns
            .iter()
            .map(|column| column.name.clone())
            .collect()
    }

    fn shows(&self, columns: &[ColumnInfo]) -> bool {
        self.columns.len() == columns.len()
            && self
                .columns
                .iter()
                .zip(columns)
                .all(|(chart, result)| chart.name == result.name)
    }

    /// Reads the roles again once more rows have loaded. A role that changed places X
    /// differently, so the points are read again too, and the block is resolved again.
    ///
    /// The choice is kept if it was picked in the toolbar or carried from the last run; one
    /// the block or the starting choice made is made again from the new roles. A view first
    /// built when a result's columns had come but none of its rows read every column without a
    /// declared type as text, and so found no Y; keeping that choice left the chart empty for
    /// good once the rows came, which a loaded machine's tests hit.
    fn refresh_roles(&mut self, rows: &[Row], spec: Option<&QuerySpec>) {
        if self.roles_from == rows.len() {
            return;
        }
        let roles = roles(&self.columns, rows);
        if roles != self.roles {
            let made_here = self.choice == self.opening_choice();
            self.roles = roles;
            self.spec = SpecState::of(spec, &self.columns, &self.roles);
            if made_here {
                self.choice = self.opening_choice();
            }
            self.data = None;
            self.laid_out = None;
        }
        self.roles_from = rows.len();
    }

    /// The choice the block, or else the starting choice, makes of the columns as their roles
    /// are now.
    fn opening_choice(&self) -> Option<Choice> {
        self.spec
            .resolved()
            .map(|resolved| resolved.choice.clone())
            .or_else(|| Choice::starting(&self.roles))
    }

    /// The chart's points, read again only when the choice or the grid's rows change.
    fn data(&mut self, source: &Source<'_>) -> Option<&ChartData> {
        let choice = self.choice.as_ref()?;
        let fresh = self
            .data
            .as_ref()
            .is_some_and(|charted| &charted.choice == choice && charted.from == source.order);
        if !fresh {
            let order = match self.spec.resolved() {
                Some(resolved) => dbrover_chart::arrange(
                    source.rows,
                    source.order,
                    &self.roles,
                    resolved.sort,
                    resolved.limit,
                ),
                None => source.order.to_vec(),
            };
            let rows: Vec<&Row> = order
                .iter()
                .filter_map(|&index| source.rows.get(index))
                .collect();
            self.data = Some(Charted {
                choice: choice.clone(),
                from: source.order.to_vec(),
                data: ChartData::read(&self.columns, &self.roles, &rows, choice),
                order,
            });
            self.laid_out = None;
        }
        self.data.as_ref().map(|charted| &charted.data)
    }

    /// The line under the chart: what was charted, and how the block sorted and cut the rows.
    fn note(&self, data: &ChartData) -> String {
        let arranged = self
            .spec
            .resolved()
            .and_then(|resolved| resolved.arrangement(&self.columns));
        let options = self.spec.options();
        match arranged {
            Some(arranged) => format!("{} · {arranged}", data.note(&options)),
            None => data.note(&options),
        }
    }
}

fn chart_columns(columns: &[ColumnInfo], dialect: Option<Dialect>) -> Vec<Column> {
    columns
        .iter()
        .map(|column| Column {
            name: column.name.clone(),
            kind: dialect.map_or(ValueKind::Undeclared, |dialect| {
                dialect.value_kind(column.type_name.as_deref())
            }),
        })
        .collect()
}

/// Each column's role, from the first rows a chart can show.
fn roles(columns: &[Column], rows: &[Row]) -> Vec<Role> {
    let rows = &rows[..rows.len().min(MAX_POINTS)];
    columns
        .iter()
        .enumerate()
        .map(|(index, column)| Role::of(column.kind, rows.iter().filter_map(|row| row.get(index))))
        .collect()
}

impl ChartTab {
    /// The chart's view of `source`, made again when its columns change.
    fn view(&mut self, source: &Source<'_>) -> &mut ChartView {
        let stale = !self
            .view
            .as_ref()
            .is_some_and(|view| view.shows(source.columns));
        if stale {
            let carried = match self.view.take() {
                Some(view) => view.remembered(),
                None => self.carried.clone(),
            };
            self.view = Some(ChartView::new(source, carried.as_ref(), self.spec.as_ref()));
        }
        let spec = self.spec.as_ref();
        let view = self
            .view
            .get_or_insert_with(|| ChartView::new(source, None, spec));
        view.refresh_roles(source.rows, spec);
        view
    }
}

/// The kind, X and Y, **Save to query**, **Copy for a report** and **Export ›**, above the
/// chart. Returns what was asked of the console, if anything was.
pub fn controls(ui: &mut Ui, tab: &mut ChartTab, source: &Source<'_>) -> Option<ChartAction> {
    let has_block = tab.spec.is_some();
    let save_error = tab.save_error.clone();
    let view = tab.view(source);
    let drawn = view.laid_out.is_some();
    // The chart's first Y column, before the toolbar borrows the choice: what **Summarise**
    // summarises.
    let chart_column = view.choice.as_ref().and_then(|choice| {
        let y = *choice.ys.first()?;
        Some(column_name(&view.columns, y).to_owned())
    });
    let choice = view.choice.as_mut()?;
    kind_picker(ui, choice);
    ui.separator();
    x_picker(ui, choice, &view.columns);
    y_menu(ui, choice, &view.columns, &view.roles);
    series_picker(ui, choice, &view.columns);
    let always = choice.kind == ChartKind::Area;
    let stackable = choice.kind.is_bars() && choice.has_series();
    // Ticked and greyed for an area, which says in the one place a reader looks that the
    // stacking isn't theirs to turn off.
    let mut stacked = choice.stack || always;
    widgets::with_square_checkboxes(ui, |ui| {
        ui.add_enabled(stackable, egui::Checkbox::new(&mut stacked, "Stacked"))
    })
    .on_hover_text("Stack the series' bars, a bar per X")
    .on_disabled_hover_text(if always {
        "An area always stacks: its bands are the parts of each point's total"
    } else {
        "Bars of several series stack: pick Bars or Hbars, and a series or two Ys"
    });
    if stackable {
        choice.stack = stacked;
    }
    ui.separator();
    let in_query = view.in_query();
    let mut action = save_to_query(ui, has_block, in_query, save_error.as_deref());
    let copy = ui
        .button("Copy for a report")
        .on_hover_text("Copy this chart as a report's [[chart]] table, ready to paste");
    if copy.clicked()
        && let Some(text) = tab.report_text()
    {
        ui.ctx().copy_text(text);
    }
    if let Some(format) = export_menu(ui, drawn) {
        action = Some(ChartAction::Export(format));
    }
    if let Some(asked) = summarise_menu(ui, &mut tab.summarise_copies, source, &chart_column) {
        action = Some(asked);
    }
    action
}

/// **Summarise ›**: a distribution or the percentiles of the chart's first Y column, as a
/// statement written below the one that ran — or copied, for anyone who would rather their file
/// wasn't touched.
///
/// The chart's own Y column rather than a list of every column of numbers: the menu is beside a
/// chart that is already about that column, and the grid's header is where another one is
/// picked.
fn summarise_menu(
    ui: &mut Ui,
    copies: &mut bool,
    source: &Source<'_>,
    column: &Option<String>,
) -> Option<ChartAction> {
    let (Some(column), Some(dialect)) = (column.as_ref(), source.dialect) else {
        return None;
    };
    let mut asked = None;
    let summaries = BUCKET_COUNTS
        .map(|buckets| Summary::Distribution { buckets })
        .into_iter()
        .chain([Summary::Percentiles]);
    widgets::menu_button(ui, "Summarise", |ui| {
        for summary in summaries {
            let refusal = summary.refusal(dialect);
            let item = ui.add_enabled(refusal.is_none(), egui::Button::new(summary.label()));
            let item = match &refusal {
                Some(reason) => item.on_disabled_hover_text(reason),
                None => item,
            };
            if item.clicked() {
                match summary.sql(dialect, source.sql, column).filter(|_| *copies) {
                    Some(summarised) => ui.ctx().copy_text(summarised.sql),
                    None => {
                        asked = Some(ChartAction::Summarise {
                            summary,
                            column: column.clone(),
                        });
                    }
                }
            }
        }
        ui.separator();
        widgets::checkbox(ui, copies, "Copy the SQL instead")
            .on_hover_text("Put the statement on the clipboard rather than in the query");
    })
    .response
    .on_hover_text(format!(
        "Write a statement below this one summarising {column}, which sees every row rather \
         than the page the grid holds"
    ));
    asked
}

/// "Not in the query" and **Save to query**, while the chart isn't its block's: there is no
/// block, or the toolbar changed the chart. Nothing is written without the click.
fn save_to_query(
    ui: &mut Ui,
    has_block: bool,
    in_query: bool,
    error: Option<&str>,
) -> Option<ChartAction> {
    if in_query {
        return None;
    }
    if let Some(error) = error {
        ui.colored_label(ui.visuals().error_fg_color, error);
    } else if has_block {
        ui.weak("Not in the query");
    }
    let hover = if has_block {
        "Write the kind, X, Y, series and stacking into the chart block above the statement; Undo takes it back"
    } else {
        "Write this chart as a block above the statement, so it opens as this chart next time"
    };
    ui.button("Save to query")
        .on_hover_text(hover)
        .clicked()
        .then_some(ChartAction::SaveToQuery)
}

/// **Kind**: how the chart draws, as one picker rather than a button each.
///
/// A button each read well while there were three. At five, with **Summarise** beside them, the
/// row wrapped at the window the app opens with, and the second row cost the results panel 62
/// points — which took a small chart's plot to 23 against the 30 below which nothing is drawn
/// at all, so a result with no block charted as an empty rectangle. One picker gives four
/// buttons' width back, so the row fits with margin and the next kind costs nothing, which is
/// the property a row of buttons never had. The cost is a click where there was none; each
/// kind keeps its [`ChartKind::hint`] as the item's hover text, so nothing it explained is
/// lost.
fn kind_picker(ui: &mut Ui, choice: &mut Choice) {
    egui::ComboBox::from_id_salt("chart_kind")
        .selected_text(choice.kind.label())
        .show_ui(ui, |ui| {
            for kind in ChartKind::ALL {
                ui.selectable_value(&mut choice.kind, kind, kind.label())
                    .on_hover_text(kind.hint());
            }
        })
        .response
        .on_hover_text("How the chart draws its points");
}

/// **X**: any column along the bottom.
fn x_picker(ui: &mut Ui, choice: &mut Choice, columns: &[Column]) {
    let mut x = choice.x;
    egui::ComboBox::from_id_salt("chart_x")
        .selected_text(format!("X: {}", column_name(columns, choice.x)))
        .show_ui(ui, |ui| {
            for (index, column) in columns.iter().enumerate() {
                ui.selectable_value(&mut x, index, &column.name);
            }
        });
    if x != choice.x {
        choice.set_x(x);
    }
}

/// **Y**: the columns of numbers measured up the side; one of them while split by a series.
fn y_menu(ui: &mut Ui, choice: &mut Choice, columns: &[Column], roles: &[Role]) {
    let numbers: Vec<usize> = (0..columns.len())
        .filter(|&index| {
            index != choice.x
                && Some(index) != choice.series
                && roles.get(index) == Some(&Role::Number)
        })
        .collect();
    widgets::menu_button(ui, y_label(columns, &choice.ys), |ui| {
        if numbers.is_empty() {
            ui.weak("No other column holds numbers");
        }
        for index in numbers {
            let mut ticked = choice.ys.contains(&index);
            let name = column_name(columns, index);
            if widgets::checkbox(ui, &mut ticked, name).changed() {
                choice.toggle_y(index);
            }
        }
    });
}

/// **Series**: a column whose values split the one Y into a series each, or none.
fn series_picker(ui: &mut Ui, choice: &mut Choice, columns: &[Column]) {
    let mut series = choice.series;
    let shown = series.map_or("none", |index| column_name(columns, index));
    egui::ComboBox::from_id_salt("chart_series")
        .selected_text(format!("Series: {shown}"))
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut series, None, "None");
            for (index, column) in columns.iter().enumerate() {
                if index != choice.x {
                    ui.selectable_value(&mut series, Some(index), &column.name);
                }
            }
        })
        .response
        .on_hover_text("Split Y into a series per value of a column, as GROUP BY returns them");
    if series != choice.series {
        choice.set_series(series);
    }
}

/// **Export ›**: the picture formats, offered once the chart has been drawn.
fn export_menu(ui: &mut Ui, drawn: bool) -> Option<PictureFormat> {
    let mut picked = None;
    ui.add_enabled_ui(drawn, |ui| {
        widgets::menu_button(ui, "Export", |ui| {
            for format in PictureFormat::ALL {
                if ui.button(format.label()).clicked() {
                    picked = Some(format);
                }
            }
        })
        .response
        .on_hover_text("Save the chart as it is drawn here, in light colours on white");
    });
    picked
}

fn y_label(columns: &[Column], ys: &[usize]) -> String {
    match ys {
        [] => "Y: none".to_owned(),
        [only] => format!("Y: {}", column_name(columns, *only)),
        [first, rest @ ..] => format!(
            "Y: {} and {} more",
            column_name(columns, *first),
            rest.len()
        ),
    }
}

fn column_name(columns: &[Column], index: usize) -> &str {
    columns.get(index).map_or("", |column| column.name.as_str())
}

/// The chart, filling the rest of the panel, with a line under it saying what was charted.
/// A block whose keys have problems shows them in place of the chart; one whose columns don't
/// fit the result shows them over the chart the tab would start with.
pub fn show(ui: &mut Ui, tab: &mut ChartTab, source: &Source<'_>) {
    let view = tab.view(source);
    match &view.spec {
        SpecState::Unread(problems) => {
            spec_problems(ui, problems);
            ui.weak("Fix the chart's block above the statement, or pick Grid to see the rows");
            return;
        }
        SpecState::Unresolved(problems) => spec_problems(ui, problems),
        SpecState::None | SpecState::Resolved(_) => {}
    }
    let palette = Palette::for_visuals(ui.visuals());
    for hint in contrast_hints(&view.spec.options().colours, &palette) {
        ui.weak(hint);
    }
    if view.choice.is_none() {
        ui.weak("A chart needs a column of numbers");
        return;
    }
    if view.data(source).is_none() {
        return;
    }
    let Some(charted) = &view.data else {
        return;
    };
    let note = view.note(&charted.data);
    if charted.data.is_empty() {
        ui.weak(note);
        return;
    }
    let font = TextStyle::Small.resolve(ui.style());
    // A label's row is as tall as a control, not only its text: room for less clipped the
    // line under the chart at the bottom of the panel.
    let note_height = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
    let available = ui.available_size() - Vec2::new(0.0, note_height);
    let (response, painter) = ui.allocate_painter(available.max(Vec2::ZERO), Sense::hover());
    let size = Size {
        width: response.rect.width(),
        height: response.rect.height(),
    };
    let options = view.spec.options();
    let ChartView {
        data: Some(charted),
        laid_out,
        ..
    } = &mut *view
    else {
        return;
    };
    let measure = Measure {
        painter: &painter,
        font: &font,
    };
    let drawing = drawing(laid_out, &charted.data, &options, size, &measure);
    let paints = Paints::of(&palette, &options.colours);
    paint(&painter, response.rect.min, &drawing, &paints, &font);
    hover(ui, &response, &drawing, view, source, &paints);
    ui.weak(note);
}

/// WCAG's contrast ratio for graphical objects. Below it, a colour is hard to make out against
/// the background it is drawn on, which is what the palette's own "stepped for its theme's
/// background" is already reaching for.
const READABLE_CONTRAST: f32 = 3.0;

/// A hint for each colour a spec named that is hard to see on this theme.
///
/// A user's hex is used as given, on both surfaces: adjusting it for contrast would make the
/// screen and the file disagree again, and would surprise someone who pasted in a brand colour.
/// But how a hue lands on the other theme is the one thing the TOML doesn't show, so the tab
/// says it. A hint, not a problem — the chart draws and a report runs — and console-only, since
/// a report has nobody to read a hint and its file is always light on white, where the question
/// doesn't arise.
fn contrast_hints(colours: &[Rgb], palette: &Palette) -> Vec<String> {
    let theme = if palette.dark { "dark" } else { "light" };
    let background = rgb(palette.field);
    colours
        .iter()
        .filter(|colour| contrast(**colour, background) < READABLE_CONTRAST)
        .map(|colour| format!("{colour} is hard to see on the {theme} theme"))
        .collect()
}

/// WCAG's contrast ratio between two colours: 1 for one colour against itself, 21 for black on
/// white.
fn contrast(a: Rgb, b: Rgb) -> f32 {
    let (first, second) = (luminance(a), luminance(b));
    let (lighter, darker) = if first > second {
        (first, second)
    } else {
        (second, first)
    };
    (lighter + 0.05) / (darker + 0.05)
}

/// WCAG's relative luminance of a colour: each channel brought back from sRGB's curve, then
/// weighted by how much the eye sees of it.
fn luminance(colour: Rgb) -> f32 {
    let channel = |value: u8| {
        let share = f32::from(value) / 255.0;
        if share <= 0.040_45 {
            share / 12.92
        } else {
            ((share + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(colour.0) + 0.7152 * channel(colour.1) + 0.0722 * channel(colour.2)
}

fn spec_problems(ui: &mut Ui, problems: &[String]) {
    for problem in problems {
        ui.colored_label(ui.visuals().error_fg_color, problem);
    }
}

/// `data` laid out in `size`, from `laid_out` when it was laid out for that already.
fn drawing(
    laid_out: &mut Option<LaidOut>,
    data: &ChartData,
    options: &LayoutOptions,
    size: Size,
    measure: &Measure<'_>,
) -> Arc<Drawing> {
    let text_size = measure.font.size;
    if let Some(cached) = laid_out
        && cached.size == size
        && cached.text_size == text_size
        && cached.colours == options.colours
    {
        return Arc::clone(&cached.drawing);
    }
    let drawing = Arc::new(dbrover_chart::layout(data, options, size, measure));
    *laid_out = Some(LaidOut {
        size,
        text_size,
        colours: options.colours.clone(),
        drawing: Arc::clone(&drawing),
    });
    drawing
}

struct Measure<'a> {
    painter: &'a Painter,
    font: &'a FontId,
}

impl Measure<'_> {
    fn galley(&self, text: &str) -> Arc<Galley> {
        self.painter
            .layout_no_wrap(text.to_owned(), self.font.clone(), Color32::PLACEHOLDER)
    }
}

impl TextMeasure for Measure<'_> {
    fn width(&self, text: &str) -> f32 {
        self.galley(text).size().x
    }

    fn line_height(&self) -> f32 {
        self.galley("Ag").size().y
    }
}

/// The colours of a chart's marks in the current theme, with the ones a spec named standing in
/// for the theme's own.
struct Paints {
    /// This theme's hues, kept as [`Rgb`] so the screen and a file ask one resolver,
    /// [`series_colour`], the same question.
    series: [Rgb; 8],
    named: Vec<Rgb>,
    axis: Color32,
    grid: Color32,
    label: Color32,
    title: Color32,
    guide: Color32,
}

impl Paints {
    fn of(palette: &Palette, named: &[Rgb]) -> Self {
        Self {
            series: if palette.dark {
                SERIES_DARK
            } else {
                SERIES_LIGHT
            },
            named: named.to_vec(),
            axis: palette.text_weak,
            grid: palette.border,
            label: palette.text_weak,
            title: palette.text,
            guide: palette.text_weak.gamma_multiply(0.5),
        }
    }

    fn colour(&self, paint: Paint) -> Color32 {
        match paint {
            Paint::Series(index) => color32(series_colour(index, &self.named, &self.series)),
            Paint::Axis => self.axis,
            Paint::Grid => self.grid,
            Paint::Label => self.label,
            Paint::Title => self.title,
        }
    }
}

fn color32(rgb: Rgb) -> Color32 {
    Color32::from_rgb(rgb.0, rgb.1, rgb.2)
}

fn rgb(colour: Color32) -> Rgb {
    Rgb(colour.r(), colour.g(), colour.b())
}

fn paint(painter: &Painter, origin: Pos2, drawing: &Drawing, paints: &Paints, font: &FontId) {
    let at = |point: dbrover_chart::Point| origin + Vec2::new(point.x, point.y);
    for mark in &drawing.marks {
        match mark {
            Mark::Rect {
                rect,
                paint,
                rounded,
            } => {
                let rounding = if *rounded && rect.width() >= ROUNDED_BAR_WIDTH {
                    BAR_ROUNDING
                } else {
                    0
                };
                painter.rect_filled(
                    egui::Rect::from_min_max(at(rect.min), at(rect.max)),
                    rounding,
                    paints.colour(*paint),
                );
            }
            Mark::Line { from, to, paint } => {
                painter.line_segment(
                    [at(*from), at(*to)],
                    Stroke::new(1.0, paints.colour(*paint)),
                );
            }
            Mark::Polyline {
                points,
                paint,
                stroke,
            } => {
                let placed: Vec<Pos2> = points.iter().map(|point| at(*point)).collect();
                let egui_stroke = Stroke::new(stroke.width, paints.colour(*paint));
                match stroke.dash {
                    // A line computed from a series, not measured: dashed, as the file writes
                    // it, from the one mark that says so.
                    Some(dash) => {
                        painter.add(egui::Shape::dashed_line(&placed, egui_stroke, dash, dash))
                    }
                    None => painter.add(egui::Shape::line(placed, egui_stroke)),
                };
            }
            // egui fills only convex shapes, so a band is drawn as the four-sided pieces it
            // splits into. The splitting lives here, where that limitation is, rather than in
            // the layout, which stays the one description of the picture: a file writes the
            // same mark as one polygon.
            Mark::Band { points, paint } => {
                let colour = paints.colour(*paint);
                for quad in dbrover_chart::band_quads(points) {
                    painter.add(egui::Shape::convex_polygon(
                        quad.iter().map(|point| at(*point)).collect(),
                        colour,
                        Stroke::NONE,
                    ));
                }
            }
            Mark::Circle {
                centre,
                radius,
                paint,
            } => {
                painter.circle_filled(at(*centre), *radius, paints.colour(*paint));
            }
            Mark::Text {
                at: point,
                text,
                anchor,
                paint,
            } => {
                let align = match anchor {
                    Anchor::Start => Align2::LEFT_CENTER,
                    Anchor::Middle => Align2::CENTER_CENTER,
                    Anchor::End => Align2::RIGHT_CENTER,
                };
                painter.text(at(*point), align, text, font.clone(), paints.colour(*paint));
            }
        }
    }
}

/// A line down the chart at the point under the pointer, and its row's values beside it.
fn hover(
    ui: &Ui,
    response: &egui::Response,
    drawing: &Drawing,
    view: &ChartView,
    source: &Source<'_>,
    paints: &Paints,
) {
    let Some(pointer) = response.hover_pos() else {
        return;
    };
    let local = pointer - response.rect.min;
    let Some(point) = drawing.hit(dbrover_chart::Point::new(local.x, local.y)) else {
        return;
    };
    if let Some((from, to)) = drawing.guide(point) {
        let at = |point: dbrover_chart::Point| response.rect.min + Vec2::new(point.x, point.y);
        ui.painter()
            .line_segment([at(from), at(to)], Stroke::new(1.0, paints.guide));
    }
    let Some(lines) = point_values(view, source, point) else {
        return;
    };
    response.clone().on_hover_ui_at_pointer(|ui| {
        egui::Grid::new("chart_point")
            .num_columns(2)
            .show(ui, |ui| {
                for (name, value) in lines {
                    ui.weak(name);
                    ui.label(value);
                    ui.end_row();
                }
            });
    });
}

/// The X column's and each series' name and value, as the grid shows them, at `point`.
fn point_values(
    view: &ChartView,
    source: &Source<'_>,
    point: usize,
) -> Option<Vec<(String, String)>> {
    let charted = view.data.as_ref()?;
    let row = |charted_row: usize| {
        charted
            .order
            .get(charted_row)
            .and_then(|&index| source.rows.get(index))
    };
    let cell = |charted_row: usize, column: usize| {
        row(charted_row)
            .and_then(|row| row.get(column))
            .and_then(Option::as_deref)
            .unwrap_or("NULL")
            .to_owned()
    };
    let choice = &charted.choice;
    let first = *charted.data.rows.get(point)?;
    let mut lines = vec![(
        column_name(&view.columns, choice.x).to_owned(),
        cell(first, choice.x),
    )];
    for (position, series) in charted.data.series.iter().enumerate() {
        let y = match choice.series {
            Some(_) => choice.ys.first(),
            None => choice.ys.get(position),
        };
        let at = series.rows.get(point).copied().flatten();
        if let (Some(&y), Some(at)) = (y, at) {
            lines.push((series.name.clone(), cell(at, y)));
        }
    }
    if charted.data.stacked {
        let total: f64 = charted
            .data
            .series
            .iter()
            .filter_map(|series| series.values.get(point).copied().flatten())
            .sum();
        lines.push(("Total".to_owned(), number_text(total)));
    }
    Some(lines)
}

/// A sum of values as text: whole numbers without a point, others to at most six places,
/// without the float's noise (`0.1 + 0.2` is `0.3`).
fn number_text(value: f64) -> String {
    let fixed = format!("{value:.6}");
    let trimmed = fixed.trim_end_matches('0').trim_end_matches('.');
    match trimmed {
        "-0" => "0".to_owned(),
        trimmed => trimmed.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use dbrover_chart::{ChartData, FILE_COLOURS, FILE_TEXT_SIZE, Series, Summary, XValues};
    use dbrover_picture::{FontMeasure, Fonts};

    use super::*;

    #[test]
    fn writes_a_stacks_total_without_float_noise() {
        let cases = [
            (1290.0, "1290"),
            (0.1 + 0.2, "0.3"),
            (-42.25, "-42.25"),
            (-0.0000001, "0"),
        ];
        for (value, expected) in cases {
            assert_eq!(number_text(value), expected, "{value}");
        }
    }

    #[test]
    fn names_the_y_columns_in_its_menu() {
        let columns: Vec<Column> = ["month", "total", "refunds"]
            .into_iter()
            .map(|name| Column {
                name: name.to_owned(),
                kind: ValueKind::Undeclared,
            })
            .collect();
        assert_eq!(y_label(&columns, &[]), "Y: none");
        assert_eq!(y_label(&columns, &[1]), "Y: total");
        assert_eq!(y_label(&columns, &[1, 2]), "Y: total and 1 more");
    }

    /// A file's chart is drawn in `dbrover_chart`'s colours, which must stay the light theme's,
    /// so **Export ›** writes what the tab shows in the light theme.
    #[test]
    fn a_files_colours_are_the_light_themes() {
        let light = Paints::of(&Palette::LIGHT, &[]);
        let paints = [
            Paint::Axis,
            Paint::Grid,
            Paint::Label,
            Paint::Title,
            Paint::Series(0),
            Paint::Series(7),
        ];
        for paint in paints {
            assert_eq!(
                light.colour(paint),
                color32(FILE_COLOURS.of(paint, &[])),
                "{paint:?}"
            );
        }
        assert_eq!(color32(FILE_COLOURS.background), Palette::LIGHT.field);
    }

    /// The tab measures labels with egui and a report's file with the font file's advances
    /// (`docs/charts-as-code.md`, "Drawing without a window"): they differ by egui's kerning
    /// and rounding, within a point on most labels and a few percent on one of kerned capitals
    /// such as "WAVY".
    #[test]
    fn the_font_files_measure_is_close_to_eguis() {
        let labels = [
            "Net sales by category",
            "accessories",
            "1,250,000",
            "2026-10",
            "Charting 4 rows",
            "WAVY TOWEL",
            "Ag",
        ];
        // How much narrower kerning may make a label than its advances, as a share of it.
        const KERNING_SHARE: f32 = 0.03;
        let font = FontId::proportional(dbrover_chart::FILE_TEXT_SIZE);
        let measured = std::cell::RefCell::new(Vec::new());
        let harness = crate::test_support::ui_harness(|ui| {
            let sizes = ui.fonts_mut(|fonts| {
                labels.map(|label| {
                    fonts
                        .layout_no_wrap(label.to_owned(), font.clone(), Color32::PLACEHOLDER)
                        .size()
                })
            });
            *measured.borrow_mut() = sizes.to_vec();
        });
        drop(harness);
        let file = dbrover_picture::FontMeasure::inter(font.size).unwrap();
        let measured = measured.into_inner();
        assert_eq!(measured.len(), labels.len());
        for (label, size) in labels.iter().zip(&measured) {
            let gap = (size.x - file.width(label)).abs();
            let bound = f32::max(1.0, KERNING_SHARE * size.x);
            assert!(
                gap < bound,
                "{label}: egui {} against {}",
                size.x,
                file.width(label)
            );
        }
        let line = measured.last().map_or(0.0, |size| size.y);
        let gap = (line - file.line_height()).abs();
        assert!(
            gap < 1.0,
            "a line: egui {line} against {}",
            file.line_height()
        );
    }

    fn undeclared(names: &[&str]) -> Vec<ColumnInfo> {
        names
            .iter()
            .map(|name| ColumnInfo {
                name: (*name).to_owned(),
                type_name: None,
            })
            .collect()
    }

    fn months() -> Vec<Row> {
        [("2026-09", "40"), ("2026-10", "12")]
            .into_iter()
            .map(|(month, net)| vec![Some(month.to_owned()), Some(net.to_owned())])
            .collect()
    }

    /// The block above `SELECT month, net FROM sales`, as a run reads it.
    fn block(keys: &str) -> QuerySpec {
        let language = dbrover_language::QueryLanguage::Sql(Dialect::Sqlite);
        let text = format!("-- [chart]\n{keys}\nSELECT month, net FROM sales;");
        let statement = language.split(&text).remove(0);
        block::Blocks::of(language, &text)
            .spec_for(&statement)
            .unwrap()
    }

    /// A result's columns may come a frame before its rows, when every column without a
    /// declared type reads as text: the chart is made again once the rows say otherwise.
    #[test]
    fn makes_the_chart_again_when_the_rows_come_after_the_columns() {
        let columns = undeclared(&["month", "net"]);
        let rows = months();
        let order = [0, 1];
        let cases = [None, Some(block("-- kind = \"lines\"\n-- y = \"net\""))];
        for spec in cases {
            let mut tab = ChartTab::default().with_spec(spec.clone());
            let before = Source {
                columns: &columns,
                sql: "SELECT month, net FROM sales",
                rows: &[],
                order: &[],
                dialect: None,
            };
            assert_eq!(tab.view(&before).choice, None, "{spec:?}");

            let after = Source {
                rows: &rows,
                order: &order,
                ..before
            };
            let view = tab.view(&after);
            let kind = if spec.is_some() {
                ChartKind::Lines
            } else {
                ChartKind::Bars
            };
            assert_eq!(view.choice, Some(Choice::of(kind, 0, vec![1])), "{spec:?}");
            assert_eq!(view.in_query(), spec.is_some());
        }
    }

    #[test]
    fn keeps_a_choice_picked_in_the_toolbar_when_the_roles_change() {
        let columns = undeclared(&["month", "net"]);
        let rows = months();
        let order = [0, 1];
        let mut tab = ChartTab::default();
        let first = Source {
            columns: &columns,
            sql: "SELECT month, net FROM sales",
            rows: &rows[..1],
            order: &order[..1],
            dialect: None,
        };
        if let Some(choice) = tab.view(&first).choice.as_mut() {
            choice.kind = ChartKind::Scatter;
        }
        let mut more = rows.clone();
        more.push(vec![Some("2026-11".to_owned()), Some("n/a".to_owned())]);
        let order = [0, 1, 2];
        let after = Source {
            rows: &more,
            order: &order,
            ..first
        };

        let view = tab.view(&after);

        assert_eq!(view.roles, [Role::Text, Role::Text]);
        assert_eq!(
            view.choice.as_ref().map(|choice| choice.kind),
            Some(ChartKind::Scatter)
        );
    }

    /// Net sales by month, two categories, as a stacked area, laid out with the font file's
    /// measure so the file and the frame are laid out alike.
    fn area_bands() -> Drawing {
        let months = ["2026-09", "2026-10", "2026-11", "2026-12"];
        let series = [
            ("bikes", [1290.0, 649.0, 940.0, 1290.0]),
            ("parts", [42.0, 70.0, 24.0, 90.0]),
        ];
        let data = ChartData {
            kind: ChartKind::Area,
            x_name: "month".to_owned(),
            x: XValues::Categories(months.iter().map(|m| (*m).to_owned()).collect()),
            series: series
                .iter()
                .map(|(name, values)| Series {
                    name: (*name).to_owned(),
                    values: values.iter().map(|value| Some(*value)).collect(),
                    rows: (0..values.len()).map(Some).collect(),
                })
                .collect(),
            split_by: Some("category".to_owned()),
            rows: (0..months.len()).collect(),
            stacked: true,
            summary: Summary {
                rows: months.len(),
                ..Summary::default()
            },
        };
        let measure = FontMeasure::inter(FILE_TEXT_SIZE).unwrap();
        let size = Size {
            width: 600.0,
            height: 300.0,
        };
        let mut drawing = dbrover_chart::layout(&data, &LayoutOptions::default(), size, &measure);
        // Only the bands: the two paths draw text with different font machinery, and this is
        // about the fills.
        drawing
            .marks
            .retain(|mark| matches!(mark, dbrover_chart::Mark::Band { .. }));
        drawing
    }

    /// `drawing`'s bands as egui tessellates them: the triangles the tab's painter hands the
    /// renderer for the same `Shape::convex_polygon` calls [`paint`] makes.
    ///
    /// egui's own tessellator, on the CPU. Rendering a frame would be closer to the tab still,
    /// but egui_kittest's only renderer is a wgpu one and a GitHub Linux runner has no GPU
    /// adapter, so a rendered frame can't be had where this has to run. Feathering is off, so
    /// the triangles are the shape itself rather than the shape plus the fringe a rasteriser
    /// would antialias — which is the geometry this is about.
    fn tessellated(drawing: &Drawing) -> Vec<[Pos2; 3]> {
        let mut tessellator = egui::epaint::Tessellator::new(
            1.0,
            egui::epaint::TessellationOptions {
                feathering: false,
                ..egui::epaint::TessellationOptions::default()
            },
            [1, 1],
            Vec::new(),
        );
        let mut mesh = egui::epaint::Mesh::default();
        for mark in &drawing.marks {
            let dbrover_chart::Mark::Band { points, .. } = mark else {
                continue;
            };
            for quad in dbrover_chart::band_quads(points) {
                let corners = quad
                    .iter()
                    .map(|point| Pos2::new(point.x, point.y))
                    .collect();
                let shape = egui::Shape::convex_polygon(corners, Color32::WHITE, Stroke::NONE);
                tessellator.tessellate_shape(shape, &mut mesh);
            }
        }
        mesh.indices
            .as_chunks::<3>()
            .0
            .iter()
            .filter_map(|corners| {
                let at = |index: u32| mesh.vertices.get(index as usize).map(|vertex| vertex.pos);
                Some([at(corners[0])?, at(corners[1])?, at(corners[2])?])
            })
            .collect()
    }

    /// Whether `at` is inside `triangle`: it is on the same side of all three edges.
    fn inside(triangle: &[Pos2; 3], at: Pos2) -> bool {
        let side = |a: Pos2, b: Pos2| (b.x - a.x) * (at.y - a.y) - (b.y - a.y) * (at.x - a.x);
        let sides = [
            side(triangle[0], triangle[1]),
            side(triangle[1], triangle[2]),
            side(triangle[2], triangle[0]),
        ];
        sides.iter().all(|side| *side >= 0.0) || sides.iter().all(|side| *side <= 0.0)
    }

    /// Where a picture has ink: anything that isn't the white it was drawn on. With only the
    /// bands drawn, that is the bands.
    fn inked(pixels: impl Iterator<Item = (u8, u8, u8)>) -> Vec<bool> {
        pixels
            .map(|(red, green, blue)| red < 240 || green < 240 || blue < 240)
            .collect()
    }

    /// Whether either mask changes value anywhere in the eight pixels around `index`, which is
    /// what makes it a pixel beside an edge.
    fn beside_an_edge(masks: [&[bool]; 2], width: usize, index: usize) -> bool {
        let (x, y) = (index % width, index / width);
        let height = masks[0].len() / width;
        masks.iter().any(|mask| {
            let here = mask[index];
            (y.saturating_sub(1)..=(y + 1).min(height - 1)).any(|row| {
                (x.saturating_sub(1)..=(x + 1).min(width - 1))
                    .any(|column| mask[row * width + column] != here)
            })
        })
    }

    /// Both ways of filling a band cover the same region.
    ///
    /// egui fills only convex shapes, so the tab paints a band as the four-sided pieces
    /// [`dbrover_chart::band_quads`] splits its ring into, while a file writes the ring as one
    /// `<polygon>`. Between two neighbouring points both of a band's edges are a straight
    /// segment, so the pieces' union *is* the polygon — nothing is approximated — and the two
    /// can only differ in how a rasteriser lands on the edges they share. So: rasterise the
    /// file with resvg, cover the same pixels from egui's tessellation of the quads, and allow
    /// a difference only beside an edge.
    #[test]
    fn a_bands_polygon_and_its_quads_cover_the_same_pixels() {
        let drawing = area_bands();
        let svg = dbrover_chart::svg(&drawing, FILE_TEXT_SIZE, &[]);
        assert_eq!(svg.matches("<polygon ").count(), 2, "{svg}");

        let bytes = dbrover_picture::png(&svg, 1.0, &Fonts::bundled()).expect("the file drawn");
        let file = image::load_from_memory(&bytes).expect("a PNG").to_rgba8();
        assert_eq!(
            (file.width() as f32, file.height() as f32),
            (drawing.size.width, drawing.size.height),
            "one pixel a point, so a pixel is a mark's own coordinate"
        );
        let triangles = tessellated(&drawing);
        assert!(!triangles.is_empty(), "the quads tessellate into triangles");

        let width = file.width() as usize;
        let from_file = inked(
            file.pixels()
                .map(|pixel| (pixel.0[0], pixel.0[1], pixel.0[2])),
        );
        let filled = from_file.iter().filter(|ink| **ink).count();
        assert!(filled > width * 50, "{filled} pixels of band in the file");
        // A rasteriser samples a pixel at its centre, so this does too.
        let from_quads: Vec<bool> = (0..from_file.len())
            .map(|index| {
                let at = Pos2::new((index % width) as f32 + 0.5, (index / width) as f32 + 0.5);
                triangles.iter().any(|triangle| inside(triangle, at))
            })
            .collect();

        let differing: Vec<usize> = (0..from_file.len())
            .filter(|&index| from_file[index] != from_quads[index])
            .filter(|&index| !beside_an_edge([&from_file, &from_quads], width, index))
            .collect();
        assert!(
            differing.is_empty(),
            "{} pixels differ away from any edge, the first at {:?}",
            differing.len(),
            differing
                .first()
                .map(|index| (index % width, index / width))
        );
    }

    /// WCAG's 3:1 for graphical objects, either side of it, on each theme.
    #[test]
    fn hints_only_where_a_named_colour_is_hard_to_see() {
        let near_black = Rgb(0x1d, 0x1f, 0x26);
        let palette_blue = Rgb(0x2a, 0x78, 0xd6);
        let white = Rgb(0xff, 0xff, 0xff);

        // The dark theme: near-black all but vanishes on it; the palette's own blue does not.
        let dark = contrast_hints(&[near_black, palette_blue], &Palette::DARK);
        assert_eq!(dark, ["#1d1f26 is hard to see on the dark theme"]);

        // The light theme: white all but vanishes on it; near-black is fine.
        let light = contrast_hints(&[white, near_black], &Palette::LIGHT);
        assert_eq!(light, ["#ffffff is hard to see on the light theme"]);

        assert!(
            contrast_hints(&[], &Palette::DARK).is_empty(),
            "a spec that names no colour has nothing to hint about"
        );
    }

    /// The ratio itself, at the two ends it is defined by.
    #[test]
    fn contrast_runs_from_one_to_twenty_one() {
        let white = Rgb(0xff, 0xff, 0xff);
        let black = Rgb(0, 0, 0);
        assert!((contrast(white, white) - 1.0).abs() < 0.01);
        assert!((contrast(black, white) - 21.0).abs() < 0.01);
        assert!(
            (contrast(black, white) - contrast(white, black)).abs() < 0.01,
            "which colour is which doesn't matter"
        );
    }
}
