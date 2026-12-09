use eframe::egui::{self, FontId, TextStyle};
use egui::text::CCursor;

use crate::app::NotepadApp;

pub fn show(app: &mut NotepadApp, ui: &mut egui::Ui) {
    if app.focus_editor {
        ui.ctx()
            .memory_mut(|memory| memory.request_focus(crate::app::editor_id()));
        app.focus_editor = false;
    }

    let font_id = FontId::monospace(14.0 * app.zoom);
    ui.style_mut()
        .text_styles
        .insert(TextStyle::Monospace, font_id.clone());

    let wrap = app.wrap;
    let gutter_width = if wrap {
        0.0
    } else {
        let digits = app.doc.line_count().max(1).to_string().len().max(2);
        let char_width = ui.ctx().fonts_mut(|fonts| fonts.glyph_width(&font_id, '0'));
        (char_width * digits as f32 + 18.0).max(34.0)
    };

    egui::CentralPanel::default().show(ui, |ui| {
        let previous_spacing = ui.spacing().item_spacing.x;
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.horizontal_top(|ui| {
            let gutter_rect = if wrap {
                None
            } else {
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2(gutter_width, ui.available_height()),
                    egui::Sense::hover(),
                );
                Some(rect)
            };

            let scroll = if wrap {
                egui::ScrollArea::vertical()
            } else {
                egui::ScrollArea::both()
            };

            let output = scroll
                .auto_shrink([false, false])
                .id_salt("editor_scroll")
                .show(ui, |ui| {
                    let desired_width = if wrap {
                        ui.available_width()
                    } else {
                        f32::INFINITY
                    };

                    // Make the editor fill the visible area so clicks below the
                    // last line still land in the text.
                    let row_height = ui.fonts_mut(|fonts| fonts.row_height(&font_id))
                        + ui.spacing().extra_text_line_spacing;
                    let desired_rows =
                        ((ui.available_height() / row_height).ceil() as usize).max(1);

                    // Use a flat frame: the default TextEdit frame turns blue
                    // while focused, which looks out of place in a plain editor.
                    let frame = egui::Frame::new()
                        .fill(ui.visuals().text_edit_bg_color())
                        .inner_margin(egui::Margin::symmetric(8, 4));

                    // In Vim command mode a block cursor replaces the thin insertion caret.
                    if app.vim.is_command_mode() {
                        let visuals = ui.visuals_mut();
                        visuals.text_cursor.stroke = egui::Stroke::NONE;
                    }

                    let output = egui::TextEdit::multiline(&mut app.doc.text)
                        .id(crate::app::editor_id())
                        .font(font_id.clone())
                        .desired_width(desired_width)
                        .desired_rows(desired_rows)
                        .frame(frame)
                        .lock_focus(true)
                        .show(ui);

                    if output.response.changed() {
                        app.on_text_changed();
                    }
                    if let Some(range) = output.cursor_range {
                        let sorted = range.as_sorted_char_range();
                        app.note_cursor(sorted.end.0, sorted.end.0 - sorted.start.0);
                        app.editor_cursor_pos = Some(
                            output
                                .galley
                                .pos_from_cursor(range.primary)
                                .translate(output.galley_pos.to_vec2())
                                .min,
                        );
                    }

                    app.editor_rect = Some(output.response.response.rect);
                    app.editor_galley = Some((output.galley.clone(), output.galley_pos));
                    paint_diagnostics(ui, &output, app);
                    paint_vim_cursor(ui, &output, app);

                    if app.reveal_cursor {
                        if let Some(range) = output.cursor_range {
                            let cursor_rect = output
                                .galley
                                .pos_from_cursor(range.primary)
                                .translate(output.galley_pos.to_vec2());
                            ui.scroll_to_rect(cursor_rect, Some(egui::Align::Center));
                        }
                        app.reveal_cursor = false;
                    }

                    output
                })
                .inner;

            if let Some(rect) = gutter_rect {
                paint_gutter(ui, rect, &output, &font_id);
            }
        });
        ui.spacing_mut().item_spacing.x = previous_spacing;
    });
}

fn paint_gutter(
    ui: &egui::Ui,
    rect: egui::Rect,
    output: &egui::text_edit::TextEditOutput,
    font_id: &FontId,
) {
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals();

    painter.rect_filled(rect, 0.0, visuals.faint_bg_color);
    painter.line_segment(
        [rect.right_top(), rect.right_bottom()],
        egui::Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color),
    );

    let color = visuals.weak_text_color();
    let x = rect.right() - 8.0;

    // Only paint the rows that overlap the gutter: a long document scrolled
    // near the bottom should not walk every line above it on each frame.
    let first_visible = output
        .galley
        .rows
        .partition_point(|row| output.galley_pos.y + row.rect().bottom() < rect.top());
    for (index, row) in output.galley.rows.iter().enumerate().skip(first_visible) {
        let row_rect = row.rect();
        let y = output.galley_pos.y + row_rect.top();
        if y > rect.bottom() {
            break;
        }
        if y + row_rect.height() < rect.top() {
            continue;
        }
        painter.text(
            egui::pos2(x, y),
            egui::Align2::RIGHT_TOP,
            (index + 1).to_string(),
            font_id.clone(),
            color,
        );
    }
}

/// Draw a wavy underline under every diagnostic reported by the language server.
fn paint_diagnostics(ui: &egui::Ui, output: &egui::text_edit::TextEditOutput, app: &NotepadApp) {
    let diagnostics = app.lsp.diagnostics();
    if diagnostics.is_empty() {
        return;
    }

    let painter = ui.painter();
    let clip = ui.clip_rect();
    let doc = &app.doc;
    let galley = &output.galley;
    let origin = output.galley_pos.to_vec2();

    for diagnostic in diagnostics {
        let color = match diagnostic.severity {
            1 => ui.visuals().error_fg_color,
            2 => ui.visuals().warn_fg_color,
            _ => ui.visuals().weak_text_color(),
        };

        let first_line = diagnostic.start_line;
        let last_line = diagnostic
            .end_line
            .max(first_line)
            .min(doc.line_count().saturating_sub(1));

        for line in first_line..=last_line {
            let start_char = if line == first_line {
                doc.position_to_char(line, diagnostic.start_col)
            } else {
                doc.line_start_char(line + 1).unwrap_or(0)
            };
            let mut end_char = if line == last_line {
                doc.position_to_char(line, diagnostic.end_col)
            } else {
                doc.line_end_char(line + 1).unwrap_or(start_char)
            };
            if end_char <= start_char {
                let line_end = doc.line_end_char(line + 1).unwrap_or(start_char);
                end_char = (start_char + 1).min(line_end.max(start_char));
            }

            let start = galley
                .pos_from_cursor(CCursor::new(start_char))
                .translate(origin);
            let end = galley
                .pos_from_cursor(CCursor::new(end_char))
                .translate(origin);
            if start.max.y < clip.top() || start.min.y > clip.bottom() {
                continue;
            }

            let y = start.max.y - 1.0;
            let x0 = start.min.x;
            let mut x1 = end.min.x;
            if x1 <= x0 {
                x1 = x0 + 6.0;
            }
            if x0 > clip.right() || x1 < clip.left() {
                continue;
            }

            let mut points = Vec::with_capacity(((x1 - x0) / 2.0) as usize + 2);
            let mut x = x0;
            let mut raised = true;
            while x < x1 {
                points.push(egui::pos2(x, y + if raised { 0.0 } else { 1.4 }));
                x += 2.0;
                raised = !raised;
            }
            painter.add(egui::Shape::line(points, egui::Stroke::new(1.0, color)));
        }
    }
}

/// Paint a Vim-style block cursor in normal and visual modes.
fn paint_vim_cursor(ui: &egui::Ui, output: &egui::text_edit::TextEditOutput, app: &NotepadApp) {
    if !app.vim.is_command_mode() {
        return;
    }
    let Some(range) = output.cursor_range else {
        return;
    };

    let origin = output.galley_pos.to_vec2();
    let start = output
        .galley
        .pos_from_cursor(range.primary)
        .translate(origin);
    let next = output
        .galley
        .pos_from_cursor(CCursor::new(range.primary.index.0 + 1))
        .translate(origin);
    let width = if (next.min.y - start.min.y).abs() < 0.5 && next.min.x > start.min.x {
        next.min.x - start.min.x
    } else {
        start.width().max(5.0)
    };

    let rect = egui::Rect::from_min_size(start.min, egui::vec2(width, start.height()));
    let color = if app.vim.mode == crate::vim::Mode::Visual
        || app.vim.mode == crate::vim::Mode::VisualLine
    {
        ui.visuals().selection.bg_fill.gamma_multiply(0.8)
    } else {
        ui.visuals().selection.bg_fill.gamma_multiply(0.55)
    };
    ui.painter().rect_filled(rect, 0.0, color);
}
