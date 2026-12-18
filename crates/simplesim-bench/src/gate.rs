//! The pass bands of docs/BENCHMARKS.md, applied to Tet10 (2D cases: Tri6) results. Tet4 (Tri3) is only recorded.
//!
//! Never loosen these numbers: a failing case means the solver or mesher needs fixing, or
//! the case is wrong (and then it is the case that changes, with a cited source).

use crate::case::{Case, Level, QuantityKind};
use crate::run::{RunRecord, SizeLabel};
use serde::{Deserialize, Serialize};

/// Fine mesh, displacement: within 1 % (docs/BENCHMARKS.md, "Pass bands").
pub const FINE_DISPLACEMENT: f64 = 0.01;
/// Fine mesh, stress: within 3 %.
pub const FINE_STRESS: f64 = 0.03;
/// Default (automatic) mesh, displacement and stress: within 5 %.
pub const AUTO_LIMIT: f64 = 0.05;
/// Below this relative error a result is at the solver's round-off (about a millionth of
/// the tightest band), so "the error must fall" cannot be asked of it: when the field is
/// reproduced exactly (a straight bar, say) the errors at all sizes are round-off noise.
pub const ROUNDOFF_FLOOR: f64 = 1e-6;

/// Allowed rise of the error between successive sizes, once the earlier error is already
/// inside the fine-mesh band: a quarter of the band (owner decision 2026-12-17). Below
/// about 1 % a point value moves by a few tenths of a percent from one mesh to the next
/// even when it is already accurate, so a strict "must fall" would pass or fail by luck.
pub const RISE_ALLOWANCE_FRACTION: f64 = 0.25;
/// Displacement: 0.25 percentage points (a quarter of [`FINE_DISPLACEMENT`]).
pub const RISE_ALLOWANCE_DISPLACEMENT: f64 = RISE_ALLOWANCE_FRACTION * FINE_DISPLACEMENT;
/// Stress: 0.75 percentage points (a quarter of [`FINE_STRESS`]).
pub const RISE_ALLOWANCE_STRESS: f64 = RISE_ALLOWANCE_FRACTION * FINE_STRESS;

/// The relative errors of one measured quantity on the Tet10 meshes. `None` = the run
/// failed or the quantity was not found.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Errors {
    /// Coarse mesh.
    pub coarse: Option<f64>,
    /// Medium mesh.
    pub medium: Option<f64>,
    /// Fine mesh.
    pub fine: Option<f64>,
    /// Automatic mesh size.
    pub auto: Option<f64>,
}

/// One pass/fail test.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GateCheck {
    /// What was tested, e.g. "fine mesh within 1 %".
    pub name: String,
    /// Whether it passed.
    pub passed: bool,
    /// The numbers behind it, in plain English.
    pub detail: String,
}

/// The gate result for one measured quantity of one case.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeasureGate {
    /// Case name.
    pub case: String,
    /// Measure name.
    pub measure: String,
    /// Whether the case is gated; an ungated case has no checks and always passes.
    pub gated: bool,
    /// The checks (empty when not gated).
    pub checks: Vec<GateCheck>,
    /// All checks passed.
    pub passed: bool,
}

fn percent(v: f64) -> String {
    format!("{:.4} %", 100.0 * v)
}

fn shown(v: Option<f64>) -> String {
    v.map_or("no result".to_string(), percent)
}

/// The three checks of docs/BENCHMARKS.md for one quantity: fine band, default band, and
/// the error falling from coarse to medium to fine.
pub fn check_errors(kind: QuantityKind, e: &Errors) -> Vec<GateCheck> {
    let fine_limit = match kind {
        QuantityKind::Displacement => FINE_DISPLACEMENT,
        QuantityKind::Stress => FINE_STRESS,
    };
    let within = |name: &str, v: Option<f64>, limit: f64| GateCheck {
        name: format!("{name} within {}", percent(limit)),
        passed: v.is_some_and(|x| x <= limit),
        detail: format!("error {}", shown(v)),
    };
    // "Error must fall": strict while the earlier error is above the fine-mesh band; once it
    // is inside the band, a rise of up to a quarter of the band is allowed (owner decision
    // 2026-12-17). The round-off floor stays.
    let allowance = fine_limit * RISE_ALLOWANCE_FRACTION;
    let falls = |name: &str, from: Option<f64>, to: Option<f64>| GateCheck {
        name: format!("error falls {name}"),
        passed: matches!((from, to), (Some(a), Some(b)) if a.is_finite() && b.is_finite()
            && (b < a || b <= ROUNDOFF_FLOOR || (a <= fine_limit && b - a <= allowance))),
        detail: format!("{} to {}", shown(from), shown(to)),
    };
    vec![
        within("fine mesh", e.fine, fine_limit),
        within("default mesh", e.auto, AUTO_LIMIT),
        falls("from coarse to medium", e.coarse, e.medium),
        falls("from medium to fine", e.medium, e.fine),
    ]
}

/// Gate every measure of `case` from its run `records` (all records may be passed; other
/// cases and Tet4 records are ignored).
pub fn evaluate(case: &Case, records: &[RunRecord]) -> Vec<MeasureGate> {
    evaluate_at(case, records, Level::Nightly)
}

/// The name of the check that stands in for the fine-mesh checks of a case whose fine
/// mesh runs nightly only (see `Case::fine_level`).
pub const FINE_NIGHTLY_ONLY: &str = "fine mesh runs nightly only";

/// [`evaluate`] for a run at `level`. When the case's fine mesh does not run at `level`,
/// the fine-mesh band and the medium-to-fine check are left to the nightly run and a
/// [`FINE_NIGHTLY_ONLY`] line says so; the default-mesh band and the coarse-to-medium
/// check are made as always.
pub fn evaluate_at(case: &Case, records: &[RunRecord], level: Level) -> Vec<MeasureGate> {
    let fine_runs = case.fine_level <= level;
    case.measures
        .iter()
        .map(|m| {
            let checks = if case.gated {
                let error_at = |label: SizeLabel| {
                    records
                        .iter()
                        .find(|r| {
                            r.case == case.name
                                && r.element == case.high_element()
                                && r.size == label
                        })
                        .and_then(|r| r.measures.iter().find(|x| x.name == m.name))
                        .and_then(|x| x.error)
                };
                let all = check_errors(
                    m.component.kind(),
                    &Errors {
                        coarse: error_at(SizeLabel::Coarse),
                        medium: error_at(SizeLabel::Medium),
                        fine: error_at(SizeLabel::Fine),
                        auto: error_at(SizeLabel::Auto),
                    },
                );
                if fine_runs {
                    all
                } else {
                    // check_errors order: fine band, default band, coarse→medium,
                    // medium→fine.
                    vec![
                        all[1].clone(),
                        all[2].clone(),
                        GateCheck {
                            name: FINE_NIGHTLY_ONLY.into(),
                            passed: true,
                            detail: "the fine-mesh band and the medium-to-fine check run \
                                     in the nightly benchmarks"
                                .into(),
                        },
                    ]
                }
            } else {
                Vec::new()
            };
            MeasureGate {
                case: case.name.clone(),
                measure: m.name.clone(),
                gated: case.gated,
                passed: checks.iter().all(|c| c.passed),
                checks,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn passed(checks: &[GateCheck]) -> bool {
        checks.iter().all(|c| c.passed)
    }

    fn errors(coarse: f64, medium: f64, fine: f64, auto: f64) -> Errors {
        Errors {
            coarse: Some(coarse),
            medium: Some(medium),
            fine: Some(fine),
            auto: Some(auto),
        }
    }

    #[test]
    fn good_results_pass() {
        let c = check_errors(QuantityKind::Displacement, &errors(0.04, 0.02, 0.005, 0.03));
        assert_eq!(c.len(), 4);
        assert!(passed(&c), "{c:?}");
    }

    #[test]
    fn the_bands_differ_for_displacement_and_stress() {
        // 2 % on the fine mesh: too much for a displacement, fine for a stress.
        let e = errors(0.05, 0.03, 0.02, 0.04);
        assert!(!passed(&check_errors(QuantityKind::Displacement, &e)));
        assert!(passed(&check_errors(QuantityKind::Stress, &e)));
        // 3.5 % on the fine mesh fails a stress too.
        let e = errors(0.08, 0.05, 0.035, 0.04);
        assert!(!passed(&check_errors(QuantityKind::Stress, &e)));
    }

    #[test]
    fn the_default_mesh_band_is_five_percent() {
        let ok = errors(0.04, 0.02, 0.005, 0.0499);
        assert!(passed(&check_errors(QuantityKind::Stress, &ok)));
        let bad = errors(0.04, 0.02, 0.005, 0.0501);
        let c = check_errors(QuantityKind::Stress, &bad);
        assert!(!passed(&c));
        assert!(!c[1].passed && c[0].passed && c[2].passed && c[3].passed);
    }

    #[test]
    fn the_error_must_keep_falling() {
        // Within the bands but the medium mesh is worse than the coarse one.
        let c = check_errors(QuantityKind::Displacement, &errors(0.01, 0.02, 0.005, 0.03));
        assert!(!c[2].passed && c[3].passed);
        // Equal errors do not count as falling.
        let c = check_errors(QuantityKind::Displacement, &errors(0.02, 0.02, 0.005, 0.03));
        assert!(!c[2].passed);
        // The fine mesh is worse than the medium one (by more than the allowance).
        let c = check_errors(
            QuantityKind::Displacement,
            &errors(0.04, 0.003, 0.0065, 0.03),
        );
        assert!(c[2].passed && !c[3].passed);
    }

    #[test]
    fn exact_fields_are_exempt_from_falling_only_at_round_off() {
        let c = check_errors(QuantityKind::Stress, &errors(1e-12, 3e-12, 2e-12, 1e-12));
        assert!(passed(&c));
        // 1e-5 is not round-off: a rise is judged by the in-band allowance, not exempt.
        let c = check_errors(QuantityKind::Stress, &errors(1e-5, 0.01, 1e-5, 1e-5));
        assert!(!c[2].passed);
    }

    #[test]
    fn nan_never_passes_through_the_round_off_floor() {
        let c = check_errors(QuantityKind::Stress, &errors(f64::NAN, 1e-9, 1e-9, 0.0));
        assert!(!c[2].passed);
        let c = check_errors(QuantityKind::Stress, &errors(0.02, f64::NAN, 1e-9, 0.0));
        assert!(!c[2].passed && !c[3].passed);
    }

    #[test]
    fn a_missing_result_fails() {
        let mut e = errors(0.04, 0.02, 0.005, 0.03);
        e.auto = None;
        let c = check_errors(QuantityKind::Displacement, &e);
        assert!(!c[1].passed && c[1].detail.contains("no result"));
        e = errors(0.04, 0.02, 0.005, 0.03);
        e.medium = None;
        let c = check_errors(QuantityKind::Displacement, &e);
        assert!(!c[2].passed && !c[3].passed);
    }

    #[test]
    fn a_small_rise_inside_the_band_is_allowed() {
        // Stress band 3 %, allowance 0.75 points: 0.5 % to 1.2 % is a rise of 0.7 points.
        let c = check_errors(QuantityKind::Stress, &errors(0.05, 0.005, 0.012, 0.01));
        assert!(c[3].passed, "{c:?}");
        // Displacement band 1 %, allowance 0.25 points: 0.4 % to 0.6 %.
        let c = check_errors(
            QuantityKind::Displacement,
            &errors(0.05, 0.004, 0.006, 0.01),
        );
        assert!(c[3].passed, "{c:?}");
    }

    #[test]
    fn a_rise_above_the_allowance_fails() {
        let c = check_errors(QuantityKind::Stress, &errors(0.05, 0.005, 0.0126, 0.01));
        assert!(!c[3].passed);
        let c = check_errors(
            QuantityKind::Displacement,
            &errors(0.05, 0.004, 0.0066, 0.01),
        );
        assert!(!c[3].passed);
    }

    #[test]
    fn a_rise_from_an_error_above_the_band_fails() {
        // Coarse 4 % (above the 3 % stress band) to medium 4.1 %: strict rule.
        let c = check_errors(QuantityKind::Stress, &errors(0.04, 0.041, 0.01, 0.01));
        assert!(!c[2].passed);
        // Just above the displacement band: 1.1 % to 1.2 %.
        let c = check_errors(
            QuantityKind::Displacement,
            &errors(0.011, 0.012, 0.005, 0.01),
        );
        assert!(!c[2].passed);
    }

    #[test]
    fn nan_fails_the_rise_allowance_too() {
        let c = check_errors(QuantityKind::Stress, &errors(0.01, f64::NAN, 0.01, 0.01));
        assert!(!c[2].passed && !c[3].passed);
        let c = check_errors(QuantityKind::Stress, &errors(f64::NAN, 0.01, 0.01, 0.01));
        assert!(!c[2].passed);
    }
}
