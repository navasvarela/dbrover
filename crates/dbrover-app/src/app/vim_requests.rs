//! Vim's `:w`, `:q`, `:q!`, `:wq` and `Ctrl-W` in a console's or a report's editor (W21j): what
//! ⌘S, closing the tab and the panes' keys do.

use super::DbRoverApp;
use crate::code_editor::OwnerRequest;
use crate::rollback_dialog::Closing;
use crate::unsaved_dialog::UnsavedFile;
use crate::workspace;

impl DbRoverApp {
    /// What the editor of `file`'s tab asked for.
    pub(super) fn editor_request(
        &mut self,
        file: UnsavedFile,
        request: OwnerRequest,
        ctx: &egui::Context,
    ) {
        match request {
            OwnerRequest::Save => {
                self.save_editor_file(&file);
            }
            OwnerRequest::Close { discard: false } => self.request_close(closing(file), ctx),
            OwnerRequest::Close { discard: true } => self.close_connections(closing(file), ctx),
            OwnerRequest::SaveAndClose => self.save_and_close(file),
            OwnerRequest::FocusPane(pane) => {
                workspace::focus_pane_toward(&mut self.dock, pane);
            }
        }
    }

    /// Writes the tab's file, as ⌘S does; returns whether a write went out. A console without
    /// a file asks where first, and nothing goes out if that is cancelled.
    fn save_editor_file(&mut self, file: &UnsavedFile) -> bool {
        match file {
            UnsavedFile::Console(key) => self.save_console(key),
            UnsavedFile::Report(name) => {
                let save = self.reports.save(name);
                let sent = save.is_some();
                self.send_if(save);
                sent
            }
        }
    }

    /// `:wq`: the tab closes once its file is written, and stays open with the error showing if
    /// the write fails, as when the unsaved-changes dialog's Save closes it.
    fn save_and_close(&mut self, file: UnsavedFile) {
        if !self.save_editor_file(&file) {
            return;
        }
        if self.closing_after_saves.is_none() && self.unsaved_confirmation.is_none() {
            self.closing_after_saves = Some((closing(file.clone()), vec![file]));
        }
    }
}

fn closing(file: UnsavedFile) -> Closing {
    match file {
        UnsavedFile::Console(key) => Closing::Console(key),
        UnsavedFile::Report(name) => Closing::Report(name),
    }
}
