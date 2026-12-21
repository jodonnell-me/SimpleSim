//! The error estimate on the meshes the app makes (Gmsh, Tet10 and Tri6), against exact
//! solutions (issue #329). `crates/simplesim-solver/tests/error_estimate.rs` checks it on
//! regular meshes built in code; irregular meshes have surface patches that fit badly, and
//! those once raised the estimate of the whole part.
//!
//! Exact stresses: Lamé's thick cylinder with ε_z = 0 and the thick sphere under inner
//! pressure (Timoshenko & Goodier, *Theory of Elasticity*, 3rd ed. — sections to be
//! checked; the same formulas as the `lame` and `sphere` cases).
#![allow(clippy::unwrap_used)]

use simplesim_bench::case::Case;
use simplesim_bench::{cases, run::prepare};
use simplesim_core::run::{Point, RunControl};
use simplesim_core::{ElementOrder, MeshSettings, MeshSize};
use simplesim_solver::{SolveInput, SolvedFields, energy_error_against};

/// Inner and outer radius (mm) and pressure (MPa) of all four cases.
const A: f64 = 10.0;
const B: f64 = 20.0;
const P: f64 = 100.0;
const NU: f64 = 0.3;

/// The range asked of the effectivity (estimated over true error) here, tighter than the
/// 0.8 to 1.25 band of docs/BENCHMARKS.md, section 10. SimpleSim's choice, from the
/// measured 0.95 to 1.03.
const LOW: f64 = 0.9;
const HIGH: f64 = 1.1;

/// Lamé: (σ_r, σ_θ, σ_z) at radius r, ε_z = 0.
fn lame(r: f64) -> (f64, f64, f64) {
    let a = P * A * A / (B * B - A * A);
    let b = a * B * B;
    let (sr, st) = (a - b / (r * r), a + b / (r * r));
    (sr, st, NU * (sr + st))
}

fn cylinder(p: Point) -> [f64; 6] {
    let r = p[0].hypot(p[1]);
    let (c, s) = (p[0] / r, p[1] / r);
    let (sr, st, sz) = lame(r);
    [
        sr * c * c + st * s * s,
        sr * s * s + st * c * c,
        sz,
        (sr - st) * c * s,
        0.0,
        0.0,
    ]
}

/// The axisymmetric section: radius along X, hoop along Y.
fn wall(p: Point) -> [f64; 6] {
    let (sr, st, sz) = lame(p[0]);
    [sr, st, sz, 0.0, 0.0, 0.0]
}

/// σ_r = k (1 − b³/r³), σ_t = k (1 + b³/(2r³)), k = p a³/(b³ − a³).
fn sphere(p: Point) -> [f64; 6] {
    let r = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
    let n = p.map(|v| v / r);
    let k = P * A.powi(3) / (B.powi(3) - A.powi(3));
    let q = (B / r).powi(3);
    let (sr, st) = (k * (1.0 - q), k * (1.0 + 0.5 * q));
    let at = |i: usize, j: usize| (sr - st) * n[i] * n[j] + if i == j { st } else { 0.0 };
    [at(0, 0), at(1, 1), at(2, 2), at(0, 1), at(1, 2), at(2, 0)]
}

fn check(case: &Case, sizes: &[f64], exact: fn(Point) -> [f64; 6]) {
    let mut prep = prepare(case).unwrap();
    for &size in sizes {
        prep.set_mesh_settings(MeshSettings {
            element: ElementOrder::Quadratic,
            size: MeshSize::Value { size },
            ..MeshSettings::default()
        })
        .unwrap();
        let project = prep.project();
        let study = &project.studies[0];
        let control = RunControl::new();
        let r = if study.dimension.is_2d() {
            simplesim_solver::run_study_2d(
                project,
                study.id,
                |p, s, m, c| simplesim_mesh::mesh_section(p, s, m, c).map_err(|e| e.to_string()),
                &control,
            )
        } else {
            simplesim_solver::run_study(
                project,
                study.id,
                |p, m, c| simplesim_mesh::mesh_part(p, m, c).map_err(|e| e.to_string()),
                &control,
            )
        }
        .unwrap();
        let fields = SolvedFields {
            displacement: r.displacement.clone(),
            stress: r.stress.clone(),
            von_mises: r.von_mises.clone(),
            strain: r.strain.clone(),
            reaction_total: r.reaction_total,
            applied_total: r.applied_total,
            applied_moment: [0.0; 3],
            reaction_moment: [0.0; 3],
            support_reactions: Vec::new(),
            support_moments: Vec::new(),
            support_own: Vec::new(),
            checks: r.checks,
        };
        let cell = project.material_cell(study.material_cell).unwrap();
        let input = SolveInput {
            mesh: &r.mesh,
            material: project.material(cell.material.unwrap()).unwrap(),
            material_orientation: Some(&cell.orientation),
            fixtures: &[],
            loads: &[],
            face_groups: &[],
            dimension: study.dimension,
            edge_groups: &[],
            part_faces: &[],
            coordinate_systems: &[],
        };
        let truth = energy_error_against(&input, &fields, &exact)
            .unwrap()
            .sqrt();
        let estimate = r.error_estimate.as_ref().unwrap();
        let theta = estimate.element_error_energy.iter().sum::<f64>().sqrt() / truth;
        println!(
            "{} {size} mm: {} elements, estimate {:.3} %, effectivity {theta:.3}",
            case.name,
            r.mesh.element_count(),
            estimate.overall_percent
        );
        assert!(
            (LOW..=HIGH).contains(&theta),
            "{} {size} mm: effectivity {theta}",
            case.name
        );
    }
}

/// One test, so the four Gmsh sessions do not run side by side.
#[test]
fn the_estimate_is_close_on_gmsh_meshes() {
    check(&cases::lame_plane_strain(), &[4.0, 2.0, 1.0], cylinder);
    check(&cases::lame_axisym(), &[4.0, 2.0, 1.0], wall);
    check(&cases::lame(), &[6.0, 2.0, 1.6], cylinder);
    check(&cases::sphere(), &[6.0, 2.2, 1.6, 1.4], sphere);
}
