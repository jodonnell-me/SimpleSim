//! The window's panels. Each submodule draws one part of the layout from
//! [`crate::app::SimpleSimApp`]; the contents they show come from the pure modules.

use egui::Color32;

use crate::status::Health;

pub mod materials_tab;
pub mod quick_access;
pub mod results_tab;
pub mod right_panel;
pub mod section_panel;
pub mod spin_button;
pub mod status_strip;
pub mod study_drag;
pub mod study_manager;
pub mod toolbar;
pub mod viewport;
pub mod work_tree;

/// Hover text for buttons that arrive in a later version.
pub const COMING_LATER: &str = "Coming in a later version";

/// Makes every corner square (owner decision 2026-12-18): buttons in all states, text
/// boxes, combo boxes, tabs, menus, popups, tooltips and windows, in Dark and Light mode.
/// Does nothing when the corners are square already, so it is cheap to call every frame.
pub fn square_corners(ctx: &egui::Context) {
    let square = |s: &egui::Style| {
        let v = &s.visuals;
        let w = &v.widgets;
        [
            &w.noninteractive,
            &w.inactive,
            &w.hovered,
            &w.active,
            &w.open,
        ]
        .iter()
        .all(|x| x.corner_radius == egui::CornerRadius::ZERO)
            && v.window_corner_radius == egui::CornerRadius::ZERO
            && v.menu_corner_radius == egui::CornerRadius::ZERO
    };
    if square(&ctx.style_of(egui::Theme::Dark)) && square(&ctx.style_of(egui::Theme::Light)) {
        return;
    }
    ctx.all_styles_mut(|s| {
        let w = &mut s.visuals.widgets;
        for x in [
            &mut w.noninteractive,
            &mut w.inactive,
            &mut w.hovered,
            &mut w.active,
            &mut w.open,
        ] {
            x.corner_radius = egui::CornerRadius::ZERO;
        }
        s.visuals.window_corner_radius = egui::CornerRadius::ZERO;
        s.visuals.menu_corner_radius = egui::CornerRadius::ZERO;
    });
}

/// Colour of the ✓ mark (ready).
pub fn ready_color(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(120, 200, 130)
    } else {
        Color32::from_rgb(30, 130, 60)
    }
}

/// Colour of the ⚠ mark (needs attention).
pub fn attention_color(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(240, 180, 80)
    } else {
        Color32::from_rgb(180, 110, 0)
    }
}

/// The mark for a health value, with its colour: ✓ or ⚠.
pub fn health_mark(health: Health, dark: bool) -> (&'static str, Color32) {
    match health {
        Health::Ready => (egui_phosphor::regular::CHECK_CIRCLE, ready_color(dark)),
        Health::NeedsAttention => (egui_phosphor::regular::WARNING, attention_color(dark)),
    }
}

#[cfg(test)]
mod square_tests {
    use egui::{CornerRadius, Theme};

    #[test]
    fn every_corner_is_square_in_dark_and_light() {
        let ctx = egui::Context::default();
        super::square_corners(&ctx);
        for theme in [Theme::Dark, Theme::Light] {
            let v = ctx.style_of(theme).visuals.clone();
            let w = &v.widgets;
            for x in [
                &w.noninteractive,
                &w.inactive,
                &w.hovered,
                &w.active,
                &w.open,
            ] {
                assert_eq!(x.corner_radius, CornerRadius::ZERO, "{theme:?}");
            }
            assert_eq!(v.window_corner_radius, CornerRadius::ZERO);
            assert_eq!(v.menu_corner_radius, CornerRadius::ZERO);
        }
        // Switching the theme keeps them square.
        ctx.set_theme(Theme::Light);
        assert_eq!(
            ctx.global_style().visuals.window_corner_radius,
            CornerRadius::ZERO
        );
    }
}
