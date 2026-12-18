//! The numbers Compare shows above and in each pane: the one colour scale shared by every
//! pane, the plots every ticked study can show, and each pane's one-line summary.
//!
//! Pure functions, unit-tested here. Units: mm, N, MPa (as the single view).

use simplesim_core::Dimension;
use simplesim_core::run::RunResults;
use simplesim_core::stress::FosCriterion;

use crate::results::plots::{self, Plot, PlotData};

/// The colour range shared by every pane: from the lowest low end to the highest high end
/// of the panes' own ranges (each worked out as in the single view, so the factor of
/// safety stays capped at [`plots::FOS_CAP`]). `None` when no pane has a range.
///
/// Never per pane: every pane is drawn with this range.
pub fn shared_range<I>(ranges: I) -> Option<[f64; 2]>
where
    I: IntoIterator<Item = [f64; 2]>,
{
    ranges
        .into_iter()
        .filter(|r| r[0].is_finite() && r[1].is_finite())
        .reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])])
}

/// The plot data of one pane: the single view's numbers for `plot` (see
/// [`plots::plot_data`]).
pub fn pane_data(results: &RunResults, plot: Plot, criterion: FosCriterion) -> Option<PlotData> {
    plots::plot_data(results, plot, criterion)
}

/// The plots every ticked study can show, in the order of [`Plot::ALL`]: a plot that
/// belongs to one kind of study only (hoop stress: axisymmetric) is offered only when
/// every ticked study is of that kind. `fos_ok` is false when a study's material lacks a
/// strength the factor-of-safety criterion needs.
pub fn common_plots(dimensions: &[Dimension], fos_ok: bool) -> Vec<Plot> {
    Plot::ALL
        .into_iter()
        .filter(|p| dimensions.iter().all(|d| p.applies_to(*d)))
        .filter(|p| fos_ok || *p != Plot::FactorOfSafety)
        .collect()
}

/// "Shared scale: 0.0 – 25.9 MPa" for the bar above the panes. Both ends are written with
/// the decimals of the larger end (as [`plots::format_value`] writes it), so a tiny low end
/// reads "0.0", a visible rounding, never a bare "0" and never "2.08e-5" next to "25.9".
/// Only an end that is exactly zero is written "0".
pub fn scale_text(plot: Plot, range: [f64; 2]) -> String {
    let unit = match plot.unit() {
        "" => String::new(),
        u => format!(" {u}"),
    };
    let capped = matches!(plot, Plot::FactorOfSafety | Plot::MeshQuality) && range[1] >= 10.0;
    let [lo, hi] = range_ends(range);
    let hi = if capped { "≥ 10".to_string() } else { hi };
    format!("Shared scale: {lo} \u{2013} {hi}{unit}")
}

/// The two ends of a range as text with one shared number of decimals: those of the end
/// with the larger size, at least one when an end that is not zero would round to zero.
/// Very large or very small ranges (written in scientific notation) keep each end's own
/// form.
pub fn range_ends(range: [f64; 2]) -> [String; 2] {
    let [lo, hi] = range;
    let larger = if lo.abs() > hi.abs() { lo } else { hi };
    let text = plots::format_value(larger);
    if text.contains('e') || !lo.is_finite() || !hi.is_finite() {
        return [plots::format_value(lo), plots::format_value(hi)];
    }
    let mut decimals = text.split_once('.').map_or(0, |(_, d)| d.len());
    let rounds_to_zero = |v: f64| v != 0.0 && (v * 10f64.powi(decimals as i32)).round() == 0.0;
    if decimals == 0 && (rounds_to_zero(lo) || rounds_to_zero(hi)) {
        // "0.0" shows that a small value was rounded; "0" would read as exactly zero.
        decimals = 1;
    }
    let write = |v: f64| {
        if v == 0.0 {
            "0".to_string()
        } else {
            format!("{v:.decimals$}")
        }
    };
    [write(lo), write(hi)]
}

/// A pane's line under its study name: "Max 205 MPa · Max displacement 0.12 mm" (the
/// factor of safety gives its lowest value, mesh quality its worst element).
pub fn pane_summary(plot: Plot, data: &PlotData, max_displacement: Option<f64>) -> String {
    let main = match plot {
        Plot::FactorOfSafety => format!("Min {}", plots::value_text(plot, data.min)),
        Plot::MeshQuality => format!("Worst {}", plots::value_text(plot, data.max)),
        _ => format!("Max {}", plots::value_text(plot, data.max)),
    };
    match max_displacement {
        Some(d) if plot != Plot::Displacement => format!(
            "{main} \u{b7} Max displacement {}",
            plots::value_text(Plot::Displacement, d)
        ),
        _ => main,
    }
}

/// The largest displacement of a result (mm), or `None` without nodes.
pub fn max_displacement(results: &RunResults) -> Option<f64> {
    results
        .displacement_magnitude()
        .into_iter()
        .filter(|v| v.is_finite())
        .reduce(f64::max)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use std::sync::Arc;

    use simplesim_core::StudyId;
    use simplesim_core::run::FeMesh;

    use super::*;

    /// Results with these von Mises values (MPa), displacements (mm, along X) and yield
    /// strength (MPa); no mesh is needed for the numbers.
    fn results(von_mises: Vec<f64>, ux: Vec<f64>, yield_strength: f64) -> RunResults {
        RunResults {
            strain: Vec::new(),
            reactions: Vec::new(),
            dimension: Dimension::Solid3d,
            study: StudyId(1),
            inputs_hash: String::new(),
            mesh: Arc::new(FeMesh::default()),
            displacement: ux.iter().map(|u| [*u, 0.0, 0.0]).collect(),
            stress: vec![],
            von_mises,
            yield_strength: Some(yield_strength),
            ultimate_strength: None,
            compressive_strength: None,
            reaction_total: [0.0; 3],
            applied_total: [0.0; 3],
            checks: Default::default(),
            mesh_seconds: 0.0,
            solve_seconds: 0.0,
        }
    }

    fn range_over(panes: &[RunResults], plot: Plot) -> [f64; 2] {
        shared_range(
            panes
                .iter()
                .map(|r| pane_data(r, plot, FosCriterion::VonMises).unwrap().range),
        )
        .unwrap()
    }

    #[test]
    fn the_shared_range_spans_every_pane_for_von_mises_displacement_and_safety() {
        // Pane 2 has the higher maximum and pane 1 the lower minimum.
        let steel = results(vec![5.0, 120.0, 150.0], vec![0.0, 0.02, 0.04], 250.0);
        let aluminium = results(vec![8.0, 140.0, 210.0], vec![0.0, 0.06, 0.12], 95.0);
        let panes = [steel, aluminium];

        assert_eq!(range_over(&panes, Plot::VonMises), [5.0, 210.0]);
        assert_eq!(range_over(&panes, Plot::Displacement), [0.0, 0.12]);
        // The factor of safety is capped as in the single view: 0 to 10 in every pane.
        assert_eq!(
            range_over(&panes, Plot::FactorOfSafety),
            [0.0, plots::FOS_CAP]
        );
        // Each pane alone has a narrower range: the shared one is not any pane's own.
        let own = pane_data(&panes[0], Plot::VonMises, FosCriterion::VonMises).unwrap();
        assert_eq!(own.range, [5.0, 150.0]);
        // The order of the panes does not matter.
        let swapped = [panes[1].clone(), panes[0].clone()];
        assert_eq!(range_over(&swapped, Plot::VonMises), [5.0, 210.0]);
    }

    #[test]
    fn a_pane_without_a_range_does_not_change_the_shared_one() {
        assert_eq!(
            shared_range([[1.0, 2.0], [f64::NAN, 9.0]]),
            Some([1.0, 2.0])
        );
        assert_eq!(shared_range(std::iter::empty()), None);
    }

    #[test]
    fn only_plots_every_ticked_study_has_are_offered() {
        let three_d = Dimension::Solid3d;
        let axi = Dimension::Axisymmetric;
        let plate = Dimension::PlaneStress { thickness: 3.0 };
        let mixed = common_plots(&[three_d, axi], true);
        assert!(
            !mixed.contains(&Plot::HoopStress),
            "3D + axisymmetric: no hoop"
        );
        assert!(mixed.contains(&Plot::VonMises) && mixed.contains(&Plot::FactorOfSafety));
        assert!(common_plots(&[axi, axi], true).contains(&Plot::HoopStress));
        let plane = common_plots(&[plate, Dimension::PlaneStrain], true);
        assert!(plane.contains(&Plot::StressU) && !plane.contains(&Plot::HoopStress));
        assert!(!common_plots(&[plate, axi], true).contains(&Plot::StressU));
        assert!(!common_plots(&[three_d, three_d], false).contains(&Plot::FactorOfSafety));
    }

    #[test]
    fn texts_are_plain_english() {
        assert_eq!(
            scale_text(Plot::VonMises, [0.0, 210.0]),
            "Shared scale: 0 \u{2013} 210 MPa"
        );
        // A tiny low end takes the larger end's decimals: rounded, never a bare "0".
        assert_eq!(
            scale_text(Plot::VonMises, [2.08e-5, 25.9]),
            "Shared scale: 0.0 \u{2013} 25.9 MPa"
        );
        assert_eq!(
            scale_text(Plot::VonMises, [2.08e-5, 210.0]),
            "Shared scale: 0.0 \u{2013} 210.0 MPa"
        );
        assert_eq!(
            scale_text(Plot::Displacement, [1.0e-6, 0.12]),
            "Shared scale: 0.00 \u{2013} 0.12 mm"
        );
        assert_eq!(
            range_ends([-50.3, 120.4]),
            ["-50".to_string(), "120".to_string()]
        );
        assert_eq!(
            range_ends([28.0, 298.0]),
            ["28".to_string(), "298".to_string()]
        );
        // Scientific ranges keep each end's own form.
        assert_eq!(
            range_ends([1.0e-7, 2.5e-5]),
            ["1e-7".to_string(), "2.5e-5".to_string()]
        );
        assert_eq!(
            scale_text(Plot::FactorOfSafety, [0.0, 10.0]),
            "Shared scale: 0 \u{2013} ≥ 10"
        );
        let r = results(vec![1.0, 205.0], vec![0.0, 0.12], 250.0);
        let data = pane_data(&r, Plot::VonMises, FosCriterion::VonMises).unwrap();
        assert_eq!(
            pane_summary(Plot::VonMises, &data, max_displacement(&r)),
            "Max 205 MPa \u{b7} Max displacement 0.12 mm"
        );
        let data = pane_data(&r, Plot::Displacement, FosCriterion::VonMises).unwrap();
        assert_eq!(
            pane_summary(Plot::Displacement, &data, max_displacement(&r)),
            "Max 0.12 mm"
        );
    }
}
