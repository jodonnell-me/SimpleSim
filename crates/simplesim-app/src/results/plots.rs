//! The numbers behind each result plot: values per node, colour range, factor of safety
//! clamping, the rounded deformed-shape scale and the plain-English labels.
//!
//! Units: mm, N, MPa. Nothing here draws; it is all pure and unit-tested.

use std::sync::Arc;

use simplesim_core::run::RunResults;

use crate::view3d::{ColorMap, ResultsView};

/// Largest factor of safety shown. Higher values are drawn as this and labelled "≥ 10".
pub const FOS_CAP: f64 = 10.0;

/// One result plot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Plot {
    /// Von Mises stress (MPa), the default.
    VonMises,
    /// Total displacement (mm).
    Displacement,
    /// Factor of safety (no unit), yield strength over von Mises stress, clamped to
    /// [0, [`FOS_CAP`]].
    FactorOfSafety,
}

impl Plot {
    /// All plots, in cycle order.
    pub const ALL: [Plot; 3] = [Plot::VonMises, Plot::Displacement, Plot::FactorOfSafety];

    /// Position in [`Plot::ALL`].
    pub fn index(self) -> usize {
        match self {
            Plot::VonMises => 0,
            Plot::Displacement => 1,
            Plot::FactorOfSafety => 2,
        }
    }

    /// Plain-English name.
    pub fn label(self) -> &'static str {
        match self {
            Plot::VonMises => "Von Mises stress",
            Plot::Displacement => "Displacement (total)",
            Plot::FactorOfSafety => "Factor of safety",
        }
    }

    /// Unit shown after values; empty for the factor of safety.
    pub fn unit(self) -> &'static str {
        match self {
            Plot::VonMises => "MPa",
            Plot::Displacement => "mm",
            Plot::FactorOfSafety => "",
        }
    }

    /// Title of the colour bar, with the unit.
    pub fn legend_title(self) -> &'static str {
        match self {
            Plot::VonMises => "Von Mises stress (MPa)",
            Plot::Displacement => "Displacement (mm)",
            Plot::FactorOfSafety => "Factor of safety",
        }
    }
}

/// A plot's values per node, with its colour range and the smallest and largest value.
#[derive(Debug, Clone, PartialEq)]
pub struct PlotData {
    /// One value per node (factor of safety already clamped).
    pub values: Vec<f64>,
    /// Colour range: (low, high).
    pub range: [f64; 2],
    /// Smallest finite value.
    pub min: f64,
    /// Largest finite value (at most [`FOS_CAP`] for the factor of safety).
    pub max: f64,
}

/// Clamps a factor of safety to [0, [`FOS_CAP`]]. Infinite values (zero stress) become
/// the cap, so the colour map never sees infinity. NaN counts as 0 (the worst case).
pub fn clamp_fos(value: f64) -> f64 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, FOS_CAP)
    }
}

/// The values of `plot` for the results, or `None` if the plot is not available (the
/// factor of safety without a yield strength).
pub fn plot_data(results: &RunResults, plot: Plot) -> Option<PlotData> {
    let values: Vec<f64> = match plot {
        Plot::VonMises => results.von_mises.clone(),
        Plot::Displacement => results.displacement_magnitude(),
        Plot::FactorOfSafety => results
            .factor_of_safety()?
            .into_iter()
            .map(clamp_fos)
            .collect(),
    };
    let finite = values.iter().copied().filter(|v| v.is_finite());
    let min = finite.clone().fold(f64::INFINITY, f64::min);
    let max = finite.fold(f64::NEG_INFINITY, f64::max);
    let (min, max) = if min.is_finite() && max.is_finite() {
        (min, max)
    } else {
        (0.0, 0.0)
    };
    let range = match plot {
        Plot::FactorOfSafety => [0.0, FOS_CAP],
        _ => [min, max],
    };
    Some(PlotData {
        values,
        range,
        min,
        max,
    })
}

/// The 3D view's result plot for `plot`, or `None` if the plot is not available.
pub fn build_view(results: &RunResults, plot: Plot, color_map: ColorMap) -> Option<ResultsView> {
    let data = plot_data(results, plot)?;
    Some(ResultsView {
        mesh: Arc::clone(&results.mesh),
        displacement: results.displacement.clone(),
        values: data.values,
        range: data.range,
        color_map,
        bands: 0,
        // Low factor of safety is the bad end, so its colours run the other way.
        reverse: plot == Plot::FactorOfSafety,
    })
}

/// The raw auto scale of the deformed shape (before rounding): the largest movement is
/// about a tenth of the part's size.
pub fn suggested_scale(results: &RunResults) -> f64 {
    build_view(results, Plot::VonMises, ColorMap::Viridis)
        .map(|v| v.suggested_scale())
        .unwrap_or(1.0)
}

/// Rounds a scale to the nearest of 1, 2, 2.5 or 5 times a power of ten, so the label
/// reads well: 237 → 250, 0.8 → 1. Non-positive or non-finite values give 1.
pub fn rounded_scale(raw: f64) -> f64 {
    if !raw.is_finite() || raw <= 0.0 {
        return 1.0;
    }
    let decade = raw.log10().floor() as i32;
    let mut best = 1.0;
    let mut best_distance = f64::INFINITY;
    for k in (decade - 1)..=(decade + 1) {
        for mantissa in [1.0, 2.0, 2.5, 5.0] {
            let candidate = mantissa * 10f64.powi(k);
            let distance = (candidate - raw).abs();
            if distance < best_distance {
                best_distance = distance;
                best = candidate;
            }
        }
    }
    best
}

/// "Shown 250× larger", or "Shown at true size" for a scale of 1.
pub fn deform_label(scale: f64) -> String {
    if (scale - 1.0).abs() < 1e-9 {
        "Shown at true size".into()
    } else if scale > 1.0 {
        format!("Shown {}× larger", plain_number(scale))
    } else {
        format!("Shown {}× true size", plain_number(scale))
    }
}

/// A number for a label: whole numbers without a decimal point.
fn plain_number(x: f64) -> String {
    if x.fract() == 0.0 {
        format!("{}", x as i64)
    } else {
        format_value(x)
    }
}

/// A value for the legend and the results tab: about three significant figures, no
/// trailing zeros, scientific notation for very large or very small values.
pub fn format_value(value: f64) -> String {
    if !value.is_finite() {
        return "-".into();
    }
    let a = value.abs();
    if a == 0.0 {
        return "0".into();
    }
    if !(0.01..10_000.0).contains(&a) {
        let text = format!("{value:.2e}");
        return match text.split_once('e') {
            Some((mantissa, exp)) => format!("{}e{exp}", trim_zeros(mantissa)),
            None => text,
        };
    }
    let decimals = if a >= 100.0 {
        0
    } else if a >= 10.0 {
        1
    } else {
        2
    };
    trim_zeros(&format!("{value:.decimals$}"))
}

/// Removes trailing zeros after a decimal point ("10.0" → "10", "2.50" → "2.5").
fn trim_zeros(text: &str) -> String {
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        text.to_string()
    }
}

/// The nine labels of the colour bar, from the low end to the high end. The top label of
/// the factor of safety reads "≥ 10".
pub fn legend_labels(plot: Plot, range: [f64; 2]) -> [String; 9] {
    let [lo, hi] = range;
    std::array::from_fn(|i| {
        if plot == Plot::FactorOfSafety && i == 8 {
            "≥ 10".to_string()
        } else {
            format_value(lo + (hi - lo) * i as f64 / 8.0)
        }
    })
}

/// A value with its unit, for the probe: "250 MPa", "2.5", "≥ 10".
pub fn value_text(plot: Plot, value: f64) -> String {
    match plot {
        Plot::FactorOfSafety if value >= FOS_CAP => "≥ 10".into(),
        Plot::FactorOfSafety => format_value(value),
        _ => format!("{} {}", format_value(value), plot.unit()),
    }
}

/// "Max 250 MPa · Min 0 MPa" for the results tab.
pub fn summary(plot: Plot, data: &PlotData) -> String {
    format!(
        "Max {} · Min {}",
        value_text(plot, data.max),
        value_text(plot, data.min)
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use simplesim_core::StudyId;
    use simplesim_core::run::FeMesh;

    fn results(von_mises: Vec<f64>, yield_strength: Option<f64>) -> RunResults {
        RunResults {
            dimension: simplesim_core::Dimension::Solid3d,
            study: StudyId(1),
            inputs_hash: String::new(),
            mesh: Arc::new(FeMesh::default()),
            displacement: vec![[3.0, 4.0, 0.0]; von_mises.len()],
            stress: vec![],
            von_mises,
            yield_strength,
            reaction_total: [0.0; 3],
            applied_total: [0.0; 3],
            checks: Default::default(),
            mesh_seconds: 0.0,
            solve_seconds: 0.0,
        }
    }

    #[test]
    fn rounding_of_the_deformed_scale() {
        assert_eq!(rounded_scale(237.0), 250.0);
        assert_eq!(rounded_scale(0.8), 1.0);
        assert_eq!(rounded_scale(1.0), 1.0);
        assert_eq!(rounded_scale(9.7), 10.0);
        assert_eq!(rounded_scale(0.0), 1.0);
        assert_eq!(rounded_scale(f64::INFINITY), 1.0);
        assert_eq!(rounded_scale(f64::NAN), 1.0);
    }

    #[test]
    fn deformed_labels() {
        assert_eq!(deform_label(250.0), "Shown 250× larger");
        assert_eq!(deform_label(1.0), "Shown at true size");
        assert_eq!(deform_label(0.5), "Shown 0.5× true size");
    }

    #[test]
    fn fos_is_clamped_and_infinity_never_reaches_the_map() {
        assert_eq!(clamp_fos(f64::INFINITY), 10.0);
        assert_eq!(clamp_fos(42.0), 10.0);
        assert_eq!(clamp_fos(2.5), 2.5);
        assert_eq!(clamp_fos(-1.0), 0.0);
        assert_eq!(clamp_fos(f64::NAN), 0.0);

        let r = results(vec![0.0, 100.0], Some(250.0));
        let data = plot_data(&r, Plot::FactorOfSafety).unwrap();
        assert_eq!(data.values, vec![10.0, 2.5]);
        assert_eq!(data.range, [0.0, 10.0]);
        assert_eq!(data.min, 2.5);
        assert_eq!(data.max, 10.0);
        assert!(data.values.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn fos_needs_a_yield_strength() {
        let r = results(vec![100.0], None);
        assert!(plot_data(&r, Plot::FactorOfSafety).is_none());
        assert!(build_view(&r, Plot::FactorOfSafety, ColorMap::Viridis).is_none());
        assert!(plot_data(&r, Plot::VonMises).is_some());
    }

    #[test]
    fn legend_has_nine_labels_with_the_cap_label_for_fos() {
        let labels = legend_labels(Plot::VonMises, [0.0, 80.0]);
        assert_eq!(labels.len(), 9);
        assert_eq!(labels[0], "0");
        assert_eq!(labels[1], "10");
        assert_eq!(labels[8], "80");
        let fos = legend_labels(Plot::FactorOfSafety, [0.0, 10.0]);
        assert_eq!(fos[0], "0");
        assert_eq!(fos[4], "5");
        assert_eq!(fos[8], "≥ 10");
    }

    #[test]
    fn values_are_short_and_plain() {
        assert_eq!(format_value(0.0), "0");
        assert_eq!(format_value(2.5), "2.5");
        assert_eq!(format_value(10.0), "10");
        assert_eq!(format_value(250.0), "250");
        assert_eq!(format_value(0.5), "0.5");
        assert_eq!(format_value(12345.0), "1.23e4");
        assert_eq!(format_value(0.001), "1e-3");
        assert_eq!(value_text(Plot::VonMises, 250.0), "250 MPa");
        assert_eq!(value_text(Plot::FactorOfSafety, 12.0), "≥ 10");
    }

    #[test]
    fn summary_gives_max_and_min_with_units() {
        let r = results(vec![0.0, 250.0], Some(250.0));
        let data = plot_data(&r, Plot::VonMises).unwrap();
        assert_eq!(summary(Plot::VonMises, &data), "Max 250 MPa · Min 0 MPa");
    }

    #[test]
    fn suggested_scale_of_a_moving_bar_is_finite_and_positive() {
        let r = results(vec![1.0, 2.0], Some(250.0));
        let s = suggested_scale(&r);
        assert!(s.is_finite() && s > 0.0);
    }
}
