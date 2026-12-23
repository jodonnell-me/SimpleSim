//! Strain plots: the values of each strain plot per node. Strain has no unit; the shears
//! are engineering shear strains (γ = 2ε), as in [`simplesim_core::run::RunResults::strain`].
//!
//! 3D results use the world components and the principal strains; 2D results the strain in
//! the section frame (εu, εv, or εr, εa, εθ), found with the same tensor rotation as the 2D
//! stress plots (the tensor shears γ/2 go in, so the rotation is the one for a tensor).

use simplesim_core::run::RunResults;

use super::plots::Plot;

/// True for the plots that show a strain.
pub fn is_strain(plot: Plot) -> bool {
    matches!(
        plot,
        Plot::EquivalentStrain
            | Plot::StrainX
            | Plot::StrainY
            | Plot::StrainZ
            | Plot::ShearXY
            | Plot::ShearYZ
            | Plot::ShearZX
            | Plot::PrincipalE1
            | Plot::PrincipalE2
            | Plot::PrincipalE3
            | Plot::StrainU
            | Plot::StrainV
            | Plot::StrainRadial
            | Plot::StrainAxial
            | Plot::StrainHoop
    )
}

/// The strain plots that exist for results of this kind of study, in plot order.
pub fn plots_for(dimension: simplesim_core::Dimension) -> Vec<Plot> {
    Plot::ALL
        .into_iter()
        .filter(|p| is_strain(*p) && p.applies_to(dimension))
        .collect()
}

/// True when the run holds a strain at every node (a run made before strain was written,
/// or one with no nodes, has none).
pub fn has_strain(results: &RunResults) -> bool {
    !results.strain.is_empty() && results.strain.len() == results.mesh.nodes.len()
}

/// The value of a strain `plot` at every node, or `None` when the plot is not a strain
/// plot, does not apply to this kind of study, or the run has no strain.
pub fn values(results: &RunResults, plot: Plot) -> Option<Vec<f64>> {
    if !is_strain(plot) || !plot.applies_to(results.dimension) || !has_strain(results) {
        return None;
    }
    let component = |k: usize| results.strain.iter().map(|e| e[k]).collect();
    let principal = |k: usize| results.principal_strains().iter().map(|e| e[k]).collect();
    // (εuu, εvv, εnn) of a 2D result in the section frame.
    let section = |k: usize| -> Option<Vec<f64>> {
        let frame = results.mesh.plane?;
        Some(
            results
                .strain
                .iter()
                .map(|e| {
                    let tensor = [e[0], e[1], e[2], 0.5 * e[3], 0.5 * e[4], 0.5 * e[5]];
                    frame.stress_to_section(&tensor)[k]
                })
                .collect(),
        )
    };
    Some(match plot {
        Plot::EquivalentStrain => results.equivalent_strain(),
        Plot::StrainX => component(0),
        Plot::StrainY => component(1),
        Plot::StrainZ => component(2),
        Plot::ShearXY => component(3),
        Plot::ShearYZ => component(4),
        Plot::ShearZX => component(5),
        Plot::PrincipalE1 => principal(0),
        Plot::PrincipalE2 => principal(1),
        Plot::PrincipalE3 => principal(2),
        Plot::StrainU | Plot::StrainRadial => section(0)?,
        Plot::StrainV | Plot::StrainAxial => section(1)?,
        Plot::StrainHoop => section(2)?,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use simplesim_core::Dimension;
    use simplesim_core::run::{FeMesh, PlaneFrame, SolveChecks};
    use std::sync::Arc;

    fn run(dimension: Dimension, plane: Option<PlaneFrame>, strain: Vec<[f64; 6]>) -> RunResults {
        let n = strain.len();
        RunResults {
            error_estimate: None,
            adaptive: None,
            assembly: None,
            thin: None,
            study: simplesim_core::StudyId(1),
            dimension,
            inputs_hash: String::new(),
            mesh: Arc::new(FeMesh {
                nodes: vec![[0.0; 3]; n],
                plane,
                ..Default::default()
            }),
            displacement: vec![[0.0; 3]; n],
            stress: vec![[0.0; 6]; n],
            strain,
            reactions: vec![],
            von_mises: vec![0.0; n],
            yield_strength: None,
            ultimate_strength: None,
            compressive_strength: None,
            reaction_total: [0.0; 3],
            applied_total: [0.0; 3],
            checks: SolveChecks::default(),
            mesh_seconds: 0.0,
            solve_seconds: 0.0,
        }
    }

    /// A bar in uniaxial tension: εx = 1e-3, εy = εz = -ν εx with ν = 0.3, no shear.
    fn bar() -> RunResults {
        run(
            Dimension::Solid3d,
            None,
            vec![[1.0e-3, -0.3e-3, -0.3e-3, 0.0, 0.0, 0.0]],
        )
    }

    #[test]
    fn the_components_are_the_strain_tensor_as_stored() {
        let mut r = bar();
        r.strain[0][3] = 2.0e-5;
        r.strain[0][4] = -3.0e-5;
        r.strain[0][5] = 4.0e-5;
        let v = |p| values(&r, p).unwrap()[0];
        assert_eq!(v(Plot::StrainX), 1.0e-3);
        assert_eq!(v(Plot::StrainY), -0.3e-3);
        assert_eq!(v(Plot::StrainZ), -0.3e-3);
        assert_eq!(v(Plot::ShearXY), 2.0e-5);
        assert_eq!(v(Plot::ShearYZ), -3.0e-5);
        assert_eq!(v(Plot::ShearZX), 4.0e-5);
    }

    #[test]
    fn a_bar_in_tension_has_the_equivalent_and_principal_strains_worked_out_by_hand() {
        let r = bar();
        // ε_eq = 2 (1 + ν) / 3 · ε = 2 · 1.3 / 3 · 1e-3 (see `simplesim_core::strain`).
        let eq = values(&r, Plot::EquivalentStrain).unwrap()[0];
        assert!((eq - 2.6e-3 / 3.0).abs() < 1e-15, "{eq}");
        let e = |p| values(&r, p).unwrap()[0];
        assert!((e(Plot::PrincipalE1) - 1.0e-3).abs() < 1e-15);
        assert!((e(Plot::PrincipalE2) + 0.3e-3).abs() < 1e-15);
        assert!((e(Plot::PrincipalE3) + 0.3e-3).abs() < 1e-15);
    }

    #[test]
    fn engineering_shear_gives_half_the_tensor_shear_in_the_principal_strains() {
        // Pure shear γxy = 2e-3: principal strains ±1e-3 (tensor shear γ/2 = 1e-3).
        let r = run(
            Dimension::Solid3d,
            None,
            vec![[0.0, 0.0, 0.0, 2.0e-3, 0.0, 0.0]],
        );
        let e = |p| values(&r, p).unwrap()[0];
        assert!((e(Plot::PrincipalE1) - 1.0e-3).abs() < 1e-15);
        assert!((e(Plot::PrincipalE3) + 1.0e-3).abs() < 1e-15);
        assert_eq!(e(Plot::ShearXY), 2.0e-3);
    }

    #[test]
    fn plane_results_give_the_strain_in_the_section_frame() {
        // The section's u is world Y and v is world Z (a plane normal to X).
        let frame = PlaneFrame {
            origin: [0.0; 3],
            u: [0.0, 1.0, 0.0],
            v: [0.0, 0.0, 1.0],
        };
        let r = run(
            Dimension::PlaneStrain,
            Some(frame),
            vec![[0.0, 4.0e-4, -2.0e-4, 0.0, 0.0, 0.0]],
        );
        let v = |p| values(&r, p).unwrap()[0];
        assert!((v(Plot::StrainU) - 4.0e-4).abs() < 1e-15);
        assert!((v(Plot::StrainV) + 2.0e-4).abs() < 1e-15);
        // The world-axis plots belong to 3D results only.
        assert_eq!(values(&r, Plot::StrainX), None);
        assert_eq!(values(&r, Plot::StrainRadial), None);
    }

    #[test]
    fn axisymmetric_results_give_radial_axial_and_hoop_strain() {
        // u = world X (radial), v = world Z (axial), normal = u × v = -Y: the hoop strain
        // is stored along the section normal.
        let frame = PlaneFrame {
            origin: [0.0; 3],
            u: [1.0, 0.0, 0.0],
            v: [0.0, 0.0, 1.0],
        };
        let r = run(
            Dimension::Axisymmetric,
            Some(frame),
            vec![[5.0e-4, 3.0e-4, 1.0e-4, 0.0, 0.0, 0.0]],
        );
        let v = |p| values(&r, p).unwrap()[0];
        assert!((v(Plot::StrainRadial) - 5.0e-4).abs() < 1e-15);
        assert!((v(Plot::StrainAxial) - 1.0e-4).abs() < 1e-15);
        assert!((v(Plot::StrainHoop) - 3.0e-4).abs() < 1e-15);
        assert_eq!(values(&r, Plot::StrainU), None);
    }

    #[test]
    fn a_run_without_strain_has_no_strain_plots() {
        let r = run(Dimension::Solid3d, None, vec![]);
        assert!(!has_strain(&r));
        assert_eq!(values(&r, Plot::EquivalentStrain), None);
        assert!(!is_strain(Plot::VonMises));
    }

    #[test]
    fn each_kind_of_study_has_its_own_strain_plots() {
        let names = |d| plots_for(d);
        assert_eq!(
            names(Dimension::Solid3d).len(),
            10,
            "equivalent, 3 normal, 3 shear, 3 principal"
        );
        let plane = names(Dimension::PlaneStrain);
        assert_eq!(
            plane,
            [
                Plot::EquivalentStrain,
                Plot::PrincipalE1,
                Plot::PrincipalE2,
                Plot::PrincipalE3,
                Plot::StrainU,
                Plot::StrainV
            ]
        );
        assert!(names(Dimension::Axisymmetric).contains(&Plot::StrainHoop));
    }

    #[test]
    fn a_strain_plot_has_no_unit_and_a_tiny_value_is_never_written_zero() {
        let r = bar();
        let data = super::super::plots::plot_data(&r, Plot::StrainX, Default::default()).unwrap();
        assert_eq!(data.values, vec![1.0e-3]);
        assert_eq!(Plot::StrainX.unit(), "");
        assert_eq!(
            super::super::plots::value_text(Plot::StrainX, 1.0e-3),
            "1e-3"
        );
        assert_eq!(
            super::super::plots::value_text(Plot::StrainX, 2.5e-9),
            "2.5e-9"
        );
        assert_eq!(super::super::plots::value_text(Plot::StrainX, 0.0), "0");
        assert_eq!(
            Plot::StrainX.legend_title(),
            "Strain in X, \u{3b5}x (no unit)"
        );
    }
}
