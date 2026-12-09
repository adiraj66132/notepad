use eframe::egui::{self, Button};

use crate::app::{Action, Dialog, NotepadApp};
use crate::settings::ThemeMode;

pub fn show(app: &mut NotepadApp, ui: &mut egui::Ui) {
    let frame = egui::Frame::new()
        .fill(ui.visuals().panel_fill)
        .inner_margin(egui::Margin::symmetric(8, 2));

    let response = egui::Panel::top("menu_bar").frame(frame).show(ui, |ui| {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if item(ui, "New", "Ctrl+N") {
                    ui.close();
                    app.request_action(Action::New);
                }
                if item(ui, "Open...", "Ctrl+O") {
                    ui.close();
                    app.request_action(Action::OpenDialog);
                }
                recent_files_menu(app, ui);
                ui.separator();
                if item(ui, "Save", "Ctrl+S") {
                    ui.close();
                    app.request_action(Action::Save);
                }
                if item(ui, "Save As...", "Ctrl+Shift+S") {
                    ui.close();
                    app.request_action(Action::SaveAs);
                }
                ui.separator();
                if item(ui, "Exit", "Alt+F4") {
                    ui.close();
                    app.request_action(Action::Close);
                }
            });

            ui.menu_button("Edit", |ui| {
                if item(ui, "Undo", "Ctrl+Z") {
                    ui.close();
                    app.undo();
                }
                if item(ui, "Redo", "Ctrl+Y") {
                    ui.close();
                    app.redo();
                }
                ui.separator();
                if item(ui, "Find...", "Ctrl+F") {
                    ui.close();
                    app.open_find(false);
                }
                if item(ui, "Replace...", "Ctrl+H") {
                    ui.close();
                    app.open_find(true);
                }
                if item(ui, "Find Next", "F3") {
                    ui.close();
                    app.find_next(true);
                }
                if item(ui, "Find Previous", "Shift+F3") {
                    ui.close();
                    app.find_next(false);
                }
                ui.separator();
                if item(ui, "Go to Line...", "Ctrl+G") {
                    ui.close();
                    app.dialog = Dialog::GotoLine {
                        input: String::new(),
                        error: None,
                        focus: true,
                    };
                }
                if item(ui, "Complete", "Ctrl+Space") {
                    ui.close();
                    app.request_completion();
                }
                ui.separator();
                if item(ui, "Select All", "Ctrl+A") {
                    ui.close();
                    let end = app.doc.char_count();
                    app.select_range(0, end);
                }
            });

            ui.menu_button("View", |ui| {
                if ui.checkbox(&mut app.wrap, "Word wrap").changed() {
                    app.persist_settings();
                }
                ui.separator();
                if item(ui, "Zoom In", "Ctrl++") {
                    ui.close();
                    app.set_zoom(app.zoom * 1.1);
                }
                if item(ui, "Zoom Out", "Ctrl+-") {
                    ui.close();
                    app.set_zoom(app.zoom / 1.1);
                }
                if item(ui, "Reset Zoom", "Ctrl+0") {
                    ui.close();
                    app.set_zoom(1.0);
                }
                ui.separator();
                theme_menu(app, ui);
            });

            ui.menu_button("Help", |ui| {
                if item(ui, "About Notepad", "") {
                    ui.close();
                    app.dialog = Dialog::About;
                }
            });
        });
    });

    // Thin separator below the menu, so the editing surface reads as its own area.
    let rect = response.response.rect;
    let stroke = egui::Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color);
    ui.painter()
        .hline(rect.x_range(), rect.bottom() - 0.5, stroke);
}

fn item(ui: &mut egui::Ui, label: &str, shortcut: &str) -> bool {
    let button = if shortcut.is_empty() {
        Button::new(label)
    } else {
        Button::new(label).shortcut_text(shortcut)
    };
    ui.add(button).clicked()
}

fn recent_files_menu(app: &mut NotepadApp, ui: &mut egui::Ui) {
    if app.settings.recent.is_empty() {
        return;
    }

    ui.menu_button("Open Recent", |ui| {
        let recent = app.settings.recent.clone();
        for path in recent {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            let response = ui.add(Button::new(name));
            response.clone().on_hover_text(path.display().to_string());
            if response.clicked() {
                ui.close();
                app.request_action(Action::OpenPath(path.clone()));
            }
        }
        ui.separator();
        if ui.button("Clear list").clicked() {
            ui.close();
            app.settings.recent.clear();
            app.persist_settings();
        }
    });
}

fn theme_menu(app: &mut NotepadApp, ui: &mut egui::Ui) {
    let mut theme = app.settings.theme;
    ui.menu_button("Theme", |ui| {
        ui.selectable_value(&mut theme, ThemeMode::System, "System");
        ui.selectable_value(&mut theme, ThemeMode::Dark, "Dark");
        ui.selectable_value(&mut theme, ThemeMode::Light, "Light");
    });
    if theme != app.settings.theme {
        app.settings.theme = theme;
        app.apply_theme();
        app.persist_settings();
    }
}
