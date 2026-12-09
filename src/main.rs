#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod document;
mod file_io;
mod file_kind;
mod lsp;
mod settings;
mod ui;
mod vim;

use std::path::PathBuf;

use eframe::egui;

fn main() -> eframe::Result {
    let initial_path = std::env::args_os().nth(1).map(PathBuf::from);
    let settings = settings::Settings::load();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Notepad")
        .with_app_id("notepad")
        .with_icon(egui::IconData {
            rgba: include_bytes!("../assets/notepad.rgba").to_vec(),
            width: 256,
            height: 256,
        })
        .with_inner_size([settings.window.width, settings.window.height])
        .with_min_inner_size([480.0, 320.0])
        .with_maximized(settings.window.maximized);

    if settings.window.has_position {
        viewport = viewport.with_position([settings.window.x, settings.window.y]);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "notepad",
        options,
        Box::new(move |cc| Ok(Box::new(app::NotepadApp::new(cc, settings, initial_path)))),
    )
}
