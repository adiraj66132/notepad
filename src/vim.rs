//! Vim-style modal editing.
//!
//! The mode is opt-in and can only be switched on or off with `Alt+V`, so the
//! editor stays a normal text box unless the user asks for modal editing.
//!
//! Supported core commands: modes (normal / insert / visual / visual line),
//! `h j k l w b e 0 ^ $ gg G`, counts, `i a I A o O`, `x X`, `dd dw d$ d0 dh
//! dl dj dk`, `yy yw p P`, `u`, and visual `d y c x`.

use eframe::egui::{self, Event, Key, Modifiers};
use egui::text::{CCursor, CCursorRange};
use egui::text_edit::TextEditState;

use crate::app::{Action, NotepadApp, editor_id};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Normal,
    Insert,
    Visual,
    VisualLine,
}

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "NORMAL",
            Self::Insert => "INSERT",
            Self::Visual => "VISUAL",
            Self::VisualLine => "VISUAL LINE",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Register {
    pub text: String,
    pub linewise: bool,
}

#[derive(Clone, Debug, Default)]
pub struct VimState {
    pub enabled: bool,
    pub mode: Mode,
    count: Option<u32>,
    pending: Option<char>,
    register: Option<Register>,
    visual_anchor: Option<usize>,
    command_line: Option<String>,
}

impl VimState {
    /// Is the editor currently in a mode where keys should be interpreted as Vim commands?
    pub fn is_command_mode(&self) -> bool {
        self.enabled && self.mode != Mode::Insert
    }

    /// Is the Ex command line (`:`) open?
    pub fn is_command_line_open(&self) -> bool {
        self.command_line.is_some()
    }

    pub fn command_line(&self) -> Option<&str> {
        self.command_line.as_deref()
    }

    /// Open the Ex command line (`:w`, `:wq`, ...).
    pub fn open_command_line(&mut self) {
        self.count = None;
        self.pending = None;
        self.visual_anchor = None;
        self.command_line = Some(String::new());
    }

    pub fn toggle(app: &mut NotepadApp) {
        let state = &mut app.vim;
        state.enabled = !state.enabled;
        state.count = None;
        state.pending = None;
        state.visual_anchor = None;
        state.command_line = None;
        state.mode = if state.enabled {
            Mode::Normal
        } else {
            Mode::Insert
        };
        let message = if state.enabled {
            "Vim mode on — press Alt+V to turn it off"
        } else {
            "Vim mode off"
        };
        app.lsp.completion = None;
        app.toast(message.to_owned());
        app.ctx.request_repaint();
    }

    /// Status-bar fragment showing the pending count and operator, e.g. `3d`.
    pub fn pending_label(&self) -> Option<String> {
        if !self.enabled {
            return None;
        }
        let mut label = String::new();
        if let Some(count) = self.count {
            label.push_str(&count.to_string());
        }
        if let Some(op) = self.pending {
            label.push(op);
        }
        (!label.is_empty()).then_some(label)
    }

    pub fn set_register(&mut self, text: String, linewise: bool) {
        self.register = Some(Register { text, linewise });
    }

    pub fn register(&self) -> Option<&Register> {
        self.register.as_ref()
    }

    pub fn reset_for_new_document(&mut self) {
        self.count = None;
        self.pending = None;
        self.visual_anchor = None;
        self.command_line = None;
        if self.enabled {
            self.mode = Mode::Normal;
        }
    }
}

/// Interpret one frame of keyboard input as Vim commands.
pub fn handle(app: &mut NotepadApp) {
    if !app.vim.enabled {
        return;
    }

    if app.vim.is_command_line_open() {
        handle_command_line(app);
        return;
    }

    if !app.ctx.memory(|memory| memory.has_focus(editor_id())) {
        return;
    }

    if app.vim.mode == Mode::Insert {
        handle_insert_escape(app);
        return;
    }

    let events = app.ctx.input_mut(|input| std::mem::take(&mut input.events));
    let mut keep = Vec::with_capacity(events.len());
    let mut events = events.into_iter();
    while let Some(event) = events.next() {
        // A command such as `i` may switch to insert mode in the middle of a
        // batch. Everything after it belongs to the text editor.
        if app.vim.mode == Mode::Insert {
            keep.push(event);
            keep.extend(events);
            break;
        }

        match event {
            Event::Key {
                key,
                physical_key,
                pressed,
                repeat,
                modifiers,
            } => {
                if pressed && !modifiers.alt && !modifiers.command && !modifiers.ctrl {
                    on_key(app, key, modifiers, repeat);
                } else if pressed && (modifiers.ctrl || modifiers.command) {
                    // Leave Ctrl+Z / Ctrl+Y and other shortcuts to the text editor.
                    if key == Key::R {
                        app.redo();
                    } else {
                        keep.push(Event::Key {
                            key,
                            physical_key,
                            pressed,
                            repeat,
                            modifiers,
                        });
                    }
                }
            }
            Event::Text(_)
            | Event::Paste(_)
            | Event::PasteImage(_)
            | Event::MiddleClickPaste { .. } => {}
            // Keep Copy/Cut so a mouse-selected range can still be copied or
            // cut with the usual Windows shortcuts in command mode.
            other => keep.push(other),
        }
    }
    app.ctx.input_mut(|input| input.events = keep);

    if visual_mode(app.vim.mode) {
        sync_visual_selection(app);
    }
}

fn handle_insert_escape(app: &mut NotepadApp) {
    let escape = app.ctx.input_mut(|input| {
        let mut found = false;
        input.events.retain(|event| match event {
            Event::Key {
                key: Key::Escape,
                pressed: true,
                ..
            } if !found => {
                found = true;
                false
            }
            _ => true,
        });
        found
    });
    if !escape {
        return;
    }

    app.vim.mode = Mode::Normal;
    app.vim.count = None;
    app.vim.pending = None;

    // Vim leaves insert mode with the cursor on the character before the
    // insertion point, unless we were already at the start of a line.
    let cursor = app.editor_cursor();
    let line = app.doc.line_col(cursor).0;
    if let Some(line_start) = app.doc.line_start_char(line)
        && cursor > line_start
    {
        app.set_editor_cursor(cursor - 1, None, false);
    }
    app.ctx.request_repaint();
}

fn visual_mode(mode: Mode) -> bool {
    matches!(mode, Mode::Visual | Mode::VisualLine)
}

fn on_key(app: &mut NotepadApp, key: Key, modifiers: Modifiers, _repeat: bool) {
    let shifted = modifiers.shift;

    if key == Key::Escape {
        app.vim.count = None;
        app.vim.pending = None;
        app.vim.visual_anchor = None;
        app.vim.mode = Mode::Normal;
        app.set_editor_cursor(app.editor_cursor(), None, false);
        return;
    }

    // `g` is a prefix: `gg` goes to a line, `ge` is accepted as a no-op.
    if app.vim.pending == Some('g') {
        app.vim.pending = None;
        if key == Key::G && !shifted {
            let line = app
                .vim
                .count
                .take()
                .map_or(app.doc.line_count(), |count| count as usize);
            goto_line(app, line);
        }

        return;
    }

    if visual_mode(app.vim.mode) && handle_visual(app, key, shifted) {
        return;
    }

    if let Some(operator) = app.vim.pending {
        apply_operator(app, operator, key, shifted);
        return;
    }

    // Counts: `1`..`9` start a count, `0` extends one but is also the
    // beginning-of-line motion on its own.
    if !shifted && let Some(digit) = key_digit(key) {
        if digit == 0 && app.vim.count.is_none() {
            move_to_line_start(app);
        } else {
            let count = app
                .vim
                .count
                .unwrap_or(0)
                .saturating_mul(10)
                .saturating_add(digit);
            app.vim.count = Some(count.max(1));
        }
        return;
    }

    match (key, shifted) {
        (Key::H, false) => move_horizontal(app, -1),
        (Key::J, false) => move_vertical(app, 1),
        (Key::K, false) => move_vertical(app, -1),
        (Key::L, false) => move_horizontal(app, 1),
        (Key::W, false) => move_word(app, WordMotion::Forward),
        (Key::B, false) => move_word(app, WordMotion::Backward),
        (Key::E, false) => move_word(app, WordMotion::End),
        (Key::Num6, true) => {
            let cursor = app.editor_cursor();
            let line = app.doc.line_col(cursor).0;
            if let Some(blank) = app.doc.first_non_blank_char(line) {
                app.vim.count = None;
                app.set_editor_cursor(blank, None, false);
            }
        }
        (Key::Num4, true) => move_to_line_end(app),
        (Key::G, true) => {
            let line = app
                .vim
                .count
                .take()
                .map_or(app.doc.line_count(), |count| count as usize);
            goto_line(app, line);
        }
        (Key::G, false) => {
            app.vim.pending = Some('g');
        }
        (Key::I, false) => enter_insert(app, app.editor_cursor()),
        (Key::I, true) => {
            let cursor = app.editor_cursor();
            let line = app.doc.line_col(cursor).0;
            let target = app
                .doc
                .first_non_blank_char(line)
                .unwrap_or(app.doc.line_start_char(line).unwrap_or(cursor));
            enter_insert(app, target);
        }
        (Key::A, false) => {
            let cursor = app.editor_cursor();
            let line = app.doc.line_col(cursor).0;
            let end = app.doc.line_end_char(line).unwrap_or(cursor);
            enter_insert(app, (cursor + 1).min(end));
        }
        (Key::A, true) => {
            let cursor = app.editor_cursor();
            let line = app.doc.line_col(cursor).0;
            let end = app.doc.line_end_char(line).unwrap_or(cursor);
            enter_insert(app, end);
        }
        (Key::O, false) => open_line(app, false),
        (Key::O, true) => open_line(app, true),
        (Key::V, false) => toggle_visual(app, false),
        (Key::V, true) => toggle_visual(app, true),
        (Key::X, false) => {
            let count = take_count(app);
            delete_chars(app, count);
        }
        (Key::X, true) => {
            let count = take_count(app);
            delete_chars_backward(app, count);
        }
        (Key::D, false) => {
            app.vim.pending = Some('d');
        }
        (Key::Y, false) => {
            app.vim.pending = Some('y');
        }
        (Key::C, false) => {
            app.vim.pending = Some('c');
        }
        (Key::D, true) => {
            let cursor = app.editor_cursor();
            let line = app.doc.line_col(cursor).0;
            let end = app.doc.line_end_char(line).unwrap_or(cursor);
            if end > cursor {
                app.vim_register_charwise(cursor..end);
                app.vim_replace(cursor..end, "", cursor);
            }
        }
        (Key::Y, true) => {
            let count = take_count(app);
            yank_lines(app, count);
        }
        (Key::C, true) => {
            let cursor = app.editor_cursor();
            let line = app.doc.line_col(cursor).0;
            let end = app.doc.line_end_char(line).unwrap_or(cursor);
            app.vim_register_charwise(cursor..end);
            app.vim_replace(cursor..end, "", cursor);
            enter_insert(app, cursor);
        }
        (Key::P, false) => paste(app, false),
        (Key::P, true) => paste(app, true),
        (Key::U, false) => app.undo(),
        // `:` is Shift+; on most layouts, so the shift bit must not matter.
        (Key::Colon, _) => app.vim.open_command_line(),
        _ => {}
    }
}

// ----------------------------------------------------------------------
// Ex command line (`:`)

/// What a parsed `:` command asks the app to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExCommand {
    Write,
    WriteQuit,
    WriteQuitForce,
    Quit,
    QuitForce,
    Noop,
    Unknown(String),
}

/// Parse the text typed after `:` in the Ex command line.
pub fn parse_ex_command(line: &str) -> ExCommand {
    match line.trim() {
        "w" => ExCommand::Write,
        "wq" | "x" => ExCommand::WriteQuit,
        "wq!" => ExCommand::WriteQuitForce,
        "q" => ExCommand::Quit,
        "q!" => ExCommand::QuitForce,
        "" => ExCommand::Noop,
        other => ExCommand::Unknown(other.to_owned()),
    }
}

fn handle_command_line(app: &mut NotepadApp) {
    let events = app.ctx.input_mut(|input| std::mem::take(&mut input.events));
    let mut keep = Vec::with_capacity(events.len());
    let mut submitted = false;

    for event in events {
        match event {
            Event::Key {
                key, pressed: true, ..
            } => match key {
                Key::Enter => submitted = true,
                Key::Escape => app.vim.command_line = None,
                Key::Backspace => {
                    if let Some(line) = &mut app.vim.command_line {
                        line.pop();
                    }
                }
                _ => {}
            },
            Event::Text(text) => {
                if let Some(line) = &mut app.vim.command_line {
                    let room = 80usize.saturating_sub(line.chars().count());
                    if room > 0 {
                        line.push_str(&text.chars().take(room).collect::<String>());
                    }
                }
            }
            other => keep.push(other),
        }
    }
    app.ctx.input_mut(|input| input.events = keep);

    if submitted {
        if let Some(line) = app.vim.command_line.take() {
            execute_command_line(app, &line);
        }
    } else {
        app.ctx.request_repaint();
    }
}

fn execute_command_line(app: &mut NotepadApp, line: &str) {
    match parse_ex_command(line) {
        ExCommand::Noop => {}
        ExCommand::Write => {
            if !app.save(false) {
                app.toast("Save cancelled".to_owned());
            }
        }
        ExCommand::WriteQuit => {
            if app.save(false) {
                app.request_action(Action::Close);
            } else {
                app.toast("Save cancelled".to_owned());
            }
        }
        ExCommand::WriteQuitForce => {
            if app.save(false) {
                app.doc.discard_changes();
                app.request_action(Action::Close);
            } else {
                app.toast("Save cancelled".to_owned());
            }
        }
        ExCommand::Quit => {
            // If the document is dirty this opens the normal "Save changes?" dialog.
            app.request_action(Action::Close);
        }
        ExCommand::QuitForce => {
            app.doc.discard_changes();
            app.request_action(Action::Close);
        }
        ExCommand::Unknown(command) => {
            app.toast(format!("E492: Not an editor command: {command}"));
        }
    }
    app.ctx.request_repaint();
}

// ----------------------------------------------------------------------
// Motions

fn take_count(app: &mut NotepadApp) -> usize {
    app.vim
        .count
        .take()
        .map_or(1, |count| count as usize)
        .max(1)
}

fn move_horizontal(app: &mut NotepadApp, direction: i32) {
    let count = take_count(app) as i64 * i64::from(direction);
    let cursor = app.editor_cursor();
    let line = app.doc.line_col(cursor).0;
    let start = app.doc.line_start_char(line).unwrap_or(0);
    let end = app.doc.line_end_char(line).unwrap_or(cursor);
    let last = if end > start { end - 1 } else { start };
    let target = cursor as i64 + count;
    let target = target.clamp(start as i64, last as i64) as usize;
    app.set_editor_cursor(target, None, false);
}

fn move_to_line_start(app: &mut NotepadApp) {
    let cursor = app.editor_cursor();
    let line = app.doc.line_col(cursor).0;
    if let Some(start) = app.doc.line_start_char(line) {
        app.vim.count = None;
        app.set_editor_cursor(start, None, false);
    }
}

fn move_to_line_end(app: &mut NotepadApp) {
    let cursor = app.editor_cursor();
    let line = app.doc.line_col(cursor).0;
    if let Some(end) = app.doc.line_end_char(line) {
        let target = if end > app.doc.line_start_char(line).unwrap_or(0) {
            end - 1
        } else {
            end
        };
        app.vim.count = None;
        app.set_editor_cursor(target, None, false);
    }
}

fn move_vertical(app: &mut NotepadApp, direction: i32) {
    let count = take_count(app);
    let cursor = app.editor_cursor();
    let (line, col) = app.doc.line_col(cursor);
    let target_line = (line as i64 + i64::from(direction) * count as i64)
        .clamp(1, app.doc.line_count() as i64) as usize;
    if target_line == line {
        return;
    }
    let target = position_in_line(&app.doc, target_line, col);
    app.set_editor_cursor(target, None, false);
}

fn goto_line(app: &mut NotepadApp, line: usize) {
    let line = line.clamp(1, app.doc.line_count());
    if let Some(start) = app.doc.line_start_char(line) {
        app.vim.count = None;
        let target = app.doc.first_non_blank_char(line).unwrap_or(start);
        app.set_editor_cursor(target, None, true);
    }
}

fn position_in_line(doc: &crate::document::Document, line: usize, column: usize) -> usize {
    let start = doc.line_start_char(line).unwrap_or(0);
    let end = doc.line_end_char(line).unwrap_or(start);
    let length = end.saturating_sub(start);
    if length == 0 {
        start
    } else {
        start + (column.saturating_sub(1)).min(length - 1)
    }
}

#[derive(Clone, Copy)]
enum WordMotion {
    Forward,
    Backward,
    End,
}

fn move_word(app: &mut NotepadApp, motion: WordMotion) {
    let count = take_count(app);
    let mut cursor = app.editor_cursor();
    for _ in 0..count {
        cursor = match motion {
            WordMotion::Forward => word_forward(&app.doc, cursor),
            WordMotion::Backward => word_backward(&app.doc, cursor),
            WordMotion::End => word_end(&app.doc, cursor),
        };
    }
    app.set_editor_cursor(cursor, None, false);
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn class(c: char) -> u8 {
    if c.is_whitespace() {
        0
    } else if is_word(c) {
        1
    } else {
        2
    }
}

/// Start of the next word (Vim's `w`). Scans from the caret's byte offset, so
/// large documents are never copied into a `Vec<char>` for a single motion.
pub fn word_forward(doc: &crate::document::Document, cursor: usize) -> usize {
    let char_count = doc.char_count();
    if cursor >= char_count {
        return char_count;
    }

    let mut index = cursor;
    let mut chars = doc.text[doc.char_to_byte(cursor)..].chars().peekable();
    let Some(&first) = chars.peek() else {
        return char_count;
    };

    if first.is_whitespace() {
        while let Some(&c) = chars.peek() {
            if !c.is_whitespace() {
                break;
            }
            chars.next();
            index += 1;
        }
    } else {
        let current = class(first);
        while let Some(&c) = chars.peek() {
            if c.is_whitespace() || class(c) != current {
                break;
            }
            chars.next();
            index += 1;
        }
        while let Some(&c) = chars.peek() {
            if !c.is_whitespace() {
                break;
            }
            chars.next();
            index += 1;
        }
    }
    index.min(char_count.saturating_sub(1))
}

/// Start of the previous word (Vim's `b`).
pub fn word_backward(doc: &crate::document::Document, cursor: usize) -> usize {
    let char_count = doc.char_count();
    if char_count == 0 || cursor == 0 {
        return 0;
    }

    let mut index = cursor.min(char_count) - 1;
    let mut chars = doc.text[..doc.char_to_byte(cursor)]
        .chars()
        .rev()
        .peekable();

    while index > 0 {
        let Some(&c) = chars.peek() else {
            return index;
        };
        if !c.is_whitespace() {
            break;
        }
        chars.next();
        index -= 1;
    }

    let Some(&c) = chars.peek() else {
        return index;
    };
    let current = class(c);
    chars.next();
    while index > 0 {
        let Some(&previous) = chars.peek() else {
            break;
        };
        if previous.is_whitespace() || class(previous) != current {
            break;
        }
        chars.next();
        index -= 1;
    }
    index
}

/// Last character of the next word (Vim's `e`).
pub fn word_end(doc: &crate::document::Document, cursor: usize) -> usize {
    let char_count = doc.char_count();
    if char_count == 0 {
        return 0;
    }

    let start = (cursor + 1).min(char_count - 1);
    let mut index = start;
    let mut chars = doc.text[doc.char_to_byte(start)..].chars().peekable();

    while let Some(&c) = chars.peek() {
        if !c.is_whitespace() {
            break;
        }
        chars.next();
        index += 1;
    }
    let Some(&first) = chars.peek() else {
        return char_count - 1;
    };
    let current = class(first);
    chars.next();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() || class(c) != current {
            break;
        }
        chars.next();
        index += 1;
    }
    index
}

// ----------------------------------------------------------------------
// Operators

fn apply_operator(app: &mut NotepadApp, operator: char, key: Key, shifted: bool) {
    let count = take_count(app);
    let cursor = app.editor_cursor();
    let line = app.doc.line_col(cursor).0;

    // Doubling the operator works on whole lines.
    let linewise_double = (operator == 'd' && key == Key::D && !shifted)
        || (operator == 'y' && key == Key::Y && !shifted)
        || (operator == 'c' && key == Key::C && !shifted);
    if linewise_double {
        apply_line_operator(app, operator, count);
        app.vim.pending = None;
        return;
    }

    let motion = match (key, shifted) {
        (Key::H, false) => Some(motion_h(app, cursor, count)),
        (Key::L, false) => Some(motion_l(app, cursor, count)),
        (Key::J, false) => Some(motion_lines(app, line, count, 1)),
        (Key::K, false) => Some(motion_lines(app, line, count, -1)),
        (Key::W, false) => Some(motion_word(app, cursor, count, WordMotion::Forward)),
        (Key::B, false) => Some(motion_word(app, cursor, count, WordMotion::Backward)),
        (Key::E, false) => Some(motion_word(app, cursor, count, WordMotion::End)),
        (Key::Num0, false) => {
            let start = app.doc.line_start_char(line).unwrap_or(cursor);
            Some(Motion {
                range: start..cursor.max(start),
                linewise: false,
            })
        }
        (Key::Num6, true) => {
            let start = app
                .doc
                .first_non_blank_char(line)
                .unwrap_or(cursor)
                .min(cursor);
            Some(Motion {
                range: start..cursor.max(start),
                linewise: false,
            })
        }
        (Key::Num4, true) => {
            let end = app.doc.line_end_char(line).unwrap_or(cursor);
            Some(Motion {
                range: cursor..end.max(cursor),
                linewise: false,
            })
        }
        (Key::G, true) => {
            let target_line = app
                .vim
                .count
                .take()
                .map_or(app.doc.line_count(), |count| count as usize);
            Some(lines_between(&app.doc, line, target_line))
        }
        (Key::G, false) => {
            // `dgg` / `ygg`: operate from the first line.
            Some(lines_between(&app.doc, 1, line))
        }
        _ => None,
    };

    app.vim.pending = None;
    let Some(motion) = motion else {
        return;
    };

    match operator {
        'd' => {
            if motion.linewise {
                app.vim_register_linewise(motion.range.clone());
            } else {
                app.vim_register_charwise(motion.range.clone());
            }
            let target = motion.range.start.min(app.doc.char_count());
            app.vim_replace(motion.range, "", target);
        }
        'y' => {
            if motion.linewise {
                app.vim_register_linewise(motion.range);
            } else {
                app.vim_register_charwise(motion.range);
            }
            app.copy_register();
            app.vim.count = None;
        }
        'c' => {
            if motion.linewise {
                app.vim_register_linewise(motion.range.clone());
            } else {
                app.vim_register_charwise(motion.range.clone());
            }
            let target = motion.range.start.min(app.doc.char_count());
            app.vim_replace(motion.range, "", target);
            enter_insert(app, target);
        }
        _ => {}
    }
}

fn apply_line_operator(app: &mut NotepadApp, operator: char, count: usize) {
    let cursor = app.editor_cursor();
    let line = app.doc.line_col(cursor).0;
    let range = line_delete_range(&app.doc, line, count);

    match operator {
        'd' => {
            app.vim_register_linewise_lines(line, count);
            let target = range.start.min(app.doc.char_count());
            app.vim_replace(range, "", target);
        }
        'y' => {
            app.vim_register_linewise_lines(line, count);
            app.copy_register();
            app.vim.count = None;
        }
        'c' => {
            app.vim_register_linewise_lines(line, count);
            let target = range.start.min(app.doc.char_count());
            app.vim_replace(range, "", target);
            enter_insert(app, target);
        }
        _ => {}
    }
}

struct Motion {
    range: std::ops::Range<usize>,
    linewise: bool,
}

fn motion_h(app: &NotepadApp, cursor: usize, count: usize) -> Motion {
    let line = app.doc.line_col(cursor).0;
    let start = app.doc.line_start_char(line).unwrap_or(0);
    let target = cursor.saturating_sub(count).max(start);
    Motion {
        range: target..cursor.max(target),
        linewise: false,
    }
}

fn motion_l(app: &NotepadApp, cursor: usize, count: usize) -> Motion {
    let line = app.doc.line_col(cursor).0;
    let start = app.doc.line_start_char(line).unwrap_or(0);
    let end = app.doc.line_end_char(line).unwrap_or(cursor);
    let last = if end > start { end - 1 } else { start };
    let target = (cursor + count).min(last);
    Motion {
        range: cursor..(target + 1).min(end.max(cursor)),
        linewise: false,
    }
}

fn motion_lines(app: &NotepadApp, line: usize, count: usize, direction: i32) -> Motion {
    let target = (line as i64 + i64::from(direction) * count as i64)
        .clamp(1, app.doc.line_count() as i64) as usize;
    let (start, end) = if target < line {
        (target, line)
    } else {
        (line, target)
    };
    lines_between(&app.doc, start, end)
}

fn lines_between(doc: &crate::document::Document, first: usize, last: usize) -> Motion {
    let (first, last) = if first <= last {
        (first, last)
    } else {
        (last, first)
    };
    let start = doc.line_start_char(first).unwrap_or(0);
    let end = doc.line_end_char(last).unwrap_or(start);
    let end = if end < doc.char_count() { end + 1 } else { end };
    Motion {
        range: start..end,
        linewise: true,
    }
}

fn motion_word(app: &NotepadApp, cursor: usize, count: usize, motion: WordMotion) -> Motion {
    let mut target = cursor;
    for _ in 0..count {
        target = match motion {
            WordMotion::Forward => word_forward(&app.doc, target),
            WordMotion::Backward => word_backward(&app.doc, target),
            WordMotion::End => word_end(&app.doc, target),
        };
    }
    let range = match motion {
        WordMotion::Forward => cursor.min(target)..cursor.max(target),
        WordMotion::Backward => target.min(cursor)..cursor.max(target),
        WordMotion::End => cursor..(target + 1).min(app.doc.char_count().max(cursor)),
    };
    Motion {
        range,
        linewise: false,
    }
}

fn line_delete_range(
    doc: &crate::document::Document,
    line: usize,
    count: usize,
) -> std::ops::Range<usize> {
    let last = (line + count - 1).min(doc.line_count());
    let start = doc.line_start_char(line).unwrap_or(0);
    let end = doc.line_end_char(last).unwrap_or(start);
    if end < doc.char_count() {
        start..end + 1
    } else if start > 0 {
        start - 1..end
    } else {
        start..end
    }
}

// ----------------------------------------------------------------------
// Editing commands

fn delete_chars(app: &mut NotepadApp, count: usize) {
    let cursor = app.editor_cursor();
    let line = app.doc.line_col(cursor).0;
    let start = app.doc.line_start_char(line).unwrap_or(0);
    let end = app.doc.line_end_char(line).unwrap_or(cursor);
    let last = if end > start { end } else { start };
    let stop = (cursor + count).min(last);
    if stop > cursor {
        app.vim_register_charwise(cursor..stop);
        app.vim_replace(cursor..stop, "", cursor);
    }
    app.vim.count = None;
}

fn delete_chars_backward(app: &mut NotepadApp, count: usize) {
    let cursor = app.editor_cursor();
    let line = app.doc.line_col(cursor).0;
    let start = app.doc.line_start_char(line).unwrap_or(0);
    let begin = cursor.saturating_sub(count).max(start);
    if begin < cursor {
        app.vim_register_charwise(begin..cursor);
        app.vim_replace(begin..cursor, "", begin);
    }
    app.vim.count = None;
}

fn open_line(app: &mut NotepadApp, above: bool) {
    let cursor = app.editor_cursor();
    let line = app.doc.line_col(cursor).0;
    if above {
        let at = app.doc.line_start_char(line).unwrap_or(cursor);
        // The new line sits between `at` and the old first character.
        app.vim_replace(at..at, "\n", at);
        enter_insert(app, at);
    } else {
        let at = app.doc.line_end_char(line).unwrap_or(cursor);
        app.vim_replace(at..at, "\n", at + 1);
        enter_insert(app, at + 1);
    }
}

fn enter_insert(app: &mut NotepadApp, cursor: usize) {
    app.vim.mode = Mode::Insert;
    app.vim.count = None;
    app.vim.pending = None;
    app.vim.visual_anchor = None;
    app.set_editor_cursor(cursor, None, true);
    app.focus_editor = true;
    app.ctx
        .memory_mut(|memory| memory.request_focus(editor_id()));
}

fn yank_lines(app: &mut NotepadApp, count: usize) {
    let cursor = app.editor_cursor();
    let line = app.doc.line_col(cursor).0;
    app.vim_register_linewise_lines(line, count);
    app.copy_register();
    app.vim.count = None;
}

fn paste(app: &mut NotepadApp, before: bool) {
    let count = take_count(app);
    let Some(register) = app.vim.register.clone() else {
        app.toast("Nothing to paste".to_owned());
        return;
    };

    if register.linewise {
        paste_lines(app, &register.text, before, count);
    } else {
        let cursor = app.editor_cursor();
        let at = if before { cursor } else { cursor + 1 };
        let at = at.min(app.doc.char_count());
        let text = register.text.repeat(count);
        let cursor_after = at + text.chars().count().saturating_sub(1);
        app.vim_replace(at..at, &text, cursor_after);
    }
    app.vim.count = None;
}

fn paste_lines(app: &mut NotepadApp, text: &str, before: bool, count: usize) {
    let cursor = app.editor_cursor();
    let line = app.doc.line_col(cursor).0;
    let mut text = text.repeat(count);
    if !text.ends_with('\n') {
        text.push('\n');
    }

    if before {
        let at = app.doc.line_start_char(line).unwrap_or(cursor);
        app.vim_replace(at..at, &text, at);
    } else {
        let end = app.doc.line_end_char(line).unwrap_or(cursor);
        if end < app.doc.char_count() {
            let at = end + 1;
            app.vim_replace(at..at, &text, at);
        } else if app.doc.text.ends_with('\n') {
            let at = app.doc.char_count();
            app.vim_replace(at..at, &text, at);
        } else {
            let at = app.doc.char_count();
            let insert = format!("\n{}", text.trim_end_matches('\n'));
            app.vim_replace(at..at, &insert, at + 1);
        }
    }

    let line = app.doc.line_col(app.editor_cursor()).0;
    if let Some(blank) = app.doc.first_non_blank_char(line) {
        app.set_editor_cursor(blank, None, false);
    }
}

// ----------------------------------------------------------------------
// Visual mode

fn toggle_visual(app: &mut NotepadApp, linewise: bool) {
    if visual_mode(app.vim.mode) {
        app.vim.mode = Mode::Normal;
        app.vim.visual_anchor = None;
        app.set_editor_cursor(app.editor_cursor(), None, false);
        return;
    }
    app.vim.visual_anchor = Some(app.editor_cursor());
    app.vim.mode = if linewise {
        Mode::VisualLine
    } else {
        Mode::Visual
    };
    app.ctx.request_repaint();
}

fn handle_visual(app: &mut NotepadApp, key: Key, shifted: bool) -> bool {
    let cursor = app.editor_cursor();
    match (key, shifted) {
        (Key::H, false) => move_horizontal(app, -1),
        (Key::J, false) => move_vertical(app, 1),
        (Key::K, false) => move_vertical(app, -1),
        (Key::L, false) => move_horizontal(app, 1),
        (Key::W, false) => move_word(app, WordMotion::Forward),
        (Key::B, false) => move_word(app, WordMotion::Backward),
        (Key::E, false) => move_word(app, WordMotion::End),
        (Key::Num0, false) => move_to_line_start(app),
        (Key::Num4, true) => move_to_line_end(app),
        (Key::G, true) => {
            let line = app
                .vim
                .count
                .take()
                .map_or(app.doc.line_count(), |count| count as usize);
            goto_line(app, line);
        }
        (Key::G, false) => {
            app.vim.pending = Some('g');
        }
        (Key::O, false) => {
            app.vim.visual_anchor = Some(cursor);
            app.set_editor_cursor(app.vim.visual_anchor.unwrap_or(cursor), None, false);
        }
        (Key::D, false) | (Key::X, false) => {
            if let Some(range) = visual_range(app) {
                register_visual(app, range.clone());
                let target = range.start;
                app.vim_replace(range, "", target);
            }
            leave_visual(app);
        }
        (Key::Y, false) => {
            if let Some(range) = visual_range(app) {
                register_visual(app, range);
                app.copy_register();
            }
            leave_visual(app);
        }
        (Key::C, false) => {
            if let Some(range) = visual_range(app) {
                register_visual(app, range.clone());
                let target = range.start;
                app.vim_replace(range, "", target);
                enter_insert(app, target);
            } else {
                leave_visual(app);
            }
        }
        (Key::V, _) => {
            app.vim.mode = Mode::Normal;
            app.vim.visual_anchor = None;
            app.set_editor_cursor(cursor, None, false);
            return true;
        }
        (Key::Escape, _) => {
            leave_visual(app);
            return true;
        }
        _ => return false,
    }
    sync_visual_selection(app);
    true
}

fn leave_visual(app: &mut NotepadApp) {
    app.vim.mode = Mode::Normal;
    app.vim.visual_anchor = None;
    app.vim.count = None;
    app.set_editor_cursor(app.editor_cursor(), None, false);
}

/// Put a visual selection in the register, preserving whether it covered whole
/// lines so `p` can paste it back line-wise.
fn register_visual(app: &mut NotepadApp, range: std::ops::Range<usize>) {
    if app.vim.mode == Mode::VisualLine {
        app.vim_register_linewise(range);
    } else {
        app.vim_register_charwise(range);
    }
}

fn visual_range(app: &NotepadApp) -> Option<std::ops::Range<usize>> {
    let anchor = app.vim.visual_anchor?;
    let cursor = app.editor_cursor();
    let count = app.doc.char_count();

    if app.vim.mode == Mode::VisualLine {
        let (a, _) = app.doc.line_col(anchor);
        let (b, _) = app.doc.line_col(cursor);
        let (first, last) = if a <= b { (a, b) } else { (b, a) };
        let start = app.doc.line_start_char(first)?;
        let end = app.doc.line_end_char(last)?;
        let end = if end < count { end + 1 } else { end };
        Some(start..end)
    } else {
        if count == 0 {
            return Some(0..0);
        }
        let (start, end) = if anchor <= cursor {
            (anchor, cursor)
        } else {
            (cursor, anchor)
        };
        Some(start.min(count)..(end + 1).min(count))
    }
}

fn sync_visual_selection(app: &mut NotepadApp) {
    if !visual_mode(app.vim.mode) {
        return;
    }
    let Some(anchor) = app.vim.visual_anchor else {
        return;
    };
    let cursor = app.editor_cursor();
    let state = TextEditState::load(&app.ctx, editor_id());
    let Some(mut state) = state else {
        return;
    };
    state.cursor.set_char_range(Some(CCursorRange::two(
        CCursor::new(anchor),
        CCursor::new(cursor),
    )));
    state.store(&app.ctx, editor_id());
}

// ----------------------------------------------------------------------
// Key helpers

fn key_digit(key: Key) -> Option<u32> {
    match key {
        Key::Num0 => Some(0),
        Key::Num1 => Some(1),
        Key::Num2 => Some(2),
        Key::Num3 => Some(3),
        Key::Num4 => Some(4),
        Key::Num5 => Some(5),
        Key::Num6 => Some(6),
        Key::Num7 => Some(7),
        Key::Num8 => Some(8),
        Key::Num9 => Some(9),
        _ => None,
    }
}

/// `$` is Shift+4 on a US layout.
#[cfg(test)]
mod tests {
    use super::*;

    fn document(text: &str) -> crate::document::Document {
        let mut doc = crate::document::Document::new();
        doc.text = text.to_owned();
        doc.refresh_metrics();
        doc
    }

    #[test]
    fn word_forward_moves_between_words() {
        let doc = document("hello world  again");
        assert_eq!(word_forward(&doc, 0), 6);
        assert_eq!(word_forward(&doc, 6), 13);
        // From the last character of the last word we stay in bounds.
        let last = doc.char_count() - 1;
        assert_eq!(word_forward(&doc, last), last);
    }

    #[test]
    fn word_forward_crosses_punctuation_and_lines() {
        let doc = document("foo(bar)\nbaz");
        // f -> ( -> b -> ) -> b (punctuation is its own word; newline skipped).
        assert_eq!(word_forward(&doc, 0), 3);
        assert_eq!(word_forward(&doc, 3), 4);
        assert_eq!(word_forward(&doc, 4), 7);
        assert_eq!(word_forward(&doc, 7), 9);
    }

    #[test]
    fn word_backward_finds_word_starts() {
        let doc = document("hello world again");
        assert_eq!(word_backward(&doc, 12), 6);
        assert_eq!(word_backward(&doc, 6), 0);
        assert_eq!(word_backward(&doc, 0), 0);
    }

    #[test]
    fn word_end_stops_on_last_character() {
        let doc = document("hello world");
        assert_eq!(word_end(&doc, 0), 4);
        assert_eq!(word_end(&doc, 4), 10);
        assert_eq!(word_end(&doc, 10), 10);
    }

    #[test]
    fn empty_text_is_safe() {
        let doc = document("");
        assert_eq!(word_forward(&doc, 0), 0);
        assert_eq!(word_backward(&doc, 0), 0);
        assert_eq!(word_end(&doc, 0), 0);
    }

    #[test]
    fn word_motions_handle_multibyte_text() {
        let doc = document("héllo wörld");
        assert_eq!(word_forward(&doc, 0), 6);
        assert_eq!(word_end(&doc, 0), 4);
        assert_eq!(word_backward(&doc, 8), 6);
    }

    #[test]
    fn parses_ex_commands() {
        assert_eq!(parse_ex_command("w"), ExCommand::Write);
        assert_eq!(parse_ex_command(" wq "), ExCommand::WriteQuit);
        assert_eq!(parse_ex_command("x"), ExCommand::WriteQuit);
        assert_eq!(parse_ex_command("wq!"), ExCommand::WriteQuitForce);
        assert_eq!(parse_ex_command("q"), ExCommand::Quit);
        assert_eq!(parse_ex_command("q!"), ExCommand::QuitForce);
        assert_eq!(parse_ex_command(""), ExCommand::Noop);
        assert_eq!(
            parse_ex_command("jump"),
            ExCommand::Unknown("jump".to_owned())
        );
    }
}
