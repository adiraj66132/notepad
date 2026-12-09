use eframe::egui::{self, RichText};

use crate::app::NotepadApp;
use crate::ui::theme;

pub fn show(app: &NotepadApp, ui: &mut egui::Ui) {
    let frame = egui::Frame::new()
        .fill(ui.visuals().widgets.noninteractive.bg_fill)
        .inner_margin(egui::Margin::symmetric(10, 4));

    let response = egui::Panel::bottom("status_bar")
        .frame(frame)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(format!("Ln {}, Col {}", app.cursor_line, app.cursor_col));
                ui.separator();

                if app.vim.enabled {
                    let (label, color) = match app.vim.mode {
                        crate::vim::Mode::Normal => {
                            (app.vim.mode.label(), ui.visuals().strong_text_color())
                        }
                        crate::vim::Mode::Insert => {
                            (app.vim.mode.label(), egui::Color32::from_rgb(76, 175, 96))
                        }
                        crate::vim::Mode::Visual | crate::vim::Mode::VisualLine => {
                            (app.vim.mode.label(), egui::Color32::from_rgb(224, 158, 50))
                        }
                    };
                    egui::Frame::new()
                        .fill(ui.visuals().faint_bg_color)
                        .corner_radius(egui::CornerRadius::same(theme::INNER_RADIUS))
                        .inner_margin(egui::Margin::symmetric(6, 1))
                        .show(ui, |ui| {
                            ui.label(RichText::new(label).small().strong().color(color));
                        });
                    if let Some(pending) = app.vim.pending_label() {
                        ui.label(RichText::new(pending).small().weak());
                    }
                    ui.separator();
                }

                if app.selection_chars > 0 {
                    ui.label(format!("{} selected", format_count(app.selection_chars)));
                    ui.separator();
                }

                ui.label(format!("{} chars", format_count(app.doc.char_count())));
                ui.separator();
                ui.label(format!("{} lines", format_count(app.doc.line_count())));
                ui.separator();
                ui.label(app.kind.label());

                let diagnostics = app.lsp.diagnostics();
                let errors = diagnostics.iter().filter(|d| d.severity == 1).count();
                let warnings = diagnostics.iter().filter(|d| d.severity == 2).count();

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(message) = app.current_toast() {
                        ui.label(RichText::new(message).small());
                    } else {
                        ui.label(
                            RichText::new(format!(
                                "{}  |  {}  |  {}",
                                app.doc.encoding.label(),
                                app.doc.eol.label(),
                                if app.wrap { "Wrap" } else { "No wrap" }
                            ))
                            .small()
                            .weak(),
                        );
                    }

                    if errors > 0 || warnings > 0 {
                        ui.separator();
                        let color = if errors > 0 {
                            ui.visuals().error_fg_color
                        } else {
                            ui.visuals().warn_fg_color
                        };
                        let summary = format!(
                            "{errors} error{}, {warnings} warning{}",
                            if errors == 1 { "" } else { "s" },
                            if warnings == 1 { "" } else { "s" }
                        );
                        ui.label(RichText::new(summary).small().color(color))
                            .on_hover_ui(|ui| {
                                ui.set_max_width(560.0);
                                for diagnostic in diagnostics.iter().take(8) {
                                    let severity = match diagnostic.severity {
                                        1 => "error",
                                        2 => "warning",
                                        _ => "info",
                                    };
                                    let source = if diagnostic.source.is_empty() {
                                        String::new()
                                    } else {
                                        format!("[{}] ", diagnostic.source)
                                    };
                                    ui.label(
                                        RichText::new(format!(
                                            "{}:{}: {severity}: {source}{}",
                                            diagnostic.start_line + 1,
                                            diagnostic.start_col + 1,
                                            diagnostic.message
                                        ))
                                        .small(),
                                    );
                                }
                            });
                    }

                    if app.lsp.server_name().is_some() || app.lsp.error.is_some() {
                        ui.separator();
                        let response = ui.label(RichText::new(&app.lsp.status).small().weak());
                        if let Some(error) = &app.lsp.error {
                            response.on_hover_text(error);
                        }
                    }
                });
            });
        });

    // Thin separator above the status bar, like the classic Windows status bar.
    let rect = response.response.rect;
    let stroke = egui::Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color);
    ui.painter().hline(rect.x_range(), rect.top() + 0.5, stroke);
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
