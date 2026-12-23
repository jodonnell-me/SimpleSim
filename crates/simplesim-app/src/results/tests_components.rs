//! Tests of the stress component and displacement X/Y/Z plots: each plot shows exactly the
//! nodal values MCP `sample_points` reads, with the right sign and axis.
#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use simplesim_core::results_sampling::{ResultField, sample_points};
use simplesim_core::run::{FeMesh, RunResults, SolveChecks};
use simplesim_core::stress::FosCriterion;
use simplesim_core::{Dimension, StudyId};

use super::plots::{self, Plot, legend_labels, plot_data};
use crate::settings::UiMode;

const ALL_NEW: [Plot; 9] = [
    Plot::DisplacementX,
    Plot::DisplacementY,
    Plot::DisplacementZ,
    Plot::StressX,
    Plot::StressY,
    Plot::StressZ,
    Plot::StressXY,
    Plot::StressYZ,
    Plot::StressZX,
];

/// One tetrahedron whose every nodal component is a different number, so swapping two
/// axes or two components changes a value. The stress order is (xx, yy, zz, xy, yz, zx).
fn tet(dimension: Dimension) -> RunResults {
    let mesh = FeMesh {
        nodes: vec![
            [0.0, 0.0, 0.0],
            [10.0, 0.0, 0.0],
            [0.0, 10.0, 0.0],
            [0.0, 0.0, 10.0],
        ],
        tets: vec![[0, 1, 2, 3]],
        ..Default::default()
    };
    // Node k: stress component c = 10 (k + 1) + c + 0.5 (positive), displacement X, Y, Z
    // = (1, -2, -3) (k + 1) / 100, so UY and UZ are negative.
    let stress: Vec<[f64; 6]> = (0..4)
        .map(|k| std::array::from_fn(|c| 10.0 * (k as f64 + 1.0) + c as f64 + 0.5))
        .collect();
    let displacement = (0..4)
        .map(|k| {
            let s = (k as f64 + 1.0) / 100.0;
            [s, -2.0 * s, -3.0 * s]
        })
        .collect();
    RunResults {
        error_estimate: None,
        adaptive: None,
        assembly: None,
        thin: None,
        study: StudyId(1),
        dimension,
        inputs_hash: String::new(),
        mesh: Arc::new(mesh),
        displacement,
        stress,
        strain: vec![[0.0; 6]; 4],
        reactions: vec![],
        von_mises: vec![1.0; 4],
        yield_strength: Some(250.0),
        ultimate_strength: None,
        compressive_strength: None,
        reaction_total: [0.0; 3],
        applied_total: [0.0; 3],
        checks: SolveChecks::default(),
        mesh_seconds: 0.0,
        solve_seconds: 0.0,
    }
}

fn values(r: &RunResults, plot: Plot) -> Vec<f64> {
    plot_data(r, plot, FosCriterion::VonMises).unwrap().values
}

#[test]
fn every_plot_shows_its_own_component_with_the_sign_as_stored() {
    let r = tet(Dimension::Solid3d);
    let stress = |c: usize| -> Vec<f64> { r.stress.iter().map(|s| s[c]).collect() };
    let disp = |c: usize| -> Vec<f64> { r.displacement.iter().map(|u| u[c]).collect() };
    assert_eq!(values(&r, Plot::StressX), stress(0));
    assert_eq!(values(&r, Plot::StressY), stress(1));
    assert_eq!(values(&r, Plot::StressZ), stress(2));
    assert_eq!(values(&r, Plot::StressXY), stress(3));
    assert_eq!(values(&r, Plot::StressYZ), stress(4));
    assert_eq!(values(&r, Plot::StressZX), stress(5));
    assert_eq!(values(&r, Plot::DisplacementX), disp(0));
    assert_eq!(values(&r, Plot::DisplacementY), disp(1));
    assert_eq!(values(&r, Plot::DisplacementZ), disp(2));
    // Spot values: a swap of two axes would put another number here.
    assert_eq!(values(&r, Plot::StressY)[0], 11.5);
    assert_eq!(values(&r, Plot::StressZX)[3], 45.5);
    assert_eq!(values(&r, Plot::DisplacementZ)[3], -0.12);
    assert_eq!(values(&r, Plot::DisplacementX)[3], 0.04);
}

#[test]
fn the_colour_range_keeps_the_sign_and_both_ends() {
    let r = tet(Dimension::Solid3d);
    let uz = plot_data(&r, Plot::DisplacementZ, FosCriterion::VonMises).unwrap();
    assert_eq!(uz.range, [-0.12, -0.03]);
    assert_eq!((uz.min, uz.max), (-0.12, -0.03));
    let sy = plot_data(&r, Plot::StressY, FosCriterion::VonMises).unwrap();
    assert_eq!((sy.min, sy.max), (11.5, 41.5));
    // The summary names both ends, with the sign and the unit.
    assert_eq!(
        plots::summary(Plot::DisplacementZ, &uz),
        "Max -0.03 mm \u{b7} Min -0.12 mm"
    );
}

#[test]
fn the_window_and_sample_points_read_the_same_nodal_values() {
    let r = tet(Dimension::Solid3d);
    // A node, and the middle of the element (the average of the four nodal values).
    let at_node = [10.0, 0.0, 0.0];
    let middle = [2.5, 2.5, 2.5];
    for plot in ALL_NEW {
        let field = plot.result_field().unwrap();
        let nodal = values(&r, plot);
        assert_eq!(nodal, field.values(&r).unwrap(), "{plot:?}");
        let got = sample_points(&r, field, &[at_node, middle]).unwrap();
        let node = got[0].unwrap().value;
        let mean = got[1].unwrap().value;
        assert!((node - nodal[1]).abs() < 1e-9, "{plot:?}: {node}");
        let expect = nodal.iter().sum::<f64>() / 4.0;
        assert!((mean - expect).abs() < 1e-9, "{plot:?}: {mean} vs {expect}");
    }
    // The map is one to one: no two plots read the same field.
    let fields: Vec<ResultField> = ALL_NEW.iter().map(|p| p.result_field().unwrap()).collect();
    for (i, f) in fields.iter().enumerate() {
        assert!(!fields[i + 1..].contains(f), "{f:?} used twice");
    }
}

#[test]
fn the_csv_columns_hold_the_plotted_values() {
    let r = tet(Dimension::Solid3d);
    let csv = simplesim_core::export::csv_string(
        &r,
        simplesim_core::DisplayUnits::MmNMpa,
        FosCriterion::VonMises,
    )
    .unwrap();
    let mut lines = csv.lines();
    let header: Vec<&str> = lines.next().unwrap().split(',').collect();
    let rows: Vec<Vec<f64>> = lines
        .map(|l| {
            l.split(',')
                .map(|c| c.parse().unwrap_or(f64::NAN))
                .collect()
        })
        .collect();
    let column = |prefix: &str| {
        header
            .iter()
            .position(|h| h.starts_with(prefix))
            .unwrap_or_else(|| panic!("{prefix}"))
    };
    for (plot, name) in [
        (Plot::DisplacementX, "UX ("),
        (Plot::DisplacementY, "UY ("),
        (Plot::DisplacementZ, "UZ ("),
        (Plot::StressX, "SXX ("),
        (Plot::StressY, "SYY ("),
        (Plot::StressZ, "SZZ ("),
        (Plot::StressXY, "TXY ("),
        (Plot::StressYZ, "TYZ ("),
        (Plot::StressZX, "TZX ("),
    ] {
        let col = column(name);
        let exported: Vec<f64> = rows.iter().map(|row| row[col]).collect();
        assert_eq!(exported, values(&r, plot), "{plot:?}");
    }
}

#[test]
fn the_colour_bar_never_writes_a_small_value_as_zero() {
    // A stress component that is tiny at one end and large at the other.
    let labels = legend_labels(Plot::StressXY, [-2.08e-5, 25.9]);
    assert_ne!(labels[0], "0");
    assert!(
        labels[0].starts_with('>') || labels[0].starts_with('-'),
        "{}",
        labels[0]
    );
    let labels = legend_labels(Plot::DisplacementZ, [-0.4, -4.0e-6]);
    assert_ne!(labels[8], "0");
    // A negative value just below zero reads "> -0.1", never "0".
    assert!(labels[8].starts_with('>'), "{}", labels[8]);
}

#[test]
fn names_units_and_titles_are_plain_english() {
    assert_eq!(Plot::StressY.label(), "Stress in Y (\u{3c3}y)");
    assert_eq!(Plot::DisplacementX.label(), "Displacement in X (UX)");
    assert_eq!(Plot::StressZX.label(), "Shear stress ZX (\u{3c4}zx)");
    assert_eq!(Plot::StressY.unit(), "MPa");
    assert_eq!(Plot::DisplacementZ.unit(), "mm");
    assert_eq!(plots::value_text(Plot::DisplacementZ, -0.12), "-0.12 mm");
    assert_eq!(plots::value_text(Plot::StressXY, -3.5), "-3.5 MPa");
    assert!(Plot::StressYZ.legend_title().contains("MPa"));
    assert!(Plot::DisplacementY.legend_title().contains("mm"));
}

#[test]
fn the_plots_belong_to_the_right_kind_of_study() {
    let plane = Dimension::PlaneStress { thickness: 1.0 };
    for plot in [
        Plot::StressX,
        Plot::StressY,
        Plot::StressZ,
        Plot::StressXY,
        Plot::StressYZ,
        Plot::StressZX,
    ] {
        assert!(plot.applies_to(Dimension::Solid3d));
        assert!(!plot.applies_to(plane));
        assert!(!plot.applies_to(Dimension::Axisymmetric));
        // A 2D result has no such plot: no values, never a wrong picture.
        assert!(plot_data(&tet(plane), plot, FosCriterion::VonMises).is_none());
    }
    for plot in [
        Plot::DisplacementX,
        Plot::DisplacementY,
        Plot::DisplacementZ,
    ] {
        assert!(plot.applies_to(Dimension::Solid3d));
        assert!(plot.applies_to(plane));
        assert!(!plot.applies_to(Dimension::Axisymmetric));
        assert!(plot_data(&tet(Dimension::Axisymmetric), plot, FosCriterion::VonMises).is_none());
    }
}

#[test]
fn simple_mode_shows_the_displacement_plots_and_hides_the_stress_components() {
    for plot in [
        Plot::DisplacementX,
        Plot::DisplacementY,
        Plot::DisplacementZ,
    ] {
        assert!(!plot.is_advanced(), "{plot:?}");
    }
    for plot in [
        Plot::StressX,
        Plot::StressY,
        Plot::StressZ,
        Plot::StressXY,
        Plot::StressYZ,
        Plot::StressZX,
    ] {
        assert!(plot.is_advanced(), "{plot:?}");
    }
    let simple = crate::layout::results_tab::tick_list(Dimension::Solid3d, UiMode::Simple);
    let advanced = crate::layout::results_tab::tick_list(Dimension::Solid3d, UiMode::Advanced);
    for plot in ALL_NEW {
        assert_eq!(simple.contains(&plot), !plot.is_advanced(), "{plot:?}");
        assert!(advanced.contains(&plot), "{plot:?}");
    }
}

#[test]
fn a_ticked_component_plot_joins_the_cycle_in_order() {
    let mut cycle = super::PlotCycle::default();
    cycle.select(Plot::StressY);
    cycle.select(Plot::DisplacementZ);
    let ticked = cycle.ticked_plots();
    let pos = |p: Plot| ticked.iter().position(|q| *q == p).unwrap();
    assert!(pos(Plot::Displacement) < pos(Plot::DisplacementZ));
    assert!(pos(Plot::DisplacementZ) < pos(Plot::StressY));
}

#[test]
fn the_lowest_value_pin_marks_the_most_negative_node() {
    let r = tet(Dimension::Solid3d);
    let uz = values(&r, Plot::DisplacementZ);
    let found = super::maxmin::find(&uz, Plot::DisplacementZ).unwrap();
    assert_eq!(found.min.node, 3);
    assert_eq!(found.max.node, 0);
    assert_eq!(found.min.text, "Min -0.12 mm");
}
