//! Deformation animation: the deformed shape moves from rest to the shown scale and back,
//! once per cycle. Pure maths; the view calls it once per frame.
//!
//! The animation is a view setting only (not part of the project, no command). The colours
//! stay with the nodes, so they follow the moving shape.

use std::f64::consts::TAU;

/// Length of one cycle (rest, full deformation, rest), in seconds.
pub const CYCLE_SECONDS: f64 = 1.0;

/// Where the animation is at `seconds` of clock time: 0 to 1 over one cycle.
pub fn phase_at(seconds: f64) -> f64 {
    if !seconds.is_finite() {
        return 0.0;
    }
    (seconds / CYCLE_SECONDS).rem_euclid(1.0)
}

/// How much of the shown scale is drawn at `phase`: 0 at rest (phase 0 and 1), 1 at full
/// deformation (phase 0.5), following a smooth sine (so the motion slows at both ends).
/// A phase outside 0 to 1 is wrapped.
pub fn scale_factor(phase: f64) -> f64 {
    let phase = if phase.is_finite() {
        phase.rem_euclid(1.0)
    } else {
        0.0
    };
    0.5 * (1.0 - (TAU * phase).cos())
}

/// The phase asked for by the screenshot hook `SIMPLESIM_ANIMATE_PHASE` (a number from 0 to
/// 1), or `None` if it is not set or not a valid number.
pub fn phase_from_env(value: Option<&str>) -> Option<f64> {
    let phase: f64 = value?.trim().parse().ok()?;
    (phase.is_finite() && (0.0..=1.0).contains(&phase)).then_some(phase)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scale_runs_from_rest_to_full_and_back() {
        assert!(scale_factor(0.0).abs() < 1e-12);
        assert!((scale_factor(0.25) - 0.5).abs() < 1e-12);
        assert!((scale_factor(0.5) - 1.0).abs() < 1e-12);
        assert!((scale_factor(0.75) - 0.5).abs() < 1e-12);
        assert!(scale_factor(1.0).abs() < 1e-12);
        // Symmetric, and never outside 0 to 1.
        for i in 0..=100 {
            let p = f64::from(i) / 100.0;
            let f = scale_factor(p);
            assert!((0.0..=1.0).contains(&f), "{p} -> {f}");
            assert!((f - scale_factor(1.0 - p)).abs() < 1e-12);
        }
    }

    #[test]
    fn the_phase_follows_the_clock_and_wraps_every_cycle() {
        assert_eq!(phase_at(0.0), 0.0);
        assert!((phase_at(0.25) - 0.25).abs() < 1e-12);
        assert!((phase_at(3.5) - 0.5).abs() < 1e-12);
        assert!((phase_at(-0.25) - 0.75).abs() < 1e-12);
        assert_eq!(phase_at(f64::NAN), 0.0);
        assert!((scale_factor(1.5) - 1.0).abs() < 1e-12, "wraps round");
    }

    #[test]
    fn the_screenshot_hook_accepts_only_numbers_from_0_to_1() {
        assert_eq!(phase_from_env(Some("0.5")), Some(0.5));
        assert_eq!(phase_from_env(Some(" 1 ")), Some(1.0));
        assert_eq!(phase_from_env(Some("1.5")), None);
        assert_eq!(phase_from_env(Some("abc")), None);
        assert_eq!(phase_from_env(Some("NaN")), None);
        assert_eq!(phase_from_env(None), None);
    }
}
