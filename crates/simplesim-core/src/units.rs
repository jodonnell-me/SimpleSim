//! Units. Internally everything is mm, N, MPa, tonne (t), s. Display units are
//! applied only at the edges (UI, MCP, import/export).

use serde::{Deserialize, Serialize};

/// The kind of number being converted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quantity {
    /// Length (internal mm).
    Length,
    /// Force (internal N).
    Force,
    /// Stress or pressure (internal MPa).
    Stress,
    /// Density (internal t/mm³).
    Density,
    /// Moment or torque (internal N·mm).
    Moment,
    /// Acceleration (internal mm/s²).
    Acceleration,
    /// Area (internal mm²).
    Area,
    /// Volume (internal mm³).
    Volume,
    /// Mass (internal tonne, t).
    Mass,
}

/// The unit system shown to the user for a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisplayUnits {
    /// mm, N, MPa (the internal system).
    #[default]
    MmNMpa,
    /// Inch, pound-force, psi.
    Ips,
    /// Metre, newton, pascal.
    Si,
}

// Exact factors, NIST SP 811 (2008), Appendix B.
const MM_PER_IN: f64 = 25.4;
const N_PER_LBF: f64 = 4.4482216152605;
const MPA_PER_PSI: f64 = 0.006894757293168361;
const MM_PER_M: f64 = 1000.0;
const MPA_PER_PA: f64 = 1e-6;
/// 1 lb/in³ = 0.45359237 kg / 16387.064 mm³ (1 kg = 1e-3 t).
const T_PER_MM3_PER_LB_IN3: f64 = 0.45359237e-3 / 16387.064;
/// 1 kg/m³ = 1e-3 t / 1e9 mm³.
const T_PER_MM3_PER_KG_M3: f64 = 1e-12;
/// 1 lb (avoirdupois pound) = 0.45359237 kg exactly (NIST SP 811, Appendix B); 1 kg = 1e-3 t.
const T_PER_LB: f64 = 0.45359237e-3;
/// 1 kg = 1e-3 t.
const T_PER_KG: f64 = 1e-3;

/// A length in display units with its unit, to three significant figures: "0.0123 mm".
pub(crate) fn length_text(u: DisplayUnits, mm: f64) -> String {
    u.value_text(Quantity::Length, mm)
}

impl DisplayUnits {
    /// Size of one display unit expressed in internal units.
    fn factor(self, q: Quantity) -> f64 {
        use Quantity::*;
        match (self, q) {
            // Mass is shown in kg (mm and SI systems) or lb: the tonne is the internal
            // unit but nobody weighs a bracket in tonnes.
            (Self::MmNMpa | Self::Si, Mass) => T_PER_KG,
            (Self::Ips, Mass) => T_PER_LB,
            (Self::Ips, Area) => MM_PER_IN * MM_PER_IN,
            (Self::Si, Area) => MM_PER_M * MM_PER_M,
            (Self::Ips, Volume) => MM_PER_IN * MM_PER_IN * MM_PER_IN,
            (Self::Si, Volume) => MM_PER_M * MM_PER_M * MM_PER_M,
            (Self::MmNMpa, _) => 1.0,
            (Self::Ips, Length) => MM_PER_IN,
            (Self::Ips, Force) => N_PER_LBF,
            (Self::Ips, Stress) => MPA_PER_PSI,
            (Self::Ips, Density) => T_PER_MM3_PER_LB_IN3,
            (Self::Ips, Moment) => N_PER_LBF * MM_PER_IN,
            (Self::Ips, Acceleration) => MM_PER_IN,
            (Self::Si, Length) => MM_PER_M,
            (Self::Si, Force) => 1.0,
            (Self::Si, Stress) => MPA_PER_PA,
            (Self::Si, Density) => T_PER_MM3_PER_KG_M3,
            (Self::Si, Moment) => MM_PER_M,
            (Self::Si, Acceleration) => MM_PER_M,
        }
    }

    /// Converts an internal value to this display unit system.
    pub fn to_display(self, q: Quantity, internal: f64) -> f64 {
        internal / self.factor(q)
    }

    /// Converts a value typed in this display unit system to internal units.
    pub fn from_display(self, q: Quantity, shown: f64) -> f64 {
        shown * self.factor(q)
    }

    /// A value (internal units) in these units with its unit, to three significant figures:
    /// "0.0123 mm".
    pub fn value_text(self, q: Quantity, internal: f64) -> String {
        let v = self.to_display(q, internal);
        let places = if v == 0.0 || !v.is_finite() {
            0
        } else {
            (2 - v.abs().log10().floor() as i32).clamp(0, 9) as usize
        };
        let mut s = format!("{v:.places$}");
        if s.contains('.') {
            s.truncate(s.trim_end_matches('0').trim_end_matches('.').len());
        }
        format!("{s} {}", self.unit_label(q))
    }

    /// Short unit label, e.g. "mm", "in", "psi".
    pub fn unit_label(self, q: Quantity) -> &'static str {
        use Quantity::*;
        match (self, q) {
            (Self::MmNMpa, Length) => "mm",
            (Self::MmNMpa, Force) => "N",
            (Self::MmNMpa, Stress) => "MPa",
            (Self::MmNMpa, Density) => "t/mm³",
            (Self::MmNMpa, Moment) => "N·mm",
            (Self::MmNMpa, Acceleration) => "mm/s²",
            (Self::Ips, Length) => "in",
            (Self::Ips, Force) => "lbf",
            (Self::Ips, Stress) => "psi",
            (Self::Ips, Density) => "lb/in³",
            (Self::Ips, Moment) => "lbf·in",
            (Self::Ips, Acceleration) => "in/s²",
            (Self::Si, Length) => "m",
            (Self::Si, Force) => "N",
            (Self::Si, Stress) => "Pa",
            (Self::Si, Density) => "kg/m³",
            (Self::Si, Moment) => "N·m",
            (Self::Si, Acceleration) => "m/s²",
            (Self::MmNMpa, Area) => "mm²",
            (Self::Ips, Area) => "in²",
            (Self::Si, Area) => "m²",
            (Self::MmNMpa, Volume) => "mm³",
            (Self::Ips, Volume) => "in³",
            (Self::Si, Volume) => "m³",
            (Self::MmNMpa | Self::Si, Mass) => "kg",
            (Self::Ips, Mass) => "lb",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rel(a: f64, b: f64) -> f64 {
        ((a - b) / b).abs()
    }

    #[test]
    fn known_conversions() {
        assert!(rel(DisplayUnits::Ips.from_display(Quantity::Length, 1.0), 25.4) < 1e-12);
        assert!(
            rel(
                DisplayUnits::Ips.from_display(Quantity::Stress, 1000.0),
                6.894757293168361
            ) < 1e-12
        );
        assert!(rel(DisplayUnits::Si.from_display(Quantity::Length, 1.0), 1000.0) < 1e-12);
        assert!(rel(DisplayUnits::Si.from_display(Quantity::Stress, 1e6), 1.0) < 1e-12);
    }

    #[test]
    fn area_volume_and_mass_conversions() {
        // 1 in^2 = 645.16 mm^2 and 1 in^3 = 16387.064 mm^3 (exact, from 25.4 mm/in).
        assert!(rel(DisplayUnits::Ips.from_display(Quantity::Area, 1.0), 645.16) < 1e-12);
        assert!(
            rel(
                DisplayUnits::Ips.from_display(Quantity::Volume, 1.0),
                16387.064
            ) < 1e-12
        );
        assert!(rel(DisplayUnits::Si.from_display(Quantity::Area, 1.0), 1e6) < 1e-12);
        assert!(rel(DisplayUnits::Si.from_display(Quantity::Volume, 1.0), 1e9) < 1e-12);
        // 1 kg = 1e-3 t; 1 lb = 0.45359237 kg.
        assert!(rel(DisplayUnits::MmNMpa.from_display(Quantity::Mass, 1.0), 1e-3) < 1e-12);
        assert!(
            rel(
                DisplayUnits::Ips.from_display(Quantity::Mass, 1.0),
                0.45359237e-3
            ) < 1e-12
        );
        assert_eq!(DisplayUnits::MmNMpa.unit_label(Quantity::Mass), "kg");
    }

    #[test]
    fn round_trip_all() {
        let qs = [
            Quantity::Length,
            Quantity::Force,
            Quantity::Stress,
            Quantity::Density,
            Quantity::Moment,
            Quantity::Acceleration,
            Quantity::Area,
            Quantity::Volume,
            Quantity::Mass,
        ];
        for u in [DisplayUnits::MmNMpa, DisplayUnits::Ips, DisplayUnits::Si] {
            for q in qs {
                let x = 123.456;
                assert!(rel(u.from_display(q, u.to_display(q, x)), x) < 1e-12);
                assert!(!u.unit_label(q).is_empty());
            }
        }
    }
}
