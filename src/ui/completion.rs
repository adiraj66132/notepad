use eframe::egui::{self, Button, RichText};

use crate::app::NotepadApp;

/// Popup listing the completion items returned by the language server.
pub fn show(app: &mut NotepadApp, ui: &mut egui::Ui) {
    let matches = app.completion_matches();
    if matches.is_empty() {
        if app.lsp.completion.is_some() {
            app.lsp.dismiss_completion();
        }
        return;
    }

    let Some(popup) = &app.lsp.completion else {
        return;
    };
    let selected = popup.selected.min(matches.len() - 1);

    let screen = ui.ctx().content_rect();
    let anchor = app
        .editor_cursor_pos
        .unwrap_or_else(|| screen.center() - egui::vec2(160.0, 12.0));
    let width = 380.0f32.min((screen.right() - anchor.x - 8.0).max(240.0));

    let mut position = anchor + egui::vec2(0.0, 22.0);
    if position.y + 220.0 > screen.bottom() {
        position.y = (anchor.y - 220.0).max(screen.top() + 4.0);
    }
    position.x = position
        .x
        .clamp(screen.left() + 4.0, screen.right() - width - 4.0);

    let mut clicked = None;
    egui::Area::new(egui::Id::unique("lsp_completion_popup"))
        .order(egui::Order::Foreground)
        .fixed_pos(position)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(width);
                egui::ScrollArea::vertical()
                    .max_height(240.0)
                    .show(ui, |ui| {
                        for (visible, &item_index) in matches.iter().enumerate() {
                            let item = &popup.items[item_index];
                            let label = if item.detail.is_empty() {
                                item.label.clone()
                            } else {
                                format!("{}    {}", item.label, item.detail)
                            };
                            let response = ui.add(
                                Button::selectable(
                                    visible == selected,
                                    RichText::new(label).monospace(),
                                )
                                .min_size(egui::vec2(ui.available_width(), 0.0)),
                            );
                            if response.clicked() {
                                clicked = Some(item_index);
                            }
                            if visible == selected {
                                response.scroll_to_me(None);
                            }
                        }
                    });
            });
        });

    if let Some(index) = clicked {
        app.apply_completion(index);
    }
}
