//! Shared visual language for the app: corner radii and interaction states.
//!
//! The UI uses square corners throughout (radius 0), like the classic
//! Notepad: menus, dialogs, tooltips, buttons, fields and hover highlights
//! are all sharp-edged. `concentric_radius` is kept so any future radius
//! still stays consistent across nested surfaces.

use eframe::egui::{self, Color32, CornerRadius, Margin, Stroke};

/// Radius of the outermost surfaces (menus, dialogs, tooltips).
pub const OUTER_RADIUS: u8 = 0;

/// Radius used by controls: buttons, menu highlights and text fields.
pub const INNER_RADIUS: u8 = 0;

/// Inset between a menu's edge and its items.
pub const MENU_INSET: u8 = 6;

const _: () = assert!(concentric_radius(OUTER_RADIUS, MENU_INSET) == INNER_RADIUS);

/// Radius an inner surface needs to stay concentric with an outer one.
pub const fn concentric_radius(outer: u8, inset: u8) -> u8 {
    outer.saturating_sub(inset)
}

/// Apply the app-wide style to both the light and dark themes.
pub fn apply(ctx: &egui::Context) {
    ctx.all_styles_mut(|style| {
        style.animation_time = 0.14;
        style.spacing.menu_margin = Margin::same(MENU_INSET as i8);
        style.spacing.button_padding = egui::vec2(8.0, 3.0);

        // Desktop-style scrollbars: always visible, reserve their space, and
        // stay a comfortable width instead of the thin floating overlay.
        style.spacing.scroll = egui::style::ScrollStyle::solid();
        style.spacing.scroll.bar_width = 10.0;
        style.spacing.scroll.bar_inner_margin = 2.0;
        style.spacing.scroll.bar_outer_margin = 2.0;

        let visuals = &mut style.visuals;
        visuals.window_corner_radius = CornerRadius::same(OUTER_RADIUS);
        visuals.menu_corner_radius = CornerRadius::same(OUTER_RADIUS);

        // Interactive widgets share one radius, so hover highlights inside a
        // menu are concentric with the menu's own corners.
        for widget in [
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
            &mut visuals.widgets.open,
        ] {
            widget.corner_radius = CornerRadius::same(INNER_RADIUS);
            widget.expansion = 0.0;
            // Keep text weight (and therefore layout) stable across states.
            widget.fg_stroke.width = 1.0;
        }

        // Flat hover/press feedback: change the fill, don't draw an outline.
        visuals.widgets.hovered.bg_stroke = Stroke::NONE;
        visuals.widgets.active.bg_stroke = Stroke::NONE;
        visuals.widgets.open.bg_stroke = Stroke::NONE;

        if visuals.dark_mode {
            visuals.widgets.hovered.weak_bg_fill = Color32::from_gray(66);
            visuals.widgets.active.weak_bg_fill = Color32::from_gray(44);
        } else {
            visuals.widgets.hovered.weak_bg_fill = Color32::from_gray(219);
            visuals.widgets.active.weak_bg_fill = Color32::from_gray(202);
        }
    });
}

/// A flat, square frame for single-line text fields.
///
/// Fields keep a subtle hover/focus ring so they still read as interactive,
/// while the main editor stays completely flat.
pub fn text_edit_frame(ui: &egui::Ui, id: egui::Id) -> egui::Frame {
    let focused = ui.memory(|memory| memory.has_focus(id));
    let hovered = ui
        .ctx()
        .read_response(id)
        .is_some_and(|response| response.hovered());

    let stroke = if focused {
        Stroke::new(1.0, ui.visuals().selection.stroke.color)
    } else if hovered {
        ui.visuals().widgets.noninteractive.bg_stroke
    } else {
        Stroke::NONE
    };

    egui::Frame::new()
        .fill(ui.visuals().text_edit_bg_color())
        .inner_margin(Margin::symmetric(8, 3))
        .corner_radius(CornerRadius::same(INNER_RADIUS))
        .stroke(stroke)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_frame(
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        button_rect: &mut egui::Rect,
    ) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(320.0, 200.0),
            )),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                *button_rect = ui.add(egui::Button::new("Hover me")).rect;
            });
        });
        output.textures_delta.clear();
        output
    }

    #[test]
    fn concentric_radius_keeps_curves_parallel() {
        assert_eq!(concentric_radius(OUTER_RADIUS, MENU_INSET), INNER_RADIUS);
        assert_eq!(concentric_radius(12, 6), 6);
        assert_eq!(concentric_radius(6, 6), 0);
        // Never underflow for a big inset in a tiny container.
        assert_eq!(concentric_radius(4, 8), 0);
    }
    #[test]
    fn both_themes_share_the_same_radii() {
        let ctx = egui::Context::default();
        apply(&ctx);

        for theme in [egui::Theme::Dark, egui::Theme::Light] {
            let style = ctx.style_of(theme);
            assert_eq!(style.spacing.menu_margin, Margin::same(MENU_INSET as i8));
            assert!(!style.spacing.scroll.floating);
            assert_eq!(style.spacing.scroll.bar_width, 10.0);
            assert_eq!(style.spacing.button_padding, egui::vec2(8.0, 3.0));
            assert_eq!(
                style.visuals.menu_corner_radius,
                CornerRadius::same(OUTER_RADIUS)
            );
            assert_eq!(
                style.visuals.window_corner_radius,
                CornerRadius::same(OUTER_RADIUS)
            );
            for widget in [
                style.visuals.widgets.inactive,
                style.visuals.widgets.hovered,
                style.visuals.widgets.active,
                style.visuals.widgets.open,
            ] {
                assert_eq!(widget.corner_radius, CornerRadius::same(INNER_RADIUS));
            }
        }
    }

    #[test]
    fn hovered_button_is_painted_with_the_inner_radius() {
        let ctx = egui::Context::default();
        apply(&ctx);
        ctx.set_theme(egui::Theme::Dark);

        let mut button_rect = egui::Rect::NOTHING;
        // First frame lays the button out; the next one moves the pointer onto
        // it and the third paints the settled hover state.
        run_frame(&ctx, Vec::new(), &mut button_rect);
        let center = button_rect.center();
        run_frame(
            &ctx,
            vec![egui::Event::PointerMoved(center)],
            &mut button_rect,
        );
        let output = run_frame(
            &ctx,
            vec![egui::Event::PointerMoved(center)],
            &mut button_rect,
        );

        let hovered_fill = ctx.global_style().visuals.widgets.hovered.weak_bg_fill;
        let background = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect)
                    if rect.fill == hovered_fill && rect.rect.contains(center) =>
                {
                    Some(rect)
                }
                _ => None,
            })
            .expect("hovered button should paint a background");

        assert_eq!(
            background.corner_radius,
            CornerRadius::same(INNER_RADIUS),
            "hover highlight must match the menu/button rounding"
        );
    }
}
