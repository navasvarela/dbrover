//! Draws a console: toolbar, editor and results, and turns clicks and shortcuts into
//! [`ConsoleAction`]s for the app.

use std::time::{Duration, Instant};

use egui::{Id, ScrollArea, Ui, vec2};

use super::{
    Candidate, CellAt, ClipboardCopy, Disk, FormatScope, LintOptions, QueryConsole,
    RecentCompletions, RowsToOpen, RunDestination, RunScope, RunState, SubmittedRun, TreeCatalog,
    cell_viewer, completion_popup, problems, results,
};
use crate::code_editor::highlight::Marks;
use crate::code_editor::{self, EditorView, Found, OwnerRequest, VimLanguage, find_bar};
use crate::icons::{self, Role};
use crate::keymap::{Action, Keymap};
use crate::picture::PictureFormat;
use crate::split::VerticalSplit;
use crate::theme::Palette;
use crate::widgets::{self, IconButton};
use dbrover_core::{CatalogPath, RelationName, ValueAddress};
use dbrover_core::{CostEstimate, JobProgress, SafetyLevel, TransactionStatus};
use dbrover_engine::{
    CostApproval, RunId, RunOrigin, RunOutcome, SessionState, TransactionEnd, TransactionMode,
};
use dbrover_language::ExplainDepth;
use dbrover_language::redis::KeyView;
use dbrover_sql::{Dialect, SearchSupport};
use dbrover_store::{ActionId, Snippet};

use super::CellMenuItems;

use crate::custom_actions::GridCells;

/// What the console's keys can do while its editor has focus.
const EDITOR_ACTIONS: [Action; 20] = [
    Action::Complete,
    Action::RunCurrent,
    Action::RunToFile,
    Action::RunAll,
    Action::Explain,
    Action::ExplainAnalyse,
    Action::Cancel,
    Action::ShowHistory,
    Action::SearchData,
    Action::Commit,
    Action::Rollback,
    Action::Format,
    Action::FormatAll,
    Action::ToggleComment,
    Action::NextProblem,
    Action::PreviousProblem,
    Action::Find,
    Action::Replace,
    Action::FindNext,
    Action::FindPrevious,
];

/// Height the results start at; the user can drag the line above them.
const RESULTS_HEIGHT: f32 = 280.0;
/// The value panel's width when it first opens, beside the grid; dragging its edge changes it.
const VALUE_PANEL_WIDTH: f32 = 320.0;

/// What the user asked a console to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsoleAction {
    Run(SubmittedRun),
    FetchMore(RunId),
    Cancel(RunId),
    EndTransaction(TransactionEnd),
    /// Saves the rows the grid has loaded, or every row; the app asks where.
    /// Opens the export dialog for the selected statement's rows.
    OpenExportDialog,
    /// Puts the selected cells on the clipboard; the app has the export options.
    Copy(ClipboardCopy),
    /// Opens the export dialog for the statement at the cursor, to run it into a file.
    RunToFile,
    /// Opens the data source's query history, to insert a past statement here.
    ShowHistory,
    /// Opens the data source's Search data tab (W16).
    SearchData,
    /// Loads these catalog levels into the explorer's cache, for completion.
    LoadCatalog(Vec<CatalogPath>),
    /// Asks which columns and key a result's table has, to decide whether rows can be edited.
    DescribeTable(RelationName),
    /// Writes the grid's pending edits.
    SubmitEdits,
    /// Formats SQL in the editor, with the formatting settings the app holds.
    Format(FormatScope),
    /// Asks the database whether it would accept these statements, without running them.
    Validate(Vec<String>),
    /// A completion was accepted; it ranks higher next time, in every console.
    CompletionAccepted(Candidate),
    /// Connects again after the connection was lost, as a new session.
    Reconnect,
    /// Opens rows a foreign key leads to, in a new console on the same data source.
    OpenRows(RowsToOpen),
    /// Runs a custom action from `actions.toml` on the grid's selected cells.
    RunAction(ActionId, GridCells),
    /// Writes the shown chart as a picture; the app asks where.
    ExportChart(PictureFormat),
    /// Writes the shown chart's kind, X and Y into the block above its statement.
    SaveChartToQuery,
    /// Writes a statement summarising `column` below the one that produced the result (CH5f).
    Summarise {
        summary: dbrover_sql::Summary,
        column: String,
    },
    /// Changes the shown Redis key from its key bar with `command`, then reads it again with
    /// `then`'s command: the same key, or the key it was renamed to.
    KeyCommand {
        command: String,
        then: KeyView,
    },
    /// Reads the value panel's value again by its row's key; the app gives the read its id and
    /// its limit (W19c).
    ReadValue(ValueAddress),
    /// Stops reading the value panel's value.
    CancelReadValue(RunId),
    /// Writes the value panel's bytes to a file; the app asks where.
    SaveValue {
        file_name: String,
        bytes: Vec<u8>,
    },
    /// Sets the cell at this place to a file's bytes; the app asks which (W19d).
    LoadValue(CellAt),
    /// Draws the column of the cell at this place, in every loaded row, on one map (W19f).
    MapColumn(CellAt),
    /// Selects the cell at this place: its shape was clicked on the column's map.
    SelectCell(CellAt),
    /// Vim's `:w`, `:q`, `:wq` or `Ctrl-W` in the editor (W21j).
    Editor(OwnerRequest),
}

impl From<cell_viewer::PanelAction> for ConsoleAction {
    fn from(action: cell_viewer::PanelAction) -> Self {
        match action {
            cell_viewer::PanelAction::Read(address) => Self::ReadValue(address),
            cell_viewer::PanelAction::CancelRead(read) => Self::CancelReadValue(read),
            cell_viewer::PanelAction::Save { file_name, bytes } => {
                Self::SaveValue { file_name, bytes }
            }
            cell_viewer::PanelAction::Load(at) => Self::LoadValue(at),
            cell_viewer::PanelAction::MapColumn(at) => Self::MapColumn(at),
            cell_viewer::PanelAction::Select(at) => Self::SelectCell(at),
        }
    }
}

/// What a console draws with besides its own state.
pub struct ConsoleContext<'a> {
    pub keymap: &'a Keymap,
    /// The data source's cached catalog, for completion. `None` if the data source is gone.
    pub catalog: Option<TreeCatalog<'a>>,
    /// Which problems to look for while typing.
    pub lint: &'a LintOptions,
    /// Completions accepted lately, which rank first.
    pub recent: &'a RecentCompletions,
    /// What the grid's cell menu offers from the user's files.
    pub cell_menu: CellMenuItems<'a>,
    /// The snippets completion offers, for this console's driver.
    pub snippets: &'a [&'a Snippet],
    /// The tile server the value panel's map draws over, if the user chose one (W19g).
    pub basemap: Option<&'a crate::map_tiles::Basemap>,
    /// Vim mode and the line numbers, from Settings › Editor (W21i).
    pub editor: dbrover_store::EditorSettings,
}

pub fn show(
    ui: &mut Ui,
    console: &mut QueryConsole,
    context: &ConsoleContext<'_>,
    actions: &mut Vec<ConsoleAction>,
) {
    let keymap = context.keymap;
    let editor_id = Id::new(("console_editor", console.id.0));
    shortcuts(ui, console, keymap, editor_id, actions);
    toolbar(ui, console, keymap, actions);
    file_bar(ui, console);
    if console.dialect().is_some_and(Dialect::has_transactions) {
        transaction_bar(ui, console, keymap, actions);
    }
    let find = find_bar::show(ui, &mut console.editor, keymap, editor_id);
    if find.edited {
        console.edited(Instant::now());
    }
    code_editor::command_line(ui, &console.editor);
    let found = find.found;
    ui.separator();
    let split = split(console);
    let (editor_height, results_height) = split.heights(ui);
    let width = ui.available_width();
    ui.allocate_ui(vec2(width, editor_height), |ui| {
        editor(ui, console, editor_id, &found, context, actions);
    });
    split.splitter(ui);
    ui.allocate_ui(vec2(width, results_height), |ui| {
        if console.value_panel.is_open() {
            let id = Id::new(("value_panel", console.id.0));
            egui::Panel::right(id)
                .resizable(true)
                .default_size(VALUE_PANEL_WIDTH)
                .show(ui, |ui| {
                    let context = cell_viewer::PanelContext {
                        console: console.id.0,
                        dialect: console.dialect(),
                        basemap: context.basemap,
                    };
                    let action = cell_viewer::show(ui, &mut console.value_panel, context);
                    actions.extend(action.map(ConsoleAction::from));
                });
        }
        results::show(ui, console, keymap, context.cell_menu, actions);
    });
    actions.extend(
        console
            .take_accepted_completion()
            .map(ConsoleAction::CompletionAccepted),
    );
}

/// The editor over the results, the results' height kept per console.
fn split(console: &QueryConsole) -> VerticalSplit {
    VerticalSplit {
        id: Id::new(("console_results_height", console.id.0)),
        bottom_height: RESULTS_HEIGHT,
    }
}

/// Shortcuts act only while this console's editor has focus, and are consumed before the
/// editor sees them, so ⌘↵ runs instead of inserting a newline.
fn shortcuts(
    ui: &mut Ui,
    console: &mut QueryConsole,
    keymap: &Keymap,
    editor_id: Id,
    actions: &mut Vec<ConsoleAction>,
) {
    if !ui.memory(|memory| memory.has_focus(editor_id)) {
        return;
    }
    completion_popup::handle_keys(ui, console);
    snippet_keys(ui, console);
    for action in ui.input_mut(|input| keymap.consume(input, &EDITOR_ACTIONS)) {
        match action {
            Action::Complete => console.open_completion(true),
            Action::ToggleComment => console.toggle_comment(Instant::now()),
            Action::NextProblem => console.jump_to_problem(true),
            Action::PreviousProblem => console.jump_to_problem(false),
            Action::Find => console.editor.open_find(false),
            Action::Replace => console.editor.open_find(true),
            Action::FindNext => console.editor.find_next(true),
            Action::FindPrevious => console.editor.find_next(false),
            action => perform(console, action, actions),
        }
    }
}

/// Tab and ⇧Tab move through the fields of the snippet just inserted, and Esc leaves them.
/// The completion list, when it has something to pick, takes Tab first.
fn snippet_keys(ui: &mut Ui, console: &mut QueryConsole) {
    if !console.in_snippet() {
        return;
    }
    let pressed = |modifiers, key| ui.input_mut(|input| input.consume_key(modifiers, key));
    if pressed(egui::Modifiers::SHIFT, egui::Key::Tab) {
        console.next_snippet_field(false);
    } else if pressed(egui::Modifiers::NONE, egui::Key::Tab) {
        console.next_snippet_field(true);
    } else if pressed(egui::Modifiers::NONE, egui::Key::Escape) {
        console.leave_snippet();
    }
}

/// Does what a toolbar button or a shortcut asks, if it can be done now.
fn perform(console: &QueryConsole, action: Action, actions: &mut Vec<ConsoleAction>) {
    if !is_enabled(console, action) {
        return;
    }
    let scope = match action {
        Action::RunCurrent => RunScope::Current,
        Action::RunAll => RunScope::All,
        Action::Explain => RunScope::Explain(ExplainDepth::Estimated),
        Action::ExplainAnalyse => RunScope::Explain(ExplainDepth::Analysed),
        Action::Cancel => {
            actions.extend(console.cancellable_run().map(ConsoleAction::Cancel));
            return;
        }
        Action::ShowHistory => {
            actions.push(ConsoleAction::ShowHistory);
            return;
        }
        Action::SearchData => {
            actions.push(ConsoleAction::SearchData);
            return;
        }
        Action::Commit => {
            actions.push(ConsoleAction::EndTransaction(TransactionEnd::Commit));
            return;
        }
        Action::Rollback => {
            actions.push(ConsoleAction::EndTransaction(TransactionEnd::Rollback));
            return;
        }
        Action::Format => {
            actions.push(ConsoleAction::Format(FormatScope::Current));
            return;
        }
        Action::FormatAll => {
            actions.push(ConsoleAction::Format(FormatScope::All));
            return;
        }
        Action::RunToFile => {
            actions.push(ConsoleAction::RunToFile);
            return;
        }
        // The grid and the editor handle these themselves, and the app the files.
        Action::ViewCell
        | Action::EditCell
        | Action::CopyWithHeaders
        | Action::CopyAs(_)
        | Action::Complete
        | Action::ToggleComment
        | Action::NextProblem
        | Action::PreviousProblem
        | Action::OpenFile
        | Action::Settings
        | Action::QuickOpen
        | Action::ToggleVim
        | Action::Commands
        | Action::Save
        | Action::SaveAs
        | Action::Find
        | Action::Replace
        | Action::FindNext
        | Action::FindPrevious
        | Action::SplitRight
        | Action::SplitDown
        | Action::MoveToNextPane
        | Action::FocusPane(_) => return,
    };
    let statements = console.statements_to_run(scope);
    let purpose = scope.purpose();
    if !statements.is_empty() {
        actions.push(ConsoleAction::Run(SubmittedRun {
            statements,
            purpose,
            parameters: dbrover_sql::ParameterValues::default(),
            origin: RunOrigin::Console,
            destination: RunDestination::Grid,
            cost: CostApproval::Ask,
        }));
    }
}

/// Actions with no meaning outside SQL: hidden and disabled in a console whose language has no
/// SQL dialect.
fn needs_sql(action: Action) -> bool {
    matches!(action, Action::Format | Action::FormatAll)
}

/// Whether the console's language has `action` at all: SQL's formatting, and a plan to explain
/// in SQL and MongoDB. Hidden and disabled where it doesn't.
fn offered(console: &QueryConsole, action: Action) -> bool {
    match action {
        Action::Explain => console
            .language()
            .can_explain(ExplainDepth::Estimated, console.server()),
        Action::ExplainAnalyse => console
            .language()
            .can_explain(ExplainDepth::Analysed, console.server()),
        Action::SearchData => console.dialect().is_some_and(|dialect| {
            let service = console.server().and_then(|server| server.service);
            dialect.data_search(service) == SearchSupport::Searchable
        }),
        action => !needs_sql(action) || console.dialect().is_some(),
    }
}

fn is_enabled(console: &QueryConsole, action: Action) -> bool {
    if !offered(console, action) {
        return false;
    }
    match action {
        Action::RunCurrent
        | Action::RunAll
        | Action::Explain
        | Action::ExplainAnalyse
        | Action::RunToFile => !console.is_running(),
        Action::Cancel => console.cancellable_run().is_some(),
        Action::Commit | Action::Rollback => console.has_open_transaction(),
        Action::ShowHistory
        | Action::SearchData
        | Action::ViewCell
        | Action::EditCell
        | Action::CopyWithHeaders
        | Action::CopyAs(_)
        | Action::Complete
        | Action::Format
        | Action::FormatAll
        | Action::ToggleComment
        | Action::NextProblem
        | Action::PreviousProblem
        | Action::OpenFile
        | Action::Settings
        | Action::QuickOpen
        | Action::ToggleVim
        | Action::Commands
        | Action::Save
        | Action::SaveAs
        | Action::Find
        | Action::Replace
        | Action::FindNext
        | Action::FindPrevious
        | Action::SplitRight
        | Action::SplitDown
        | Action::MoveToNextPane
        | Action::FocusPane(_) => true,
    }
}

/// A toolbar button for `action`, described with its shortcut, if it has one.
fn action_button(
    ui: &mut Ui,
    console: &QueryConsole,
    keymap: &Keymap,
    (label, action): (&str, Action),
    actions: &mut Vec<ConsoleAction>,
) {
    let hint = match keymap.hint(ui.ctx(), action) {
        Some(shortcut) => format!("{} ({shortcut})", action.description()),
        None => action.description().to_owned(),
    };
    let enabled = is_enabled(console, action);
    let response = match toolbar_icon(action) {
        Some((glyph, role)) => IconButton::new(glyph, label)
            .color(role.color(&Palette::for_visuals(ui.visuals())))
            .enabled(enabled)
            .tooltip(hint)
            .show(ui),
        None => ui
            .add_enabled(enabled, egui::Button::new(label))
            .on_hover_text(hint),
    };
    if response.clicked() {
        perform(console, action, actions);
    }
}

/// The icon a toolbar action is shown with. Commit and Rollback stay words: they end a
/// transaction, and an icon alone would be too easy to misread.
fn toolbar_icon(action: Action) -> Option<(&'static str, Role)> {
    match action {
        Action::RunCurrent => Some((icons::PLAY, Role::Success)),
        Action::RunAll => Some((icons::FAST_FORWARD, Role::Success)),
        Action::Explain => Some((icons::TREE_VIEW, Role::Secondary)),
        Action::Cancel => Some((icons::STOP, Role::Error)),
        Action::ShowHistory => Some((icons::CLOCK_COUNTER_CLOCKWISE, Role::Weak)),
        Action::Format => Some((icons::TEXT_INDENT, Role::Primary)),
        Action::SearchData
        | Action::Commit
        | Action::Rollback
        | Action::ExplainAnalyse
        | Action::RunToFile
        | Action::FormatAll
        | Action::ToggleComment
        | Action::NextProblem
        | Action::PreviousProblem
        | Action::ViewCell
        | Action::EditCell
        | Action::CopyWithHeaders
        | Action::CopyAs(_)
        | Action::Complete
        | Action::OpenFile
        | Action::Settings
        | Action::QuickOpen
        | Action::ToggleVim
        | Action::Commands
        | Action::Save
        | Action::SaveAs
        | Action::Find
        | Action::Replace
        | Action::FindNext
        | Action::FindPrevious
        | Action::SplitRight
        | Action::SplitDown
        | Action::MoveToNextPane
        | Action::FocusPane(_) => None,
    }
}

fn toolbar(
    ui: &mut Ui,
    console: &mut QueryConsole,
    keymap: &Keymap,
    actions: &mut Vec<ConsoleAction>,
) {
    let palette = &Palette::for_visuals(ui.visuals());
    widgets::toolbar(ui, |ui| {
        for button in [
            ("Run", Action::RunCurrent),
            ("Run all", Action::RunAll),
            ("Explain", Action::Explain),
            ("Cancel", Action::Cancel),
            ("History", Action::ShowHistory),
            ("Format", Action::Format),
        ] {
            if !offered(console, button.1) {
                continue;
            }
            action_button(ui, console, keymap, button, actions);
        }
        ui.add_space(6.0);
        ui.separator();
        ui.add_space(6.0);
        safety_badge(ui, console, palette);
        lost_connection(ui, console, palette, actions);
        run_status(ui, console, palette);
        problem_count(ui, console, keymap, palette);
        scan_estimate(ui, console);
        if let Some(error) = console.save_error() {
            ui.colored_label(palette.error, "Not saved")
                .on_hover_text(error);
        }
        if let Some(error) = &console.format_error {
            ui.colored_label(palette.error, "Not formatted")
                .on_hover_text(error);
        }
        ui.add_space(6.0);
        code_editor::mode_line(ui, &console.editor);
    });
}

/// What another program did to the console's `.sql` file, while that matters: changed under
/// unsaved edits (which to keep?), or deleted (Save writes it again).
fn file_bar(ui: &mut Ui, console: &mut QueryConsole) {
    let Some(disk) = console.disk() else {
        return;
    };
    let palette = &Palette::for_visuals(ui.visuals());
    let name = console.title().to_owned();
    match disk {
        Disk::Changed(_) => {
            ui.horizontal(|ui| {
                let text = format!("{name} changed on disk, and you have unsaved changes");
                ui.label(widgets::icon_text(
                    ui,
                    icons::WARNING,
                    palette.warning,
                    &text,
                ));
                if ui
                    .button("Reload")
                    .on_hover_text("Show what the file holds now, dropping your changes")
                    .clicked()
                {
                    console.reload_file();
                }
                if ui
                    .button("Keep mine")
                    .on_hover_text("Keep your text; saving it replaces the file")
                    .clicked()
                {
                    console.keep_mine();
                }
            });
        }
        Disk::Deleted => {
            let text = format!("{name} was deleted from disk; Save writes it again");
            ui.label(widgets::icon_text(
                ui,
                icons::WARNING,
                palette.warning,
                &text,
            ));
        }
        Disk::Unchanged => {}
    }
}

/// While the connection is lost: that it is, what went with it, and Reconnect. The console
/// never reconnects by itself, so nothing runs in a new session unawares.
fn lost_connection(
    ui: &mut Ui,
    console: &QueryConsole,
    palette: &Palette,
    actions: &mut Vec<ConsoleAction>,
) {
    let SessionState::Lost(reason) = &console.session else {
        return;
    };
    let job = widgets::icon_text(
        ui,
        icons::PLUGS,
        palette.warning,
        "Disconnected: its transaction, temporary tables and session settings are gone",
    );
    ui.label(job).on_hover_text(reason);
    let reconnect = widgets::icon_text(ui, icons::ARROWS_CLOCKWISE, palette.primary, "Reconnect");
    let response = widgets::name(
        ui.button(reconnect),
        egui::WidgetType::Button,
        "Reconnect",
        true,
    )
    .on_hover_text("Connect again, as a new session");
    if response.clicked() {
        actions.push(ConsoleAction::Reconnect);
    }
    ui.add_space(6.0);
}

/// The data source's safety level, unless it is normal, with what it means on hover.
fn safety_badge(ui: &mut Ui, console: &QueryConsole, palette: &Palette) {
    let safety = console.safety();
    let (glyph, color) = match safety {
        SafetyLevel::Normal => return,
        SafetyLevel::Careful => (icons::WARNING, palette.warning),
        SafetyLevel::ReadOnly => (icons::LOCK_SIMPLE, palette.primary),
    };
    let job = widgets::icon_text(ui, glyph, color, safety.display_name());
    ui.label(job).on_hover_text(format!(
        "\u{201c}{}\u{201d} is {}. {}",
        console.data_source_name(),
        safety.display_name().to_lowercase(),
        safety.description()
    ));
    ui.add_space(6.0);
}

/// How many errors and warnings the console has; a click goes to the next one.
fn problem_count(ui: &mut Ui, console: &mut QueryConsole, keymap: &Keymap, palette: &Palette) {
    let (errors, warnings) = console.problem_counts();
    let (glyph, color) = match (errors, warnings) {
        (0, 0) => return,
        (0, _) => (icons::WARNING, palette.warning),
        _ => (icons::X_CIRCLE, palette.error),
    };
    let text = problem_summary(errors, warnings);
    let hint = match keymap.hint(ui.ctx(), Action::NextProblem) {
        Some(shortcut) => format!("{} ({shortcut})", Action::NextProblem.description()),
        None => Action::NextProblem.description().to_owned(),
    };
    let job = widgets::icon_text(ui, glyph, color, &text);
    let response = ui
        .add(egui::Button::new(job).frame(false))
        .on_hover_text(hint);
    let response = widgets::name(response, egui::WidgetType::Button, &text, true);
    if response.clicked() {
        console.jump_to_problem(true);
    }
}

/// What the statement at the cursor will scan, where its engine says before running it
/// (BigQuery's dry run, C4): `Will scan 1.4 GB`.
fn scan_estimate(ui: &mut Ui, console: &QueryConsole) {
    let Some(CostEstimate::Bytes(scan)) = console.scan_estimate() else {
        return;
    };
    ui.weak(format!("Will scan {scan}")).on_hover_text(
        "What the statement at the cursor scans if it runs, from the database's dry run. \
         It is billed whatever the statement returns, LIMIT or not.",
    );
}

/// `1 error, 2 warnings`, leaving out a count of zero.
fn problem_summary(errors: usize, warnings: usize) -> String {
    let count = |n: usize, one: &str, many: &str| match n {
        0 => None,
        1 => Some(format!("1 {one}")),
        n => Some(format!("{n} {many}")),
    };
    [
        count(errors, "error", "errors"),
        count(warnings, "warning", "warnings"),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ")
}

/// The transaction mode, Commit and Rollback, and whether a transaction is pending. The
/// buttons show in manual mode, or whenever a transaction is open (one the user began with
/// their own `BEGIN`, say).
fn transaction_bar(
    ui: &mut Ui,
    console: &mut QueryConsole,
    keymap: &Keymap,
    actions: &mut Vec<ConsoleAction>,
) {
    ui.horizontal(|ui| {
        let open = console.has_open_transaction();
        ui.add_enabled_ui(!open, |ui| {
            egui::ComboBox::from_id_salt(("transaction_mode", console.id.0))
                .selected_text(mode_label(console.transactions))
                .show_ui(ui, |ui| {
                    for mode in [TransactionMode::Auto, TransactionMode::Manual] {
                        ui.selectable_value(&mut console.transactions, mode, mode_label(mode));
                    }
                })
        })
        .response
        .on_disabled_hover_text("Commit or roll back the open transaction first");
        if console.transactions == TransactionMode::Manual || open {
            for button in [("Commit", Action::Commit), ("Rollback", Action::Rollback)] {
                action_button(ui, console, keymap, button, actions);
            }
        }
        transaction_status(ui, console);
    });
}

fn mode_label(mode: TransactionMode) -> &'static str {
    match mode {
        TransactionMode::Auto => "Auto-commit",
        TransactionMode::Manual => "Manual commit",
    }
}

fn transaction_status(ui: &mut Ui, console: &QueryConsole) {
    let palette = &Palette::for_visuals(ui.visuals());
    match (console.transaction, &console.transaction_ended) {
        (TransactionStatus::InTransaction, _) => {
            ui.colored_label(palette.warning, "● Transaction open")
                .on_hover_text("Changes stay pending until you commit or roll back");
        }
        (TransactionStatus::Failed, _) => {
            ui.colored_label(palette.error, "● Transaction failed")
                .on_hover_text(
                    "A statement failed, so the database only accepts Rollback now \
                     (Commit rolls back too)",
                );
        }
        (TransactionStatus::Idle, Some(Ok(TransactionEnd::Commit))) => {
            ui.colored_label(palette.success, "Committed");
        }
        (TransactionStatus::Idle, Some(Ok(TransactionEnd::Rollback))) => {
            ui.weak("Rolled back");
        }
        (TransactionStatus::Idle, Some(Err(_)) | None) => {}
    }
    // A failed commit can leave the transaction open (SQLite's "database is locked", say),
    // so the error shows whatever the status.
    if let Some(Err(error)) = &console.transaction_ended {
        ui.colored_label(palette.error, error);
    }
}

fn run_status(ui: &mut Ui, console: &QueryConsole, palette: &Palette) {
    match (&console.session, console.run.as_ref().map(|run| run.state)) {
        (SessionState::Connecting, _) => {
            ui.spinner();
            ui.weak("Connecting…");
        }
        (_, Some(RunState::Running)) => {
            ui.spinner();
            ui.weak(running_text(console.run_progress()));
        }
        (_, Some(RunState::Finished { outcome, elapsed })) => {
            let millis = elapsed.as_millis();
            let (glyph, color, text) = match outcome {
                RunOutcome::Completed => (
                    icons::CHECK_CIRCLE,
                    palette.success,
                    format!("Done in {millis} ms"),
                ),
                RunOutcome::Failed => (icons::X_CIRCLE, palette.error, "Failed".to_owned()),
                RunOutcome::Cancelled => (icons::PROHIBIT, palette.warning, "Cancelled".to_owned()),
            };
            widgets::status(ui, glyph, color, &text);
        }
        (SessionState::Connected(server), None) => {
            ui.weak(format!("Connected to {server}"));
        }
        (_, None) => {}
    }
}

/// "Running…", with what the statement has done so far when its engine says (C0f):
/// `Running… 12 s · 1234 rows · 2.1 GB read`.
fn running_text(progress: Option<(JobProgress, Duration)>) -> String {
    let Some((progress, elapsed)) = progress else {
        return "Running…".to_owned();
    };
    let done = progress.to_string();
    let seconds = elapsed.as_secs();
    match done.is_empty() {
        true => format!("Running… {seconds} s"),
        false => format!("Running… {seconds} s · {done}"),
    }
}

fn editor(
    ui: &mut Ui,
    console: &mut QueryConsole,
    editor_id: Id,
    found: &Found,
    context: &ConsoleContext<'_>,
    actions: &mut Vec<ConsoleAction>,
) {
    let catalog = context.catalog.as_ref();
    let checked = console.check_problems(catalog, context.lint, Instant::now());
    if let Some(wait) = checked.repaint_after {
        crate::repaint::request_repaint_after_pause(ui.ctx(), wait);
    }
    if !checked.ask_database.is_empty() {
        actions.push(ConsoleAction::Validate(checked.ask_database));
    }
    let marks = Marks {
        error: console.error_marker.clone(),
        current_statement: console.current_statement(),
        code_blocks: Vec::new(),
        current_match: found.current.map(|index| found.matches[index].clone()),
        matches: found.matches.clone(),
    };
    let language = console.language();
    console.refresh_chart_problems();
    ScrollArea::vertical()
        .id_salt(("console_editor_scroll", console.id.0))
        .auto_shrink(false)
        .show(ui, |ui| {
            let view = EditorView {
                id: editor_id,
                hint_text: "SELECT …",
                highlighter: &language,
                marks: &marks,
                problems: &problems::ShownProblem::all(
                    console.problems.shown(),
                    console.chart_problems.shown(),
                ),
                settings: context.editor,
                language: VimLanguage {
                    statements: &|text| language.split(text),
                    line_comment: Some(language.line_comment()),
                },
            };
            let output = code_editor::edit(ui, &mut console.editor, &view);
            if output.response.changed() {
                console.edited(Instant::now());
            }
            console.follow_snippet(output.response.changed(), output.response.clicked());
            completion_popup::follow_editor(ui, console, &output);
            let missing = console.refresh_completion(catalog, context.recent, context.snippets);
            if !missing.is_empty() {
                actions.push(ConsoleAction::LoadCatalog(missing));
            }
            completion_popup::show(ui, console, &output);
        });
    actions.extend(
        console
            .editor
            .take_owner_requests()
            .into_iter()
            .map(ConsoleAction::Editor),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disables_what_only_sql_has_in_a_console_of_another_language() {
        let console_in = |language| {
            let key = dbrover_store::ConsoleKey {
                data_source: dbrover_core::DataSourceId::generate(),
                name: dbrover_store::ConsoleName::numbered(1),
            };
            QueryConsole::new(
                dbrover_engine::ConsoleId(1),
                key,
                "test".to_owned(),
                language,
                String::new(),
            )
        };
        let sql = console_in(dbrover_language::QueryLanguage::Sql(Dialect::Postgres));
        let test = console_in(dbrover_language::QueryLanguage::Test);
        for action in [Action::Explain, Action::Format, Action::FormatAll] {
            assert!(is_enabled(&sql, action), "{action:?}");
            assert!(!is_enabled(&test, action), "{action:?}");
        }
        assert!(is_enabled(&test, Action::RunCurrent));
    }

    #[test]
    fn the_running_line_shows_what_the_engine_reports() {
        assert_eq!(running_text(None), "Running…");
        let seconds = Duration::from_millis(12_400);
        assert_eq!(
            running_text(Some((JobProgress::default(), seconds))),
            "Running… 12 s"
        );
        let progress = JobProgress {
            rows_read: Some(1234),
            bytes_read: Some(dbrover_core::ByteCount(2_100_000_000)),
        };
        assert_eq!(
            running_text(Some((progress, seconds))),
            "Running… 12 s · 1234 rows · 2.1 GB read"
        );
    }
}
