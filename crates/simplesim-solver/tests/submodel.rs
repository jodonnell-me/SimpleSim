//! Tests of submodelling: a fine mesh of one area driven by a coarse run (`submodel`).
//! Meshes are built in code; the coarse displacements are either a known exact field at the
//! coarse nodes (so that only the submodel is tested) or a real coarse run.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::*;
use simplesim_core::results_sampling::Locator;
use simplesim_core::run::{FeMesh, Point, RunControl, TET_EDGES, tet_volume};
use simplesim_core::*;
use simplesim_solver::{
    CoarseRun, SolveError, SolveInput, SolvedFields, SubmodelFields, cut_displacements,
    cut_face_nodes, solve, solve_submodel, solve_with_cut_displacements,
};
use std::collections::{BTreeSet, HashMap};

const PART: PartId = PartId(1);
const Y1: FaceId = FaceId(4);
const Z1: FaceId = FaceId(6);
const ALL_FACES: [FaceId; 6] = [X0, X1, Y0, Y1, Z0, Z1];
/// (coarse is Tet10, fine is Tet10)
const COMBINATIONS: [(bool, bool); 4] =
    [(false, false), (false, true), (true, false), (true, true)];

fn tet(quadratic: bool) -> &'static str {
    if quadratic { "Tet10" } else { "Tet4" }
}

fn input<'a>(
    mesh: &'a FeMesh,
    material: &'a Material,
    fixtures: &'a [Fixture],
    loads: &'a [Load],
) -> SolveInput<'a> {
    SolveInput {
        material_orientation: None,
        mesh,
        material,
        fixtures,
        loads,
        face_groups: &[],
        dimension: Dimension::Solid3d,
        edge_groups: &[],
        part_faces: &[],
        coordinate_systems: &[],
    }
}

fn run(mesh: &FeMesh, fixtures: &[Fixture], loads: &[Load]) -> SolvedFields {
    solve(&input(mesh, &steel(), fixtures, loads), &RunControl::new()).unwrap()
}

fn submodel(
    fine: &FeMesh,
    fixtures: &[Fixture],
    loads: &[Load],
    coarse: (&FeMesh, &[Point]),
    cut: &[usize],
) -> SubmodelFields {
    let coarse = CoarseRun {
        mesh: coarse.0,
        displacement: coarse.1,
    };
    let r = solve_submodel(
        &input(fine, &steel(), fixtures, loads),
        &coarse,
        cut,
        &RunControl::new(),
    )
    .unwrap();
    assert!(r.fields.checks.all_ok(), "{:?}", r.fields.checks);
    r
}

/// [`box_mesh`] with its inner nodes moved, checked to still fill the box: `box_mesh` turns
/// round an element that was moved inside out, which then lies on top of its neighbours
/// (it happens at 0.3 for some cell counts), and no exact solution holds in such a mesh.
fn distorted(size: [f64; 3], cells: [usize; 3], quadratic: bool, by: f64) -> FeMesh {
    let mesh = box_mesh(size, cells, quadratic, by);
    let volume: f64 = mesh.tets.iter().map(|t| tet_volume(&mesh.nodes, t)).sum();
    let want = size[0] * size[1] * size[2];
    assert!((volume - want).abs() < 1e-9 * want, "folded: {volume}");
    mesh
}

fn moved(mut mesh: FeMesh, by: Point) -> FeMesh {
    for p in &mut mesh.nodes {
        *p = add(*p, by);
    }
    mesh
}

fn add(a: Point, b: Point) -> Point {
    std::array::from_fn(|k| a[k] + b[k])
}
fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|k| a[k] - b[k])
}
fn size(a: Point) -> f64 {
    a.iter().map(|v| v * v).sum::<f64>().sqrt()
}
fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn largest(u: &[Point]) -> f64 {
    u.iter().map(|v| size(*v)).fold(0.0, f64::max)
}

/// Stress of a strain (xx, yy, zz, xy, yz, zx; engineering shears): Hooke's law for a
/// material that is the same in every direction, σ = λ tr(ε) I + 2 G ε (e.g. Timoshenko &
/// Goodier, *Theory of Elasticity*, ch. 1 — chapter to be checked).
fn hooke(e: [f64; 6]) -> [f64; 6] {
    let m = steel();
    let g = m.youngs_modulus / (2.0 * (1.0 + m.poisson_ratio));
    let lambda = 2.0 * g * m.poisson_ratio / (1.0 - 2.0 * m.poisson_ratio);
    let tr = lambda * (e[0] + e[1] + e[2]);
    [
        tr + 2.0 * g * e[0],
        tr + 2.0 * g * e[1],
        tr + 2.0 * g * e[2],
        g * e[3],
        g * e[4],
        g * e[5],
    ]
}

/// The largest difference of any stress component from `want` (MPa).
fn stress_error(r: &SolvedFields, want: impl Fn(usize) -> [f64; 6]) -> f64 {
    let mut worst = 0.0_f64;
    for (n, s) in r.stress.iter().enumerate() {
        for (a, b) in s.iter().zip(want(n)) {
            worst = worst.max((a - b).abs());
        }
    }
    worst
}

/// A constant strain (all six components) with a turn, given at the nodes of a distorted
/// coarse mesh, passes through a cut all round an inner, tilted, distorted fine box: the
/// displacement and the stress are exact to round-off.
#[test]
fn constant_strain_passes_through_the_cut() {
    // Gradient of the displacement: not symmetric, so it has a turn too.
    let g = [
        [1.0e-3, 0.7e-3, -0.4e-3],
        [0.1e-3, -0.6e-3, 0.5e-3],
        [0.3e-3, -0.2e-3, 0.8e-3],
    ];
    let field = |p: Point| add(mat_vec(&g, p), [0.01, -0.02, 0.03]);
    let want = hooke([
        g[0][0],
        g[1][1],
        g[2][2],
        g[0][1] + g[1][0],
        g[1][2] + g[2][1],
        g[2][0] + g[0][2],
    ]);
    for (cq, fq) in COMBINATIONS {
        let coarse = distorted([40.0, 30.0, 30.0], [4, 3, 3], cq, 0.3);
        let u: Vec<Point> = coarse.nodes.iter().map(|p| field(*p)).collect();
        let mut fine = distorted([12.0, 9.0, 9.0], [5, 4, 4], fq, 0.3);
        rotate_mesh(&mut fine, &mat_mul(&rot_z(20.0), &rot_x(35.0)));
        let fine = moved(fine, [16.0, 12.0, 8.0]);
        let cut = cut_face_nodes(&fine, &ALL_FACES).unwrap();
        let r = submodel(&fine, &[], &[], (&coarse, &u), &cut);
        assert_eq!(r.cut.nodes, cut);
        assert_eq!((r.cut.nodes_not_inside, r.cut.nodes_extrapolated), (0, 0));
        let du = (0..fine.nodes.len())
            .map(|n| size(sub(r.fields.displacement[n], field(fine.nodes[n]))))
            .fold(0.0, f64::max);
        let ds = stress_error(&r.fields, |_| want);
        println!(
            "constant strain, {} -> {}: displacement error {du:.1e} mm, stress error {ds:.1e} MPa",
            tet(cq),
            tet(fq)
        );
        assert!(du < 1e-12, "{du:e}");
        assert!(ds < 1e-8, "{ds:e}");
        assert_eq!(r.fixture_difference, None);
    }
}

/// A bar pulled along X, with free sides and a cut at both ends of the fine model only: the
/// free sides stay free of stress, and a fine model that keeps the held end carries σ A
/// through its one cut, apart from the fixture's reaction.
#[test]
fn a_pulled_bar_carries_its_load_through_the_cut() {
    let (sigma, e, nu) = (100.0, 200_000.0, 0.3);
    let field = |p: Point| {
        [
            sigma / e * p[0],
            -nu * sigma / e * p[1],
            -nu * sigma / e * p[2],
        ]
    };
    for (cq, fq) in COMBINATIONS {
        let coarse = distorted([40.0, 10.0, 20.0], [5, 2, 3], cq, 0.3);
        let u: Vec<Point> = coarse.nodes.iter().map(|p| field(*p)).collect();
        let fine = distorted([15.0, 10.0, 20.0], [5, 4, 4], fq, 0.3);

        let middle = moved(fine.clone(), [11.0, 0.0, 0.0]);
        let ends = cut_face_nodes(&middle, &[X0, X1]).unwrap();
        let r = submodel(&middle, &[], &[], (&coarse, &u), &ends);
        let ds = stress_error(&r.fields, |_| [sigma, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert!(ds < 1e-8, "{ds:e}");
        assert!(size(r.cut_force) < 1e-7, "{:?}", r.cut_force);

        // The held end: rollers on the three planes through the origin.
        let fixtures = [
            support("Wall", PART, &[X0], FixtureKind::Roller),
            support("Side", PART, &[Y0], FixtureKind::Roller),
            support("Floor", PART, &[Z0], FixtureKind::Roller),
        ];
        let one = cut_face_nodes(&fine, &[X1]).unwrap();
        let r = submodel(&fine, &fixtures, &[], (&coarse, &u), &one);
        let pull = sigma * 200.0;
        assert!(size(sub(r.cut_force, [pull, 0.0, 0.0])) < 1e-6);
        // Through the middle of the section (y = 5, z = 10): M = r × F.
        let m = [0.0, 10.0 * pull, -5.0 * pull];
        assert!(size(sub(r.cut_moment, m)) < 1e-5, "{:?}", r.cut_moment);
        assert!(size(sub(r.fields.support_reactions[0], [-pull, 0.0, 0.0])) < 1e-6);
        assert_eq!(r.fields.support_reactions.len(), 3);
        assert_eq!(r.fields.support_moments.len(), 3);
        assert_eq!(r.fields.support_own.len(), 3);
        assert!(size(add(r.fields.reaction_total, r.cut_force)) < 1e-6);
        assert!(size(add(r.fields.reaction_moment, r.cut_moment)) < 1e-5);
        assert!(r.fixture_difference.unwrap().amount < 1e-15);
    }
}

/// A rigid-body motion (a turn and a shift) through the cut strains nothing: boxes, and a
/// round tube whose fine nodes lie outside the flat sides of the coarse Tet4 elements.
#[test]
fn a_rigid_body_motion_gives_no_stress() {
    let turn = [0.004, -0.007, 0.01];
    let field = |p: Point| add(cross(turn, p), [0.3, -0.5, 0.2]);
    for (cq, fq) in COMBINATIONS {
        let box_coarse = distorted([40.0, 30.0, 30.0], [4, 3, 3], cq, 0.3);
        let box_fine = moved(
            distorted([12.0, 9.0, 30.0], [5, 4, 4], fq, 0.3),
            [9.0, 7.0, 0.0],
        );
        let tube_coarse = tube_mesh(10.0, 20.0, 10.0, 360.0, [2, 24, 2], cq);
        let mut tube_fine = tube_mesh(10.0, 20.0, 10.0, 70.0, [5, 14, 4], fq);
        rotate_mesh(&mut tube_fine, &rot_z(8.0));
        for (name, coarse, fine, faces) in [
            ("box", box_coarse, box_fine, &[X0, X1, Y0, Y1][..]),
            ("tube", tube_coarse, tube_fine, &[Y0, Y1][..]),
        ] {
            let u: Vec<Point> = coarse.nodes.iter().map(|p| field(*p)).collect();
            let cut = cut_face_nodes(&fine, faces).unwrap();
            let r = submodel(&fine, &[], &[], (&coarse, &u), &cut);
            let ds = stress_error(&r.fields, |_| [0.0; 6]);
            let du = (0..fine.nodes.len())
                .map(|n| size(sub(r.fields.displacement[n], field(fine.nodes[n]))))
                .fold(0.0, f64::max);
            println!(
                "rigid motion, {name}, {} -> {}: stress {ds:.1e} MPa, displacement error \
                 {du:.1e} mm; {} of {} cut nodes not inside, {} extrapolated, gap {:.4} mm",
                tet(cq),
                tet(fq),
                r.cut.nodes_not_inside,
                cut.len(),
                r.cut.nodes_extrapolated,
                r.cut.largest_gap
            );
            assert!(ds < 1e-7, "{ds:e}");
            assert!(du < 1e-11, "{du:e}");
            assert!(size(r.cut_force) < 1e-6, "{:?}", r.cut_force);
            if name == "tube" && !cq {
                assert!(r.cut.nodes_extrapolated > 0 && r.cut.largest_gap > 0.01);
                assert_eq!(r.cut.nodes_extrapolated, r.cut.nodes_not_inside);
            }
        }
    }
}

/// The elements of `mesh` whose corners all have x in [from, to], as a mesh of its own with
/// the parts of the CAD faces they have. Also gives each new node's old number and the new
/// numbers of the nodes shared with elements that were left out.
fn piece(mesh: &FeMesh, from: f64, to: f64) -> (FeMesh, Vec<usize>, Vec<usize>) {
    let quadratic = mesh.is_quadratic();
    let mut new: HashMap<usize, usize> = HashMap::new();
    let mut old = Vec::new();
    let mut out = FeMesh::default();
    let mut left_out: BTreeSet<usize> = BTreeSet::new();
    for (e, t) in mesh.tets.iter().enumerate() {
        let keep = t
            .iter()
            .all(|&n| (from - 1e-9..=to + 1e-9).contains(&mesh.nodes[n][0]));
        if !keep {
            left_out.extend(t);
            if quadratic {
                left_out.extend(&mesh.mid[e]);
            }
            continue;
        }
        let mut number = |n: usize| {
            *new.entry(n).or_insert_with(|| {
                old.push(n);
                out.nodes.push(mesh.nodes[n]);
                old.len() - 1
            })
        };
        out.tets.push(t.map(&mut number));
        if quadratic {
            out.mid.push(mesh.mid[e].map(&mut number));
        }
    }
    let kept: BTreeSet<[usize; 3]> = out
        .tets
        .iter()
        .flat_map(|t| {
            (0..4).map(|skip| {
                let mut f: Vec<usize> = (0..4).filter(|v| *v != skip).map(|v| t[v]).collect();
                f.sort_unstable();
                [f[0], f[1], f[2]]
            })
        })
        .collect();
    for (face, tris) in &mesh.face_tris {
        for t in tris {
            if let [Some(&a), Some(&b), Some(&c)] = t.map(|n| new.get(&n)) {
                let mut key = [a, b, c];
                key.sort_unstable();
                if kept.contains(&key) {
                    out.face_tris.entry(*face).or_default().push([a, b, c]);
                }
            }
        }
    }
    let shared = old
        .iter()
        .enumerate()
        .filter(|(_, o)| left_out.contains(*o))
        .map(|(n, _)| n)
        .collect();
    (out, old, shared)
}

fn pressure(faces: &[FaceId], value: f64) -> Load {
    let mut l = force("Pressure", PART, faces, [0.0; 3]);
    l.kind = LoadKind::Pressure {
        value: value.into(),
    };
    l
}

/// The fine mesh is made of the coarse run's own elements, with the load that acts on them:
/// the same displacements and, away from the cut (where the average at a node misses no
/// element), the same stresses. The cut carries what the coarse run carries there.
#[test]
fn the_same_elements_give_the_same_displacements() {
    for q in [false, true] {
        let mesh = distorted([80.0, 10.0, 10.0], [16, 3, 3], q, 0.2);
        let wall = [fixture("Wall", PART, &[X0])];
        let tip = [50.0, 30.0, -200.0];
        let loads = [force("Tip", PART, &[X1], tip), pressure(&[Z1], 0.5)];
        let whole = run(&mesh, &wall, &loads);
        let top = largest(&whole.displacement);

        // The middle: two cuts, and the pressure on its own top.
        let (fine, old, cut) = piece(&mesh, 30.0, 55.0);
        let r = submodel(&fine, &[], &loads[1..], (&mesh, &whole.displacement), &cut);
        let du = (0..old.len())
            .map(|n| size(sub(r.fields.displacement[n], whole.displacement[old[n]])))
            .fold(0.0, f64::max);
        println!(
            "same elements, {}: difference {:.1e} of the largest",
            tet(q),
            du / top
        );
        assert!(du < 1e-10 * top, "{du:e} of {top:e}");
        let shared: BTreeSet<usize> = cut.iter().copied().collect();
        let inner = (0..old.len()).filter(|n| !shared.contains(n));
        for n in inner {
            for k in 0..6 {
                let (a, b) = (r.fields.stress[n][k], whole.stress[old[n]][k]);
                assert!((a - b).abs() < 1e-7, "{a} {b}");
            }
        }
        // Pressure 0.5 MPa on 25 × 10 mm.
        let down = [0.0, 0.0, -125.0];
        assert!(size(sub(r.fields.applied_total, down)) < 1e-9);
        assert!(size(add(r.cut_force, down)) < 1e-6);
        assert_eq!(r.fields.reaction_total, [0.0; 3]);
        assert_eq!(r.fields.reaction_moment, [0.0; 3]);
        moments_balance(&r.fields.checks);

        // The held end: its one cut at x = 30 carries the tip load and the pressure beyond
        // it, which the coarse run alone knows; the wall has the same reaction as before.
        let (fine, _, cut) = piece(&mesh, 0.0, 30.0);
        let r = submodel(
            &fine,
            &wall,
            &loads[1..],
            (&mesh, &whole.displacement),
            &cut,
        );
        let carried = add(tip, [0.0, 0.0, -0.5 * 50.0 * 10.0]);
        println!(
            "held end, {}: cut force {:?}, carried {carried:?}",
            tet(q),
            r.cut_force
        );
        assert!(size(sub(r.cut_force, carried)) < 1e-6, "{:?}", r.cut_force);
        let about = add(
            cross([80.0, 5.0, 5.0], tip),
            cross([55.0, 5.0, 10.0], [0.0, 0.0, -250.0]),
        );
        assert!(size(sub(r.cut_moment, about)) < 1e-5, "{:?}", r.cut_moment);
        let wall_before = whole.support_reactions[0];
        assert!(size(sub(r.fields.support_reactions[0], wall_before)) < 1e-6);
        moments_balance(&r.fields.checks);
    }
}

/// Bending stress in the middle of a cantilever, from a coarse run of the whole.
///
/// 200 × 20 × 20 mm, fixed at x = 0, 1000 N down at x = 200. The fine model is
/// 80 ≤ x ≤ 120. Bending stress σ_xx = M z / I with M = P (L − x), z from the middle,
/// I = b h³ / 12 (Gere & Goodno, *Mechanics of Materials*, flexure formula — chapter to be
/// checked): at x = 100, 75 MPa at the top.
///
/// Tolerance, set before the first run: 2 % of 75 MPa, at x = 100 over the whole section,
/// for Tet10 on both sides. Reasons: the exact elastic solution of an end-loaded bar has this
/// very σ_xx; x = 100 is one beam depth from both cuts and five from the ends, so end effects
/// are gone (Saint-Venant); and the project's own check of the moment in this beam
/// (`section_forces.rs`) allows 3 %. Runs with Tet4 are printed, not checked against it: a
/// Tet4 coarse run is itself too stiff in bending, which a submodel cannot repair.
#[test]
fn the_middle_of_a_cantilever_has_the_beam_stress() {
    let (l, h, p) = (200.0, 20.0_f64, 1000.0);
    let i = h * h.powi(3) / 12.0;
    let beam = |q: Point| p * (l - q[0]) * (q[2] - 0.5 * h) / i;
    for (cq, fq) in COMBINATIONS {
        let coarse = box_mesh([l, h, h], [20, 2, 2], cq, 0.0);
        let whole = run(
            &coarse,
            &[fixture("Wall", PART, &[X0])],
            &[force("Tip", PART, &[X1], [0.0, 0.0, -p])],
        );
        let fine = moved(
            box_mesh([40.0, h, h], [16, 7, 7], fq, 0.0),
            [80.0, 0.0, 0.0],
        );
        let cut = cut_face_nodes(&fine, &[X0, X1]).unwrap();
        let r = submodel(&fine, &[], &[], (&coarse, &whole.displacement), &cut);
        let worst = |from: f64, to: f64| {
            (0..fine.nodes.len())
                .filter(|&n| (from - 1e-6..=to + 1e-6).contains(&fine.nodes[n][0]))
                .map(|n| (r.fields.stress[n][0] - beam(fine.nodes[n])).abs())
                .fold(0.0, f64::max)
                / 75.0
        };
        let at_mid = worst(100.0, 100.0);
        println!(
            "cantilever, {} -> {}: bending stress error {:.2} % of 75 MPa at x = 100, {:.2} % \
             on the cut",
            tet(cq),
            tet(fq),
            100.0 * at_mid,
            100.0 * worst(80.0, 80.0).max(worst(120.0, 120.0)),
        );
        // Nothing acts on the fine model but the cut: its force is in balance by itself.
        assert!(size(r.cut_force) < 1e-6 * p, "{:?}", r.cut_force);
        if cq && fq {
            assert!(at_mid < 0.02, "{at_mid}");
        }
    }
}

/// The held end of the cantilever with a finer mesh of its own: the force and moment through
/// the cut are the load that the section carries (statics: P, and P (L − x) about the
/// section). Not an identity: they come from the coarse displacement alone.
///
/// Tolerance, set before the first run: 3 %, as for the moment in `section_forces.rs`, for
/// Tet10 on both sides, with that test's coarse mesh (4 elements through the depth). With 2
/// elements the shear force is 5 % off and the moment 0.7 %: the shear is the small
/// difference of the moments at the two ends of a stubby piece, so it is the more sensitive
/// check. Those runs are printed only.
#[test]
fn the_cut_force_is_the_load_through_the_section() {
    let (l, h, p) = (200.0, 20.0_f64, 1000.0);
    let wall = [fixture("Wall", PART, &[X0])];
    for n in [2, 4] {
        for (cq, fq) in COMBINATIONS {
            let coarse = box_mesh([l, h, h], [10 * n, n, n], cq, 0.0);
            let whole = run(&coarse, &wall, &[force("Tip", PART, &[X1], [0.0, 0.0, -p])]);
            // The cut at x = 67 goes through the middle of the coarse elements.
            let x = 67.0;
            let fine = box_mesh([x, h, h], [18, 5, 5], fq, 0.0);
            let cut = cut_face_nodes(&fine, &[X1]).unwrap();
            let r = submodel(&fine, &wall, &[], (&coarse, &whole.displacement), &cut);
            let m = sub(r.cut_moment, cross([x, 10.0, 10.0], r.cut_force));
            let bending = p * (l - x);
            println!(
                "force through the cut, {} with {n} through the depth -> {}: {:.1} N of {p}, \
                 moment {:.0} N mm of {bending:.0}",
                tet(cq),
                tet(fq),
                -r.cut_force[2],
                m[1],
            );
            assert!(size(add(r.fields.support_reactions[0], r.cut_force)) < 1e-6 * p);
            moments_balance(&r.fields.checks);
            if cq && fq && n == 4 {
                assert!((r.cut_force[2] + p).abs() < 0.03 * p);
                assert!((m[1] - bending).abs() < 0.03 * bending);
            }
        }
    }
}

/// Pure bending with curvature κ about Y through the origin: u = κ (x z, −ν y z,
/// −(x² + ν (z² − y²)) / 2), so σ_xx = E κ z and no other stress (Timoshenko & Goodier,
/// *Theory of Elasticity*, pure bending of prismatical bars — section to be checked; the
/// strains of this field are worked out by hand: ε = κ z (1, −ν, −ν), no shears).
fn pure_bending(kappa: f64, p: Point) -> Point {
    let [x, y, z] = p;
    [
        kappa * x * z,
        -0.3 * kappa * y * z,
        -0.5 * kappa * (x * x + 0.3 * (z * z - y * y)),
    ]
}

/// What the straight pieces of a Tet4 run do to the stress next to the cut. The exact pure
/// bending field is given at the coarse nodes, so the coarse run itself has no error; all
/// error comes from reading between the nodes. A Tet10 run holds this quadratic field
/// exactly. The numbers are printed; what is checked is that Tet10 gives none, and that the
/// Tet4 error is local: a beam depth from the cut it is under a tenth of that at the cut.
#[test]
fn stress_next_to_the_cut() {
    let e = 200_000.0;
    let kappa = 100.0 / (e * 10.0); // 100 MPa at z = ±10
    let centre = [0.0, -10.0, -10.0];
    for cq in [false, true] {
        for cells in [2, 4] {
            let coarse = moved(
                box_mesh([100.0, 20.0, 20.0], [5 * cells, cells, cells], cq, 0.0),
                [-50.0, -10.0, -10.0],
            );
            let u: Vec<Point> = coarse
                .nodes
                .iter()
                .map(|p| pure_bending(kappa, *p))
                .collect();
            for n in [5, 10] {
                let fine = moved(
                    box_mesh([60.0, 20.0, 20.0], [3 * n, n, n], true, 0.0),
                    add(centre, [-30.0, 0.0, 0.0]),
                );
                let cut = cut_face_nodes(&fine, &[X0, X1]).unwrap();
                let r = submodel(&fine, &[], &[], (&coarse, &u), &cut);
                let worst = |from: f64, to: f64| {
                    let mut w = 0.0_f64;
                    for (p, s) in fine.nodes.iter().zip(&r.fields.stress) {
                        let distance = 30.0 - p[0].abs();
                        if distance >= from - 1e-6 && distance <= to + 1e-6 {
                            w = w.max((s[0] - e * kappa * p[2]).abs());
                        }
                    }
                    w
                };
                let (at, near, half, depth) = (
                    worst(0.0, 0.0),
                    worst(4.0, 6.0),
                    worst(9.0, 12.0),
                    worst(20.0, 30.0),
                );
                println!(
                    "next to the cut, coarse {} of {} mm, fine Tet10 of {} mm: error in % of \
                     the bending stress {at:.2} at the cut, {near:.2} at 4-6 mm, {half:.2} at \
                     9-12 mm, {depth:.2} from 20 mm on",
                    tet(cq),
                    20 / cells,
                    20 / n
                );
                if cq {
                    assert!(at < 1e-6, "{at:e}");
                } else {
                    assert!(depth < 0.1 * at, "{depth} {at}");
                }
            }
        }
    }
}

/// Curved sides: how much the straight-sided reading of `Locator` is off for cut nodes near
/// a hole, and that the submodel's own reading is not.
///
/// A plate ring with a hole of radius 10 (outside 30), stretched evenly from outside: Lamé's
/// solution with a free bore, σ_θ = A (1 + a²/r²), σ_r = A (1 − a²/r²), no stress along Z;
/// u_r = A ((1 − ν) r + (1 + ν) a²/r) / E, u_z = −2 ν A z / E (Timoshenko & Goodier, *Theory
/// of Elasticity*, thick-walled cylinder — section to be checked; it is differentiated and
/// put through Hooke's law by hand). The exact field, with a rigid turn, is given at the
/// coarse nodes. The fine model is a 50 degree sector next to the hole.
#[test]
fn reading_near_a_hole() {
    let (e, nu, a, s) = (200_000.0, 0.3, 10.0, 100.0);
    let lame = |p: Point, turn: f64| {
        let r = p[0].hypot(p[1]);
        let ur = s / e * ((1.0 - nu) * r + (1.0 + nu) * a * a / r);
        [
            ur * p[0] / r - turn * p[1],
            ur * p[1] / r + turn * p[0],
            -2.0 * nu * s / e * p[2],
        ]
    };
    let mut fine = tube_mesh(a, 15.0, 4.0, 50.0, [8, 24, 4], true);
    rotate_mesh(&mut fine, &rot_z(3.0));
    let cut = cut_face_nodes(&fine, &[X1, Y0, Y1]).unwrap();
    for around in [16, 36] {
        let mut without_turn = 0.0;
        let coarse = tube_mesh(a, 30.0, 4.0, 360.0, [around / 4, around, 1], true);
        for turn in [0.0, 0.01] {
            let u: Vec<Point> = coarse.nodes.iter().map(|p| lame(*p, turn)).collect();
            let run = CoarseRun {
                mesh: &coarse,
                displacement: &u,
            };
            let own = cut_displacements(&run, &fine, &cut).unwrap();
            let mut plain = own.clone();
            let locator = Locator::new(&coarse, &Dimension::Solid3d);
            for (n, v) in plain.nodes.iter().zip(&mut plain.displacement) {
                *v = locator.locate(fine.nodes[*n]).unwrap().value_of(&u);
            }
            let mut errors = Vec::new();
            for (name, read) in [("straight", plain), ("curved", own)] {
                let du = read
                    .nodes
                    .iter()
                    .zip(&read.displacement)
                    .map(|(n, v)| size(sub(*v, lame(fine.nodes[*n], turn))))
                    .fold(0.0, f64::max);
                let count = (read.nodes_not_inside, read.nodes_extrapolated);
                let r = solve_with_cut_displacements(
                    &input(&fine, &steel(), &[], &[]),
                    read,
                    &RunControl::new(),
                )
                .unwrap();
                // Errors in the hoop stress on the bore (exactly 2 s): at the cut, and over
                // the middle third of the sector.
                let (mut at_cut, mut middle) = (0.0_f64, 0.0_f64);
                for (p, t) in fine.nodes.iter().zip(&r.fields.stress) {
                    let rad = p[0].hypot(p[1]);
                    if (rad - a).abs() > 1e-6 {
                        continue;
                    }
                    let (c, d) = (p[0] / rad, p[1] / rad);
                    let hoop = d * d * t[0] + c * c * t[1] - 2.0 * c * d * t[3];
                    let error = (hoop - 2.0 * s).abs() / (2.0 * s);
                    let angle = p[1].atan2(p[0]).to_degrees() - 3.0;
                    if !(1e-6..50.0 - 1e-6).contains(&angle) {
                        at_cut = at_cut.max(error);
                    } else if (17.0..=33.0).contains(&angle) {
                        middle = middle.max(error);
                    }
                }
                println!(
                    "hole, {around} elements round, turn {turn}: {name} reading is off by \
                     {du:.2e} mm; bore hoop stress off by {:.2} % at the cut, {:.2} % in the \
                     middle; {} of {} nodes not inside, {} extrapolated",
                    100.0 * at_cut,
                    100.0 * middle,
                    count.0,
                    cut.len(),
                    count.1
                );
                errors.push((du, at_cut));
            }
            // The submodel's own reading is by far the better one, and a rigid turn does not
            // matter to it.
            let [(straight, _), (curved, _)] = errors[..] else {
                panic!("two readings");
            };
            assert!(curved < 0.1 * straight, "{errors:?}");
            if turn == 0.0 {
                without_turn = curved;
            }
            assert!((curved - without_turn).abs() < 1e-14, "{errors:?}");
        }
    }
}

/// Nodes on the round outside of a tube with few elements round: with curved Tet10 sides the
/// coarse mesh holds them, also where `Locator` finds no element, and they are read right
/// (within the coarse mesh's own small distance from the circle). With flat Tet4 sides they
/// really are outside it, and are refused.
#[test]
fn nodes_on_a_round_outside_face_are_found_in_curved_elements() {
    let turn = [0.004, -0.007, 0.01];
    let field = |p: Point| add(cross(turn, p), [0.3, -0.5, 0.2]);
    let mut fine = tube_mesh(12.0, 20.0, 10.0, 50.0, [4, 12, 2], true);
    rotate_mesh(&mut fine, &rot_z(8.0));
    let cut = cut_face_nodes(&fine, &[X1, Y0, Y1]).unwrap();
    for round in [8, 12, 16, 24, 36] {
        for quadratic in [false, true] {
            let cells = [(round / 6).max(1), round, 2];
            let coarse = tube_mesh(10.0, 20.0, 10.0, 360.0, cells, quadratic);
            let u: Vec<Point> = coarse.nodes.iter().map(|p| field(*p)).collect();
            let run = CoarseRun {
                mesh: &coarse,
                displacement: &u,
            };
            let locator = Locator::new(&coarse, &Dimension::Solid3d);
            let lost = cut
                .iter()
                .filter(|&&n| locator.locate(fine.nodes[n]).is_none())
                .count();
            let read = cut_displacements(&run, &fine, &cut);
            println!(
                "outside face, {round} round, {}: locate finds no element for {lost} of {}; {:?}",
                tet(quadratic),
                cut.len(),
                read.as_ref()
                    .map(|r| (r.nodes_not_inside, r.nodes_extrapolated, r.largest_gap))
            );
            if !quadratic {
                assert_eq!(read.is_err(), lost > 0);
                continue;
            }
            let read = read.unwrap();
            assert!(read.nodes_not_inside >= lost);
            for (n, v) in read.nodes.iter().zip(&read.displacement) {
                assert!(size(sub(*v, field(fine.nodes[*n]))) < 1e-13);
            }
        }
    }
}

/// Where a fixture holds a cut node, the fixture wins in its directions, the cut gives the
/// others, and the difference is told.
#[test]
fn a_fixture_wins_over_the_cut_and_the_difference_is_told() {
    let field = |p: Point| [1e-3 * p[0] + 0.02, 1e-3 * p[1] - 0.01, 0.05];
    for (cq, fq) in COMBINATIONS {
        let coarse = distorted([20.0, 10.0, 10.0], [4, 2, 2], cq, 0.2);
        let u: Vec<Point> = coarse.nodes.iter().map(|p| field(*p)).collect();
        let fine = distorted([10.0, 10.0, 10.0], [3, 3, 3], fq, 0.2);
        let cut = cut_face_nodes(&fine, &[X1]).unwrap();
        let shared = |n: usize| fine.nodes[n][2].abs() < 1e-9 && fine.nodes[n][0] > 10.0 - 1e-9;
        let floor = |z: f64| {
            [support(
                "Floor",
                PART,
                &[Z0],
                FixtureKind::Displacement {
                    x: None,
                    y: None,
                    z: Some(z),
                    system: None,
                },
            )]
        };
        // Agreeing, then 0.03 mm apart.
        let r = submodel(&fine, &floor(0.05), &[], (&coarse, &u), &cut);
        assert!(r.fixture_difference.unwrap().amount < 1e-15);
        let r = submodel(&fine, &floor(0.02), &[], (&coarse, &u), &cut);
        let d = r.fixture_difference.unwrap();
        assert!((d.amount - 0.03).abs() < 1e-14, "{d:?}");
        assert!(shared(d.node));
        for &n in &cut {
            let mut want = field(fine.nodes[n]);
            if shared(n) {
                want[2] = 0.02;
            }
            assert!(size(sub(r.fields.displacement[n], want)) < 1e-14);
        }
        // The cut pushes up as much as the floor pulls down.
        assert!(r.cut_force[2] > 1.0, "{:?}", r.cut_force);
        assert!(size(add(r.cut_force, r.fields.support_reactions[0])) < 1e-6);
        // The floor holds Z alone: the rest of the shared nodes' force is the cut's.
        assert!(r.fields.support_reactions[0][0].abs() < 1e-9);
        moments_balance(&r.fields.checks);

        // An elastic support holds no node: no difference, and its force is its own.
        let soft = [support(
            "Bed",
            PART,
            &[Z0],
            FixtureKind::Elastic {
                stiffness_per_area: 10.0,
            },
        )];
        let r = submodel(&fine, &soft, &[], (&coarse, &u), &cut);
        assert_eq!(r.fixture_difference, None);
        assert!(size(r.fields.support_reactions[0]) > 1.0);
        assert!(size(add(r.cut_force, r.fields.support_reactions[0])) < 1e-6);
        moments_balance(&r.fields.checks);
    }
}

fn refusal(r: Result<SubmodelFields, SolveError>) -> String {
    match r {
        Err(SolveError::NotSupported(why)) => why,
        other => panic!("not refused in plain words: {other:?}"),
    }
}

#[test]
fn what_cannot_be_done_is_refused() {
    let mat = steel();
    let coarse = box_mesh([20.0, 10.0, 10.0], [4, 2, 2], true, 0.0);
    let u = vec![[0.0; 3]; coarse.nodes.len()];
    let fine = moved(
        box_mesh([10.0, 10.0, 10.0], [2, 2, 2], true, 0.0),
        [12.0, 0.0, 0.0],
    );
    let run = CoarseRun {
        mesh: &coarse,
        displacement: &u,
    };
    let control = RunControl::new();
    let go = |i: &SolveInput, c: &CoarseRun, cut: &[usize]| solve_submodel(i, c, cut, &control);
    let plain = input(&fine, &mat, &[], &[]);

    // x = 22 is outside the coarse part, x = 12 is not: 25 nodes of a 2 × 2 Tet10 face.
    let both = cut_face_nodes(&fine, &[X0, X1]).unwrap();
    let why = refusal(go(&plain, &run, &both));
    assert!(why.contains("25 of the 50 points"), "{why}");
    assert!(why.contains("(22.0000, "), "{why}");

    let left = cut_face_nodes(&fine, &[X0]).unwrap();
    assert!(go(&plain, &run, &left).is_ok());
    assert!(refusal(go(&plain, &run, &[])).contains("no points"));
    assert!(matches!(
        go(&plain, &run, &[fine.nodes.len()]),
        Err(SolveError::Numerical(_))
    ));
    let short = CoarseRun {
        displacement: &u[1..],
        ..run
    };
    assert!(matches!(
        go(&plain, &short, &left),
        Err(SolveError::Numerical(_))
    ));
    assert!(cut_face_nodes(&fine, &[FaceId(99)]).is_err());

    // 2D: the fine study, or either mesh.
    let flat = SolveInput {
        dimension: Dimension::PlaneStress { thickness: 1.0 },
        ..plain
    };
    assert!(refusal(go(&flat, &run, &left)).contains("3D studies only"));
    let mut section = coarse.clone();
    section.plane = Some(simplesim_core::run::PlaneFrame {
        origin: [0.0; 3],
        u: [1.0, 0.0, 0.0],
        v: [0.0, 1.0, 0.0],
    });
    let flat_run = CoarseRun {
        mesh: &section,
        displacement: &u,
    };
    assert!(refusal(go(&plain, &flat_run, &left)).contains("3D studies only"));
    let flat_fine = input(&section, &mat, &[], &[]);
    assert!(refusal(go(&flat_fine, &run, &left)).contains("3D studies only"));

    // Several parts, on either side.
    let several = |mesh: &FeMesh| {
        let mut m = mesh.clone();
        for part in [1, 2] {
            m.parts.push(simplesim_core::run::MeshPart {
                keys: simplesim_core::run::PartKeys {
                    part: PartId(part),
                    faces: 0,
                    edges: 0,
                },
                nodes: 0..m.nodes.len(),
                elements: 0..m.tets.len(),
            });
        }
        m
    };
    let (many_coarse, many_fine) = (several(&coarse), several(&fine));
    let many_run = CoarseRun {
        mesh: &many_coarse,
        displacement: &u,
    };
    assert!(refusal(go(&plain, &many_run, &left)).contains("one part only"));
    let many = input(&many_fine, &mat, &[], &[]);
    assert!(refusal(go(&many, &run, &left)).contains("one part only"));

    // A rigid remote load on a face that the cut meets.
    let mut remote = force("Arm", PART, &[Z1], [0.0; 3]);
    remote.kind = LoadKind::Remote {
        point: Vec3::new(0.0, 0.0, 50.0),
        force: Vec3::new(0.0, 0.0, 1.0),
        moment: Vec3::default(),
        mass: None,
        connection: RemoteConnection::Rigid,
    };
    let loads = [remote];
    let why = refusal(go(&input(&fine, &mat, &[], &loads), &run, &left));
    assert!(why.contains("'Arm'") && why.contains("cut"), "{why}");

    // Too few points to hold the model.
    let one = go(&plain, &run, &left[..1]);
    assert!(matches!(one, Err(SolveError::FreeMotion(_))), "{one:?}");
}

/// The mid-edge order that `piece` relies on is that of the mesh, so its Tet10 pieces are
/// whole: every mid-edge node lies in the middle of its edge.
#[test]
fn pieces_keep_their_mid_edge_nodes() {
    let (m, _, _) = piece(&distorted([4.0, 2.0, 2.0], [4, 2, 2], true, 0.1), 1.0, 3.0);
    for (t, mid) in m.tets.iter().zip(&m.mid) {
        for ([a, b], &c) in TET_EDGES.iter().zip(mid) {
            let want = add(m.nodes[t[*a]], m.nodes[t[*b]]).map(|v| 0.5 * v);
            assert!(size(sub(m.nodes[c], want)) < 1e-12);
        }
    }
}
