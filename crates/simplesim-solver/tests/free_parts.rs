//! Acceptance tests of soft springs and inertia relief for parts without enough fixtures
//! (issue #157). Reference values cite their sources; tolerances are those of the issue
//! and are never loosened.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::needless_range_loop)]

mod common;

use common::*;
use simplesim_core::run::{FeMesh, FreePartsUsed, PlaneFrame, RunControl};
use simplesim_core::*;
use simplesim_solver::{
    SolveError, SolveInput, SolvedFields, solve, solve_with_extra_constraints, solve_with_settings,
};
use std::collections::BTreeMap;

const PART: PartId = PartId(1);
/// Bar 100 x 10 x 10 mm, F = 10 000 N, so F / A = 100 MPa.
const L: f64 = 100.0;
const F: f64 = 10_000.0;
const SIGMA: f64 = 100.0;

fn settings(free: FreeParts) -> SolverSettings {
    SolverSettings { free_parts: free }
}

fn input<'a>(
    mesh: &'a FeMesh,
    mat: &'a Material,
    fixtures: &'a [Fixture],
    loads: &'a [Load],
) -> SolveInput<'a> {
    SolveInput {
        material_orientation: None,
        mesh,
        material: mat,
        fixtures,
        loads,
        face_groups: &[],
        dimension: Dimension::Solid3d,
        edge_groups: &[],
        part_faces: &[],
        coordinate_systems: &[],
    }
}

fn run_free(
    mesh: &FeMesh,
    fixtures: &[Fixture],
    loads: &[Load],
    free: FreeParts,
) -> Result<SolvedFields, SolveError> {
    solve_with_settings(
        &input(mesh, &steel(), fixtures, loads),
        &settings(free),
        &RunControl::new(),
    )
}

/// Largest stress difference over the nodes, as a fraction of `scale` (all six
/// components).
fn worst_stress_diff(a: &SolvedFields, b: &SolvedFields, scale: f64) -> f64 {
    a.stress
        .iter()
        .zip(&b.stress)
        .flat_map(|(s, t)| (0..6).map(move |c| (s[c] - t[c]).abs() / scale))
        .fold(0.0, f64::max)
}

/// Self-balanced loads on an unsupported part: a bar pulled by F at both ends, nothing
/// holding it. The properly fixed model is the same bar held only against rigid motion
/// (axially at x = 0 plus the minimum, test-only constraints) and pulled at x = L, whose
/// stress is the exact σxx = F / A (Hooke's law; Gere & Goodno, *Mechanics of
/// Materials*, eq. 2-3 — equation number to be checked). Soft springs and inertia relief
/// must give that stress within 0.5 % at every node, and the springs must take less than
/// 0.1 % of the load (issue #157). Tet4 and Tet10.
#[test]
fn self_balanced_bar_matches_the_fixed_model() {
    for quadratic in [false, true] {
        let mesh = box_mesh([L, 10.0, 10.0], [10, 2, 2], quadratic, 0.2);
        let pull_both = [
            force("Left", PART, &[X0], [-F, 0.0, 0.0]),
            force("Right", PART, &[X1], [F, 0.0, 0.0]),
        ];
        let fixed = solve_with_extra_constraints(
            &input(
                &mesh,
                &steel(),
                &[],
                &[force("Right", PART, &[X1], [F, 0.0, 0.0])],
            ),
            &bar_constraints(&mesh, 10.0),
            &RunControl::new(),
        )
        .unwrap();
        for free in [FreeParts::SoftSprings, FreeParts::InertiaRelief] {
            let r = run_free(&mesh, &[], &pull_both, free).unwrap();
            let diff = worst_stress_diff(&r, &fixed, SIGMA);
            let used = r.checks.free_parts.expect("the method is reported");
            println!(
                "{} {free:?}: worst stress difference {:.2e} of F/A; {used:?}",
                mesh.element_name(),
                diff
            );
            assert!(diff < 0.005, "{free:?} stress differs by {diff}");
            match used {
                FreePartsUsed::SoftSprings {
                    spring_share,
                    rigid_motion,
                    elastic_motion,
                } => {
                    assert_eq!(free, FreeParts::SoftSprings);
                    assert!(spring_share < 1e-3, "spring share {spring_share}");
                    assert!(
                        rigid_motion <= elastic_motion,
                        "{rigid_motion} vs {elastic_motion}"
                    );
                }
                FreePartsUsed::InertiaRelief {
                    support_share,
                    acceleration,
                    ..
                } => {
                    assert_eq!(free, FreeParts::InertiaRelief);
                    assert!(support_share < 1e-6, "hold share {support_share}");
                    // Balanced loads: no acceleration (to round-off).
                    assert!(
                        acceleration.iter().all(|a| a.abs() < 1e-6),
                        "{acceleration:?}"
                    );
                }
            }
            assert!(r.checks.all_ok(), "{:?}", r.checks.lines());
            moments_balance(&r.checks);
            // The method line comes last (after forces, moments and accuracy).
            let lines = r.checks.lines();
            let line = &lines.last().unwrap().text;
            assert!(
                line.contains(
                    "Soft springs on \u{2014} results assume the part is held only by weak springs"
                ) || line.contains("Inertia relief on"),
                "{line}"
            );
        }
    }
}

/// Inertia relief, a free bar pulled by F at one end (x = 0, force in −x): the inertia
/// −ρ a A per unit length with a = F / (ρ A L) leaves the axial force N(x) = F (1 − x/L)
/// at a cut at x (d'Alembert's principle: the part beyond the cut, of mass ρ A (L − x),
/// is accelerated by N), so σxx(x) = (F/A)(1 − x/L), exact (issue #157). Tet10 represents
/// this field exactly (the elasticity solution of a bar under a uniform axial body force
/// has a quadratic displacement, Timoshenko & Goodier, *Theory of Elasticity*, the bar
/// hanging under its own weight — section to be checked), so every nodal σxx is checked
/// within 0.5 % of F/A and the other components to the same scale; Tet4 (constant stress
/// per element, not gated) is printed. The three hold points take ≈ 0 (≤ 1e-6 of the
/// load), and the acceleration is F / (ρ V).
#[test]
fn inertia_relief_free_bar_has_a_linear_stress() {
    for quadratic in [false, true] {
        let mesh = box_mesh([L, 10.0, 10.0], [20, 2, 2], quadratic, 0.0);
        let loads = [force("Pull", PART, &[X0], [-F, 0.0, 0.0])];
        let r = run_free(&mesh, &[], &loads, FreeParts::InertiaRelief).unwrap();
        let mut worst = 0.0_f64;
        for (p, s) in mesh.nodes.iter().zip(&r.stress) {
            let want = SIGMA * (1.0 - p[0] / L);
            worst = worst.max((s[0] - want).abs() / SIGMA);
            for c in 1..6 {
                worst = worst.max(s[c].abs() / SIGMA);
            }
        }
        let Some(FreePartsUsed::InertiaRelief {
            support_share,
            acceleration,
            angular_acceleration,
        }) = r.checks.free_parts
        else {
            panic!("inertia relief is reported");
        };
        let a = -F / (steel().density * L * 100.0);
        println!(
            "{}: worst stress error {:.2e} of F/A, hold share {support_share:.1e}, a = {acceleration:?} (want {a}), alpha = {angular_acceleration:?}",
            mesh.element_name(),
            worst
        );
        assert!((acceleration[0] - a).abs() < 1e-9 * a.abs());
        assert!(acceleration[1].abs() < 1e-9 * a.abs() && acceleration[2].abs() < 1e-9 * a.abs());
        assert!(
            angular_acceleration
                .iter()
                .all(|w| w.abs() < 1e-9 * a.abs() / L)
        );
        assert!(support_share < 1e-6, "hold share {support_share}");
        // Applied + reactions (incl. inertia) balance.
        assert!(r.checks.balance_ok());
        assert!((r.applied_total[0] + F).abs() < 1e-6 * F);
        if quadratic {
            assert!(worst < 0.005, "Tet10 stress error {worst}");
        }
    }
}

/// Beam statics of a free bar along x (length `l`, mass per length `mu`, density
/// `rho`), loaded at its far end by `p` across the bar and balanced by inertia relief:
/// a = p / (mu l) across, α = M_c / J_c with M_c = p l / 2 and J_c = mu l (l² + h²) / 12
/// (rigid-body dynamics of a uniform rectangular bar; J_c of a rectangle about its centre,
/// e.g. Meriam & Kraige, *Engineering Mechanics: Dynamics*, table of mass moments of
/// inertia — to be checked). The part beyond a cut at x (d = l − x) carries the end load
/// and the inertia loads −ρ (a + α × r) (d'Alembert); their moment about the cut centroid
/// and their force across, by integrating that linear field over the part beyond the cut:
///
///   M(x) = p d − mu [a d²/2 + α (d³/3 + (x − l/2) d²/2)] − ρ α I d,
///   V(x) = p − mu [a d + α (d²/2 + (x − l/2) d)],
///
/// with I = ∫ z'² dA over the cross-section (the axial inertia force ρ α z' turns about
/// the cut as well). Signs: p, a, V along the load; M and α about the axis (load × bar).
struct FreeBeam {
    l: f64,
    mu: f64,
    rho: f64,
    i_area: f64,
    p: f64,
    a: f64,
    alpha: f64,
}

impl FreeBeam {
    fn new(l: f64, h: f64, area: f64, i_area: f64, rho: f64, p: f64) -> Self {
        let mu = rho * area;
        let a = p / (mu * l);
        let alpha = (p * l / 2.0) / (mu * l * (l * l + h * h) / 12.0);
        Self {
            l,
            mu,
            rho,
            i_area,
            p,
            a,
            alpha,
        }
    }

    fn moment(&self, x: f64) -> f64 {
        let d = self.l - x;
        self.p * d
            - self.mu
                * (self.a * d * d / 2.0
                    + self.alpha * (d * d * d / 3.0 + (x - self.l / 2.0) * d * d / 2.0))
            - self.rho * self.alpha * self.i_area * d
    }

    fn shear(&self, x: f64) -> f64 {
        let d = self.l - x;
        self.p - self.mu * (self.a * d + self.alpha * (d * d / 2.0 + (x - self.l / 2.0) * d))
    }
}

/// 3D free bar 100 × 10 × 10 mm (Tet10, 40 × 8 × 8 cells), side force P = 500 N down (−Z) on the end
/// x = L, inertia relief. The angular acceleration about Y and the acceleration in Z
/// match [`FreeBeam`] (rigid-body dynamics; to 1e-9, the mass properties are exact on
/// this mesh). The section forces at cuts from 0.2 L to 0.8 L (bending about Y, shear in
/// Z, from the stresses) match the beam statics with the inertia loads: moment within
/// 3 % and shear within 2 % of their largest values along the bar (the #156 section-force
/// tolerances, judged against the largest value because M falls to 0 at the free ends).
/// The top-fibre σxx at mid-span is within 5 % of M c / I (flexure formula, Gere &
/// Goodno, eq. 5-13 — to be checked). The hold points take ≈ 0. The shear comes from the
/// averaged nodal shear stress, whose recovery error falls with the mesh (5.4 % at
/// 20 × 4 × 4 cells, 1.5 % at 40 × 8 × 8), hence this mesh; the moment is within 0.23 %
/// on both.
#[test]
fn inertia_relief_off_centre_load_3d_matches_beam_statics() {
    let (b, h, p0) = (10.0, 10.0, 500.0);
    let mesh = box_mesh([L, b, h], [40, 8, 8], true, 0.0);
    let loads = [force("Side", PART, &[X1], [0.0, 0.0, -p0])];
    let r = run_free(&mesh, &[], &loads, FreeParts::InertiaRelief).unwrap();
    let Some(FreePartsUsed::InertiaRelief {
        support_share,
        acceleration,
        angular_acceleration,
    }) = r.checks.free_parts
    else {
        panic!("reported");
    };
    let rho = steel().density;
    let i_area = b * h * h * h / 12.0;
    // Load along −Z; turning about +Y (x̂ × −ẑ = +ŷ).
    let beam = FreeBeam::new(L, h, b * h, i_area, rho, p0);
    println!(
        "3D: a = {acceleration:?} (want z {}), alpha = {angular_acceleration:?} (want y {}), hold share {support_share:.1e}",
        -beam.a, beam.alpha
    );
    assert!((acceleration[2] + beam.a).abs() < 1e-9 * beam.a);
    assert!((angular_acceleration[1] - beam.alpha).abs() < 1e-9 * beam.alpha);
    assert!(support_share < 1e-6);
    let cuts = simplesim_core::section_forces::section_forces_of(
        &mesh,
        &r.stress,
        &Dimension::Solid3d,
        [0.2 * L, b / 2.0, h / 2.0],
        [0.8 * L, b / 2.0, h / 2.0],
        13,
    )
    .unwrap();
    let m_max = cuts
        .iter()
        .map(|c| beam.moment(c.point[0]).abs())
        .fold(0.0, f64::max);
    let v_max = cuts
        .iter()
        .map(|c| beam.shear(c.point[0]).abs())
        .fold(0.0, f64::max);
    let (mut worst_m, mut worst_v) = (0.0_f64, 0.0_f64);
    for c in &cuts {
        let f = c.forces.unwrap();
        let x = c.point[0];
        // bending_1 is about e1 = Y; shear_2 along e2 = Z (the load is −Z: V = −p0 …).
        let (m, v) = (f.bending_1.unwrap(), f.shear_2.unwrap());
        println!(
            "x = {x:5.1}: M = {m:10.2} (want {:10.2}), V = {v:8.3} (want {:8.3})",
            beam.moment(x),
            -beam.shear(x)
        );
        worst_m = worst_m.max((m - beam.moment(x)).abs() / m_max);
        worst_v = worst_v.max((v + beam.shear(x)).abs() / v_max);
    }
    println!(
        "3D: worst moment error {:.3} %, worst shear error {:.3} %",
        100.0 * worst_m,
        100.0 * worst_v
    );
    assert!(worst_m < 0.03, "moment {worst_m}");
    assert!(worst_v < 0.02, "shear {worst_v}");
    let top = nearest(&mesh, [L / 2.0, b / 2.0, h]);
    let want = beam.moment(L / 2.0) * (h / 2.0) / i_area;
    let got = r.stress[top][0];
    println!("3D mid-span top fibre: sigma = {got:.4} MPa (flexure {want:.4})");
    assert!((got - want).abs() < 0.05 * want.abs(), "{got} vs {want}");
    assert!(r.checks.all_ok(), "{:?}", r.checks.lines());
    moments_balance(&r.checks);
}

/// Soft springs with a tiny unbalance (one end pulled 1e-6 harder): the springs take
/// far less than 0.1 % of the load, but the part drifts on them further than it
/// stretches. The check line says how far, as a warning; the drift stays in the
/// displacements (rule 6).
#[test]
fn soft_spring_drift_is_reported_and_warned() {
    let mesh = box_mesh([L, 10.0, 10.0], [10, 2, 2], true, 0.0);
    let loads = [
        force("Left", PART, &[X0], [-F, 0.0, 0.0]),
        force("Right", PART, &[X1], [F * (1.0 + 1e-6), 0.0, 0.0]),
    ];
    let r = run_free(&mesh, &[], &loads, FreeParts::SoftSprings).unwrap();
    let Some(FreePartsUsed::SoftSprings {
        spring_share,
        rigid_motion,
        elastic_motion,
    }) = r.checks.free_parts
    else {
        panic!("reported");
    };
    // The method line comes last (after forces, moments and accuracy).
    let line = r.checks.lines().last().unwrap().clone();
    println!(
        "drift: share {spring_share:.1e}, rigid {rigid_motion:.4} mm, elastic {elastic_motion:.4} mm\n{}",
        line.text
    );
    assert!(spring_share < 1e-3);
    assert!(rigid_motion > elastic_motion);
    assert!(!line.ok && !r.checks.all_ok());
    assert!(
        line.text.contains("as a whole on the soft springs"),
        "{}",
        line.text
    );
    // The drift is in the displacements, not removed: the mean x movement is about the
    // rigid motion.
    let mean: f64 = r.displacement.iter().map(|u| u[0]).sum::<f64>() / r.displacement.len() as f64;
    assert!(
        (mean - rigid_motion).abs() < 0.1 * rigid_motion,
        "{mean} vs {rigid_motion}"
    );
    // The stresses do not change with the drift: still F / A within 0.5 %.
    let worst = r
        .stress
        .iter()
        .map(|s| (s[0] - SIGMA).abs() / SIGMA)
        .fold(0.0, f64::max);
    assert!(worst < 0.005, "{worst}");
}

/// Loads that do not balance cannot be held by soft springs: plain refusal.
#[test]
fn soft_springs_refuse_loads_that_do_not_balance() {
    let mesh = box_mesh([L, 10.0, 10.0], [5, 1, 1], false, 0.0);
    let loads = [force("Pull", PART, &[X1], [F, 0.0, 0.0])];
    match run_free(&mesh, &[], &loads, FreeParts::SoftSprings) {
        Err(SolveError::FreeMotion(m)) => {
            assert!(m.starts_with("Soft springs cannot hold this part"), "{m}")
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
}

/// Stop (the default) is unchanged: no fixture is refused, a free part is refused, and a
/// fixed part solves exactly as `solve` with no free-parts line.
#[test]
fn stop_keeps_the_old_behaviour() {
    let mesh = box_mesh([L, 10.0, 10.0], [5, 1, 1], false, 0.0);
    let loads = [force("Pull", PART, &[X1], [F, 0.0, 0.0])];
    assert_eq!(
        run_free(&mesh, &[], &loads, FreeParts::Stop).unwrap_err(),
        SolveError::NoFixtures
    );
    let fixtures = [fixture("Wall", PART, &[X0])];
    let a = run_free(&mesh, &fixtures, &loads, FreeParts::Stop).unwrap();
    let b = solve(
        &input(&mesh, &steel(), &fixtures, &loads),
        &RunControl::new(),
    )
    .unwrap();
    assert_eq!(a, b);
    assert!(a.checks.free_parts.is_none());
    // Forces, moments and solver accuracy; no free-parts line.
    assert_eq!(a.checks.lines().len(), 3);
    // Soft springs with a fixture: the fixture holds the load, the springs take ~nothing.
    let s = run_free(&mesh, &fixtures, &loads, FreeParts::SoftSprings).unwrap();
    assert_eq!(s.support_reactions.len(), 1);
    match s.checks.free_parts {
        Some(FreePartsUsed::SoftSprings { spring_share, .. }) => assert!(spring_share < 1e-6),
        other => panic!("{other:?}"),
    }
    assert!((s.support_reactions[0][0] + F).abs() < 1e-3 * F);
}

#[test]
fn inertia_relief_refusals_are_plain() {
    let mesh = box_mesh([L, 10.0, 10.0], [5, 1, 1], false, 0.0);
    let loads = [force("Pull", PART, &[X1], [F, 0.0, 0.0])];
    let fixtures = [fixture("Wall", PART, &[X0])];
    match run_free(&mesh, &fixtures, &loads, FreeParts::InertiaRelief) {
        Err(SolveError::NotSupported(m)) => {
            assert!(m.contains("for a part with no fixtures"), "{m}")
        }
        other => panic!("{other:?}"),
    }
    let no_density = Material {
        density: 0.0,
        ..steel()
    };
    match solve_with_settings(
        &input(&mesh, &no_density, &[], &loads),
        &settings(FreeParts::InertiaRelief),
        &RunControl::new(),
    ) {
        Err(SolveError::NotSupported(m)) => assert!(m.contains("has no density"), "{m}"),
        other => panic!("{other:?}"),
    }
    let remote = Load {
        id: LoadId(9),
        name: "Handle".into(),
        suppressed: false,
        target: Target::Faces {
            part: PART,
            faces: vec![X1],
        },
        kind: LoadKind::Remote {
            point: Vec3::new(150.0, 5.0, 5.0),
            force: Vec3::new(0.0, 0.0, -100.0),
            moment: Vec3::default(),
            mass: Some(0.002),
            connection: RemoteConnection::Rigid,
        },
    };
    match run_free(
        &mesh,
        &[],
        &[loads[0].clone(), remote],
        FreeParts::InertiaRelief,
    ) {
        Err(SolveError::NotSupported(m)) => {
            assert!(
                m.starts_with(
                    "'Handle': a remote load with a mass cannot be used with inertia relief"
                ),
                "{m}"
            )
        }
        other => panic!("{other:?}"),
    }
}

// ---------------------------------------------------------------------------------------
// 2D

const S0: EdgeId = EdgeId(1);
const S1: EdgeId = EdgeId(2);
const SECTION: SectionId = SectionId(1);

/// A structured Tri3 / Tri6 mesh of the rectangle [u0, u0 + lu] × [v0, v0 + lv] in
/// `frame`; edges S0 (u = u0), S1 (u = u0 + lu), 3 (v = v0), 4 (v = v0 + lv).
fn rect2d(
    frame: PlaneFrame,
    origin: [f64; 2],
    size: [f64; 2],
    cells: [usize; 2],
    quadratic: bool,
) -> FeMesh {
    let k = if quadratic { 2 } else { 1 };
    let (fs, ft) = (k * cells[0], k * cells[1]);
    let id = |i: usize, j: usize| i * (ft + 1) + j;
    let mut nodes = Vec::new();
    for i in 0..=fs {
        for j in 0..=ft {
            nodes.push(frame.to_world([
                origin[0] + size[0] * i as f64 / fs as f64,
                origin[1] + size[1] * j as f64 / ft as f64,
            ]));
        }
    }
    let mut tris = Vec::new();
    let mut tri_mid = Vec::new();
    for ci in 0..cells[0] {
        for cj in 0..cells[1] {
            let (i, j) = (k * ci, k * cj);
            let corners = [(i, j), (i + k, j), (i + k, j + k), (i, j + k)];
            for t in [[0, 1, 2], [0, 2, 3]] {
                let c = t.map(|x| corners[x]);
                tris.push(c.map(|(a, b)| id(a, b)));
                if quadratic {
                    tri_mid.push(
                        [[0, 1], [1, 2], [2, 0]]
                            .map(|[a, b]| id((c[a].0 + c[b].0) / 2, (c[a].1 + c[b].1) / 2)),
                    );
                }
            }
        }
    }
    let mut edge_segs: BTreeMap<EdgeId, Vec<[usize; 2]>> = BTreeMap::new();
    for cj in 0..cells[1] {
        edge_segs
            .entry(S0)
            .or_default()
            .push([id(0, k * cj), id(0, k * cj + k)]);
        edge_segs
            .entry(S1)
            .or_default()
            .push([id(fs, k * cj + k), id(fs, k * cj)]);
    }
    for ci in 0..cells[0] {
        edge_segs
            .entry(EdgeId(3))
            .or_default()
            .push([id(k * ci, 0), id(k * ci + k, 0)]);
        edge_segs
            .entry(EdgeId(4))
            .or_default()
            .push([id(k * ci, ft), id(k * ci + k, ft)]);
    }
    let mesh = FeMesh {
        nodes,
        tris,
        tri_mid,
        edge_segs,
        plane: Some(frame),
        ..FeMesh::default()
    };
    mesh.validate().unwrap();
    mesh
}

fn edge_force(name: &str, e: EdgeId, f: Vec3) -> Load {
    Load {
        id: LoadId(1),
        name: name.into(),
        suppressed: false,
        target: Target::Edges {
            section: SECTION,
            edges: vec![e],
        },
        kind: LoadKind::Force {
            direction: ForceDirection::Vector {
                force: f,
                system: None,
            },
            distribution: ForceDistribution::Total,
        },
    }
}

fn solve_2d(mesh: &FeMesh, dimension: Dimension, loads: &[Load], free: FreeParts) -> SolvedFields {
    solve_with_settings(
        &SolveInput {
            dimension,
            ..input(mesh, &steel(), &[], loads)
        },
        &settings(free),
        &RunControl::new(),
    )
    .unwrap()
}

/// 2D plane stress strip 100 × 10 mm, t = 2 mm, in a tilted plane. Pulled by F at both
/// ends (soft springs and inertia relief): σuu = F / (h t) everywhere (0.5 %, spring
/// share < 0.1 %). Pulled at u = 0 only (inertia relief): σuu = (F / (h t))(1 − u/L)
/// (d'Alembert, as in 3D); Tri6 within 0.5 % of F / (h t), the hold points ≈ 0.
#[test]
fn plane_stress_strip_soft_springs_and_inertia_relief() {
    let u = [0.6, 0.8, 0.0];
    let frame = PlaneFrame {
        origin: [3.0, -2.0, 1.0],
        u,
        v: [0.0, 0.0, 1.0],
    };
    let (h, t, force) = (10.0, 2.0, 2000.0);
    let sigma = force / (h * t);
    let dim = Dimension::PlaneStress { thickness: t };
    for quadratic in [false, true] {
        let mesh = rect2d(frame, [0.0, 0.0], [L, h], [20, 2], quadratic);
        let fu = |s: f64| Vec3::new(s * u[0], s * u[1], s * u[2]);
        let both = [
            edge_force("Left", S0, fu(-force)),
            edge_force("Right", S1, fu(force)),
        ];
        for free in [FreeParts::SoftSprings, FreeParts::InertiaRelief] {
            let r = solve_2d(&mesh, dim, &both, free);
            let frame_of = mesh.plane.unwrap();
            let mut worst = 0.0_f64;
            for s in &r.stress {
                let c = frame_of.stress_to_section(s);
                worst = worst.max((c[0] - sigma).abs() / sigma);
                worst = worst.max(c[1].abs() / sigma).max(c[3].abs() / sigma);
            }
            println!(
                "{} {free:?}: worst {worst:.2e}, {:?}",
                mesh.element_name(),
                r.checks.free_parts
            );
            assert!(worst < 0.005, "{free:?} {worst}");
            assert!(r.checks.all_ok(), "{:?}", r.checks.lines());
            moments_balance(&r.checks);
            if let Some(FreePartsUsed::SoftSprings { spring_share, .. }) = r.checks.free_parts {
                assert!(spring_share < 1e-3);
            }
        }
        let one = [edge_force("Left", S0, fu(-force))];
        let r = solve_2d(&mesh, dim, &one, FreeParts::InertiaRelief);
        let mut worst = 0.0_f64;
        for (p, s) in mesh.nodes.iter().zip(&r.stress) {
            let st = frame.to_local(*p);
            let c = frame.stress_to_section(s);
            worst = worst.max((c[0] - sigma * (1.0 - st[0] / L)).abs() / sigma);
            worst = worst.max(c[1].abs() / sigma).max(c[3].abs() / sigma);
        }
        let Some(FreePartsUsed::InertiaRelief {
            support_share,
            acceleration,
            ..
        }) = r.checks.free_parts
        else {
            panic!("reported");
        };
        let a = force / (steel().density * L * h * t);
        println!(
            "{} pulled at one end: worst {worst:.2e}, hold share {support_share:.1e}",
            mesh.element_name()
        );
        assert!(support_share < 1e-6);
        let along: f64 = (0..3).map(|i| acceleration[i] * u[i]).sum();
        assert!((along + a).abs() < 1e-9 * a);
        if quadratic {
            assert!(worst < 0.005, "Tri6 {worst}");
        }
    }
}

/// Axisymmetric tube (radii 50 to 60 mm, length 100 mm) pulled along its axis by F at
/// one end, inertia relief: axial only, σaa = (F/A)(1 − a/L) with A = π (b² − a²)
/// (d'Alembert, as in 3D); Tri6 within 0.5 % of F/A. Soft springs with loads that
/// balance (pulled at both ends): σaa = F/A within 0.5 %.
#[test]
fn axisymmetric_tube_axial_only() {
    let frame = PlaneFrame {
        origin: [0.0; 3],
        u: [1.0, 0.0, 0.0],
        v: [0.0, 0.0, 1.0],
    };
    let (ri, ro, force) = (50.0, 60.0, 30_000.0);
    let area = std::f64::consts::PI * (ro * ro - ri * ri);
    let sigma = force / area;
    let mesh = rect2d(frame, [ri, 0.0], [ro - ri, L], [2, 20], true);
    // Edges of `rect2d`: 3 is a = 0, 4 is a = L.
    let down = edge_force("Bottom", EdgeId(3), Vec3::new(0.0, 0.0, -force));
    let up = edge_force("Top", EdgeId(4), Vec3::new(0.0, 0.0, force));
    let r = solve_2d(
        &mesh,
        Dimension::Axisymmetric,
        std::slice::from_ref(&down),
        FreeParts::InertiaRelief,
    );
    let mut worst = 0.0_f64;
    for (p, s) in mesh.nodes.iter().zip(&r.stress) {
        let a = frame.to_local(*p)[1];
        let c = frame.stress_to_section(s);
        worst = worst.max((c[1] - sigma * (1.0 - a / L)).abs() / sigma);
    }
    let Some(FreePartsUsed::InertiaRelief { support_share, .. }) = r.checks.free_parts else {
        panic!("reported");
    };
    println!("axisymmetric inertia relief: worst {worst:.2e}, hold share {support_share:.1e}");
    assert!(worst < 0.005, "{worst}");
    assert!(support_share < 1e-6);
    let s = solve_2d(
        &mesh,
        Dimension::Axisymmetric,
        &[down, up],
        FreeParts::SoftSprings,
    );
    let mut worst = 0.0_f64;
    for st in &s.stress {
        worst = worst.max((frame.stress_to_section(st)[1] - sigma).abs() / sigma);
    }
    println!(
        "axisymmetric soft springs: worst {worst:.2e}, {:?}",
        s.checks.free_parts
    );
    assert!(worst < 0.005, "{worst}");
    assert!(s.checks.all_ok(), "{:?}", s.checks.lines());
    assert_eq!(s.checks.moment_balance, None, "axisymmetric: not checked");
}

/// 2D plane stress free strip 100 × 10 mm, t = 2 mm (Tri6, 80 × 16 cells), force P = 200 N across the
/// strip (+v) on the end u = L, inertia relief: the angular term of the 2D inertia
/// relief. Acceleration and turn match [`FreeBeam`] (to 1e-9); the in-plane shear and
/// bending at cuts from 0.2 L to 0.8 L match the beam statics with the inertia loads
/// (moment within 3 %, shear within 2 % of their largest values, as in 3D); the hold
/// points take ≈ 0. The shear's recovery error falls with the mesh (5.7 %, 1.6 %, 0.43 %
/// at 20 × 4, 40 × 8, 80 × 16 cells), hence this mesh.
#[test]
fn inertia_relief_off_centre_load_2d_turns_the_strip() {
    let frame = PlaneFrame {
        origin: [0.0; 3],
        u: [1.0, 0.0, 0.0],
        v: [0.0, 1.0, 0.0],
    };
    let (h, t, p) = (10.0, 2.0, 200.0);
    let dim = Dimension::PlaneStress { thickness: t };
    let mesh = rect2d(frame, [0.0, 0.0], [L, h], [80, 16], true);
    let r = solve_2d(
        &mesh,
        dim,
        &[edge_force("Side", S1, Vec3::new(0.0, p, 0.0))],
        FreeParts::InertiaRelief,
    );
    let Some(FreePartsUsed::InertiaRelief {
        support_share,
        acceleration,
        angular_acceleration,
    }) = r.checks.free_parts
    else {
        panic!("reported");
    };
    let rho = steel().density;
    let beam = FreeBeam::new(L, h, h * t, t * h * h * h / 12.0, rho, p);
    println!(
        "2D: a = {acceleration:?} (want y {}), alpha = {angular_acceleration:?} (want z {})",
        beam.a, beam.alpha
    );
    assert!((acceleration[1] - beam.a).abs() < 1e-9 * beam.a);
    assert!((angular_acceleration[2] - beam.alpha).abs() < 1e-9 * beam.alpha);
    assert!(support_share < 1e-6);
    let cuts = simplesim_core::section_forces::section_forces_of(
        &mesh,
        &r.stress,
        &dim,
        [0.2 * L, h / 2.0, 0.0],
        [0.8 * L, h / 2.0, 0.0],
        13,
    )
    .unwrap();
    let m_max = cuts
        .iter()
        .map(|c| beam.moment(c.point[0]).abs())
        .fold(0.0, f64::max);
    let v_max = cuts
        .iter()
        .map(|c| beam.shear(c.point[0]).abs())
        .fold(0.0, f64::max);
    let (mut worst_m, mut worst_v) = (0.0_f64, 0.0_f64);
    for c in &cuts {
        let f = c.forces.unwrap();
        let x = c.point[0];
        // 2D: bending_2 about the plane normal (z), shear_1 along e1 = z × x = y.
        println!(
            "x = {x:5.1}: M = {:10.3} (want {:10.3}), V = {:8.4} (want {:8.4})",
            f.bending_2,
            beam.moment(x),
            f.shear_1,
            beam.shear(x)
        );
        worst_m = worst_m.max((f.bending_2 - beam.moment(x)).abs() / m_max);
        worst_v = worst_v.max((f.shear_1 - beam.shear(x)).abs() / v_max);
    }
    println!(
        "2D: worst moment error {:.3} %, worst shear error {:.3} %",
        100.0 * worst_m,
        100.0 * worst_v
    );
    assert!(worst_m < 0.03, "moment {worst_m}");
    assert!(worst_v < 0.02, "shear {worst_v}");
    assert!(r.checks.all_ok(), "{:?}", r.checks.lines());
    moments_balance(&r.checks);
}
