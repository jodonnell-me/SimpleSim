//! The window's panels. Each submodule draws one part of the layout from
//! [`crate::app::SimpleSimApp`]; the contents they show come from the pure modules.

use egui::Color32;

use crate::status::Health;

pub mod agent_tab;
pub mod agent_toast;
pub mod connector_marks;
pub mod corner_cube;
pub mod draw_plane;
pub mod error_estimate;
pub mod explode_slider;
pub mod free_parts;
pub mod heads_up_row;
pub mod iso_panel;
pub mod keys_tab;
pub mod kind_icons;
pub mod material_bands;
pub mod materials_tab;
pub mod parts_tree;
pub mod profile_question;
pub mod quick_access;
pub mod report_window;
pub mod results_assembly;
pub mod results_component;
pub mod results_extra;
pub mod results_tab;
pub mod results_thin;
pub mod right_panel;
pub mod section_panel;
pub mod settings_window;
pub mod spin_button;
pub mod start_page;
pub mod status_strip;
pub mod study_drag;
pub mod study_fold;
pub mod study_links;
pub mod study_manager;
pub mod thin_tree;
pub mod toolbar;
pub mod top_right;
pub mod tree_clicks;
pub mod viewport;
pub mod work_tree;

/// The layer order of the panels and the cube that sit on the 3D view (corner cube, Section
/// and Iso / clip panels). Windows (Help, Settings, Diagram ...) are `Order::Middle`, so
/// these must be below that: just above the central panel (also `Background`, drawn first)
/// and below every window. Guided tours and tooltips stay above everything.
pub const VIEW_OVERLAY_ORDER: egui::Order = egui::Order::Background;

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
    #![allow(clippy::unwrap_used)]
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
        // Switching the theme keeps both of them square.
        for first in [Theme::Light, Theme::Dark, Theme::Light] {
            ctx.set_theme(first);
            super::square_corners(&ctx);
            for theme in [Theme::Dark, Theme::Light] {
                let v = ctx.style_of(theme).visuals.clone();
                assert_eq!(v.window_corner_radius, CornerRadius::ZERO);
                assert_eq!(v.menu_corner_radius, CornerRadius::ZERO);
                assert_eq!(v.widgets.inactive.corner_radius, CornerRadius::ZERO);
            }
            assert_eq!(
                ctx.global_style().visuals.window_corner_radius,
                CornerRadius::ZERO
            );
        }
    }

    /// Guard: no painter call in this crate draws a rectangle with a literal corner
    /// radius other than 0 (square corners everywhere, owner decision 2026-12-18).
    #[test]
    fn no_rectangle_is_drawn_with_a_rounded_corner() {
        fn files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    files(&path, out);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    out.push(path);
                }
            }
        }
        // The text of the argument after the first top-level comma of a call.
        fn second_argument(after_paren: &str) -> Option<&str> {
            let mut depth = 0i32;
            let mut start = None;
            for (i, c) in after_paren.char_indices() {
                match c {
                    '(' | '[' | '{' => depth += 1,
                    ')' | ']' | '}' => {
                        if depth == 0 {
                            return start.map(|s| &after_paren[s..i]);
                        }
                        depth -= 1;
                    }
                    ',' if depth == 0 => match start {
                        None => start = Some(i + 1),
                        Some(s) => return Some(&after_paren[s..i]),
                    },
                    _ => {}
                }
            }
            None
        }
        let mut all = Vec::new();
        files(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut all,
        );
        let mut bad = Vec::new();
        for path in all {
            // This file mentions the calls in its own text.
            if path.ends_with("layout/mod.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for call in [".rect(", ".rect_filled(", ".rect_stroke("] {
                for (at, _) in text.match_indices(call) {
                    let rest = &text[at + call.len()..];
                    if let Some(arg) = second_argument(rest)
                        && let Ok(radius) = arg.trim().parse::<f32>()
                        && radius != 0.0
                    {
                        bad.push(format!("{}: {call}.. {radius}", path.display()));
                    }
                }
            }
            for (at, _) in text.match_indices(".corner_radius(") {
                let rest = &text[at + ".corner_radius(".len()..];
                if let Some(end) = rest.find(')')
                    && let Ok(radius) = rest[..end].trim().parse::<f32>()
                    && radius != 0.0
                {
                    bad.push(format!("{}: corner_radius({radius})", path.display()));
                }
            }
        }
        assert!(bad.is_empty(), "rounded corners: {bad:#?}");
    }
}
