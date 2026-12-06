use eframe::egui::{self, FontId, TextStyle};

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
        let char_width = ui
            .ctx()
            .fonts_mut(|fonts| fonts.glyph_width(&font_id, '0'));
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
                    }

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

    painter.rect_filled(rect, 0.0, visuals.extreme_bg_color);
    painter.line_segment(
        [rect.right_top(), rect.right_bottom()],
        egui::Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color),
    );

    let color = visuals.weak_text_color();
    let x = rect.right() - 8.0;

    for (index, row) in output.galley.rows.iter().enumerate() {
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
