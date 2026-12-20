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

/// A coordinate system (a compass drawing tool).
pub const COORDINATE_SYSTEM: &str = icons::COMPASS_TOOL;

/// The icon of a fixture kind.
pub fn fixture_icon(kind: &FixtureKind) -> &'static str {
    match kind {
        FixtureKind::Fixed => FIXED,
        FixtureKind::Roller => ROLLER,
        FixtureKind::Hinge => HINGE,
        FixtureKind::Displacement { .. } => DISPLACEMENT,
        FixtureKind::Elastic { .. } => ELASTIC,
        // Placeholder until the cylindrical fixture's own icon (issue #304).
        FixtureKind::Cylindrical { .. } => HINGE,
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
        // Placeholders until their own icons (issue #304).
        LoadKind::ForcePerArea { .. } => PRESSURE,
        LoadKind::Centrifugal { .. } => TORQUE,
    }
}
