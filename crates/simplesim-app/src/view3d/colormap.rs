//! Colour maps for result plots, as 256-entry tables (also uploaded to the GPU).
//!
//! * Viridis (the default): the table published with matplotlib, `_cm_listed.py`
//!   (`_viridis_data`; CC0). See `viridis_table.rs`.
//! * Rainbow: blue, cyan, green, yellow, red; the same formula FEASolver uses
//!   (`fea-gui/src/colormap.rs`).

use egui::Color32;
use serde::{Deserialize, Serialize};

use super::viridis_table::VIRIDIS;

/// Number of entries in a colour table.
pub const TABLE_SIZE: usize = 256;

/// A colour map.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ColorMap {
    /// Viridis (default): dark purple to yellow.
    #[default]
    Viridis,
    /// Rainbow: blue to red.
    Rainbow,
}

impl ColorMap {
    /// Plain-English name.
    pub fn label(self) -> &'static str {
        match self {
            ColorMap::Viridis => "Viridis",
            ColorMap::Rainbow => "Rainbow",
        }
    }

    /// The 256-entry table, RGB 0 to 1, from the low end to the high end.
    pub fn table(self) -> [[f32; 3]; TABLE_SIZE] {
        match self {
            ColorMap::Viridis => VIRIDIS,
            ColorMap::Rainbow => {
                std::array::from_fn(|i| rainbow(i as f32 / (TABLE_SIZE - 1) as f32))
            }
        }
    }

    /// Colour for `t` (0 to 1, clamped), interpolating between table entries. The GPU
    /// shader does the same lookup.
    pub fn sample(self, t: f32) -> [f32; 3] {
        let table = self.table();
        let x = t.clamp(0.0, 1.0) * (TABLE_SIZE - 1) as f32;
        let i0 = (x.floor() as usize).min(TABLE_SIZE - 1);
        let i1 = (i0 + 1).min(TABLE_SIZE - 1);
        let f = x - i0 as f32;
        std::array::from_fn(|k| table[i0][k] + f * (table[i1][k] - table[i0][k]))
    }

    /// Colour for the legend swatches.
    pub fn color32(self, t: f32) -> Color32 {
        let [r, g, b] = self.sample(t);
        Color32::from_rgb(
            (r * 255.0).round() as u8,
            (g * 255.0).round() as u8,
            (b * 255.0).round() as u8,
        )
    }
}

/// Rainbow for `t` in 0 to 1: blue, cyan, green, yellow, red.
fn rainbow(t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    let ch = |c: f32| (1.5 - (4.0 * t - c).abs()).clamp(0.0, 1.0);
    [ch(3.0), ch(2.0), ch(1.0)]
}

/// Position 0 to 1 of `value` between `lo` and `hi` (clamped; 0.5 if the range is empty),
/// reversed when `reverse` is set (used for the factor of safety, where low is bad).
pub fn normalise(value: f64, lo: f64, hi: f64, reverse: bool) -> f32 {
    let t = if hi > lo {
        ((value - lo) / (hi - lo)).clamp(0.0, 1.0) as f32
    } else {
        0.5
    };
    if reverse { 1.0 - t } else { t }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f32; 3], b: [f32; 3]) {
        for k in 0..3 {
            assert!((a[k] - b[k]).abs() < 1e-6, "{a:?} vs {b:?}");
        }
    }

    #[test]
    fn viridis_ends_match_the_published_table() {
        // matplotlib _cm_listed.py _viridis_data: first and last rows.
        close(
            ColorMap::Viridis.sample(0.0),
            [0.267004, 0.004874, 0.329415],
        );
        close(
            ColorMap::Viridis.sample(1.0),
            [0.993248, 0.906157, 0.143936],
        );
    }

    #[test]
    fn viridis_midpoint_matches_the_published_table() {
        // Rows 127 and 128 of _viridis_data; 0.5 lies halfway between them.
        let r127 = [0.128729, 0.563265, 0.551229];
        let r128 = [0.127568, 0.566949, 0.550556];
        close(
            ColorMap::Viridis.sample(0.5),
            std::array::from_fn(|k| 0.5 * (r127[k] + r128[k])),
        );
        close(ColorMap::Viridis.sample(128.0 / 255.0), r128);
    }

    #[test]
    fn rainbow_runs_blue_to_red() {
        close(ColorMap::Rainbow.sample(0.0), [0.0, 0.0, 0.5]);
        close(ColorMap::Rainbow.sample(1.0), [0.5, 0.0, 0.0]);
        let mid = ColorMap::Rainbow.sample(0.5);
        assert!(mid[1] > 0.9 && mid[0] < 0.6 && mid[2] < 0.6, "{mid:?}");
    }

    #[test]
    fn normalise_clamps_and_reverses() {
        assert_eq!(normalise(5.0, 0.0, 10.0, false), 0.5);
        assert_eq!(normalise(-3.0, 0.0, 10.0, false), 0.0);
        assert_eq!(normalise(20.0, 0.0, 10.0, false), 1.0);
        assert_eq!(normalise(2.5, 0.0, 10.0, true), 0.75);
        assert_eq!(normalise(1.0, 1.0, 1.0, false), 0.5);
    }
}
