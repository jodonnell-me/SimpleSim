//! Metric bolts: thread sizes, strength classes and the tightening force.
//!
//! **Thread** (ISO metric coarse thread, basic profile, H = √3/2 · P; ISO 68-1, ISO 724):
//! pitch diameter d₂ = d − 3/4 · H and basic minor diameter d₁ = d − 5/4 · H; the minor
//! diameter of the bolt d₃ = d₁ − H/6 and the nominal stress area
//! A_s = π/4 · ((d₂ + d₃)/2)² are those of ISO 898-1, clause on the tensile stress area.
//!
//! **To be checked against the printed standards** (written from general knowledge; the
//! standards are not free to read): the pitches (ISO 261/262), the washer face diameters
//! d_w,min and widths across flats s (ISO 4014, product grade A up to M24, B above), and the
//! strengths (ISO 898-1, tables of mechanical properties). Cross-checked so far: the
//! stress areas follow from the pitches by the formula above and agree with the rounded areas
//! printed in the common tables (see the test); each class's nominal strengths follow from
//! its name (first number × 100 = tensile strength, × second number / 10 = yield); classes
//! 4.6 (225 / 400 MPa) and 8.8 (580 and 600 / 800 / 640 MPa) against the Fastenal reference
//! "Mechanical Properties of Metric Fasteners" (fastenal.com, seen as a search extract on
//! 2026-12-22).

use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// Young's modulus of a steel bolt or pin with a strength class (MPa). VDI 2230 gives
/// 205 000 MPa for bolt steels at room temperature (to be checked).
pub const BOLT_STEEL_E: f64 = 205_000.0;
/// Poisson's ratio of steel, as the built-in steels of the material library.
pub const BOLT_STEEL_NU: f64 = 0.3;
/// The friction factor K at the start (owner decision 2026-12-22).
pub const FRICTION_FACTOR: f64 = 0.2;

/// One size of the metric coarse series.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MetricSize {
    /// The number after the M: the nominal diameter d (mm).
    pub m: u32,
    /// Pitch P (mm).
    pub pitch: f64,
    /// Width across flats of the hexagon head and nut, s (mm).
    pub across_flats: f64,
    /// Smallest diameter of the washer face under the head, d_w,min (mm): the ring that
    /// presses on the part.
    pub head_diameter: f64,
}

const fn size(m: u32, pitch: f64, across_flats: f64, head_diameter: f64) -> MetricSize {
    MetricSize {
        m,
        pitch,
        across_flats,
        head_diameter,
    }
}

/// M3 to M36, coarse thread (see the module documentation for the sources).
pub const METRIC_SIZES: [MetricSize; 17] = [
    size(3, 0.5, 5.5, 4.57),
    size(4, 0.7, 7.0, 5.88),
    size(5, 0.8, 8.0, 6.88),
    size(6, 1.0, 10.0, 8.88),
    size(8, 1.25, 13.0, 11.63),
    size(10, 1.5, 16.0, 14.63),
    size(12, 1.75, 18.0, 16.63),
    size(14, 2.0, 21.0, 19.64),
    size(16, 2.0, 24.0, 22.49),
    size(18, 2.5, 27.0, 25.34),
    size(20, 2.5, 30.0, 28.19),
    size(22, 2.5, 34.0, 31.71),
    size(24, 3.0, 36.0, 33.61),
    size(27, 3.0, 41.0, 38.0),
    size(30, 3.5, 46.0, 42.75),
    size(33, 3.5, 50.0, 46.55),
    size(36, 4.0, 55.0, 51.11),
];

impl MetricSize {
    /// The size with this number ("M8" is 8).
    pub fn find(m: u32) -> Option<Self> {
        METRIC_SIZES.into_iter().find(|s| s.m == m)
    }

    /// The largest size that goes through a round hole of this diameter (mm): d at most
    /// the hole's diameter (+0.01 mm for a hole drawn at the size itself).
    pub fn for_hole(diameter: f64) -> Option<Self> {
        METRIC_SIZES
            .into_iter()
            .rfind(|s| f64::from(s.m) <= diameter + 0.01)
    }

    /// "M8".
    pub fn name(self) -> String {
        format!("M{}", self.m)
    }

    /// Nominal diameter d (mm).
    pub fn diameter(self) -> f64 {
        f64::from(self.m)
    }

    /// Height of the thread's basic triangle, H = √3/2 · P (mm).
    fn h(self) -> f64 {
        3f64.sqrt() / 2.0 * self.pitch
    }

    /// Pitch diameter d₂ (mm).
    pub fn pitch_diameter(self) -> f64 {
        self.diameter() - 0.75 * self.h()
    }

    /// Minor diameter of the bolt thread d₃ (mm).
    pub fn minor_diameter(self) -> f64 {
        self.diameter() - 1.25 * self.h() - self.h() / 6.0
    }

    /// Nominal tensile stress area A_s (mm²).
    pub fn stress_area(self) -> f64 {
        PI / 4.0 * ((self.pitch_diameter() + self.minor_diameter()) / 2.0).powi(2)
    }
}

/// Strength class of a steel bolt (ISO 898-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StrengthClass {
    /// 4.6
    #[serde(rename = "4.6")]
    C4_6,
    /// 4.8
    #[serde(rename = "4.8")]
    C4_8,
    /// 5.6
    #[serde(rename = "5.6")]
    C5_6,
    /// 5.8
    #[serde(rename = "5.8")]
    C5_8,
    /// 6.8
    #[serde(rename = "6.8")]
    C6_8,
    /// 8.8
    #[serde(rename = "8.8")]
    C8_8,
    /// 10.9
    #[serde(rename = "10.9")]
    C10_9,
    /// 12.9
    #[serde(rename = "12.9")]
    C12_9,
}

/// The strengths of a class (MPa).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoltStrengths {
    /// Stress under the proof load, S_p.
    pub proof: f64,
    /// Lowest yield strength (R_eL, or R_p0.2 where that is what the class gives).
    pub yield_strength: f64,
    /// Lowest tensile strength R_m.
    pub tensile: f64,
}

impl StrengthClass {
    /// All classes, weakest first.
    pub const ALL: [Self; 8] = [
        Self::C4_6,
        Self::C4_8,
        Self::C5_6,
        Self::C5_8,
        Self::C6_8,
        Self::C8_8,
        Self::C10_9,
        Self::C12_9,
    ];

    /// "8.8".
    pub fn label(self) -> &'static str {
        match self {
            Self::C4_6 => "4.6",
            Self::C4_8 => "4.8",
            Self::C5_6 => "5.6",
            Self::C5_8 => "5.8",
            Self::C6_8 => "6.8",
            Self::C8_8 => "8.8",
            Self::C10_9 => "10.9",
            Self::C12_9 => "12.9",
        }
    }

    /// The class with this label.
    pub fn from_label(label: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.label() == label.trim())
    }

    /// The strengths for a bolt of nominal diameter `d` mm (class 8.8 is a little stronger
    /// above 16 mm). See the module documentation for the source.
    pub fn strengths(self, d: f64) -> BoltStrengths {
        let (proof, yield_strength, tensile) = match self {
            Self::C4_6 => (225.0, 240.0, 400.0),
            Self::C4_8 => (310.0, 340.0, 420.0),
            Self::C5_6 => (280.0, 300.0, 500.0),
            Self::C5_8 => (380.0, 420.0, 520.0),
            Self::C6_8 => (440.0, 480.0, 600.0),
            Self::C8_8 if d <= 16.0 => (580.0, 640.0, 800.0),
            Self::C8_8 => (600.0, 660.0, 830.0),
            Self::C10_9 => (830.0, 940.0, 1040.0),
            Self::C12_9 => (970.0, 1100.0, 1220.0),
        };
        BoltStrengths {
            proof,
            yield_strength,
            tensile,
        }
    }
}

/// The tightening force (N) of a torque (N·mm): F = T / (K · d) with the friction factor
/// (nut factor) K and the nominal diameter d (mm). Only approximate: ±25 to 30 %. Shigley's
/// Mechanical Engineering Design, "Relating Bolt Torque to Bolt Tension", T = K F_i d (to be
/// checked in the printed book).
pub fn force_from_torque(torque: f64, friction_factor: f64, diameter: f64) -> f64 {
    torque / (friction_factor * diameter)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// The areas printed (rounded) in ISO 898-1 and most bolt tables (mm²; from general
    /// knowledge, to be checked against the standard). They were not used to write the
    /// formula, so they check the pitches.
    #[test]
    fn stress_areas_agree_with_the_printed_tables() {
        for (m, area, digit) in [
            (3, 5.03, 0.01),
            (4, 8.78, 0.01),
            (5, 14.2, 0.1),
            (6, 20.1, 0.1),
            (8, 36.6, 0.1),
            (10, 58.0, 0.1),
            (12, 84.3, 0.1),
            (14, 115.0, 1.0),
            (16, 157.0, 1.0),
            (18, 192.0, 1.0),
            (20, 245.0, 1.0),
            (22, 303.0, 1.0),
            (24, 353.0, 1.0),
            (27, 459.0, 1.0),
            (30, 561.0, 1.0),
            (33, 694.0, 1.0),
            (36, 817.0, 1.0),
        ] {
            let a = MetricSize::find(m).unwrap().stress_area();
            assert!((a - area).abs() <= digit * 0.75, "M{m}: {a}, table {area}");
        }
    }

    #[test]
    fn the_size_comes_from_the_hole() {
        let name = |d: f64| MetricSize::for_hole(d).map(MetricSize::name);
        assert_eq!(name(9.0).as_deref(), Some("M8"));
        assert_eq!(name(8.0).as_deref(), Some("M8"));
        assert_eq!(name(11.0).as_deref(), Some("M10"));
        assert_eq!(name(2.0), None);
    }

    #[test]
    fn classes_follow_their_names() {
        for c in StrengthClass::ALL {
            let (first, second) = c.label().split_once('.').unwrap();
            let rm = first.parse::<f64>().unwrap() * 100.0;
            let re = rm * second.parse::<f64>().unwrap() / 10.0;
            let s = c.strengths(10.0);
            assert!(s.tensile >= rm && s.tensile <= 1.05 * rm, "{c:?}");
            assert!(
                s.yield_strength >= re && s.yield_strength <= 1.07 * re,
                "{c:?}"
            );
            assert!(s.proof < s.yield_strength);
            assert_eq!(StrengthClass::from_label(c.label()), Some(c));
            assert_eq!(
                serde_json::to_string(&c).unwrap(),
                format!("\"{}\"", c.label())
            );
        }
    }

    #[test]
    fn torque_gives_the_force() {
        // 20 N·m on M8 with K = 0.2: 20000 / 1.6 = 12.5 kN.
        assert_eq!(force_from_torque(20_000.0, 0.2, 8.0), 12_500.0);
    }
}
