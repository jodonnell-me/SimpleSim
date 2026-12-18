//! The window's panels. Each submodule draws one part of the layout from
//! [`crate::app::SimpleSimApp`]; the contents they show come from the pure modules.

use egui::Color32;

use crate::status::Health;

pub mod free_parts;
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
