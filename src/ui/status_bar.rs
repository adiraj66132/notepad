use eframe::egui;

use crate::app::NotepadApp;

pub fn show(app: &mut NotepadApp, ui: &mut egui::Ui) {
    egui::Panel::bottom("status_bar").show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(format!("Ln {}, Col {}", app.cursor_line, app.cursor_col));
            ui.separator();

            if app.selection_chars > 0 {
                ui.label(format!(
                    "{} selected",
                    format_count(app.selection_chars)
                ));
                ui.separator();
            }

            ui.label(format!("{} chars", format_count(app.doc.char_count())));
            ui.separator();
            ui.label(format!("{} lines", format_count(app.doc.line_count())));
            ui.separator();
            ui.label(app.kind.label());

            let toast = app.current_toast().map(str::to_owned);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(message) = toast {
                    ui.label(message);
                } else {
                    ui.weak(format!(
                        "{}  |  {}  |  {}",
                        app.doc.encoding.label(),
                        app.doc.eol.label(),
                        if app.wrap { "Wrap" } else { "No wrap" }
                    ));
                }
            });
        });
    });
}

fn format_count(value: usize) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, c) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}
