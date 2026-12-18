//! Window settings that are remembered between runs (saved by eframe next to the app).
//! They are about the window, never about the project.

use serde::{Deserialize, Serialize};

use crate::view3d::{ColorMap, DisplayStyle};

fn symbols_on() -> bool {
    true
}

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
    /// Display style of the 3D view (shaded, with edges, wireframe, mesh), remembered.
    #[serde(default)]
    pub display_style: DisplayStyle,
    /// Show the fixture and load symbols (on by default), remembered between runs.
    #[serde(default = "symbols_on")]
    pub show_symbols: bool,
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
            display_style: DisplayStyle::default(),
            show_symbols: true,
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
    use eframe::Storage;

    #[test]
    fn defaults_are_light_simple_overlay() {
        let s = UiSettings::default();
        assert!(!s.dark);
        assert_eq!(s.mode, UiMode::Simple);
        assert_eq!(s.tree_style, TreeStyle::Overlay);
        assert!(!s.max_min_pins, "pins start off");
    }

    /// A memory stand-in for the file eframe saves settings in.
    #[derive(Default)]
    struct MemoryStorage(std::collections::HashMap<String, String>);

    impl Storage for MemoryStorage {
        fn get_string(&self, key: &str) -> Option<String> {
            self.0.get(key).cloned()
        }
        fn set_string(&mut self, key: &str, value: String) {
            self.0.insert(key.to_string(), value);
        }
        fn remove_string(&mut self, key: &str) {
            self.0.remove(key);
        }
        fn flush(&mut self) {}
    }

    #[test]
    fn display_settings_round_trip() {
        let s = UiSettings {
            display_style: DisplayStyle::Wireframe,
            show_symbols: false,
            ..UiSettings::default()
        };
        let mut storage = MemoryStorage::default();
        eframe::set_value(&mut storage, STORAGE_KEY, &s);
        let back: UiSettings = eframe::get_value(&storage, STORAGE_KEY).unwrap();
        assert_eq!(back.display_style, DisplayStyle::Wireframe);
        assert!(!back.show_symbols);
        assert_eq!(back, s);
    }

    #[test]
    fn settings_saved_before_styles_existed_still_load() {
        let mut storage = MemoryStorage::default();
        storage.set_string(
            STORAGE_KEY,
            "(dark:true,mode:Simple,tree_style:Overlay,tree_open:true,tree_width:260.0,\
             right_width:320.0,study_height:170.0)"
                .to_string(),
        );
        let s: UiSettings = eframe::get_value(&storage, STORAGE_KEY).unwrap();
        assert!(s.dark);
        assert_eq!(s.display_style, DisplayStyle::ShadedWithEdges);
        assert!(s.show_symbols, "symbols stay on for old settings");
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
