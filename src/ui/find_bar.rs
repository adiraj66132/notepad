use eframe::egui::{self, Key, Modifiers};

use crate::app::NotepadApp;
use crate::ui::theme;

fn query_id() -> egui::Id {
    egui::Id::unique("find_query")
}

fn replace_id() -> egui::Id {
    egui::Id::unique("find_replace")
}

pub fn show(app: &mut NotepadApp, ui: &mut egui::Ui) {
    if !app.find.open {
        return;
    }

    app.refresh_find_matches();
    let total = app.find.matches.len();

    let frame = egui::Frame::new()
        .fill(ui.visuals().widgets.noninteractive.bg_fill)
        .inner_margin(egui::Margin::symmetric(10, 4));

    let response = egui::Panel::top("find_bar").frame(frame).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(if app.find.replace_open {
                "Replace"
            } else {
                "Find"
            });

            let response = ui.add(
                egui::TextEdit::singleline(&mut app.find.query)
                    .id(query_id())
                    .desired_width(220.0)
                    .hint_text("Search")
                    .frame(theme::text_edit_frame(ui, query_id()))
                    .return_key(None),
            );
            if response.changed() {
                app.find.dirty = true;
                app.find.last_match = None;
            }
            if app.find.focus_query {
                response.request_focus();
                app.find.focus_query = false;
            }

            if ui.button("Prev").clicked() {
                app.find_next(false);
            }
            if ui.button("Next").clicked() {
                app.find_next(true);
            }

            if ui.checkbox(&mut app.find.case_sensitive, "Aa").changed() {
                app.find.dirty = true;
                app.find.last_match = None;
            }

            if total == 0 {
                if app.find.query.is_empty() {
                    ui.weak("Type to search");
                } else {
                    ui.weak("No matches");
                }
            } else {
                let current = app.find.last_match.map_or(0, |i| i + 1);
                ui.weak(format!("{current} of {total}"));
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Close").clicked() {
                    app.close_find();
                }
            });
        });

        if app.find.replace_open {
            ui.horizontal(|ui| {
                ui.label("With");
                ui.add(
                    egui::TextEdit::singleline(&mut app.find.replacement)
                        .id(replace_id())
                        .desired_width(220.0)
                        .hint_text("Replacement")
                        .frame(theme::text_edit_frame(ui, replace_id()))
                        .return_key(None),
                );
                if ui.button("Replace").clicked() {
                    app.replace_current();
                }
                if ui.button("Replace All").clicked() {
                    app.replace_all();
                }
            });
        }
    });

    // Thin separator below the find bar.
    let rect = response.response.rect;
    let stroke = egui::Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color);
    ui.painter()
        .hline(rect.x_range(), rect.bottom() - 0.5, stroke);

    let escape = app.dialog == crate::app::Dialog::None
        && ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
    if escape {
        app.close_find();
        return;
    }

    let query_focused = ui.memory(|memory| memory.has_focus(query_id()));
    let replace_focused = ui.memory(|memory| memory.has_focus(replace_id()));
    if query_focused || replace_focused {
        let enter = ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter));
        if enter {
            if app.find.replace_open && replace_focused {
                app.replace_current();
            } else {
                app.find_next(true);
            }
        }
    }
}
