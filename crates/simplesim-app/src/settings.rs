//! Window settings that are remembered between runs (saved by eframe next to the app).
//! They are about the window, never about the project.

use serde::{Deserialize, Serialize};

use crate::shortcut_box::default_pins;
use crate::view3d::{ColorMap, DisplayStyle};

fn symbols_on() -> bool {
    true
}

fn full_zoom() -> f32 {
    1.0
}

/// Smallest and largest zoom of the study manager (1.0 is 100 %).
pub const STUDY_ZOOM_RANGE: (f32, f32) = (0.4, 1.5);

fn auto_rerun_on() -> bool {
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
    /// Commands pinned to the shortcut box (S), in the order they were pinned. Personal,
    /// not part of the project.
    #[serde(default = "default_pins")]
    pub pinned_commands: Vec<String>,
    /// Max/min pins on the results (heads-up button), remembered between runs.
    #[serde(default)]
    pub max_min_pins: bool,
    /// Display style of the 3D view (shaded, with edges, wireframe, mesh), remembered.
    #[serde(default)]
    pub display_style: DisplayStyle,
    /// Show the fixture and load symbols (on by default), remembered between runs.
    #[serde(default = "symbols_on")]
    pub show_symbols: bool,
    /// Zoom of the study manager (1.0 is 100 %), remembered between runs. Below 0.6
    /// each study shows as a compact block.
    #[serde(default = "full_zoom")]
    pub study_zoom: f32,
    /// Re-run the active study by itself after a change when its last run took 10 s or
    /// less (on by default). Personal, not part of the project.
    #[serde(default = "auto_rerun_on")]
    pub auto_rerun: bool,
    /// Show a short tooltip on every button (on by default). Personal, not part of the
    /// project. Off hides the tooltips only; F1 still opens the help page of the button
    /// under the pointer.
    #[serde(default = "symbols_on")]
    pub show_tooltips: bool,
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
            study_height: 240.0,
            color_map: ColorMap::default(),
            pinned_commands: default_pins(),
            max_min_pins: false,
            display_style: DisplayStyle::default(),
            show_symbols: true,
            study_zoom: 1.0,
            auto_rerun: true,
            show_tooltips: true,
        }
    }
}

impl UiSettings {
    /// Pins the command `name` to the shortcut box, or unpins it if it is pinned. Returns
    /// true when it is now pinned.
    pub fn toggle_pin(&mut self, name: &str) -> bool {
        if let Some(index) = self.pinned_commands.iter().position(|p| p == name) {
            self.pinned_commands.remove(index);
            false
        } else {
            self.pinned_commands.push(name.to_string());
            true
        }
    }

    /// Keeps panel sizes inside sensible limits, so a bad saved value cannot hide a panel.
    pub fn clamped(mut self) -> Self {
        self.tree_width = self.tree_width.clamp(180.0, 480.0);
        self.right_width = self.right_width.clamp(220.0, 640.0);
        self.study_height = self.study_height.clamp(90.0, 400.0);
        self.study_zoom = if self.study_zoom.is_finite() {
            self.study_zoom
                .clamp(STUDY_ZOOM_RANGE.0, STUDY_ZOOM_RANGE.1)
        } else {
            1.0
        };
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
    fn auto_rerun_is_on_by_default_and_round_trips() {
        assert!(UiSettings::default().auto_rerun);
        let s = UiSettings {
            auto_rerun: false,
            ..UiSettings::default()
        };
        let mut storage = MemoryStorage::default();
        eframe::set_value(&mut storage, STORAGE_KEY, &s);
        let back: UiSettings = eframe::get_value(&storage, STORAGE_KEY).unwrap();
        assert!(!back.auto_rerun);
    }

    #[test]
    fn settings_saved_before_auto_rerun_existed_load_with_it_on() {
        let mut storage = MemoryStorage::default();
        storage.set_string(
            STORAGE_KEY,
            "(dark:false,mode:Simple,tree_style:Overlay,tree_open:true,tree_width:260.0,\
             right_width:320.0,study_height:170.0)"
                .to_string(),
        );
        let s: UiSettings = eframe::get_value(&storage, STORAGE_KEY).unwrap();
        assert!(s.auto_rerun);
    }

    #[test]
    fn pins_start_as_the_defaults_and_toggle_back_and_forth() {
        let mut s = UiSettings::default();
        assert_eq!(s.pinned_commands, default_pins());
        assert!(s.toggle_pin("Mesh"));
        assert_eq!(s.pinned_commands.last().map(String::as_str), Some("Mesh"));
        assert!(!s.toggle_pin("Mesh"));
        assert!(!s.pinned_commands.iter().any(|p| p == "Mesh"));
        // Unpinning a default and pinning it again keeps it in the list once.
        assert!(!s.toggle_pin("Run"));
        assert!(s.toggle_pin("Run"));
        assert_eq!(s.pinned_commands.iter().filter(|p| *p == "Run").count(), 1);
    }

    #[test]
    fn settings_saved_before_pins_existed_load_with_the_six_default_pins() {
        // Save current settings with a non-default pin, then cut the pins field out of
        // the saved text: that is what a file from before this feature looks like.
        let mut storage = MemoryStorage::default();
        let mut current = UiSettings::default();
        current.toggle_pin("Mesh");
        eframe::set_value(&mut storage, STORAGE_KEY, &current);
        let saved = storage.get_string(STORAGE_KEY).unwrap();
        let start = saved.find(",pinned_commands:").unwrap();
        let end = start + saved[start..].find(']').unwrap() + 1;
        let old_format = format!("{}{}", &saved[..start], &saved[end..]);
        assert!(!old_format.contains("pinned_commands"));
        storage.set_string(STORAGE_KEY, old_format);

        let loaded: UiSettings = eframe::get_value(&storage, STORAGE_KEY).unwrap();
        assert_eq!(loaded.pinned_commands, default_pins());
        assert_eq!(loaded.pinned_commands.len(), 6);
    }

    #[test]
    fn study_zoom_round_trips_and_old_files_get_full_size() {
        let s = UiSettings {
            study_zoom: 0.5,
            ..UiSettings::default()
        };
        let mut storage = MemoryStorage::default();
        eframe::set_value(&mut storage, STORAGE_KEY, &s);
        let back: UiSettings = eframe::get_value(&storage, STORAGE_KEY).unwrap();
        assert_eq!(back.study_zoom, 0.5);

        // A file from before the zoom existed.
        storage.set_string(
            STORAGE_KEY,
            "(dark:false,mode:Simple,tree_style:Overlay,tree_open:true,tree_width:260.0,\
             right_width:320.0,study_height:170.0)"
                .to_string(),
        );
        let old: UiSettings = eframe::get_value(&storage, STORAGE_KEY).unwrap();
        assert_eq!(old.study_zoom, 1.0);
    }

    #[test]
    fn study_zoom_is_kept_in_range() {
        for (given, wanted) in [(0.01, 0.4), (9.0, 1.5), (0.8, 0.8), (f32::NAN, 1.0)] {
            let s = UiSettings {
                study_zoom: given,
                ..UiSettings::default()
            }
            .clamped();
            assert_eq!(s.study_zoom, wanted);
        }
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
