use eframe::egui::{self, RichText};

use crate::app::NotepadApp;
use crate::ui::theme;

pub fn show(app: &mut NotepadApp, ui: &mut egui::Ui) {
    egui::Panel::bottom("status_bar").show(ui, |ui| {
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
                    .fill(ui.visuals().widgets.noninteractive.bg_fill)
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

            let toast = app.current_toast().map(str::to_owned);
            let diagnostics = app.lsp.diagnostics().to_vec();
            let errors = diagnostics.iter().filter(|d| d.severity == 1).count();
            let warnings = diagnostics.iter().filter(|d| d.severity == 2).count();
            let lsp_status = app.lsp.status.clone();
            let lsp_error = app.lsp.error.clone();
            let has_server = app.lsp.server_name().is_some();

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
                    let detail = diagnostics
                        .iter()
                        .take(8)
                        .map(|diagnostic| {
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
                            format!(
                                "{}:{}: {severity}: {source}{}",
                                diagnostic.start_line + 1,
                                diagnostic.start_col + 1,
                                diagnostic.message
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    ui.label(RichText::new(summary).small().color(color))
                        .on_hover_text(detail);
                }

                if has_server || lsp_error.is_some() {
                    ui.separator();
                    let response = ui.weak(&lsp_status);
                    if let Some(error) = lsp_error {
                        response.on_hover_text(error);
                    }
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
