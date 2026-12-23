//! Tests of the cut check and the comparison numbers of a fine model (issue #355), and the
//! measurements behind the choice of the check (`cut_check_table`, run by hand).
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::*;
use simplesim_core::fine_results::{AreaNumbers, BoxSide, Compared, NearCut};
use simplesim_core::run::{FeMesh, Point, RunControl, TET_EDGES, von_mises};
use simplesim_core::stress::{FosCriterion, Strengths};
use simplesim_core::*;
use simplesim_solver::{
    CoarseRun, CutDisplacements, CutFace, FaceInArea, FaceShare, FinePiece, FineRun, FullRun,
    SolveInput, SolvedFields, area_numbers, cut_check, cut_displacements, cut_face_nodes, solve,
    solve_fine_model, solve_with_cut_displacements,
};
use std::collections::{BTreeMap, HashMap};
use std::f64::consts::FRAC_PI_2;

const PART: PartId = PartId(1);
const Y1: FaceId = FaceId(4);
const Z1: FaceId = FaceId(6);
const LIMIT: f64 = 0.05;

fn input<'a>(
    mesh: &'a FeMesh,
    material: &'a Material,
    fixtures: &'a [Fixture],
    loads: &'a [Load],
) -> SolveInput<'a> {
    SolveInput {
        mesh,
        material,
        material_orientation: None,
        fixtures,
        loads,
        face_groups: &[],
        dimension: Dimension::Solid3d,
        edge_groups: &[],
        part_faces: &[],
        coordinate_systems: &[],
    }
}

fn full_run<'a>(mesh: &'a FeMesh, fields: &'a SolvedFields) -> FullRun<'a> {
    FullRun {
        mesh,
        displacement: &fields.displacement,
        stress: &fields.stress,
        free_parts: None,
    }
}

/// A fine mesh whose faces `cut` are the cut; its other faces are the part's own.
struct Piece {
    mesh: FeMesh,
    cut: Vec<CutFace>,
    faces: BTreeMap<FaceId, FaceShare>,
    low: Point,
    high: Point,
}

impl Piece {
    fn new(mesh: FeMesh, cut: &[(FaceId, BoxSide)]) -> Self {
        let (low, high) = simplesim_core::run::bounds_of(&mesh.nodes).unwrap();
        let share = |id: u32| {
            let inside = mesh.face_tris.contains_key(&FaceId(id));
            let place = if inside {
                FaceInArea::Partly
            } else {
                FaceInArea::Outside
            };
            FaceShare {
                place,
                area: if inside { 1.0 } else { 0.0 },
                whole_area: 2.0,
            }
        };
        Self {
            faces: (1..=6).map(|i| (FaceId(i), share(i))).collect(),
            cut: cut.iter().map(|&(id, side)| CutFace { id, side }).collect(),
            mesh,
            low,
            high,
        }
    }

    fn get(&self) -> FinePiece<'_> {
        FinePiece {
            mesh: &self.mesh,
            cut_faces: &self.cut,
            faces: &self.faces,
            low: self.low,
            high: self.high,
        }
    }
}

fn moved(mut mesh: FeMesh, by: Point) -> FeMesh {
    for p in &mut mesh.nodes {
        *p = std::array::from_fn(|k| p[k] + by[k]);
    }
    mesh
}

fn fields(mesh: &FeMesh, u: impl Fn(Point) -> Point, xx: impl Fn(Point) -> f64) -> SolvedFields {
    let stress: Vec<[f64; 6]> = (mesh.nodes.iter())
        .map(|p| [xx(*p), 0.0, 0.0, 0.0, 0.0, 0.0])
        .collect();
    SolvedFields {
        displacement: mesh.nodes.iter().map(|p| u(*p)).collect(),
        von_mises: stress.iter().map(von_mises).collect(),
        stress,
        strain: Vec::new(),
        reaction_total: [0.0; 3],
        applied_total: [0.0; 3],
        applied_moment: [0.0; 3],
        reaction_moment: [0.0; 3],
        support_reactions: Vec::new(),
        support_moments: Vec::new(),
        support_own: Vec::new(),
        checks: Default::default(),
    }
}

/// A given stress: the full run has σxx = 5 z on a bar 20 mm high, the fine run 5.5 z. The
/// difference is 0.5 z, so 10 at the top, of the highest 110; 95 % of the cut is under
/// z = 19. The high Y cut has the same. Tolerance: half a millimetre of height, what 8
/// elements over 20 mm can tell apart.
#[test]
fn the_difference_of_a_known_stress() {
    for (cq, fq) in [(false, false), (false, true), (true, false), (true, true)] {
        let coarse = box_mesh([60.0, 20.0, 20.0], [6, 2, 2], cq, 0.0);
        let mesh = moved(
            box_mesh([20.0, 10.0, 20.0], [8, 4, 8], fq, 0.0),
            [10.0, 0.0, 0.0],
        );
        let piece = Piece::new(mesh, &[(X1, BoxSide::XHigh), (Y1, BoxSide::YHigh)]);
        let whole = fields(&coarse, |_| [0.0; 3], |p| 5.0 * p[2]);
        let fine = fields(&piece.mesh, |_| [0.0; 3], |p| 5.5 * p[2]);
        let full = full_run(&coarse, &whole);
        let c = cut_check(&full, &piece.get(), (&[], &[]), &fine.stress).unwrap();
        assert!((c.highest_stress - 110.0).abs() < 1e-9);
        assert_eq!(c.faces.len(), 2);
        for (f, area) in c.faces.iter().zip([200.0, 400.0]) {
            assert!((f.area - area).abs() < 1e-9);
            assert!((f.difference - 9.5 / 110.0).abs() < 0.25 / 110.0, "{f:?}");
            assert!((f.largest.value - 10.0 / 110.0).abs() < 1e-12, "{f:?}");
            assert!((f.largest.position[2] - 20.0).abs() < 1e-12);
            assert_eq!(
                piece.mesh.nodes[f.largest.node.unwrap()],
                f.largest.position
            );
        }
        assert_eq!(c.faces[1].side, BoxSide::YHigh);
        let most = c.faces.iter().map(|f| f.difference).fold(0.0, f64::max);
        assert_eq!(c.difference, most);
        // The same stress: no difference. No stress anywhere: none either.
        let same = fields(&piece.mesh, |_| [0.0; 3], |p| 5.0 * p[2]);
        assert!(
            cut_check(&full, &piece.get(), (&[], &[]), &same.stress)
                .unwrap()
                .difference
                < 1e-12
        );
        let still = fields(&coarse, |_| [0.0; 3], |_| 0.0);
        let none = fields(&piece.mesh, |_| [0.0; 3], |_| 0.0);
        let c = cut_check(
            &full_run(&coarse, &still),
            &piece.get(),
            (&[], &[]),
            &none.stress,
        )
        .unwrap();
        assert_eq!((c.difference, c.highest_stress), (0.0, 0.0));
    }
}

/// Where a fixture holds an edge the stress has no limit: what it is there does not count for
/// the reference, nor 1 mm (2 % of the part's diagonal of 63.2 mm is 1.26 mm) from it or in the
/// elements that touch it. Without the fixture, and with nothing further away, all counts.
#[test]
fn stress_at_a_held_edge_is_not_the_reference() {
    let coarse = box_mesh([60.0, 14.0, 14.0], [6, 2, 2], true, 0.0);
    // Edge 1 of the box lies along X at y = z = 0 (`BOX_EDGES`).
    let edge = edge_fixture("Line", PART, &[1], FixtureKind::Fixed);
    let from_edge = |p: Point| p[1].hypot(p[2]);
    for cells in [[10, 28, 28], [2, 7, 7]] {
        let mesh = moved(
            box_mesh([20.0, 14.0, 14.0], cells, true, 0.0),
            [10.0, 0.0, 0.0],
        );
        let piece = Piece::new(mesh, &[(X1, BoxSide::XHigh)]);
        // Falls with the distance from the edge.
        let peak = |p: Point| 100.0 / (0.1 + from_edge(p));
        let whole = fields(&coarse, |_| [0.0; 3], |_| 1.0);
        let fine = fields(&piece.mesh, |_| [0.0; 3], peak);
        let full = full_run(&coarse, &whole);
        let held = [edge.clone()];
        let c = cut_check(&full, &piece.get(), (&held, &[]), &fine.stress).unwrap();
        assert!((c.highest_stress - 1000.0).abs() < 1e-9);
        // The elements are 0.5 or 2 mm wide. Fine: the first node past 1.26 mm; with half-size
        // steps of 0.25 mm that is less than 1.52 mm away. Coarse: the first node past the
        // elements at the edge, 2 to 4 mm away.
        let far = 100.0 / c.reference_stress - 0.1;
        let want = if cells[1] == 28 { 1.26..1.52 } else { 2.0..4.0 };
        assert!(want.contains(&far), "{far}");
        let sharp = c.sharp.as_ref().unwrap();
        assert_eq!(sharp.kind, simplesim_core::adaptive::SharpKind::HeldEdge);
        assert!(from_edge(sharp.position) < 1e-12 && !c.all_near_sharp);
        assert!(
            c.reference_note()
                .unwrap()
                .contains("an edge that a fixture holds")
        );
        let plain = cut_check(&full, &piece.get(), (&[], &[]), &fine.stress).unwrap();
        assert_eq!(
            (plain.reference_stress, plain.sharp.is_none()),
            (plain.highest_stress, true)
        );
        assert!((c.of_highest(c.difference) - plain.difference).abs() < 1e-12);
        assert!(c.difference > plain.difference);
    }
    // One layer of elements: all of them touch a held edge.
    let piece = Piece::new(
        box_mesh([4.0; 3], [1, 1, 1], true, 0.0),
        &[(X1, BoxSide::XHigh)],
    );
    let all: Vec<u32> = (1..=12).collect();
    let held = [edge_fixture("Lines", PART, &all, FixtureKind::Fixed)];
    let whole = fields(&coarse, |_| [0.0; 3], |_| 1.0);
    let fine = fields(&piece.mesh, |_| [0.0; 3], |p| 1.0 + p[0]);
    let full = full_run(&coarse, &whole);
    let c = cut_check(&full, &piece.get(), (&held, &[]), &fine.stress).unwrap();
    assert!(c.all_near_sharp && c.reference_stress == c.highest_stress);
    assert!(c.reference_note().unwrap().contains("too easily"));
}

/// Stresses of opposite sign have the same von Mises stress: the check still sees them.
#[test]
fn opposite_stresses_do_not_agree() {
    let coarse = box_mesh([60.0, 20.0, 20.0], [6, 2, 2], true, 0.0);
    let piece = Piece::new(
        box_mesh([20.0, 20.0, 20.0], [4, 4, 4], true, 0.0),
        &[(X1, BoxSide::XHigh)],
    );
    let whole = fields(&coarse, |_| [0.0; 3], |_| 50.0);
    let fine = fields(&piece.mesh, |_| [0.0; 3], |_| -50.0);
    let c = cut_check(
        &full_run(&coarse, &whole),
        &piece.get(),
        (&[], &[]),
        &fine.stress,
    )
    .unwrap();
    assert!((c.difference - 2.0).abs() < 1e-12);
}

/// The table: the full run counts only inside the box (its stress grows along the bar, so the
/// highest one in all of it is far higher), also at places between its own nodes.
/// Full run σxx = 2 x, u = x / 100; the box is 15 to 35 of a bar of 60 with nodes every 10.
/// Fine run 10 % more stress. So 70 and 77 MPa at x = 35, on the cut; yield 250 MPa.
#[test]
fn the_numbers_of_the_table_are_those_of_the_area() {
    for q in [false, true] {
        let coarse = box_mesh([60.0, 20.0, 20.0], [6, 2, 2], q, 0.0);
        let mesh = moved(
            box_mesh([20.0, 20.0, 10.0], [8, 4, 4], q, 0.0),
            [15.0, 0.0, 10.0],
        );
        let sides = [
            (X0, BoxSide::XLow),
            (X1, BoxSide::XHigh),
            (Z0, BoxSide::ZLow),
        ];
        let piece = Piece::new(mesh, &sides);
        let move_x = |p: Point| [0.01 * p[0], 0.0, 0.0];
        let whole = fields(&coarse, move_x, |p| 2.0 * p[0]);
        let fine = fields(&piece.mesh, move_x, |p| 2.2 * p[0]);
        let full = full_run(&coarse, &whole);
        let n = area_numbers(&full, &piece.get(), &fine, &yield_only(250.0)).unwrap();
        let near = |got: f64, want: f64| assert!((got - want).abs() < 1e-9, "{got} not {want}");
        let row = |c: Compared| (c.full.unwrap(), c.fine.unwrap());
        let (a, b) = row(n.highest_stress);
        near(a.value, 70.0);
        near(b.value, 77.0);
        near(a.position[0], 35.0);
        near(b.position[0], 35.0);
        near(n.highest_stress.percent().unwrap(), 10.0);
        let (a, b) = row(safety(&n, FosCriterion::VonMises));
        near(a.value, 250.0 / 70.0);
        near(b.value, 250.0 / 77.0);
        let (a, b) = row(n.largest_displacement);
        near(a.value, 0.35);
        near(b.value, 0.35);
        assert_eq!(n.highest_stress_is, NearCut::OnCut);
        assert!(n.near_cut_note().unwrap().contains("on a cut face"));
        for row in &n.lowest_factor_of_safety {
            if row.values.is_ok() {
                assert_eq!(row.lowest_is, NearCut::OnCut, "{:?}", row.criterion);
            }
        }
        // The box is only 10 mm high, less than an element of the full run (mean edge
        // (3 + 2 √2 + √3) 10 / 6 = 12.6 mm), so nothing in it is away from the cut.
        assert_eq!(n.highest_stress_away_from_cut, None);
        let none = area_numbers(&full, &piece.get(), &fine, &Strengths::default()).unwrap();
        for c in FosCriterion::ALL {
            let row = none.safety_by(c).unwrap();
            assert_eq!(row.values, Err(c.check(&Strengths::default()).unwrap_err()));
        }
    }
}

fn yield_only(y: f64) -> Strengths {
    Strengths {
        yield_strength: Some(y),
        ..Default::default()
    }
}

fn safety(n: &AreaNumbers, c: FosCriterion) -> Compared {
    n.safety_by(c).unwrap().values.clone().unwrap()
}

/// Each criterion has its lowest factor of safety where its own stress is worst. Both runs have
/// a pull of 190 MPa at x < 20, a shear of 105 MPa (von Mises 181.9, Tresca 210) at x > 30 and
/// little in between, and a push of 400 MPa at the top.
#[test]
fn each_criterion_has_its_own_lowest_factor_of_safety() {
    let tensor = |p: Point| {
        if p[2] > 19.0 {
            [-400.0, 0.0, 0.0, 0.0, 0.0, 0.0]
        } else if p[0] < 20.0 {
            [190.0, 0.0, 0.0, 0.0, 0.0, 0.0]
        } else if p[0] > 30.0 {
            [0.0, 0.0, 0.0, 105.0, 0.0, 0.0]
        } else {
            [10.0, 0.0, 0.0, 0.0, 0.0, 0.0]
        }
    };
    let coarse = box_mesh([60.0, 20.0, 20.0], [12, 4, 4], true, 0.0);
    let mesh = moved(
        box_mesh([30.0, 20.0, 20.0], [6, 4, 4], true, 0.0),
        [10.0, 0.0, 0.0],
    );
    let sides = [(X0, BoxSide::XLow), (X1, BoxSide::XHigh)];
    let piece = Piece::new(mesh, &sides);
    let with = |mesh: &FeMesh| {
        let mut f = fields(mesh, |_| [0.0; 3], |_| 0.0);
        f.stress = mesh.nodes.iter().map(|p| tensor(*p)).collect();
        f.von_mises = f.stress.iter().map(von_mises).collect();
        f
    };
    let (whole, fine) = (with(&coarse), with(&piece.mesh));
    // Without the push at the top, the pull has the highest von Mises stress of the two.
    let below = |f: &mut SolvedFields, mesh: &FeMesh| {
        for (s, p) in f.stress.iter_mut().zip(&mesh.nodes) {
            if p[2] > 19.0 {
                *s = [0.0; 6];
            }
        }
        f.von_mises = f.stress.iter().map(von_mises).collect();
    };
    let (mut low_whole, mut low_fine) = (whole.clone(), fine.clone());
    below(&mut low_whole, &coarse);
    below(&mut low_fine, &piece.mesh);
    let n = area_numbers(
        &full_run(&coarse, &low_whole),
        &piece.get(),
        &low_fine,
        &yield_only(250.0),
    )
    .unwrap();
    for (c, worst, x) in [
        (FosCriterion::VonMises, 190.0, (10.0, 20.0)),
        (FosCriterion::Tresca, 210.0, (30.0, 40.0)),
    ] {
        let row = safety(&n, c);
        for at in [row.full.unwrap(), row.fine.unwrap()] {
            assert!((at.value - 250.0 / worst).abs() < 1e-9, "{c:?}: {at:?}");
            let x_there = at.position[0];
            assert!(x.0 <= x_there && x_there <= x.1, "{c:?}: {at:?}");
        }
    }
    // The highest stress stays von Mises.
    let highest = n.highest_stress.fine.unwrap().value;
    assert!((highest - 190.0).abs() < 1e-9, "{highest}");

    // Cast iron: only the tensile and the compressive strength.
    let iron = Strengths {
        yield_strength: None,
        tensile_strength: Some(200.0),
        compressive_strength: Some(600.0),
    };
    let n = area_numbers(&full_run(&coarse, &whole), &piece.get(), &fine, &iron).unwrap();
    for c in [FosCriterion::VonMises, FosCriterion::Tresca] {
        let why = n.safety_by(c).unwrap().values.clone().unwrap_err();
        assert_eq!(why, c.check(&iron).unwrap_err());
        assert!(why.to_string().contains("needs a yield strength"), "{why}");
    }
    // The pull: 190 / 200 (the shear, 105 / 200 + 105 / 600 = 0.7; the push, 400 / 600).
    for c in [FosCriterion::MohrCoulomb, FosCriterion::MaxNormal] {
        let row = safety(&n, c);
        for at in [row.full.unwrap(), row.fine.unwrap()] {
            assert!((at.value - 200.0 / 190.0).abs() < 1e-9, "{c:?}: {at:?}");
            assert!(at.position[0] <= 20.0, "{c:?}: {at:?}");
        }
    }
}

/// A pull of 100 MPa in the middle (von Mises and Tresca 100) and a shear of 55 MPa next to the
/// cut (von Mises 95.3, Tresca 110): the lowest Tresca factor is there, the highest von Mises
/// stress is not.
#[test]
fn each_criterion_says_where_its_lowest_value_is_seen_from_the_cut() {
    let coarse = box_mesh([60.0, 10.0, 10.0], [12, 2, 2], true, 0.0);
    let piece = Piece::new(
        box_mesh([40.0, 10.0, 10.0], [40, 4, 4], true, 0.0),
        &[(X1, BoxSide::XHigh)],
    );
    let whole = fields(&coarse, |_| [0.0; 3], |_| 1.0);
    let mut fine = fields(&piece.mesh, |_| [0.0; 3], |_| 1.0);
    for (s, p) in fine.stress.iter_mut().zip(&piece.mesh.nodes) {
        if (p[0] - 20.0).abs() < 0.1 {
            *s = [100.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        } else if (p[0] - 39.0).abs() < 0.1 {
            *s = [0.0, 0.0, 0.0, 55.0, 0.0, 0.0];
        }
    }
    fine.von_mises = fine.stress.iter().map(von_mises).collect();
    let n = area_numbers(
        &full_run(&coarse, &whole),
        &piece.get(),
        &fine,
        &yield_only(250.0),
    )
    .unwrap();
    assert_eq!(n.highest_stress_is, NearCut::Away);
    let row = |c| n.safety_by(c).unwrap();
    assert_eq!(row(FosCriterion::VonMises).lowest_is, NearCut::Away);
    assert_eq!(row(FosCriterion::VonMises).near_cut_note(), None);
    assert_eq!(row(FosCriterion::Tresca).lowest_is, NearCut::NextToCut);
    let note = row(FosCriterion::Tresca).near_cut_note().unwrap();
    assert!(note.contains("next to a cut face"), "{note}");
    // Without a strength there is no value and no place.
    assert_eq!(row(FosCriterion::MaxNormal).lowest_is, NearCut::Away);
}

/// Between the nodes of a quadratic element the curve can go past every node value: here the
/// stress is 100 MPa at the nodes with x = 5 and 10 and 0 elsewhere, so along an edge from
/// x = 0 to 10 it is 100 (3 t - 2 t²), at most 112.5 at t = 3/4. No plot shows that, so the
/// table says 100 MPa, as the highest node of the full run; yield 250 MPa gives 2.5.
#[test]
fn a_reading_never_goes_past_the_nodes_of_its_element() {
    let coarse = box_mesh([20.0, 10.0, 10.0], [2, 1, 1], true, 0.0);
    let piece = Piece::new(
        box_mesh([10.0, 10.0, 10.0], [8, 8, 8], true, 0.0),
        &[(X1, BoxSide::XHigh)],
    );
    let at = |p: Point| if p[0] > 1.0 && p[0] < 11.0 { 1.0 } else { 0.0 };
    let whole = fields(&coarse, |p| [at(p), 0.0, 0.0], |p| 100.0 * at(p));
    let fine = fields(&piece.mesh, |_| [0.0; 3], |_| 90.0);
    let full = full_run(&coarse, &whole);
    let n = area_numbers(&full, &piece.get(), &fine, &yield_only(250.0)).unwrap();
    let near = |got: f64, want: f64| assert!((got - want).abs() < 1e-9, "{got} not {want}");
    near(n.highest_stress.full.unwrap().value, 100.0);
    near(n.largest_displacement.full.unwrap().value, 1.0);
    near(safety(&n, FosCriterion::VonMises).full.unwrap().value, 2.5);
}

/// A high stress in material that only touches a side of the box is not in the area: here the
/// piece is a corner of the bar whose box is said to reach over all of its end.
#[test]
fn material_that_touches_the_box_is_not_in_the_area() {
    let coarse = box_mesh([40.0, 20.0, 20.0], [8, 4, 4], true, 0.0);
    let mut piece = Piece::new(
        box_mesh([20.0, 20.0, 10.0], [8, 8, 4], true, 0.0),
        &[(X1, BoxSide::XHigh), (Z1, BoxSide::ZHigh)],
    );
    // As for a step in the part: the plane x = 20 goes on beyond the piece.
    piece.high[2] = 20.0;
    let whole = fields(
        &coarse,
        |_| [0.0; 3],
        |p| {
            if (p[0] - 20.0).abs() < 1e-9 && p[2] > 14.0 {
                500.0
            } else {
                10.0
            }
        },
    );
    let fine = fields(&piece.mesh, |_| [0.0; 3], |_| 10.0);
    let n = area_numbers(
        &full_run(&coarse, &whole),
        &piece.get(),
        &fine,
        &Strengths::default(),
    )
    .unwrap();
    assert!((n.highest_stress.full.unwrap().value - 10.0).abs() < 1e-9);
}

/// Next to the cut is closer than one element of the full run.
#[test]
fn the_highest_stress_can_be_next_to_the_cut_or_away() {
    // Elements of the full run: edges 5, 7.07 and 8.66 mm, mean 6.7 to 6.8 mm.
    let coarse = box_mesh([60.0, 10.0, 10.0], [12, 2, 2], true, 0.0);
    let piece = Piece::new(
        box_mesh([40.0, 10.0, 10.0], [40, 4, 4], true, 0.0),
        &[(X1, BoxSide::XHigh)],
    );
    let whole = fields(&coarse, |_| [0.0; 3], |_| 1.0);
    for (at, want) in [
        (40.0, NearCut::OnCut),
        (35.0, NearCut::NextToCut),
        (30.0, NearCut::Away),
    ] {
        let fine = fields(&piece.mesh, |_| [0.0; 3], |p| 100.0 - (p[0] - at).abs());
        let n = area_numbers(
            &full_run(&coarse, &whole),
            &piece.get(),
            &fine,
            &Strengths::default(),
        )
        .unwrap();
        assert_eq!(n.highest_stress_is, want);
        assert_eq!(n.near_cut_note().is_none(), want == NearCut::Away);
        let away = n.highest_stress_away_from_cut.unwrap();
        assert!(40.0 - away.position[0] > 6.0, "{away:?}");
        if want == NearCut::Away {
            assert!((away.value - 100.0).abs() < 1e-9);
        }
    }
}

// ---------------------------------------------------------------------------------------
// Fine models with a known answer

/// The largest pull S (MPa) far from the hole.
const S: f64 = 100.0;
const E: f64 = 200_000.0;

/// With Poisson's ratio 0 the plane solution of a plate is exact in 3D.
fn no_poisson() -> Material {
    Material {
        poisson_ratio: 0.0,
        ..steel()
    }
}

/// Movement of an endless plate with a hole of radius 1 pulled by S along X, ν = 0 (G. Kirsch,
/// 1898; displacements with κ = (3 − ν)/(1 + ν) as in N. I. Muskhelishvili, *Some Basic
/// Problems of the Mathematical Theory of Elasticity* — both to be checked). The test
/// `the_plate_solution_is_right` checks the field itself.
fn pulled_along_x(p: Point) -> Point {
    let (r, t) = (p[0].hypot(p[1]), p[1].atan2(p[0]));
    let kappa = 3.0;
    let f = S / (4.0 * (E / 2.0));
    let (s2, c2) = (2.0 * t).sin_cos();
    let radial = r * ((kappa - 1.0) / 2.0 + c2) + (1.0 + (1.0 + kappa) * c2) / r - c2 / r.powi(3);
    let round = ((1.0 - kappa) / r - r - 1.0 / r.powi(3)) * s2;
    let (s, c) = t.sin_cos();
    [
        f * (radial * c - round * s),
        f * (radial * s + round * c),
        0.0,
    ]
}

/// The plate pulled by `pull` × S along X and Y.
fn plate_movement(p: Point, pull: [f64; 2]) -> Point {
    let a = pulled_along_x(p);
    let b = pulled_along_x([p[1], p[0], p[2]]);
    [
        pull[0] * a[0] + pull[1] * b[1],
        pull[0] * a[1] + pull[1] * b[0],
        0.0,
    ]
}

/// Its stress (xx, yy, xy), from the movement by differences and Hooke's law for ν = 0.
fn plate_stress(p: Point, pull: [f64; 2]) -> [f64; 3] {
    let h = 1e-4;
    let slope = |k: usize| -> Point {
        let (mut a, mut b) = (p, p);
        a[k] += h;
        b[k] -= h;
        let (a, b) = (plate_movement(a, pull), plate_movement(b, pull));
        std::array::from_fn(|i| (a[i] - b[i]) / (2.0 * h))
    };
    let (dx, dy) = (slope(0), slope(1));
    [E * dx[0], E * dy[1], 0.5 * E * (dx[1] + dy[0])]
}

/// The highest stress is at the hole, |3 a − b| S or |3 b − a| S.
fn plate_peak([a, b]: [f64; 2]) -> f64 {
    S * (3.0 * a - b).abs().max((3.0 * b - a).abs())
}

/// The field has the stress S far away, none on the edge of the hole, is in balance, and has
/// 3 S at the sides of the hole.
#[test]
fn the_plate_solution_is_right() {
    let pull = [1.0, 0.0];
    for degrees in [10.0_f64, 40.0, 75.0] {
        let (s, c) = degrees.to_radians().sin_cos();
        let far = plate_stress([1e4 * c, 1e4 * s, 0.0], pull);
        assert!((far[0] - S).abs() < 1e-3 && far[1].abs() < 1e-3 && far[2].abs() < 1e-3);
        let [xx, yy, xy] = plate_stress([c, s, 0.0], pull);
        assert!((xx * c + xy * s).abs() < 1e-3 && (xy * c + yy * s).abs() < 1e-3);
        // div σ = 0 at r = 1.7.
        let (x, h) = ([1.7 * c, 1.7 * s, 0.0], 1e-3);
        let at = |k: usize, by: f64| {
            let mut p = x;
            p[k] += by;
            plate_stress(p, pull)
        };
        let d = |k: usize, i: usize| (at(k, h)[i] - at(k, -h)[i]) / (2.0 * h);
        assert!((d(0, 0) + d(1, 2)).abs() < 0.01 && (d(0, 2) + d(1, 1)).abs() < 0.01);
    }
    assert!((plate_stress([0.0, 1.0, 0.0], pull)[0] - 3.0 * S).abs() < 1e-3);
    for pull in [[1.0, 1.0], [1.0, -1.0], [1.0, 0.25]] {
        let top = plate_stress([0.0, 1.0, 0.0], pull)[0];
        assert!((top - plate_peak(pull)).abs() < 1e-3);
    }
}

/// The new id of the outer side at the highest Y ([`plate`]).
const PLATE_Y: FaceId = FaceId(7);

/// A quarter of a square plate, 0..`half` along X and Y, with a hole of radius 1: elements
/// that grow from the hole outwards, straight sides but for the edge of the hole. Faces: 1 the
/// hole, 2 the outer side at X, 7 that at Y, 3 the plane y = 0, 4 the plane x = 0.
/// `distort` as in [`box_mesh`].
fn plate(half: f64, t: f64, cells: [usize; 3], quadratic: bool, distort: f64) -> FeMesh {
    let mut m = box_mesh([1.0, FRAC_PI_2, t], cells, quadratic, distort);
    let on_hole: Vec<bool> = m.nodes.iter().map(|p| p[0] == 0.0).collect();
    for p in &mut m.nodes {
        let (s, c) = p[1].sin_cos();
        let r = (half / c.abs().max(s.abs())).powf(p[0]);
        // Exactly on the planes of symmetry.
        let clean = |v: f64| if v.abs() < 1e-14 { 0.0 } else { v };
        *p = [clean(r * c), clean(r * s), p[2]];
    }
    for (t, mid) in m.tets.iter().zip(&m.mid) {
        for ([a, b], n) in TET_EDGES.iter().zip(mid) {
            let (a, b) = (t[*a], t[*b]);
            if !(on_hole[a] && on_hole[b]) {
                m.nodes[*n] = std::array::from_fn(|k| 0.5 * (m.nodes[a][k] + m.nodes[b][k]));
            }
        }
    }
    let outer = m.face_tris.remove(&X1).unwrap();
    let (x, y): (Vec<_>, Vec<_>) =
        (outer.into_iter()).partition(|t| t.iter().all(|&n| (m.nodes[n][0] - half).abs() < 1e-9));
    m.face_tris.insert(X1, x);
    m.face_tris.insert(PLATE_Y, y);
    m.validate().unwrap();
    m
}

/// One case: how wrong the highest stress away from the cut is, and the numbers of the cut:
/// largest at a node, then within 98, 95 (the product's own) and 90 % of the area, then the
/// root mean square. All as fractions.
struct Case {
    name: String,
    error: f64,
    measures: [f64; 5],
}

/// The degree-4 rule of D. A. Dunavant (1985) with 6 points: area coordinates and the share of
/// the area (the numbers of `simplesim_solver`'s `loads::tri_rule`).
fn triangle_points() -> Vec<([f64; 3], f64)> {
    let mut out = Vec::new();
    for (a, w) in [
        (0.445_948_490_915_965, 0.223_381_589_678_011),
        (0.091_576_213_509_771, 0.109_951_743_655_322),
    ] {
        for k in 0..3 {
            let mut l = [a; 3];
            l[k] = 1.0 - 2.0 * a;
            out.push((l, w));
        }
    }
    out
}

fn triangle_area(p: [Point; 3]) -> f64 {
    let side = |b: usize| -> Point { std::array::from_fn(|k| p[b][k] - p[0][k]) };
    let (u, v) = (side(1), side(2));
    let n = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    0.5 * n.iter().map(|v| v * v).sum::<f64>().sqrt()
}

fn measure(name: String, error: f64, full: &FullRun, piece: &Piece, r: &FineRun) -> Case {
    let check = &r.outcome.cut_check;
    let pair = |a: usize, b: usize| (a.min(b), a.max(b));
    let mut mid_of: HashMap<(usize, usize), usize> = HashMap::new();
    for (t, mid) in piece.mesh.tets.iter().zip(&piece.mesh.mid) {
        for ([a, b], n) in TET_EDGES.iter().zip(mid) {
            mid_of.insert(pair(t[*a], t[*b]), *n);
        }
    }
    let mut worst = [0.0_f64; 5];
    for f in &check.faces {
        // The other candidates, made here from Δσ at the nodes. The stress of the full run is
        // read as if it were a displacement, three components at a time.
        let nodes = cut_face_nodes(&piece.mesh, &[f.face]).unwrap();
        let half = |from: usize| -> Vec<Point> {
            let field: Vec<Point> = (full.stress.iter())
                .map(|s| [s[from], s[from + 1], s[from + 2]])
                .collect();
            let run = CoarseRun {
                mesh: full.mesh,
                displacement: &field,
            };
            cut_displacements(&run, &piece.mesh, &nodes)
                .unwrap()
                .displacement
        };
        let (a, b) = (half(0), half(3));
        let delta: BTreeMap<usize, [f64; 6]> = (nodes.iter().enumerate())
            .map(|(i, &n)| {
                let s = r.solved.fields.stress[n];
                let of = |c: usize| if c < 3 { a[i][c] } else { b[i][c - 3] };
                (n, std::array::from_fn(|c| s[c] - of(c)))
            })
            .collect();
        // At the points and with the shape functions of the check itself, written again here.
        let mut parts: Vec<(f64, f64)> = Vec::new();
        for t in &piece.mesh.face_tris[&f.face] {
            let p = t.map(|n| piece.mesh.nodes[n]);
            let mids = [(0, 1), (1, 2), (2, 0)].map(|(a, b)| mid_of[&pair(t[a], t[b])]);
            for (l, w) in triangle_points() {
                let corner = |k: usize| l[k] * (2.0 * l[k] - 1.0);
                let side = |a: usize, b: usize| 4.0 * l[a] * l[b];
                let n = [
                    corner(0),
                    corner(1),
                    corner(2),
                    side(0, 1),
                    side(1, 2),
                    side(2, 0),
                ];
                let nodes = [t[0], t[1], t[2], mids[0], mids[1], mids[2]];
                let d: [f64; 6] =
                    std::array::from_fn(|c| (0..6).map(|k| n[k] * delta[&nodes[k]][c]).sum());
                let area = triangle_area(p);
                parts.push((von_mises(&d) / check.highest_stress, w * area));
            }
        }
        parts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let total: f64 = parts.iter().map(|p| p.1).sum();
        let within = |share: f64| {
            let mut covered = 0.0;
            let at = parts.iter().find(|p| {
                covered += p.1;
                covered >= share * total
            });
            at.unwrap().0
        };
        // Sides of the cut are straight here (but for the hole's edge, which is not on it).
        assert!((within(0.95) - f.difference).abs() < 1e-9, "{name}: {f:?}");
        let square: f64 = parts.iter().map(|p| p.0 * p.0 * p.1).sum();
        let here = [
            f.largest.value,
            within(0.98),
            f.difference,
            within(0.90),
            (square / total).sqrt(),
        ];
        for (w, h) in worst.iter_mut().zip(here) {
            *w = w.max(h);
        }
    }
    Case {
        name,
        error,
        measures: worst,
    }
}

/// A set of plates: element counts round the hole, plate and mesh, pulls, cuts.
struct Plates<'a> {
    quadratic: &'a [bool],
    quarter: &'a [usize],
    half: f64,
    thick: f64,
    layers: [usize; 2],
    distort: f64,
    pulls: &'a [[f64; 2]],
    cuts: &'a [f64],
    fine: &'a [usize],
}

fn plates(set: &Plates) -> Vec<Case> {
    let mat = no_poisson();
    let sides = [
        support("Side", PART, &[Y0], FixtureKind::Roller),
        support("Floor", PART, &[Y1], FixtureKind::Roller),
    ];
    let mut out = Vec::new();
    // Elements about as long as they are wide.
    let radial = |ratio: f64, n: usize| (ratio.ln() * n as f64 / 1.57).ceil() as usize;
    for &q in set.quadratic {
        for &n in set.quarter {
            let cells = [radial(set.half, n), n, set.layers[0]];
            let coarse = plate(set.half, set.thick, cells, q, set.distort);
            let outer = cut_face_nodes(&coarse, &[X1, PLATE_Y]).unwrap();
            for &pull in set.pulls {
                // The full run has its own errors: only its outer sides move as they should.
                let held = CutDisplacements {
                    displacement: (outer.iter())
                        .map(|&n| plate_movement(coarse.nodes[n], pull))
                        .collect(),
                    nodes: outer.clone(),
                    nodes_not_inside: 0,
                    nodes_extrapolated: 0,
                    largest_gap: 0.0,
                };
                let study = input(&coarse, &mat, &sides, &[]);
                let whole = solve_with_cut_displacements(&study, held, &RunControl::new())
                    .unwrap()
                    .fields;
                let full = full_run(&coarse, &whole);
                for &cut in set.cuts {
                    for &m in set.fine {
                        let cells = [radial(1.2 * cut, m), m, set.layers[1]];
                        let piece = Piece::new(
                            plate(cut, set.thick, cells, true, set.distort),
                            &[(X1, BoxSide::XHigh), (PLATE_Y, BoxSide::YHigh)],
                        );
                        let r = solve_fine_model(&study, &full, &piece.get(), &RunControl::new())
                            .unwrap();
                        let at_hole = (piece.mesh.nodes.iter())
                            .zip(&r.solved.fields.von_mises)
                            .filter(|(p, _)| p[0].hypot(p[1]) < 1.0 + 1e-6);
                        let top = at_hole.map(|(_, v)| *v).fold(0.0, f64::max);
                        let name = format!(
                            "plate {pull:?}, {} {} round, cut {cut}, fine {}",
                            if q { "Tet10" } else { "Tet4" },
                            4 * n,
                            4 * m
                        );
                        let error = top / plate_peak(pull) - 1.0;
                        out.push(measure(name, error, &full, &piece, &r));
                    }
                }
            }
        }
    }
    out
}

/// A cantilever 200 × 20 × 20 mm, 1000 N down at its end, and the fine model `from`..`to`
/// along it and 0..`width` across. The error is that of the highest bending stress in the
/// part `look` of it, against beam theory (σ = P (L − x) z / I; Gere & Goodno, *Mechanics of
/// Materials*, flexure formula — chapter to be checked; the exact solution of an end-loaded
/// bar has this very stress away from its ends).
struct Bars<'a> {
    quadratic: &'a [bool],
    deep: &'a [usize],
    along: usize,
    distort: f64,
    boxes: &'a [(f64, f64, f64)],
    fine: &'a [usize],
}

fn bars(set: &Bars) -> Vec<Case> {
    let (l, h, p) = (200.0, 20.0_f64, 1000.0);
    let i = h.powi(4) / 12.0;
    let mat = steel();
    let wall = [fixture("Wall", PART, &[X0])];
    let tip = [force("Tip", PART, &[X1], [0.0, 0.0, -p])];
    let mut out = Vec::new();
    for &q in set.quadratic {
        for &n in set.deep {
            let cells = [(set.along * n).min(40), n, n];
            let coarse = box_mesh([l, h, h], cells, q, set.distort);
            let study = input(&coarse, &mat, &wall, &tip);
            let whole = solve(&study, &RunControl::new()).unwrap();
            let full = full_run(&coarse, &whole);
            for &(from, to, width) in set.boxes {
                for &m in set.fine {
                    let at_wall = from == 0.0;
                    let per_mm = if at_wall { 2.0 / 60.0 } else { 0.7 / h };
                    let cells = [
                        ((to - from) * m as f64 * per_mm).round() as usize,
                        (m as f64 * width / h) as usize,
                        m,
                    ];
                    let mut mesh = moved(
                        box_mesh([to - from, width, h], cells, true, set.distort),
                        [from, 0.0, 0.0],
                    );
                    let mut cut = vec![(X1, BoxSide::XHigh)];
                    if !at_wall {
                        // Not the wall: a face of its own.
                        let tris = mesh.face_tris.remove(&X0).unwrap();
                        mesh.face_tris.insert(FaceId(100), tris);
                        cut.push((FaceId(100), BoxSide::XLow));
                    }
                    // The tip load is outside: its face is only a cut here.
                    let tris = mesh.face_tris.remove(&X1).unwrap();
                    mesh.face_tris.insert(FaceId(101), tris);
                    cut[0].0 = FaceId(101);
                    if width < h {
                        cut.push((Y1, BoxSide::YHigh));
                    }
                    let piece = Piece::new(mesh, &cut);
                    let r =
                        solve_fine_model(&study, &full, &piece.get(), &RunControl::new()).unwrap();
                    let look = |q: &Point| {
                        if at_wall {
                            (25.0..=45.0).contains(&q[0]) && q[1] < 5.0
                        } else {
                            (from + 15.0..=to - 15.0).contains(&q[0])
                        }
                    };
                    let (mut top, mut beam) = (0.0_f64, 0.0_f64);
                    for (q, v) in piece.mesh.nodes.iter().zip(&r.solved.fields.von_mises) {
                        if look(q) {
                            top = top.max(*v);
                            beam = beam.max(p * (l - q[0]) * (q[2] - h / 2.0).abs() / i);
                        }
                    }
                    let name = format!(
                        "bar, {} {n} deep, box {from}-{to} x {width}, fine {m}",
                        if q { "Tet10" } else { "Tet4" }
                    );
                    out.push(measure(name, top / beam - 1.0, &full, &piece, &r));
                }
            }
        }
    }
    out
}

/// A cut far from the hole passes the check, one near it fails it. High-quality full run with
/// 16 elements round the hole, the cut 3 radii from its middle; and one with 8, at 1.25.
#[test]
fn a_far_cut_passes_and_a_near_cut_fails() {
    let set = |quarter, cut| Plates {
        quadratic: &[true],
        quarter,
        half: 10.0,
        thick: 0.5,
        layers: [1, 2],
        distort: 0.0,
        pulls: &[[1.0, 0.0]],
        cuts: cut,
        fine: &[8],
    };
    let far = &plates(&set(&[4], &[3.0]))[0];
    assert!(
        far.measures[2] < LIMIT && far.error.abs() < LIMIT,
        "{:?}",
        far.measures
    );
    let near = &plates(&set(&[2], &[1.25]))[0];
    assert!(near.measures[2] > LIMIT, "{:?}", near.measures);
}

/// The measurements behind the choice of the check (the table in `cut_check`). Prints every
/// case and the totals; checks nothing but the totals told in the module notes. About three
/// minutes: `cargo test -p simplesim-solver --test cut_check -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement of about three minutes, run by hand"]
fn cut_check_table() {
    let both = &[false, true][..];
    let mut cases = plates(&Plates {
        quadratic: both,
        quarter: &[2, 4, 6],
        half: 10.0,
        thick: 0.5,
        layers: [1, 2],
        distort: 0.0,
        pulls: &[[1.0, 0.0], [1.0, 1.0], [1.0, -1.0]],
        cuts: &[1.1, 1.25, 1.5, 2.0, 3.0, 5.0],
        fine: &[8, 14],
    });
    cases.extend(plates(&Plates {
        quadratic: both,
        quarter: &[4, 8, 10],
        half: 7.0,
        thick: 0.25,
        layers: [1, 2],
        distort: 0.0,
        pulls: &[[0.0, 1.0], [1.0, 0.5], [1.0, -0.5]],
        cuts: &[1.15, 1.35, 1.75, 2.5, 4.0],
        fine: &[10],
    }));
    cases.extend(plates(&Plates {
        quadratic: both,
        quarter: &[4, 6, 10],
        half: 7.0,
        thick: 0.4,
        layers: [2, 3],
        distort: 0.2,
        pulls: &[[1.0, 0.25], [1.0, -0.25]],
        cuts: &[1.2, 1.6, 2.2, 3.5],
        fine: &[10],
    }));
    let bar = |quadratic, deep, along, distort, boxes, fine| {
        bars(&Bars {
            quadratic,
            deep,
            along,
            distort,
            boxes,
            fine,
        })
    };
    let middle = &[(80.0, 120.0, 20.0), (60.0, 140.0, 20.0)][..];
    cases.extend(bar(both, &[1, 2, 4, 6], 10, 0.0, middle, &[6, 10]));
    let middle = &[(70.0, 120.0, 20.0), (100.0, 150.0, 20.0)][..];
    cases.extend(bar(both, &[3, 5, 8, 10], 5, 0.0, middle, &[8]));
    cases.extend(bar(both, &[4, 7, 9], 5, 0.2, &[(75.0, 125.0, 20.0)], &[8]));
    // At the wall, where the edge of the fixture meets the cut when the box is narrower.
    let wall = &[(0.0, 60.0, 9.0), (0.0, 60.0, 20.0)][..];
    cases.extend(bar(&[false], &[2, 4, 6, 8, 10], 5, 0.0, wall, &[6, 10]));
    cases.extend(bar(&[true], &[2, 4, 6], 5, 0.0, wall, &[6, 10]));
    let wall = &[(0.0, 60.0, 7.0), (0.0, 60.0, 13.0)][..];
    cases.extend(bar(&[false], &[3, 5, 7, 9], 5, 0.2, wall, &[8]));
    cases.extend(bar(&[true], &[3, 5], 5, 0.2, wall, &[8]));

    println!("error %; largest at a node, 98 %, 95 %, 90 % of the area, root mean square (%)");
    for c in &cases {
        let m = c.measures.map(|v| 100.0 * v);
        println!(
            "{:7.2} | {:6.2} {:6.2} {:6.2} {:6.2} {:6.2} | {}",
            100.0 * c.error,
            m[0],
            m[1],
            m[2],
            m[3],
            m[4],
            c.name
        );
    }
    for order in ["", "Tet4", "Tet10"] {
        let those: Vec<&Case> = cases.iter().filter(|c| c.name.contains(order)).collect();
        let is_bad = |c: &&&Case| c.error.abs() > LIMIT;
        let bad: Vec<_> = those.iter().filter(is_bad).collect();
        println!("{order} {} cases, {} bad", those.len(), bad.len());
        for (k, name) in ["node", "98 %", "95 %", "90 %", "rms"].iter().enumerate() {
            let missed: Vec<_> = bad.iter().filter(|c| c.measures[k] <= LIMIT).collect();
            let worst = missed.iter().map(|c| c.error.abs()).fold(0.0, f64::max);
            let flagged = (those.iter())
                .filter(|c| c.error.abs() <= LIMIT && c.measures[k] > LIMIT)
                .count();
            println!(
                "  {name}: {} bad ones missed (worst error {:.1} %), {flagged} of {} good ones \
                 flagged",
                missed.len(),
                100.0 * worst,
                those.len() - bad.len()
            );
        }
    }
    assert_eq!(cases.len(), 452);
}
