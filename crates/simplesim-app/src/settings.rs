//! Window settings that are remembered between runs (saved by eframe next to the app).
//! They are about the window, never about the project.

use serde::{Deserialize, Serialize};

use crate::view3d::ColorMap;

/// Storage key used by eframe.
pub const STORAGE_KEY: &str = "simplesim_ui";

/// Simple mode hides advanced commands; Advanced shows them all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum UiMode {
    /// Fewer commands and no accuracy notes.
    #[default]
    Simple,
    /// Every command and note.
    Advanced,
}

/// How the work tree is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TreeStyle {
    /// Translucent overlay on the viewport (the default).
    #[default]
    Overlay,
    /// Solid side panel.
    Panel,
}

/// Remembered window settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiSettings {
    /// Dark colours when true.
    pub dark: bool,
    /// Simple or Advanced.
    pub mode: UiMode,
    /// Overlay or solid panel for the work tree.
    pub tree_style: TreeStyle,
    /// Whether the solid work tree panel is open.
    pub tree_open: bool,
    /// Width of the solid work tree panel (points).
    pub tree_width: f32,
    /// Width of the right panel (points).
    pub right_width: f32,
    /// Height of the study manager (points).
    pub study_height: f32,
    /// Colour map of the result plots (Viridis or Rainbow), remembered between runs.
    #[serde(default)]
    pub color_map: ColorMap,
    /// Max/min pins on the results (heads-up button), remembered between runs.
    #[serde(default)]
    pub max_min_pins: bool,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            dark: false,
            mode: UiMode::Simple,
            tree_style: TreeStyle::Overlay,
            tree_open: true,
            tree_width: 260.0,
            right_width: 320.0,
            study_height: 170.0,
            color_map: ColorMap::default(),
            max_min_pins: false,
        }
    }
}

impl UiSettings {
    /// Keeps panel sizes inside sensible limits, so a bad saved value cannot hide a panel.
    pub fn clamped(mut self) -> Self {
        self.tree_width = self.tree_width.clamp(180.0, 480.0);
        self.right_width = self.right_width.clamp(220.0, 640.0);
        self.study_height = self.study_height.clamp(90.0, 400.0);
        self
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn defaults_are_light_simple_overlay() {
        let s = UiSettings::default();
        assert!(!s.dark);
        assert_eq!(s.mode, UiMode::Simple);
        assert_eq!(s.tree_style, TreeStyle::Overlay);
        assert!(!s.max_min_pins, "pins start off");
    }

    #[test]
    fn clamping_keeps_sizes_in_range() {
        let s = UiSettings {
            right_width: 10.0,
            study_height: 9000.0,
            tree_width: 1.0,
            ..UiSettings::default()
        }
        .clamped();
        assert_eq!(s.right_width, 220.0);
        assert_eq!(s.study_height, 400.0);
        assert_eq!(s.tree_width, 180.0);
    }
}
