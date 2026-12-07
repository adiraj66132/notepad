use eframe::egui::{self, Key, Modifiers, RichText};
use egui::Modal;

use crate::app::{APP_NAME, Dialog, NotepadApp, OpenWarning, UnsavedChoice};
use crate::ui::theme;

/// FOSS components shipped in the binary, with their license identifiers.
const CREDITS: &[(&str, &str)] = &[
    ("egui / eframe (GUI)", "MIT OR Apache-2.0"),
    ("epaint · emath · ecolor (rendering)", "MIT OR Apache-2.0"),
    ("rfd (native file dialogs)", "MIT"),
    (
        "encoding_rs (text encodings)",
        "Apache-2.0 OR MIT + BSD-3-Clause",
    ),
    ("chardetng (encoding detection)", "Apache-2.0 OR MIT"),
    ("serde / serde_json (settings)", "MIT OR Apache-2.0"),
    ("winresource (Windows resources)", "MIT"),
];

pub fn show(app: &mut NotepadApp, ui: &mut egui::Ui) {
    if app.dialog == Dialog::None {
        return;
    }

    let ctx = ui.ctx().clone();
    let mut dialog = std::mem::replace(&mut app.dialog, Dialog::None);
    let mut restore = true;

    match &mut dialog {
        Dialog::None => {}

        Dialog::Unsaved => {
            let mut choice = None;
            let modal = Modal::new(egui::Id::unique("unsaved_dialog")).show(&ctx, |ui| {
                ui.set_max_width(420.0);
                ui.heading("Save changes?");
                ui.label(format!("{} has unsaved changes.", app.doc.file_name()));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        choice = Some(UnsavedChoice::Save);
                    }
                    if ui.button("Don't Save").clicked() {
                        choice = Some(UnsavedChoice::Discard);
                    }
                    if ui.button("Cancel").clicked() {
                        choice = Some(UnsavedChoice::Cancel);
                    }
                });
            });

            if modal.should_close() && choice.is_none() {
                choice = Some(UnsavedChoice::Cancel);
            }
            if let Some(choice) = choice
                && app.resolve_unsaved(choice)
            {
                restore = false;
            }
        }

        Dialog::ConfirmOpen { path, warning } => {
            let path = path.clone();
            let warning = *warning;
            let mut open_anyway = false;
            let mut cancel = false;

            let modal = Modal::new(egui::Id::unique("confirm_open")).show(&ctx, |ui| {
                ui.set_max_width(480.0);
                ui.heading("Open this file?");
                ui.label(path.display().to_string());
                ui.add_space(4.0);
                match warning {
                    OpenWarning::Binary => {
                        ui.label(
                            "This file contains binary data and may not be a text file. \
                             Opening it as text can scramble its contents if you save.",
                        );
                    }
                    OpenWarning::Large(size) => {
                        ui.label(format!(
                            "This file is {:.1} MB. Very large files can make the editor slow.",
                            size as f64 / (1024.0 * 1024.0)
                        ));
                    }
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Open Anyway").clicked() {
                        open_anyway = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });

            if modal.should_close() && !open_anyway {
                cancel = true;
            }
            if open_anyway {
                app.load_path(path);
                restore = false;
            } else if cancel {
                restore = false;
            }
        }

        Dialog::Error { title, message } => {
            let mut close = false;
            let modal = Modal::new(egui::Id::unique("error_dialog")).show(&ctx, |ui| {
                ui.set_max_width(520.0);
                ui.heading(title.as_str());
                ui.add_space(4.0);
                ui.label(message.as_str());
                ui.add_space(8.0);
                if ui.button("OK").clicked() {
                    close = true;
                }
            });
            if close || modal.should_close() {
                restore = false;
            }
        }

        Dialog::GotoLine {
            input,
            error,
            focus,
        } => {
            let mut submit = false;
            let mut cancel = false;

            let modal = Modal::new(egui::Id::unique("goto_dialog")).show(&ctx, |ui| {
                ui.set_max_width(320.0);
                ui.heading("Go to line");
                let response = ui.add(
                    egui::TextEdit::singleline(input)
                        .id(egui::Id::unique("goto_input"))
                        .desired_width(120.0)
                        .hint_text("Line number")
                        .frame(theme::text_edit_frame(ui, egui::Id::unique("goto_input")))
                        .return_key(None),
                );
                if *focus {
                    response.request_focus();
                    *focus = false;
                }
                if let Some(error) = error {
                    ui.colored_label(ui.visuals().error_fg_color, error.as_str());
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Go").clicked() {
                        submit = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });

            if ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter)) {
                submit = true;
            }
            if modal.should_close() && !submit {
                cancel = true;
            }

            if submit {
                match input.trim().parse::<usize>() {
                    Ok(line) if app.goto_line(line) => restore = false,
                    _ => {
                        *error = Some(format!(
                            "Enter a line between 1 and {}.",
                            app.doc.line_count()
                        ));
                    }
                }
            } else if cancel {
                restore = false;
            }
        }

        Dialog::About => {
            let mut close = false;
            let modal = Modal::new(egui::Id::unique("about_dialog")).show(&ctx, |ui| {
                ui.set_max_width(460.0);
                ui.heading(APP_NAME);
                ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
                ui.add_space(4.0);
                ui.label("A small, fast text editor for Windows.");
                ui.label("Built with Rust and egui.");
                ui.add_space(10.0);
                ui.strong("Open-source credits");
                ui.label(
                    RichText::new("Notepad is free software under the MIT license and is built with free and open-source software:")
                        .weak()
                        .small(),
                );
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .max_height(170.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for (name, license) in CREDITS {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(*name).strong());
                                ui.weak(format!("— {license}"));
                            });
                        }
                    });
                ui.add_space(10.0);
                if ui.button("Close").clicked() {
                    close = true;
                }
            });
            if close || modal.should_close() {
                restore = false;
            }
        }
    }

    if restore {
        app.dialog = dialog;
    }
}
