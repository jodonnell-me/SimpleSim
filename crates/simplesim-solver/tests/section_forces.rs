//! Acceptance tests of section forces on solved models (issue #156). Reference values
//! are statics (free-body equilibrium of the part beyond the cut); tolerances are those
//! of the issue and are never loosened.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::*;
use simplesim_core::run::RunControl;
use simplesim_core::section_forces::section_forces_of;
use simplesim_core::*;
use simplesim_solver::{SolveInput, solve, solve_with_extra_constraints};

const PART: PartId = PartId(1);

/// Cantilever 200 × 20 × 20 mm (Tet10, 40 × 4 × 4 cells), fixed at x = 0, tip force
/// P = −1000 N in Z on the end face x = 200. Statics of the free end beyond a cut at x
/// (e.g. Gere & Goodno, *Mechanics of Materials*, shear-force and bending-moment
/// diagrams of a cantilever — chapter to be checked): shear V = P (here along e₂ = Z:
/// −1000 N) and bending moment |M| = |P| (L − x) (here about e₁ = Y: +1000 (L − x)
/// N·mm). Checked away from the ends (x from 0.2 L to 0.8 L), where Saint-Venant's
/// principle lets the fixed end's and the load's local effects die out: shear within
/// 2 %, moment within 3 % (issue #156). Axial force and torque are reported (they are
/// zero by statics) as a fraction of |P| and |P| L.
#[test]
fn cantilever_shear_and_moment_diagrams_tet10() {
    let (l, p) = (200.0, -1000.0);
    let mesh = box_mesh([l, 20.0, 20.0], [40, 4, 4], true, 0.0);
    let mat = steel();
    let fixtures = [fixture("Wall", PART, &[X0])];
    let loads = [force("Tip", PART, &[X1], [0.0, 0.0, p])];
    let input = SolveInput {
        material_orientation: None,
        mesh: &mesh,
        material: &mat,
        fixtures: &fixtures,
        loads: &loads,
        face_groups: &[],
        dimension: Dimension::Solid3d,
        edge_groups: &[],
        part_faces: &[],
        coordinate_systems: &[],
    };
    let r = solve(&input, &RunControl::new()).unwrap();
    // 13 stations from x = 40 to x = 160 (every 10 mm; x = 40, 50, ... lie on node layers
    // of the 5 mm cells and the half-cells, which also tests cuts along element faces).
    let stations = section_forces_of(
        &mesh,
        &r.stress,
        &Dimension::Solid3d,
        [0.2 * l, 10.0, 10.0],
        [0.8 * l, 10.0, 10.0],
        13,
    )
    .unwrap();
    let (mut worst_v, mut worst_m, mut worst_n, mut worst_t, mut worst_v1) =
        (0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64);
    for st in &stations {
        let x = st.point[0];
        let f = st.forces.expect("the cut crosses the beam");
        assert!((f.area - 400.0).abs() < 1e-9, "area {}", f.area);
        let v = f.shear_2.unwrap();
        let m = f.bending_1.unwrap();
        let want_m = -p * (l - x);
        let ev = (v - p).abs() / p.abs();
        let em = (m - want_m).abs() / want_m.abs();
        println!(
            "x = {x:6.1}: V = {v:10.3} N (error {:.3} %), M = {m:12.1} N mm (error {:.3} %), \
             N = {:.3e}, V1 = {:.3e}, T = {:.3e}, M2 = {:.3e}",
            100.0 * ev,
            100.0 * em,
            f.axial,
            f.shear_1,
            f.torque.unwrap(),
            f.bending_2
        );
        worst_v = worst_v.max(ev);
        worst_m = worst_m.max(em);
        worst_n = worst_n.max(f.axial.abs() / p.abs());
        worst_t = worst_t.max(f.torque.unwrap().abs() / (p.abs() * l));
        worst_v1 = worst_v1.max(f.shear_1.abs() / p.abs());
    }
    println!(
        "cantilever Tet10: worst shear error {:.3} %, worst moment error {:.3} %, \
         |N|/|P| {worst_n:.2e}, |T|/(|P| L) {worst_t:.2e}",
        100.0 * worst_v,
        100.0 * worst_m
    );
    assert!(worst_v < 0.02, "shear error {worst_v}");
    assert!(worst_m < 0.03, "moment error {worst_m}");
    // Regression ceilings, not issue tolerances: observed bounds of the recovery error of
    // the averaged nodal stress on this mesh (|N| up to 8.9 % of |P|, |V1| up to 0.29 %,
    // |T| up to 3.8e-7 |P| L at the time of writing). These forces are zero by statics;
    // the ceilings catch a regression, they do not claim accuracy.
    assert!(worst_n < 0.15, "axial force / |P| {worst_n}");
    assert!(worst_v1 < 0.01, "off-axis shear / |P| {worst_v1}");
    assert!(worst_t < 1e-4, "torque / (|P| L) {worst_t}");
}

/// Bar 100 × 10 × 10 mm in tension, F = 10 000 N on x = 100, held by the test-only
/// constraints of the solver tests (axial only at x = 0, plus the minimum against rigid
/// motion), Tet4 and Tet10. Statics: the axial force at every cut equals F (Gere &
/// Goodno, axially loaded members, N = F — chapter to be checked); within 1 % at every
/// station, including both end faces (x = 0 and x = 100).
#[test]
fn axial_bar_force_is_the_applied_force_everywhere() {
    for quadratic in [false, true] {
        let mesh = box_mesh([100.0, 10.0, 10.0], [10, 2, 2], quadratic, 0.0);
        let mat = steel();
        let loads = [force("Pull", PART, &[X1], [10_000.0, 0.0, 0.0])];
        let input = SolveInput {
            material_orientation: None,
            mesh: &mesh,
            material: &mat,
            fixtures: &[],
            loads: &loads,
            face_groups: &[],
            dimension: Dimension::Solid3d,
            edge_groups: &[],
            part_faces: &[],
            coordinate_systems: &[],
        };
        let extra = bar_constraints(&mesh, 10.0);
        let r = solve_with_extra_constraints(&input, &extra, &RunControl::new()).unwrap();
        let stations = section_forces_of(
            &mesh,
            &r.stress,
            &Dimension::Solid3d,
            [0.0, 5.0, 5.0],
            [100.0, 5.0, 5.0],
            21,
        )
        .unwrap();
        let mut worst = 0.0_f64;
        for st in &stations {
            let f = st.forces.expect("the cut crosses the bar");
            worst = worst.max((f.axial - 10_000.0).abs() / 10_000.0);
        }
        println!(
            "axial bar {}: worst axial force error {:.2e}",
            mesh.element_name(),
            worst
        );
        assert!(worst < 0.01, "{} axial error {worst}", mesh.element_name());
    }
}
