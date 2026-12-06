use eframe::egui::{self, RichText};

use crate::app::NotepadApp;

/// Floating hover documentation from the language server.
pub fn show(app: &NotepadApp, ui: &mut egui::Ui) {
    let Some(hover) = &app.lsp.hover else {
        return;
    };

    let screen = ui.ctx().content_rect();
    let width = 480.0f32.min(screen.width() - 16.0);
    let mut position = hover.pos + egui::vec2(16.0, 20.0);

    if position.x + width > screen.right() {
        position.x = (hover.pos.x - width - 16.0).max(screen.left() + 4.0);
    }
    if position.y + 200.0 > screen.bottom() {
        position.y = (hover.pos.y - 200.0).max(screen.top() + 4.0);
    }

    egui::Area::new(egui::Id::unique("lsp_hover_popup"))
        .order(egui::Order::Tooltip)
        .fixed_pos(position)
        .interactable(false)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_max_width(width);
                ui.label(RichText::new(&hover.text).monospace().size(12.0));
            });
        });
}
