//! The numbers behind each result plot: values per node, colour range, factor of safety
//! clamping, the rounded deformed-shape scale and the plain-English labels.
//!
//! Units: mm, N, MPa. Nothing here draws; it is all pure and unit-tested.

use std::sync::Arc;

use simplesim_core::Dimension;
use simplesim_core::results_sampling::ResultField;
use simplesim_core::run::RunResults;
use simplesim_core::stress::FosCriterion;

use super::strain;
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
    /// Displacement in X, UX (mm), signed.
    DisplacementX,
    /// Displacement in Y, UY (mm), signed.
    DisplacementY,
    /// Displacement in Z, UZ (mm), signed.
    DisplacementZ,
    /// Largest principal stress P1 (MPa).
    PrincipalP1,
    /// Middle principal stress P2 (MPa).
    PrincipalP2,
    /// Smallest principal stress P3 (MPa).
    PrincipalP3,
    /// Tresca stress P1 − P3 (MPa), twice the maximum shear stress.
    Tresca,
    /// 3D only: normal stress in X, σx (MPa), world axes, tension positive.
    StressX,
    /// 3D only: normal stress in Y, σy (MPa), world axes, tension positive.
    StressY,
    /// 3D only: normal stress in Z, σz (MPa), world axes, tension positive.
    StressZ,
    /// 3D only: shear stress τxy (MPa), world axes.
    StressXY,
    /// 3D only: shear stress τyz (MPa), world axes.
    StressYZ,
    /// 3D only: shear stress τzx (MPa), world axes.
    StressZX,
    /// Axisymmetric only: hoop stress σθθ (MPa), around the axis.
    HoopStress,
    /// Axisymmetric only: radial stress σrr (MPa), away from the axis.
    RadialStress,
    /// Axisymmetric only: axial stress σaa (MPa), along the axis.
    AxialStress,
    /// Plane stress and plane strain only: normal stress along the section's u direction
    /// (MPa).
    StressU,
    /// Plane stress and plane strain only: normal stress along the section's v direction
    /// (MPa).
    StressV,
    /// Equivalent (von Mises) strain (no unit), from the strain tensor.
    EquivalentStrain,
    /// 3D only: normal strain in X, εx (no unit).
    StrainX,
    /// 3D only: normal strain in Y, εy (no unit).
    StrainY,
    /// 3D only: normal strain in Z, εz (no unit).
    StrainZ,
    /// 3D only: engineering shear strain γxy (no unit).
    ShearXY,
    /// 3D only: engineering shear strain γyz (no unit).
    ShearYZ,
    /// 3D only: engineering shear strain γzx (no unit).
    ShearZX,
    /// Largest principal strain E1 (no unit).
    PrincipalE1,
    /// Middle principal strain E2 (no unit).
    PrincipalE2,
    /// Smallest principal strain E3 (no unit).
    PrincipalE3,
    /// Plane stress and plane strain only: normal strain along the section's u direction.
    StrainU,
    /// Plane stress and plane strain only: normal strain along the section's v direction.
    StrainV,
    /// Axisymmetric only: radial strain εrr.
    StrainRadial,
    /// Axisymmetric only: axial strain εaa.
    StrainAxial,
    /// Axisymmetric only: hoop strain εθθ (u_r / r).
    StrainHoop,
    /// Factor of safety (no unit) by the chosen [`FosCriterion`], clamped to
    /// [0, [`FOS_CAP`]].
    FactorOfSafety,
    /// Aspect ratio of each element (1 = regular, larger = worse), flat per element. Not a
    /// result of the run but of the mesh; it is not in the plot cycle until ticked.
    MeshQuality,
    /// Estimated error of each element in % (Zienkiewicz-Zhu), flat per element. A guide
    /// for where the mesh is too coarse; it changes no result. Advanced mode only.
    ErrorEstimate,
    /// A displacement or stress component along the axes of a coordinate system (or
    /// radial, hoop, axial about its Z axis). Which one is the Results tab's choice (see
    /// [`super::component`]), so [`plot_data`] has no values for it alone. Advanced mode only.
    Component,
}

/// Elements with an aspect ratio above this are counted as poor ("worse than 10:1").
pub const POOR_ASPECT_RATIO: f64 = 10.0;

/// Largest aspect ratio the colour bar reaches; worse elements are drawn in the top colour
/// and the top label reads "≥ 10".
pub const QUALITY_CAP: f64 = POOR_ASPECT_RATIO;

/// Value drawn for an element whose aspect ratio is infinite or not a number (a flat or
/// broken element), so the colour map and the numbers stay finite.
pub const BROKEN_ELEMENT_VALUE: f64 = 1.0e6;

impl Plot {
    /// All plots, in cycle order.
    pub const ALL: [Plot; 39] = [
        Plot::VonMises,
        Plot::Displacement,
        Plot::DisplacementX,
        Plot::DisplacementY,
        Plot::DisplacementZ,
        Plot::PrincipalP1,
        Plot::PrincipalP2,
        Plot::PrincipalP3,
        Plot::Tresca,
        Plot::StressX,
        Plot::StressY,
        Plot::StressZ,
        Plot::StressXY,
        Plot::StressYZ,
        Plot::StressZX,
        Plot::HoopStress,
        Plot::RadialStress,
        Plot::AxialStress,
        Plot::StressU,
        Plot::StressV,
        Plot::EquivalentStrain,
        Plot::StrainX,
        Plot::StrainY,
        Plot::StrainZ,
        Plot::ShearXY,
        Plot::ShearYZ,
        Plot::ShearZX,
        Plot::PrincipalE1,
        Plot::PrincipalE2,
        Plot::PrincipalE3,
        Plot::StrainU,
        Plot::StrainV,
        Plot::StrainRadial,
        Plot::StrainAxial,
        Plot::StrainHoop,
        Plot::FactorOfSafety,
        Plot::MeshQuality,
        Plot::ErrorEstimate,
        Plot::Component,
    ];

    /// Position in [`Plot::ALL`].
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|p| *p == self).unwrap_or(0)
    }

    /// Plain-English name.
    pub fn label(self) -> &'static str {
        match self {
            Plot::VonMises => "Von Mises stress",
            Plot::Displacement => "Displacement (total)",
            Plot::DisplacementX => "Displacement in X (UX)",
            Plot::DisplacementY => "Displacement in Y (UY)",
            Plot::DisplacementZ => "Displacement in Z (UZ)",
            Plot::StressX => "Stress in X (σx)",
            Plot::StressY => "Stress in Y (σy)",
            Plot::StressZ => "Stress in Z (σz)",
            Plot::StressXY => "Shear stress XY (τxy)",
            Plot::StressYZ => "Shear stress YZ (τyz)",
            Plot::StressZX => "Shear stress ZX (τzx)",
            Plot::PrincipalP1 => "Principal stress P1 (largest)",
            Plot::PrincipalP2 => "Principal stress P2 (middle)",
            Plot::PrincipalP3 => "Principal stress P3 (smallest)",
            Plot::Tresca => "Tresca stress (max shear)",
            Plot::HoopStress => "Hoop stress (around the axis)",
            Plot::RadialStress => "Radial stress",
            Plot::AxialStress => "Axial stress",
            Plot::StressU => "Stress in the u direction",
            Plot::StressV => "Stress in the v direction",
            Plot::EquivalentStrain => "Equivalent strain (von Mises)",
            Plot::StrainX => "Strain in X (εx)",
            Plot::StrainY => "Strain in Y (εy)",
            Plot::StrainZ => "Strain in Z (εz)",
            Plot::ShearXY => "Shear strain XY (γxy)",
            Plot::ShearYZ => "Shear strain YZ (γyz)",
            Plot::ShearZX => "Shear strain ZX (γzx)",
            Plot::PrincipalE1 => "Principal strain E1 (largest)",
            Plot::PrincipalE2 => "Principal strain E2 (middle)",
            Plot::PrincipalE3 => "Principal strain E3 (smallest)",
            Plot::StrainU => "Strain in the u direction (εu)",
            Plot::StrainV => "Strain in the v direction (εv)",
            Plot::StrainRadial => "Radial strain (εr)",
            Plot::StrainAxial => "Axial strain (εa)",
            Plot::StrainHoop => "Hoop strain (εθ)",
            Plot::FactorOfSafety => "Factor of safety",
            Plot::MeshQuality => "Mesh quality (aspect ratio)",
            Plot::ErrorEstimate => "Error estimate (%)",
            Plot::Component => "Component in a coordinate system",
        }
    }

    /// True for the plots that Simple mode hides: principal stresses P1 to P3, Tresca, the stress
    /// components and every strain plot. Advanced mode shows them all. One place decides this;
    /// every menu asks it (through `Action::is_advanced` or directly).
    pub fn is_advanced(self) -> bool {
        matches!(
            self,
            Plot::PrincipalP1
                | Plot::PrincipalP2
                | Plot::PrincipalP3
                | Plot::Tresca
                | Plot::StressX
                | Plot::StressY
                | Plot::StressZ
                | Plot::StressXY
                | Plot::StressYZ
                | Plot::StressZX
                | Plot::ErrorEstimate
                | Plot::Component
        ) || self.is_strain()
    }

    /// The result field (the one MCP and the command line call `ux`, `sxx`, ...) that holds
    /// this plot's values per node, for the displacement and stress component plots.
    /// These plots read their values from [`ResultField::values`], so the window, MCP
    /// `sample_points` and the exports all show the same nodal numbers.
    pub fn result_field(self) -> Option<ResultField> {
        match self {
            Plot::DisplacementX => Some(ResultField::DisplacementX),
            Plot::DisplacementY => Some(ResultField::DisplacementY),
            Plot::DisplacementZ => Some(ResultField::DisplacementZ),
            Plot::StressX => Some(ResultField::StressXX),
            Plot::StressY => Some(ResultField::StressYY),
            Plot::StressZ => Some(ResultField::StressZZ),
            Plot::StressXY => Some(ResultField::StressXY),
            Plot::StressYZ => Some(ResultField::StressYZ),
            Plot::StressZX => Some(ResultField::StressZX),
            _ => None,
        }
    }

    /// True for the plots of one signed component (stress components, displacement in X,
    /// Y or Z): both ends of the colour bar matter, so the lowest value is shown next to the
    /// highest.
    pub fn is_signed_component(self) -> bool {
        self.result_field().is_some()
    }

    /// True for the strain plots (no unit; they need `RunResults::strain`).
    pub fn is_strain(self) -> bool {
        strain::is_strain(self)
    }

    /// True if the plot belongs to results of this kind of study: hoop, radial and axial
    /// stress only to axisymmetric studies, the u and v stresses only to plane stress and
    /// plane strain studies; every other plot to all studies.
    pub fn applies_to(self, dimension: Dimension) -> bool {
        match self {
            Plot::HoopStress | Plot::RadialStress | Plot::AxialStress => {
                matches!(dimension, Dimension::Axisymmetric)
            }
            Plot::StressU | Plot::StressV | Plot::StrainU | Plot::StrainV => matches!(
                dimension,
                Dimension::PlaneStress { .. } | Dimension::PlaneStrain
            ),
            Plot::StrainRadial | Plot::StrainAxial | Plot::StrainHoop => {
                matches!(dimension, Dimension::Axisymmetric)
            }
            Plot::StrainX
            | Plot::StrainY
            | Plot::StrainZ
            | Plot::ShearXY
            | Plot::ShearYZ
            | Plot::ShearZX
            | Plot::StressX
            | Plot::StressY
            | Plot::StressZ
            | Plot::StressXY
            | Plot::StressYZ
            | Plot::StressZX => matches!(dimension, Dimension::Solid3d),
            Plot::DisplacementX | Plot::DisplacementY | Plot::DisplacementZ => {
                !matches!(dimension, Dimension::Axisymmetric)
            }
            Plot::Component => super::component::applies_to(dimension),
            _ => true,
        }
    }

    /// Unit shown after values; empty for the factor of safety.
    pub fn unit(self) -> &'static str {
        match self {
            Plot::Displacement
            | Plot::DisplacementX
            | Plot::DisplacementY
            | Plot::DisplacementZ => "mm",
            Plot::FactorOfSafety | Plot::MeshQuality | Plot::Component => "",
            Plot::ErrorEstimate => "%",
            p if p.is_strain() => "",
            _ => "MPa",
        }
    }

    /// Title of the colour bar, with the unit. The factor of safety's title names the
    /// criterion only through [`legend_title`].
    pub fn legend_title(self) -> &'static str {
        match self {
            Plot::VonMises => "Von Mises stress (MPa)",
            Plot::Displacement => "Displacement (mm)",
            Plot::DisplacementX => "Displacement in X, UX (mm)",
            Plot::DisplacementY => "Displacement in Y, UY (mm)",
            Plot::DisplacementZ => "Displacement in Z, UZ (mm)",
            Plot::StressX => "Stress in X, \u{3c3}x (MPa)",
            Plot::StressY => "Stress in Y, \u{3c3}y (MPa)",
            Plot::StressZ => "Stress in Z, \u{3c3}z (MPa)",
            Plot::StressXY => "Shear stress XY, \u{3c4}xy (MPa)",
            Plot::StressYZ => "Shear stress YZ, \u{3c4}yz (MPa)",
            Plot::StressZX => "Shear stress ZX, \u{3c4}zx (MPa)",
            Plot::PrincipalP1 => "Principal stress P1 (MPa)",
            Plot::PrincipalP2 => "Principal stress P2 (MPa)",
            Plot::PrincipalP3 => "Principal stress P3 (MPa)",
            Plot::Tresca => "Tresca stress P1 \u{2212} P3 (MPa)",
            Plot::HoopStress => "Hoop stress (MPa)",
            Plot::RadialStress => "Radial stress (MPa)",
            Plot::AxialStress => "Axial stress (MPa)",
            Plot::StressU => "Stress in u (MPa)",
            Plot::StressV => "Stress in v (MPa)",
            Plot::EquivalentStrain => "Equivalent strain (no unit)",
            Plot::StrainX => "Strain in X, \u{3b5}x (no unit)",
            Plot::StrainY => "Strain in Y, \u{3b5}y (no unit)",
            Plot::StrainZ => "Strain in Z, \u{3b5}z (no unit)",
            Plot::ShearXY => "Shear strain XY, \u{3b3}xy (no unit)",
            Plot::ShearYZ => "Shear strain YZ, \u{3b3}yz (no unit)",
            Plot::ShearZX => "Shear strain ZX, \u{3b3}zx (no unit)",
            Plot::PrincipalE1 => "Principal strain E1 (no unit)",
            Plot::PrincipalE2 => "Principal strain E2 (no unit)",
            Plot::PrincipalE3 => "Principal strain E3 (no unit)",
            Plot::StrainU => "Strain in u (no unit)",
            Plot::StrainV => "Strain in v (no unit)",
            Plot::StrainRadial => "Radial strain (no unit)",
            Plot::StrainAxial => "Axial strain (no unit)",
            Plot::StrainHoop => "Hoop strain (no unit)",
            Plot::FactorOfSafety => "Factor of safety",
            Plot::MeshQuality => "Mesh quality (aspect ratio)",
            Plot::ErrorEstimate => "Error estimate (%)",
            Plot::Component => "Component in a coordinate system",
        }
    }
}

/// Title of the colour bar: [`Plot::legend_title`], and for the factor of safety also
/// the criterion, so a picture always says how it was worked out.
pub fn legend_title(plot: Plot, criterion: FosCriterion) -> String {
    match plot {
        Plot::FactorOfSafety => format!("Factor of safety, {}", criterion_short(criterion)),
        _ => plot.legend_title().to_owned(),
    }
}

/// Short criterion name for the colour bar.
pub fn criterion_short(criterion: FosCriterion) -> &'static str {
    criterion.short_name()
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
    /// For a plot with a value per element (mesh quality): the value of each element, in
    /// element order. `values` then holds, for each node, the worst value of the elements
    /// that touch it (used by the probe and the max/min pins).
    pub element_values: Option<Vec<f64>>,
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
/// factor of safety when the material lacks a strength that `criterion` needs).
pub fn plot_data(results: &RunResults, plot: Plot, criterion: FosCriterion) -> Option<PlotData> {
    if plot == Plot::MeshQuality {
        return quality_plot_data(results);
    }
    if plot == Plot::ErrorEstimate {
        return error_plot_data(results);
    }
    let principal = |k: usize| results.principal_stresses().iter().map(|p| p[k]).collect();
    // (σuu or σrr, σvv or σaa, σnn or σθθ, τuv) of a 2D result.
    let section = |k: usize| -> Option<Vec<f64>> {
        plot.applies_to(results.dimension)
            .then(|| results.section_components())
            .flatten()
            .map(|c| c.iter().map(|s| s[k]).collect())
    };
    let values: Vec<f64> = match plot {
        Plot::VonMises => results.von_mises.clone(),
        Plot::Displacement => results.displacement_magnitude(),
        Plot::PrincipalP1 => principal(0),
        Plot::PrincipalP2 => principal(1),
        Plot::PrincipalP3 => principal(2),
        Plot::Tresca => results.tresca(),
        Plot::RadialStress | Plot::StressU => section(0)?,
        Plot::AxialStress | Plot::StressV => section(1)?,
        Plot::HoopStress => section(2)?,
        Plot::FactorOfSafety => results
            .factor_of_safety_by(criterion)
            .ok()?
            .into_iter()
            .map(clamp_fos)
            .collect(),
        Plot::MeshQuality | Plot::ErrorEstimate | Plot::Component => return None,
        p if p.result_field().is_some() => p
            .applies_to(results.dimension)
            .then(|| p.result_field())
            .flatten()?
            .values(results)
            .ok()?,
        p if p.is_strain() => strain::values(results, p)?,
        _ => return None,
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
        element_values: None,
    })
}

/// The mesh quality plot: aspect ratio per element (see [`simplesim_mesh::mesh_quality`]).
/// Infinite or broken values are drawn as [`BROKEN_ELEMENT_VALUE`]. The colour range runs
/// from 1 (a regular element) to the worst value, at most [`QUALITY_CAP`].
fn quality_plot_data(results: &RunResults) -> Option<PlotData> {
    let mesh = &results.mesh;
    let quality = simplesim_mesh::mesh_quality(mesh);
    let elements: Vec<f64> = quality
        .aspect_ratio
        .iter()
        .map(|&v| {
            if v.is_finite() {
                v
            } else {
                BROKEN_ELEMENT_VALUE
            }
        })
        .collect();
    if elements.is_empty() {
        return None;
    }
    // Per node: the worst element that touches it.
    let mut nodes = vec![1.0_f64; mesh.nodes.len()];
    let corners = |e: usize| -> Vec<usize> {
        if mesh.tets.is_empty() {
            // 2D: the mid-edge nodes of Tri6 too (they are drawn and can be probed).
            let mut nodes = mesh.tris.get(e).map(|t| t.to_vec()).unwrap_or_default();
            nodes.extend(mesh.tri_mid.get(e).into_iter().flatten());
            nodes
        } else {
            mesh.tets.get(e).map(|t| t.to_vec()).unwrap_or_default()
        }
    };
    for (e, &value) in elements.iter().enumerate() {
        for n in corners(e) {
            if let Some(slot) = nodes.get_mut(n) {
                *slot = slot.max(value);
            }
        }
    }
    let min = elements.iter().copied().fold(f64::INFINITY, f64::min);
    let max = elements.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    Some(PlotData {
        values: nodes,
        range: [1.0, max.clamp(2.0, QUALITY_CAP)],
        min,
        max,
        element_values: Some(elements),
    })
}

/// The error estimate plot: the estimated error of each element in % (flat per element).
/// `values` holds, per node, the mean of the elements that use the node
/// ([`simplesim_core::error_estimate::ErrorEstimate::nodal_percent`]), for the probe and the
/// pins. `None` for results without an estimate (runs from before 0.9.2).
fn error_plot_data(results: &RunResults) -> Option<PlotData> {
    let estimate = results.error_estimate.as_ref()?;
    let elements = estimate.element_percent.clone();
    if elements.is_empty() {
        return None;
    }
    let finite = elements.iter().copied().filter(|v| v.is_finite());
    let min = finite.clone().fold(f64::INFINITY, f64::min);
    let max = finite.fold(f64::NEG_INFINITY, f64::max);
    let (min, max) = if min.is_finite() && max.is_finite() {
        (min, max)
    } else {
        (0.0, 0.0)
    };
    Some(PlotData {
        values: estimate.nodal_percent(&results.mesh),
        range: [0.0, max],
        min,
        max,
        element_values: Some(elements),
    })
}

/// How many elements have an aspect ratio worse than [`POOR_ASPECT_RATIO`] (10:1), for the
/// line in the Results tab.
pub fn poor_element_count(results: &RunResults) -> usize {
    simplesim_mesh::mesh_quality(&results.mesh).count_aspect_worse_than(POOR_ASPECT_RATIO)
}

/// The Results tab line about element quality: "No elements worse than 10:1" or
/// "3 elements worse than 10:1".
pub fn quality_line(count: usize) -> String {
    match count {
        0 => "No elements worse than 10:1".to_string(),
        1 => "1 element worse than 10:1".to_string(),
        n => format!("{n} elements worse than 10:1"),
    }
}

/// The 3D view's result plot for `plot`, or `None` if the plot is not available.
pub fn build_view(
    results: &RunResults,
    plot: Plot,
    criterion: FosCriterion,
    color_map: ColorMap,
) -> Option<ResultsView> {
    build_view_with(results, plot, criterion, color_map, None)
}

/// [`plot_data`], with the Results tab's choice for [`Plot::Component`].
pub fn plot_data_with(
    results: &RunResults,
    plot: Plot,
    criterion: FosCriterion,
    component: Option<&super::component::ComponentPlot>,
) -> Option<PlotData> {
    match (plot, component) {
        (Plot::Component, Some(c)) => super::component::plot_data(results, c).ok(),
        _ => plot_data(results, plot, criterion),
    }
}

/// [`build_view`], with the Results tab's choice for [`Plot::Component`].
pub fn build_view_with(
    results: &RunResults,
    plot: Plot,
    criterion: FosCriterion,
    color_map: ColorMap,
    component: Option<&super::component::ComponentPlot>,
) -> Option<ResultsView> {
    if results.thin.is_some() {
        // Shells and beams as they open: the higher of both sides.
        let (side, all) = (Default::default(), super::thin_draw::Shown::all());
        // Without the project's materials there are no strain plots of shells and beams:
        // those who show them ask [`super::thin_draw::draw`].
        let materials = Default::default();
        return super::thin_draw::draw(
            results, &materials, plot, criterion, color_map, component, side, &all,
        )
        .map(|d| d.view);
    }
    let data = plot_data_with(results, plot, criterion, component)?;
    Some(ResultsView {
        mesh: Arc::clone(&results.mesh),
        displacement: results.displacement.clone(),
        values: data.values,
        range: data.range,
        color_map,
        bands: 0,
        element_values: data.element_values,
        // Low factor of safety is the bad end, so its colours run the other way.
        reverse: plot == Plot::FactorOfSafety,
    })
}

/// The raw auto scale of the deformed shape (before rounding): the largest movement is
/// about a tenth of the part's size.
pub fn suggested_scale(results: &RunResults) -> f64 {
    build_view(
        results,
        Plot::VonMises,
        FosCriterion::VonMises,
        ColorMap::Viridis,
    )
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
pub(crate) fn plain_number(x: f64) -> String {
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
    let [lo_text, hi_text] = range_ends(range);
    std::array::from_fn(|i| {
        if matches!(plot, Plot::FactorOfSafety | Plot::MeshQuality) && i == 8 && hi >= 10.0 {
            "≥ 10".to_string()
        } else if i == 0 {
            lo_text.clone()
        } else if i == 8 {
            hi_text.clone()
        } else {
            format_value(lo + (hi - lo) * i as f64 / 8.0)
        }
    })
}

/// The two ends of a range as text. The end with the larger size is written as
/// [`format_value`] writes it. The smaller end uses that end's decimals, raised to the
/// decimals it needs for two significant figures (trailing zeros dropped: 1.2, 0.5), but at
/// most one more. If it needs more than that, it is never written as a zero: it reads
/// "< 0.1" (or "> -0.1" when negative), the limit having the larger end's decimals. Only an
/// end that is exactly zero reads "0". Very large or very small ranges (scientific
/// notation) keep each end's own form.
///
/// Examples: `[1.2, 8]` gives "1.2" and "8"; `[2.08e-5, 25.9]` gives "< 0.1" and "25.9";
/// `[0.004, 120]` gives "< 1" and "120".
pub fn range_ends(range: [f64; 2]) -> [String; 2] {
    let [lo, hi] = range;
    if !lo.is_finite() || !hi.is_finite() {
        return [format_value(lo), format_value(hi)];
    }
    let lo_is_smaller = lo.abs() <= hi.abs();
    let (small, big) = if lo_is_smaller { (lo, hi) } else { (hi, lo) };
    let big_text = format_value(big);
    if big_text.contains('e') {
        return [format_value(lo), format_value(hi)];
    }
    let shared = big_text.split_once('.').map_or(0, |(_, d)| d.len());
    let small_text = if small == 0.0 {
        "0".to_string()
    } else {
        let needed = decimals_for_two_figures(small);
        if needed <= shared + 1 {
            {
                let decimals = needed.max(shared);
                format!("{small:.decimals$}")
            }
        } else {
            let limit = format!("{:.shared$}", 10f64.powi(-(shared as i32)));
            if small > 0.0 {
                format!("< {limit}")
            } else {
                format!("> -{limit}")
            }
        }
    };
    if lo_is_smaller {
        [small_text, big_text]
    } else {
        [big_text, small_text]
    }
}

/// The decimals that write a non-zero `v` with two significant figures, trailing zeros
/// dropped (1.2 gives 1, 0.5 gives 1, 0.004 gives 3, 50.3 gives 0).
fn decimals_for_two_figures(v: f64) -> usize {
    let text = format!("{:.1e}", v.abs());
    let Some((mantissa, exponent)) = text.split_once('e') else {
        return 0;
    };
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let mut decimals = (1 - exponent).max(0) as usize;
    if mantissa.ends_with('0') && decimals > 0 {
        decimals -= 1;
    }
    decimals
}

/// A value with its unit, for the probe: "250 MPa", "2.5", "≥ 10".
pub fn value_text(plot: Plot, value: f64) -> String {
    match plot {
        Plot::FactorOfSafety if value >= FOS_CAP => "≥ 10".into(),
        Plot::FactorOfSafety => format_value(value),
        Plot::MeshQuality if value >= BROKEN_ELEMENT_VALUE => "flat or broken".into(),
        Plot::MeshQuality => format_value(value),
        Plot::ErrorEstimate => format!("{} %", simplesim_core::error_estimate::percent_text(value)),
        _ if plot.unit().is_empty() => format_value(value),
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
            error_estimate: None,
            adaptive: None,
            assembly: None,
            thin: None,
            strain: Vec::new(),
            reactions: Vec::new(),
            dimension: simplesim_core::Dimension::Solid3d,
            study: StudyId(1),
            inputs_hash: String::new(),
            mesh: Arc::new(FeMesh::default()),
            displacement: vec![[3.0, 4.0, 0.0]; von_mises.len()],
            stress: vec![],
            von_mises,
            yield_strength,
            ultimate_strength: None,
            compressive_strength: None,
            reaction_total: [0.0; 3],
            applied_total: [0.0; 3],
            checks: Default::default(),
            mesh_seconds: 0.0,
            solve_seconds: 0.0,
        }
    }

    /// A mesh of one regular tetrahedron and one flattened one (shared face 1-2-3).
    fn quality_mesh() -> FeMesh {
        FeMesh {
            nodes: vec![
                [1.0, 1.0, 1.0],
                [1.0, -1.0, -1.0],
                [-1.0, -1.0, 1.0],
                [-1.0, 1.0, -1.0],
                [-1.0, 1.0, 1.0],
            ],
            // The second element: nearly flat (node 4 almost in the plane of 1, 2, 3 is not
            // needed; it simply is far from regular).
            tets: vec![[0, 1, 2, 3], [1, 2, 3, 4]],
            ..Default::default()
        }
    }

    #[test]
    fn the_mesh_quality_plot_has_one_value_per_element_and_one_per_node() {
        let mut r = results(vec![0.0; 5], Some(250.0));
        r.mesh = Arc::new(quality_mesh());
        let data = plot_data(&r, Plot::MeshQuality, FosCriterion::VonMises).unwrap();
        let elements = data.element_values.as_ref().unwrap();
        assert_eq!(elements.len(), 2);
        assert!((elements[0] - 1.0).abs() < 1e-12, "regular tetrahedron");
        assert!(elements[1] > 1.0);
        assert_eq!(data.values.len(), 5);
        // A node takes the worst element that touches it: node 0 only the regular one.
        assert!((data.values[0] - 1.0).abs() < 1e-12);
        assert!((data.values[1] - elements[0].max(elements[1])).abs() < 1e-12);
        assert!((data.min - 1.0).abs() < 1e-12);
        assert_eq!(data.max, elements[1]);
        assert_eq!(data.range[0], 1.0);
        assert!(data.range[1] >= 2.0 && data.range[1] <= QUALITY_CAP);
        // The view draws flat per element.
        let view = build_view(
            &r,
            Plot::MeshQuality,
            FosCriterion::VonMises,
            ColorMap::Viridis,
        )
        .unwrap();
        assert_eq!(view.element_values.as_ref().unwrap().len(), 2);
        // Other plots have no element values.
        assert!(
            plot_data(&r, Plot::VonMises, FosCriterion::VonMises)
                .unwrap()
                .element_values
                .is_none()
        );
    }

    #[test]
    fn a_broken_element_stays_finite_and_is_counted() {
        let mut mesh = quality_mesh();
        mesh.nodes[4] = [1.0, -1.0, -1.0]; // the second element collapses onto node 1
        let mut r = results(vec![0.0; 5], None);
        r.mesh = Arc::new(mesh);
        let data = plot_data(&r, Plot::MeshQuality, FosCriterion::VonMises).unwrap();
        assert!(data.element_values.unwrap().iter().all(|v| v.is_finite()));
        assert_eq!(data.max, BROKEN_ELEMENT_VALUE);
        assert_eq!(data.range[1], QUALITY_CAP);
        assert_eq!(poor_element_count(&r), 1);
        assert_eq!(value_text(Plot::MeshQuality, data.max), "flat or broken");
    }

    #[test]
    fn the_quality_line_and_labels_are_plain_english() {
        assert_eq!(quality_line(0), "No elements worse than 10:1");
        assert_eq!(quality_line(1), "1 element worse than 10:1");
        assert_eq!(quality_line(12), "12 elements worse than 10:1");
        assert_eq!(Plot::MeshQuality.label(), "Mesh quality (aspect ratio)");
        assert_eq!(
            Plot::MeshQuality.legend_title(),
            "Mesh quality (aspect ratio)"
        );
        let labels = legend_labels(Plot::MeshQuality, [1.0, 10.0]);
        assert_eq!(labels[0], "1");
        assert_eq!(labels[8], "≥ 10");
        // A good mesh (colour bar ends below 10) shows its true top value.
        assert_eq!(legend_labels(Plot::MeshQuality, [1.0, 4.0])[8], "4");
        assert_eq!(value_text(Plot::MeshQuality, 3.2), "3.2");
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
        let data = plot_data(&r, Plot::FactorOfSafety, FosCriterion::VonMises).unwrap();
        assert_eq!(data.values, vec![10.0, 2.5]);
        assert_eq!(data.range, [0.0, 10.0]);
        assert_eq!(data.min, 2.5);
        assert_eq!(data.max, 10.0);
        assert!(data.values.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn fos_needs_a_yield_strength() {
        let r = results(vec![100.0], None);
        let vm = FosCriterion::VonMises;
        assert!(plot_data(&r, Plot::FactorOfSafety, vm).is_none());
        assert!(build_view(&r, Plot::FactorOfSafety, vm, ColorMap::Viridis).is_none());
        assert!(plot_data(&r, Plot::VonMises, vm).is_some());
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
        let data = plot_data(&r, Plot::VonMises, FosCriterion::VonMises).unwrap();
        assert_eq!(summary(Plot::VonMises, &data), "Max 250 MPa · Min 0 MPa");
    }

    #[test]
    fn suggested_scale_of_a_moving_bar_is_finite_and_positive() {
        let r = results(vec![1.0, 2.0], Some(250.0));
        let s = suggested_scale(&r);
        assert!(s.is_finite() && s > 0.0);
    }

    /// Two nodes: (σx = 80, σy = −40, τxy = 25) → P = 85, 0, −45; and zero stress.
    fn stressed(yield_strength: Option<f64>, compressive: Option<f64>) -> RunResults {
        let s = [80.0, -40.0, 0.0, 25.0, 0.0, 0.0];
        let mut r = results(
            vec![simplesim_core::run::von_mises(&s), 0.0],
            yield_strength,
        );
        r.stress = vec![s, [0.0; 6]];
        r.ultimate_strength = Some(200.0);
        r.compressive_strength = compressive;
        r
    }

    #[test]
    fn principal_and_tresca_plots() {
        let r = stressed(Some(260.0), None);
        let vm = FosCriterion::VonMises;
        let close = |a: f64, b: f64| (a - b).abs() < 1e-12;
        let p1 = plot_data(&r, Plot::PrincipalP1, vm).unwrap();
        let p2 = plot_data(&r, Plot::PrincipalP2, vm).unwrap();
        let p3 = plot_data(&r, Plot::PrincipalP3, vm).unwrap();
        let t = plot_data(&r, Plot::Tresca, vm).unwrap();
        assert!(close(p1.values[0], 85.0) && close(p1.max, 85.0));
        assert!(close(p2.values[0], 0.0));
        assert!(close(p3.values[0], -45.0) && close(p3.min, -45.0));
        assert_eq!(p3.range, [p3.min, p3.max]);
        assert!(close(t.values[0], 130.0) && t.values[1] == 0.0);
        assert_eq!(value_text(Plot::Tresca, 130.0), "130 MPa");
    }

    #[test]
    fn factor_of_safety_follows_the_criterion() {
        let r = stressed(Some(260.0), None);
        let tresca = plot_data(&r, Plot::FactorOfSafety, FosCriterion::Tresca).unwrap();
        assert!((tresca.values[0] - 2.0).abs() < 1e-12);
        assert_eq!(tresca.values[1], FOS_CAP);
        // Mohr-Coulomb needs the compressive strength.
        assert!(plot_data(&r, Plot::FactorOfSafety, FosCriterion::MohrCoulomb).is_none());
        let r = stressed(None, Some(800.0));
        assert!(plot_data(&r, Plot::FactorOfSafety, FosCriterion::VonMises).is_none());
        let mc = plot_data(&r, Plot::FactorOfSafety, FosCriterion::MohrCoulomb).unwrap();
        assert!((mc.values[0] - 1.0 / 0.48125).abs() < 1e-12);
    }

    #[test]
    fn legend_titles_name_the_criterion() {
        assert_eq!(
            legend_title(Plot::FactorOfSafety, FosCriterion::Tresca),
            "Factor of safety, Tresca"
        );
        assert_eq!(
            legend_title(Plot::PrincipalP1, FosCriterion::Tresca),
            "Principal stress P1 (MPa)"
        );
        assert_eq!(Plot::ALL.len(), 39);
        for (i, p) in Plot::ALL.iter().enumerate() {
            assert_eq!(p.index(), i);
        }
    }

    #[test]
    fn colour_bar_ends_follow_the_two_figure_rule_and_never_read_zero_for_a_value() {
        let ends = |lo: f64, hi: f64| range_ends([lo, hi]).map(|t| t.replace('\u{2212}', "-"));
        let t = |a: &str, b: &str| [a.to_string(), b.to_string()];
        assert_eq!(ends(1.2, 8.0), t("1.2", "8"));
        assert_eq!(ends(0.5, 8.0), t("0.5", "8"));
        assert_eq!(ends(2.08e-5, 25.9), t("< 0.1", "25.9"));
        assert_eq!(ends(0.004, 120.0), t("< 1", "120"));
        assert_eq!(ends(0.0, 25.9), t("0", "25.9"));
        assert_eq!(ends(-50.3, 120.4), t("-50", "120"));
        assert_eq!(ends(-0.004, 120.0), t("> -1", "120"));
        assert_eq!(ends(1.0e-7, 2.5e-5), t("1e-7", "2.5e-5"));
        // The larger end can be the low one (all values negative).
        assert_eq!(ends(-120.0, -0.004), t("-120", "> -1"));
        // The legend's first and last labels are these ends.
        let labels = legend_labels(Plot::VonMises, [2.08e-5, 25.9]);
        assert_eq!((labels[0].as_str(), labels[8].as_str()), ("< 0.1", "25.9"));
        // Only an exact zero reads "0".
        for (lo, hi) in [(1e-9, 50.0), (-1e-9, 50.0), (0.3, 4000.0), (0.0004, 9.0)] {
            assert_ne!(ends(lo, hi)[0], "0", "{lo}");
        }
    }

    #[test]
    fn the_error_estimate_plot_is_per_element_and_advanced() {
        use simplesim_core::error_estimate::ErrorEstimate;
        let mut r = results(vec![0.0; 5], Some(250.0));
        r.mesh = Arc::new(quality_mesh());
        assert!(plot_data(&r, Plot::ErrorEstimate, FosCriterion::VonMises).is_none());
        assert!(Plot::ErrorEstimate.is_advanced());
        let n = r.mesh.tets.len();
        r.error_estimate = Some(ErrorEstimate {
            element_error_energy: vec![0.0; n],
            element_energy: vec![0.0; n],
            element_volume: vec![1.0; n],
            element_percent: (0..n).map(|i| 1.0 + i as f64).collect(),
            overall_percent: 4.0,
            ..ErrorEstimate::default()
        });
        let data = plot_data(&r, Plot::ErrorEstimate, FosCriterion::VonMises).unwrap();
        assert_eq!(data.element_values.as_ref().unwrap().len(), n);
        assert_eq!(data.values.len(), r.mesh.nodes.len());
        assert_eq!(
            (data.min, data.max, data.range),
            (1.0, n as f64, [0.0, n as f64])
        );
        assert_eq!(Plot::ErrorEstimate.label(), "Error estimate (%)");
        assert_eq!(value_text(Plot::ErrorEstimate, 12.0), "12 %");
        assert_eq!(value_text(Plot::ErrorEstimate, 0.4), "0.4 %");
    }
}
