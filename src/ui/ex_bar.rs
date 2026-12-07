use eframe::egui::{self, RichText};

use crate::app::NotepadApp;

/// Bottom-left command-line bar for Vim Ex commands (`:wq`, `:q!`, ...).
pub fn show(app: &NotepadApp, ui: &mut egui::Ui) {
    let Some(input) = app.vim.command_line() else {
        return;
    };

    let screen = ui.ctx().content_rect();
    let position = egui::pos2(screen.left() + 8.0, screen.bottom() - 42.0);

    egui::Area::new(egui::Id::unique("vim_command_line"))
        .order(egui::Order::Foreground)
        .fixed_pos(position)
        .interactable(false)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(":").strong());
                    ui.label(RichText::new(input).monospace().size(14.0));

                    // Block caret at the end of the typed command.
                    let painter = ui.painter();
                    let rect = ui.min_rect();
                    painter.rect_filled(
                        egui::Rect::from_min_max(
                            egui::pos2(rect.max.x - 1.0, rect.top() + 2.0),
                            egui::pos2(rect.max.x + 1.0, rect.bottom() - 2.0),
                        ),
                        0.0,
                        ui.visuals().text_cursor.stroke.color,
                    );
                });
            });
        });
}
