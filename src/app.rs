use std::ops::Range;
use std::path::PathBuf;

use eframe::egui;
use egui::text::{CCursor, CCursorRange};
use egui::{
    Key, KeyboardShortcut, Modifiers, ThemePreference, ViewportCommand, text_edit::TextEditState,
};

use crate::document::Document;
use crate::file_io::{self, LARGE_FILE_LIMIT};
use crate::file_kind::FileKind;
use crate::settings::{Settings, ThemeMode};
use crate::ui;

pub const APP_NAME: &str = "Notepad";
/// Maximum number of search hits we keep track of.
const FIND_LIMIT: usize = 100_000;

pub fn editor_id() -> egui::Id {
    egui::Id::unique("notepad_editor")
}

/// Something the user asked for, possibly deferred while we ask about unsaved changes.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    New,
    OpenDialog,
    OpenPath(PathBuf),
    Save,
    SaveAs,
    Close,
    About,
}

impl Action {
    fn needs_unsaved_guard(&self) -> bool {
        matches!(
            self,
            Self::New | Self::OpenDialog | Self::OpenPath(_) | Self::Close
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenWarning {
    Binary,
    Large(u64),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Dialog {
    None,
    Unsaved,
    ConfirmOpen {
        path: PathBuf,
        warning: OpenWarning,
    },
    Error {
        title: String,
        message: String,
    },
    GotoLine {
        input: String,
        error: Option<String>,
        focus: bool,
    },
    About,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnsavedChoice {
    Save,
    Discard,
    Cancel,
}

#[derive(Default)]
pub struct FindState {
    pub open: bool,
    pub replace_open: bool,
    pub query: String,
    pub replacement: String,
    pub case_sensitive: bool,
    pub matches: Vec<Range<usize>>,
    pub dirty: bool,
    pub last_match: Option<usize>,
    pub focus_query: bool,
}

pub struct NotepadApp {
    pub ctx: egui::Context,
    pub doc: Document,
    pub kind: FileKind,
    pub settings: Settings,
    pub wrap: bool,
    pub zoom: f32,
    pub find: FindState,
    pub dialog: Dialog,
    pub pending_action: Option<Action>,
    pub cursor_line: usize,
    pub cursor_col: usize,
    pub selection_chars: usize,
    pub focus_editor: bool,
    pub reveal_cursor: bool,
    pub vim: crate::vim::VimState,
    pub lsp: crate::lsp::LspState,
    pub editor_rect: Option<egui::Rect>,
    pub editor_galley: Option<(std::sync::Arc<egui::Galley>, egui::Pos2)>,
    pub editor_cursor_pos: Option<egui::Pos2>,
    toast: Option<(String, f64)>,
    last_title: String,
}

impl NotepadApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        settings: Settings,
        initial_path: Option<PathBuf>,
    ) -> Self {
        // We implement editor zoom ourselves, so turn off egui's whole-UI zoom keys.
        cc.egui_ctx
            .options_mut(|options| options.zoom_with_keyboard = false);
        ui::theme::apply(&cc.egui_ctx);

        let mut app = Self {
            ctx: cc.egui_ctx.clone(),
            doc: Document::new(),
            kind: FileKind::Plain,
            wrap: settings.wrap,
            zoom: settings.zoom.clamp(0.5, 3.0),
            settings,
            find: FindState::default(),
            dialog: Dialog::None,
            pending_action: None,
            cursor_line: 1,
            cursor_col: 1,
            selection_chars: 0,
            focus_editor: true,
            reveal_cursor: false,
            vim: crate::vim::VimState::default(),
            lsp: crate::lsp::LspState::default(),
            editor_rect: None,
            editor_galley: None,
            editor_cursor_pos: None,
            toast: None,
            last_title: String::new(),
        };

        app.apply_theme();
        if let Some(path) = initial_path {
            app.request_action(Action::OpenPath(path));
        }
        app
    }

    // ------------------------------------------------------------------
    // Frame

    fn handle_dropped_files(&mut self) {
        if self.dialog != Dialog::None {
            return;
        }
        let dropped: Vec<PathBuf> = self.ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if let Some(path) = dropped.into_iter().next() {
            self.request_action(Action::OpenPath(path));
        }
    }

    fn handle_close_request(&mut self) {
        let close_requested = self.ctx.input(|i| i.viewport().close_requested());
        if close_requested && self.doc.is_dirty() {
            self.ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            if self.dialog != Dialog::Unsaved {
                self.pending_action = Some(Action::Close);
                self.dialog = Dialog::Unsaved;
            }
        }
    }

    fn handle_shortcuts(&mut self) {
        if self.dialog != Dialog::None {
            return;
        }
        let mut actions: Vec<Action> = Vec::new();
        let mut find_mode: Option<bool> = None;
        let mut find_step: Option<bool> = None;
        let mut goto = false;
        let mut zoom_step = 0.0f32;
        let mut zoom_reset = false;
        let mut toggle_vim = false;
        let mut completion = false;

        let shift_command = Modifiers {
            shift: true,
            ..Modifiers::COMMAND
        };
        let shift_only = Modifiers::SHIFT;

        self.ctx.input_mut(|input| {
            if input.consume_shortcut(&KeyboardShortcut::new(shift_command, Key::S)) {
                actions.push(Action::SaveAs);
            } else if input.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::S)) {
                actions.push(Action::Save);
            }
            if input.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::N)) {
                actions.push(Action::New);
            }
            if input.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::O)) {
                actions.push(Action::OpenDialog);
            }
            if input.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::W)) {
                actions.push(Action::Close);
            }
            if input.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::F)) {
                find_mode = Some(false);
            }
            if input.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::H)) {
                find_mode = Some(true);
            }
            if input.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::G)) {
                goto = true;
            }
            if input.consume_shortcut(&KeyboardShortcut::new(shift_only, Key::F3)) {
                find_step = Some(false);
            } else if input.consume_shortcut(&KeyboardShortcut::new(Modifiers::NONE, Key::F3)) {
                find_step = Some(true);
            }

            let ctrl = Modifiers::COMMAND;
            if input.consume_shortcut(&KeyboardShortcut::new(ctrl, Key::Plus))
                || input.consume_shortcut(&KeyboardShortcut::new(ctrl, Key::Equals))
            {
                zoom_step += 1.0;
            }
            if input.consume_shortcut(&KeyboardShortcut::new(ctrl, Key::Minus)) {
                zoom_step -= 1.0;
            }
            if input.consume_shortcut(&KeyboardShortcut::new(ctrl, Key::Num0)) {
                zoom_reset = true;
            }
            if input.consume_shortcut(&KeyboardShortcut::new(Modifiers::ALT, Key::V)) {
                toggle_vim = true;
            }
            if input.consume_shortcut(&KeyboardShortcut::new(ctrl, Key::Space)) {
                completion = true;
            }
        });

        for action in actions {
            self.request_action(action);
        }
        if let Some(replace) = find_mode {
            self.open_find(replace);
        }
        if let Some(forward) = find_step {
            self.find_next(forward);
        }
        if goto {
            self.dialog = Dialog::GotoLine {
                input: String::new(),
                error: None,
                focus: true,
            };
        }
        if zoom_step != 0.0 {
            let factor = 1.1f32.powf(zoom_step);
            self.set_zoom(self.zoom * factor);
        }
        if zoom_reset {
            self.set_zoom(1.0);
        }
        if toggle_vim {
            crate::vim::VimState::toggle(self);
        }
        if completion {
            self.request_completion();
        }
    }

    fn handle_zoom_gesture(&mut self) {
        let delta = self.ctx.input(|i| i.zoom_delta());
        if (delta - 1.0).abs() > 0.001 {
            self.set_zoom(self.zoom * delta);
        }
    }

    fn update_title(&mut self) {
        let title = format!("{} - {APP_NAME}", self.doc.title());
        if title != self.last_title {
            self.ctx
                .send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
    }

    // ------------------------------------------------------------------
    // Actions

    pub fn request_action(&mut self, action: Action) {
        if action == Action::About {
            self.dialog = Dialog::About;
            return;
        }
        if self.doc.is_dirty() && action.needs_unsaved_guard() {
            self.pending_action = Some(action);
            self.dialog = Dialog::Unsaved;
            return;
        }
        self.perform_action(action);
    }

    fn perform_action(&mut self, action: Action) {
        match action {
            Action::New => self.new_document(),
            Action::OpenDialog => self.pick_open_file(),
            Action::OpenPath(path) => self.begin_open(path),
            Action::Save => {
                self.save(false);
            }
            Action::SaveAs => {
                self.save(true);
            }
            Action::Close => {
                self.ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            Action::About => {
                self.dialog = Dialog::About;
            }
        }
    }

    fn new_document(&mut self) {
        self.doc = Document::new();
        self.kind = FileKind::Plain;
        self.wrap = self.settings.wrap;
        self.find = FindState::default();
        self.cursor_line = 1;
        self.cursor_col = 1;
        self.selection_chars = 0;
        self.vim.reset_for_new_document();
        self.lsp.dismiss_completion();
        self.lsp.hover = None;
        self.reset_editor_state();
        self.toast("New document".to_owned());
    }

    fn pick_open_file(&mut self) {
        let mut dialog = rfd::FileDialog::new();
        if let Some(dir) = &self.settings.last_dir {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.pick_file() {
            self.begin_open(path);
        }
    }

    fn pick_save_path(&self) -> Option<PathBuf> {
        let suggested = self
            .doc
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("Untitled.{}", self.kind.default_extension()));

        let mut dialog = rfd::FileDialog::new().set_file_name(suggested);
        let dir = self
            .doc
            .path
            .as_ref()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
            .or_else(|| self.settings.last_dir.clone());
        if let Some(dir) = dir {
            dialog = dialog.set_directory(dir);
        }

        let path = dialog.save_file()?;
        Some(file_io::with_default_extension(
            path,
            self.kind.default_extension(),
        ))
    }

    /// Saves the current document. Returns false if the user cancelled or the save failed.
    pub fn save(&mut self, save_as: bool) -> bool {
        let path = if !save_as {
            match &self.doc.path {
                Some(path) => path.clone(),
                None => match self.pick_save_path() {
                    Some(path) => path,
                    None => return false,
                },
            }
        } else {
            match self.pick_save_path() {
                Some(path) => path,
                None => return false,
            }
        };

        match file_io::save(&path, &self.doc.text, self.doc.encoding, self.doc.eol) {
            Ok(outcome) => {
                self.doc.path = Some(path.clone());
                self.doc.mark_saved();
                self.kind = FileKind::from_path(Some(&path));
                self.settings.last_dir = path.parent().map(|p| p.to_path_buf());
                self.settings.add_recent(path.clone());
                self.persist_settings();

                if outcome.lossy {
                    self.toast(format!(
                        "Saved, but some characters were replaced in {}",
                        self.doc.encoding.label()
                    ));
                } else {
                    self.toast(format!(
                        "Saved {}",
                        path.file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| path.display().to_string())
                    ));
                }
                true
            }
            Err(error) => {
                self.show_error("Save failed", error);
                false
            }
        }
    }

    fn begin_open(&mut self, path: PathBuf) {
        let metadata = match std::fs::metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) => {
                self.show_error(
                    "Could not open file",
                    format!("{}: {error}", path.display()),
                );
                return;
            }
        };

        if metadata.is_dir() {
            self.show_error(
                "Could not open file",
                format!("{} is a folder.", path.display()),
            );
            return;
        }

        if metadata.len() > LARGE_FILE_LIMIT {
            self.dialog = Dialog::ConfirmOpen {
                path,
                warning: OpenWarning::Large(metadata.len()),
            };
            return;
        }

        match file_io::is_probably_binary(&path) {
            Ok(true) => {
                self.dialog = Dialog::ConfirmOpen {
                    path,
                    warning: OpenWarning::Binary,
                };
            }
            Ok(false) => self.load_path(path),
            Err(error) => self.show_error("Could not open file", error),
        }
    }

    pub fn load_path(&mut self, path: PathBuf) {
        match file_io::load(&path) {
            Ok(loaded) => {
                self.kind = FileKind::from_path(Some(&path));
                self.doc
                    .set_loaded(path.clone(), loaded.text, loaded.encoding, loaded.eol);
                self.settings.last_dir = path.parent().map(|p| p.to_path_buf());
                self.settings.add_recent(path.clone());
                self.persist_settings();

                self.find = FindState::default();
                self.cursor_line = 1;
                self.cursor_col = 1;
                self.selection_chars = 0;
                self.vim.reset_for_new_document();
                self.lsp.dismiss_completion();
                self.lsp.hover = None;
                self.dialog = Dialog::None;
                self.reset_editor_state();
                self.toast(format!(
                    "Opened {} ({})",
                    self.doc.file_name(),
                    self.doc.encoding.label()
                ));
            }
            Err(error) => self.show_error("Could not open file", error),
        }
    }

    pub fn show_error(&mut self, title: impl Into<String>, message: impl Into<String>) {
        self.dialog = Dialog::Error {
            title: title.into(),
            message: message.into(),
        };
    }

    pub fn resolve_unsaved(&mut self, choice: UnsavedChoice) -> bool {
        match choice {
            UnsavedChoice::Cancel => {
                self.pending_action = None;
                true
            }
            UnsavedChoice::Discard => {
                self.doc.discard_changes();
                self.run_pending_action();
                true
            }
            UnsavedChoice::Save => {
                if self.save(false) {
                    self.run_pending_action();
                    true
                } else {
                    // If saving failed we have already replaced this dialog with an error.
                    matches!(self.dialog, Dialog::Error { .. })
                }
            }
        }
    }

    fn run_pending_action(&mut self) {
        if let Some(action) = self.pending_action.take() {
            self.perform_action(action);
        }
    }

    // ------------------------------------------------------------------
    // Editor helpers

    pub fn reset_editor_state(&mut self) {
        let id = editor_id();
        let mut state = TextEditState::load(&self.ctx, id).unwrap_or_default();
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(0usize))));
        state.clear_undoer();
        state.store(&self.ctx, id);
        self.focus_editor = true;
    }

    pub fn select_range(&mut self, start: usize, end: usize) {
        let id = editor_id();
        let mut state = TextEditState::load(&self.ctx, id).unwrap_or_default();
        state.cursor.set_char_range(Some(CCursorRange::two(
            CCursor::new(start),
            CCursor::new(end),
        )));
        state.store(&self.ctx, id);
        self.ctx.memory_mut(|memory| memory.request_focus(id));
        self.focus_editor = false;
        self.reveal_cursor = true;
        self.ctx.request_repaint();
    }

    /// Character index of the primary editor caret.
    pub fn editor_cursor(&self) -> usize {
        TextEditState::load(&self.ctx, editor_id())
            .and_then(|state| state.cursor.char_range())
            .map_or(0, |range| range.primary.index.0.min(self.doc.char_count()))
    }

    /// Move the editor caret, optionally extending a selection back to `anchor`.
    pub fn set_editor_cursor(&mut self, char_index: usize, anchor: Option<usize>, reveal: bool) {
        let id = editor_id();
        let mut state = TextEditState::load(&self.ctx, id).unwrap_or_default();
        let index = char_index.min(self.doc.char_count());
        let cursor_range = match anchor {
            Some(anchor) => CCursorRange::two(
                CCursor::new(anchor.min(self.doc.char_count())),
                CCursor::new(index),
            ),
            None => CCursorRange::one(CCursor::new(index)),
        };
        state.cursor.set_char_range(Some(cursor_range));
        state.store(&self.ctx, id);
        self.ctx.memory_mut(|memory| memory.request_focus(id));
        self.focus_editor = false;
        self.reveal_cursor = reveal;
        self.ctx.request_repaint();
    }

    /// Record the current text and caret as an undo point. Used by Vim commands
    /// so that `u` can undo them together with regular edits.
    pub fn push_undo_point(&self) {
        let id = editor_id();
        let Some(mut state) = TextEditState::load(&self.ctx, id) else {
            return;
        };
        let range = state
            .cursor
            .char_range()
            .unwrap_or_else(|| CCursorRange::one(CCursor::new(0)));
        let mut undoer = state.undoer();
        undoer.add_undo(&(range, self.doc.text.clone()));
        state.set_undoer(undoer);
        state.store(&self.ctx, id);
    }

    /// Replace a character range and place the caret at `cursor`.
    pub fn vim_replace(&mut self, range: Range<usize>, replacement: &str, cursor: usize) {
        if range.start > self.doc.char_count() || range.end > self.doc.char_count() {
            return;
        }
        self.push_undo_point();
        self.doc
            .replace_ranges(std::slice::from_ref(&range), replacement);
        self.note_edit();
        self.set_editor_cursor(cursor, None, true);
    }

    pub fn undo(&mut self) {
        let id = editor_id();
        let Some(mut state) = TextEditState::load(&self.ctx, id) else {
            return;
        };
        let range = state
            .cursor
            .char_range()
            .unwrap_or_else(|| CCursorRange::one(CCursor::new(0)));
        let current = (range, self.doc.text.clone());
        let mut undoer = state.undoer();
        let Some((cursor_range, text)) = undoer.undo(&current).cloned() else {
            self.toast("Already at the oldest change".to_owned());
            return;
        };
        self.doc.text = text;
        self.doc.text_edited();
        self.doc.reconcile_dirty();
        self.note_edit();
        state.cursor.set_char_range(Some(cursor_range));
        state.set_undoer(undoer);
        state.store(&self.ctx, id);
        self.reveal_cursor = true;
        self.ctx.request_repaint();
    }

    pub fn redo(&mut self) {
        let id = editor_id();
        let Some(mut state) = TextEditState::load(&self.ctx, id) else {
            return;
        };
        let range = state
            .cursor
            .char_range()
            .unwrap_or_else(|| CCursorRange::one(CCursor::new(0)));
        let current = (range, self.doc.text.clone());
        let mut undoer = state.undoer();
        let Some((cursor_range, text)) = undoer.redo(&current).cloned() else {
            self.toast("Already at the newest change".to_owned());
            return;
        };
        self.doc.text = text;
        self.doc.text_edited();
        self.doc.reconcile_dirty();
        self.note_edit();
        state.cursor.set_char_range(Some(cursor_range));
        state.set_undoer(undoer);
        state.store(&self.ctx, id);
        self.reveal_cursor = true;
        self.ctx.request_repaint();
    }

    pub fn vim_register_charwise(&mut self, range: Range<usize>) {
        let text = self.doc.char_slice(range);
        self.vim.set_register(text, false);
    }

    pub fn vim_register_linewise(&mut self, range: Range<usize>) {
        let mut text = self.doc.char_slice(range);
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        self.vim.set_register(text, true);
    }

    pub fn vim_register_linewise_lines(&mut self, line: usize, count: usize) {
        let last = (line + count.saturating_sub(1)).min(self.doc.line_count());
        let (Some(start), Some(end)) =
            (self.doc.line_start_char(line), self.doc.line_end_char(last))
        else {
            return;
        };
        let end = if end < self.doc.char_count() {
            end + 1
        } else {
            end
        };
        self.vim_register_linewise(start..end);
    }

    /// Copy the current Vim register to the system clipboard.
    pub fn copy_register(&self) {
        if let Some(register) = self.vim.register() {
            self.ctx.copy_text(register.text.clone());
        }
    }

    // ------------------------------------------------------------------
    // Language server

    fn sync_lsp(&mut self) {
        let now = self.ctx.input(|input| input.time);
        self.lsp
            .sync(&self.ctx, self.doc.path.as_deref(), &self.doc.text, now);
    }

    pub fn request_completion(&mut self) {
        let cursor = self.editor_cursor().min(self.doc.char_count());
        let mut start = cursor;
        let byte = self.doc.char_to_byte(cursor);
        for c in self.doc.text[..byte].chars().rev() {
            if !is_word_char(c) {
                break;
            }
            start -= 1;
        }

        let (line, character) = self.doc.char_to_position(cursor);
        if let Err(message) = self.lsp.request_completion(line, character, start) {
            self.toast(message.to_owned());
        }
    }

    /// Indices into the completion list that match the word under the caret.
    pub fn completion_matches(&self) -> Vec<usize> {
        let Some(popup) = &self.lsp.completion else {
            return Vec::new();
        };
        let cursor = self.editor_cursor().min(self.doc.char_count());
        if cursor < popup.start {
            return Vec::new();
        }
        let prefix = self.doc.char_slice(popup.start..cursor).to_lowercase();

        popup
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| item.label_lower.starts_with(&prefix))
            .map(|(index, _)| index)
            .take(200)
            .collect()
    }

    pub fn apply_completion(&mut self, index: usize) {
        let Some(popup) = self.lsp.completion.take() else {
            return;
        };
        let Some(item) = popup.items.get(index) else {
            return;
        };
        let cursor = self.editor_cursor().min(self.doc.char_count());
        let start = popup.start.min(cursor);
        let insert = item.insert.clone();
        self.push_undo_point();
        self.doc
            .replace_ranges(std::slice::from_ref(&(start..cursor)), &insert);
        self.note_edit();
        let end = start + insert.chars().count();
        self.set_editor_cursor(end, None, false);
        self.focus_editor = true;
    }

    /// Arrow keys, Enter/Tab and Escape while the completion popup is open.
    pub fn handle_completion_keys(&mut self) {
        if self.lsp.completion.is_none() {
            return;
        }
        let matches = self.completion_matches();
        if matches.is_empty() {
            self.lsp.dismiss_completion();
            return;
        }

        let mut up = 0usize;
        let mut down = 0usize;
        let mut accept = false;
        let mut dismiss = false;
        self.ctx.input_mut(|input| {
            input.events.retain(|event| {
                let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = event
                else {
                    return true;
                };
                if !modifiers.is_none() {
                    return true;
                }
                match key {
                    Key::ArrowUp => {
                        up += 1;
                        false
                    }
                    Key::ArrowDown => {
                        down += 1;
                        false
                    }
                    Key::Enter | Key::Tab => {
                        accept = true;
                        false
                    }
                    Key::Escape => {
                        dismiss = true;
                        false
                    }
                    _ => true,
                }
            });
        });

        if dismiss {
            self.lsp.dismiss_completion();
            return;
        }

        let len = matches.len();
        let selected_slot = &mut self
            .lsp
            .completion
            .as_mut()
            .expect("completion was open")
            .selected;
        *selected_slot = (*selected_slot + down + len - (up % len)) % len;

        if accept {
            let visible = *selected_slot;
            self.apply_completion(matches[visible]);
        }
    }

    fn update_lsp_hover(&mut self) {
        let now = self.ctx.input(|input| input.time);
        let Some((galley, galley_pos)) = self.editor_galley.clone() else {
            return;
        };
        let Some(rect) = self.editor_rect else {
            return;
        };
        let Some(pointer) = self.ctx.input(|input| input.pointer.hover_pos()) else {
            return;
        };
        if !rect.contains(pointer) {
            return;
        }
        if self.ctx.input(|input| input.pointer.any_down()) {
            return;
        }

        if let Some(hover) = &self.lsp.hover
            && hover.pos.distance(pointer) > 36.0
        {
            self.lsp.hover = None;
        }
        // While a popup is visible, don't ask the server again: repeated
        // requests would make the popup flicker and keep the server busy.
        if self.lsp.hover.is_some() {
            return;
        }
        if !self.lsp.hover_request_allowed(now) {
            return;
        }

        let char_count = self.doc.char_count();
        if char_count == 0 {
            return;
        }
        let cursor = galley
            .cursor_from_pos(pointer - galley_pos)
            .index
            .0
            .min(char_count - 1);
        let Some(character) = self.doc.char_at(cursor) else {
            return;
        };
        if character.is_whitespace() {
            return;
        }

        let (line, column) = self.doc.char_to_position(cursor);
        self.lsp.request_hover(line, column, pointer, now);
    }

    pub fn editor_selection(&self) -> Option<Range<usize>> {
        let state = TextEditState::load(&self.ctx, editor_id())?;
        let range = state.cursor.char_range()?;
        let sorted = range.as_sorted_char_range();
        Some(sorted.start.0.min(self.doc.char_count())..sorted.end.0.min(self.doc.char_count()))
    }

    pub fn note_cursor(&mut self, char_index: usize, selection: usize) {
        let (line, col) = self.doc.line_col(char_index);
        self.cursor_line = line;
        self.cursor_col = col;
        self.selection_chars = selection;
    }

    pub fn on_text_changed(&mut self) {
        self.doc.text_edited();
        self.note_edit();
    }

    /// Update search/LSP bookkeeping after the text has already been reindexed.
    fn note_edit(&mut self) {
        self.find.dirty = true;
        let now = self.ctx.input(|input| input.time);
        self.lsp.mark_dirty(now);
    }

    // ------------------------------------------------------------------
    // Find & replace

    pub fn open_find(&mut self, replace: bool) {
        self.find.open = true;
        self.find.replace_open = replace;
        self.find.focus_query = true;
        self.find.dirty = true;

        if let Some(selection) = self.editor_selection() {
            let text = self.doc.char_slice(selection);
            if !text.is_empty() && !text.contains('\n') && text.chars().count() <= 200 {
                self.find.query = text;
                self.find.last_match = None;
                self.find.dirty = true;
            }
        }
    }

    pub fn close_find(&mut self) {
        self.find.open = false;
        self.focus_editor = true;
    }

    pub fn refresh_find_matches(&mut self) {
        if !self.find.dirty {
            return;
        }
        self.find.matches = find_all(
            &self.doc.text,
            &self.find.query,
            self.find.case_sensitive,
            FIND_LIMIT,
        );
        self.find.dirty = false;
        if let Some(index) = self.find.last_match
            && index >= self.find.matches.len()
        {
            self.find.last_match = None;
        }
    }

    pub fn find_next(&mut self, forward: bool) {
        if self.find.query.is_empty() {
            self.open_find(false);
            return;
        }
        self.refresh_find_matches();

        let count = self.find.matches.len();
        if count == 0 {
            self.toast("No matches".to_owned());
            self.find.last_match = None;
            return;
        }

        let selection = self.editor_selection();
        let cursor = selection
            .as_ref()
            .map(|r| if forward { r.end } else { r.start })
            .unwrap_or(0);

        let selection_is_last = self
            .find
            .last_match
            .and_then(|index| self.find.matches.get(index))
            .is_some_and(|m| selection.as_ref() == Some(m));

        if !selection_is_last {
            self.find.last_match = None;
        }

        let index = if forward {
            self.find.last_match.map_or_else(
                || {
                    self.find
                        .matches
                        .iter()
                        .position(|m| m.start >= cursor)
                        .unwrap_or(0)
                },
                |index| (index + 1) % count,
            )
        } else {
            self.find.last_match.map_or_else(
                || {
                    self.find
                        .matches
                        .iter()
                        .rposition(|m| m.end <= cursor)
                        .unwrap_or(count - 1)
                },
                |index| (index + count - 1) % count,
            )
        };

        let matched = self.find.matches[index].clone();
        self.find.last_match = Some(index);
        self.select_range(matched.start, matched.end);
    }

    pub fn replace_current(&mut self) {
        self.refresh_find_matches();
        let Some(selection) = self.editor_selection() else {
            self.find_next(true);
            return;
        };
        let Some(index) = self
            .find
            .matches
            .iter()
            .position(|matched| matched == &selection)
        else {
            self.find_next(true);
            return;
        };

        let matched = self.find.matches[index].clone();
        let replacement = self.find.replacement.clone();
        self.push_undo_point();
        self.doc
            .replace_ranges(std::slice::from_ref(&matched), &replacement);
        self.note_edit();
        self.find.dirty = true;
        self.find.last_match = None;

        let end = matched.start + replacement.chars().count();
        self.select_range(end, end);

        // Move on to the next occurrence, like Notepad's Replace button.
        self.find_next(true);
    }

    pub fn replace_all(&mut self) {
        self.refresh_find_matches();
        let matches = self.find.matches.clone();
        if matches.is_empty() {
            self.toast("No matches".to_owned());
            return;
        }
        let replacement = self.find.replacement.clone();
        self.push_undo_point();
        let count = self.doc.replace_ranges(&matches, &replacement);
        self.note_edit();
        self.find.dirty = true;
        self.find.last_match = None;
        self.ctx.request_repaint();
        self.toast(format!(
            "Replaced {count} occurrence{}",
            if count == 1 { "" } else { "s" }
        ));
    }

    // ------------------------------------------------------------------
    // Misc

    pub fn goto_line(&mut self, line: usize) -> bool {
        match self.doc.line_start_char(line) {
            Some(start) => {
                self.select_range(start, start);
                true
            }
            None => false,
        }
    }

    pub fn set_zoom(&mut self, zoom: f32) {
        self.zoom = zoom.clamp(0.5, 3.0);
    }

    pub fn apply_theme(&self) {
        let preference = match self.settings.theme {
            ThemeMode::System => ThemePreference::System,
            ThemeMode::Dark => ThemePreference::Dark,
            ThemeMode::Light => ThemePreference::Light,
        };
        self.ctx.set_theme(preference);
    }

    pub fn persist_settings(&mut self) {
        self.capture_window();
        self.settings.wrap = self.wrap;
        self.settings.zoom = self.zoom;
        let _ = self.settings.save();
    }

    fn capture_window(&mut self) {
        let info = self.ctx.input(|i| i.viewport().clone());
        let maximized = info.maximized.unwrap_or(false);
        self.settings.window.maximized = maximized;

        if !maximized {
            if let Some(inner) = info.inner_rect {
                let size = inner.size();
                if size.x > 200.0 && size.y > 200.0 {
                    self.settings.window.width = size.x;
                    self.settings.window.height = size.y;
                }
            }
            if let Some(outer) = info.outer_rect {
                self.settings.window.x = outer.min.x;
                self.settings.window.y = outer.min.y;
                self.settings.window.has_position = true;
            }
        }
    }

    pub fn toast(&mut self, message: String) {
        let now = self.ctx.input(|i| i.time);
        self.toast = Some((message, now + 4.0));
    }

    pub fn current_toast(&self) -> Option<&str> {
        let now = self.ctx.input(|i| i.time);
        self.toast
            .as_ref()
            .filter(|(_, until)| *until > now)
            .map(|(message, _)| message.as_str())
    }

    /// Schedule a repaint for when a transient popup (toast, hover) should
    /// disappear, so it doesn't linger until the next mouse/keyboard event.
    fn schedule_repaints(&self) {
        let now = self.ctx.input(|input| input.time);
        let mut delay: Option<f64> = None;

        if let Some((_, until)) = &self.toast
            && *until > now
        {
            delay = Some(*until - now);
        }
        if let Some(hover) = &self.lsp.hover
            && hover.expires > now
        {
            let wait = hover.expires - now;
            delay = Some(delay.map_or(wait, |current| current.min(wait)));
        }

        if let Some(delay) = delay {
            self.ctx
                .request_repaint_after(std::time::Duration::from_secs_f64(delay.max(0.01)));
        }
    }
}

impl eframe::App for NotepadApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.apply_theme();
        self.sync_lsp();
        self.handle_dropped_files();
        self.handle_close_request();
        self.handle_shortcuts();
        self.handle_completion_keys();
        crate::vim::handle(self);
        self.handle_zoom_gesture();
        self.update_title();

        ui::menu::show(self, ui);
        ui::find_bar::show(self, ui);
        ui::status_bar::show(self, ui);
        ui::ex_bar::show(self, ui);
        ui::editor::show(self, ui);
        ui::completion::show(self, ui);
        ui::hover::show(self, ui);
        ui::dialogs::show(self, ui);
        self.update_lsp_hover();
        self.schedule_repaints();
    }
}

impl Drop for NotepadApp {
    fn drop(&mut self) {
        self.capture_window();
        self.settings.zoom = self.zoom;
        self.settings.wrap = self.wrap;
        let _ = self.settings.save();
    }
}

fn fold_char(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

/// Lowercase every character one-to-one, keeping character indices aligned
/// with the original text.
fn fold_string(text: &str) -> String {
    text.chars().map(fold_char).collect()
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Finds all (non-overlapping) matches of `query` in `text`, returning character ranges.
///
/// The substring search runs over UTF-8 bytes (`str::match_indices`), and only
/// maps the hits back to character indices. This avoids collecting the whole
/// document into a `Vec<char>` on every search keystroke.
fn find_all(text: &str, query: &str, case_sensitive: bool, limit: usize) -> Vec<Range<usize>> {
    let mut matches = Vec::new();
    if query.is_empty() || limit == 0 {
        return matches;
    }

    let folded_hay;
    let hay = if case_sensitive {
        text
    } else {
        folded_hay = fold_string(text);
        &folded_hay
    };
    let folded_needle;
    let needle = if case_sensitive {
        query
    } else {
        folded_needle = fold_string(query);
        &folded_needle
    };

    let mut char_cursor = 0usize;
    let mut byte_cursor = 0usize;
    for (byte_index, matched) in hay.match_indices(needle) {
        char_cursor += hay[byte_cursor..byte_index].chars().count();
        let matched_chars = matched.chars().count();
        matches.push(char_cursor..char_cursor + matched_chars);
        char_cursor += matched_chars;
        byte_cursor = byte_index + matched.len();
        if matches.len() >= limit {
            break;
        }
    }
    matches
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_case_insensitively() {
        let hits = find_all("Hello hello HELLO", "hello", false, 100);
        assert_eq!(hits, vec![0..5, 6..11, 12..17]);
    }

    #[test]
    fn finds_case_sensitively() {
        let hits = find_all("Hello hello HELLO", "hello", true, 100);
        assert_eq!(hits, vec![6..11]);
    }

    #[test]
    fn find_does_not_overlap() {
        let hits = find_all("aaaa", "aa", true, 100);
        assert_eq!(hits, vec![0..2, 2..4]);
    }

    #[test]
    fn empty_query_finds_nothing() {
        assert!(find_all("abc", "", false, 100).is_empty());
    }

    #[test]
    fn finds_unicode_case_insensitively_without_shifting_indices() {
        let hits = find_all("Äpfel äPFEL", "äpfel", false, 100);
        assert_eq!(hits, vec![0..5, 6..11]);
        // A byte-based search must still report character ranges.
        let hits = find_all("ééé", "é", true, 100);
        assert_eq!(hits, vec![0..1, 1..2, 2..3]);
    }
}
