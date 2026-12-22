//! The Phosphor icon of each fixture and load kind. The toolbar's Fixture and Load menus and
//! the work tree both read it, so a kind has the same picture in both places.

use egui_phosphor::regular as icons;
use simplesim_core::{FixtureKind, LoadKind};

/// Fixed support.
pub const FIXED: &str = icons::ANCHOR;
/// Roller.
pub const ROLLER: &str = icons::ARROWS_HORIZONTAL;
/// Hinge.
pub const HINGE: &str = icons::CIRCLE_HALF;
/// Prescribed displacement.
pub const DISPLACEMENT: &str = icons::ARROWS_OUT_CARDINAL;
/// Elastic support.
pub const ELASTIC: &str = icons::WAVE_SINE;
/// Force.
pub const FORCE: &str = icons::ARROW_LINE_DOWN;
/// Pressure.
pub const PRESSURE: &str = icons::GAUGE;
/// Gravity.
pub const GRAVITY: &str = icons::ARROW_FAT_LINE_DOWN;
/// Torque.
pub const TORQUE: &str = icons::ARROW_CLOCKWISE;
/// Bearing load.
pub const BEARING: &str = icons::CIRCLE;
/// Remote load.
pub const REMOTE: &str = icons::CROSSHAIR;
/// Force per area: a ramp, the size changing along the faces.
pub const FORCE_PER_AREA: &str = icons::WAVE_SAWTOOTH;
/// Centrifugal load: a spinning fan.
pub const CENTRIFUGAL: &str = icons::FAN;
/// Cylindrical fixture: a cylinder.
pub const CYLINDRICAL: &str = icons::CYLINDER;

/// A coordinate system (a compass drawing tool).
pub const COORDINATE_SYSTEM: &str = icons::COMPASS_TOOL;

/// A split line or split point (scissors).
pub const SPLIT: &str = icons::SCISSORS;

/// The icon of a fixture kind.
pub fn fixture_icon(kind: &FixtureKind) -> &'static str {
    match kind {
        FixtureKind::Fixed => FIXED,
        FixtureKind::Roller => ROLLER,
        FixtureKind::Hinge => HINGE,
        FixtureKind::Displacement { .. } => DISPLACEMENT,
        FixtureKind::Elastic { .. } => ELASTIC,
        FixtureKind::Cylindrical { .. } => CYLINDRICAL,
    }
}

/// The icon of a load kind.
pub fn load_icon(kind: &LoadKind) -> &'static str {
    match kind {
        LoadKind::Force { .. } => FORCE,
        LoadKind::Pressure { .. } => PRESSURE,
        LoadKind::Gravity { .. } => GRAVITY,
        LoadKind::Torque { .. } => TORQUE,
        LoadKind::Bearing { .. } => BEARING,
        LoadKind::Remote { .. } => REMOTE,
        LoadKind::ForcePerArea { .. } => FORCE_PER_AREA,
        LoadKind::Centrifugal { .. } => CENTRIFUGAL,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_has_its_own_icon() {
        let all = [
            FIXED,
            ROLLER,
            HINGE,
            DISPLACEMENT,
            ELASTIC,
            CYLINDRICAL,
            FORCE,
            PRESSURE,
            GRAVITY,
            TORQUE,
            BEARING,
            REMOTE,
            FORCE_PER_AREA,
            CENTRIFUGAL,
            SPLIT,
        ];
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert_ne!(a, b);
            }
        }
    }

    #[test]
    fn the_new_kinds_use_their_icons_in_the_work_tree() {
        use simplesim_core::{AreaDirection, Magnitude, Movement, PartAxis, SpinAxis};
        assert_eq!(
            load_icon(&LoadKind::ForcePerArea {
                value: Magnitude::Value(1.0),
                direction: AreaDirection::Normal,
            }),
            FORCE_PER_AREA
        );
        assert_eq!(
            load_icon(&LoadKind::Centrifugal {
                rpm: 1.0,
                axis: SpinAxis::Global { axis: PartAxis::Z },
                angular_acceleration: 0.0,
            }),
            CENTRIFUGAL
        );
        assert_eq!(
            fixture_icon(&FixtureKind::Cylindrical {
                radial: Movement::Fixed,
                tangential: Movement::Free,
                axial: Movement::Free,
            }),
            CYLINDRICAL
        );
    }
}
