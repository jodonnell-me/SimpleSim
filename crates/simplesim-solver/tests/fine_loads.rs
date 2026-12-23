//! Tests of the loads and fixtures that act in the area of a fine model (issue #355).
//!
//! The strongest check is `same_elements`: the fine mesh is made of the full run's own
//! elements, so with the right loads and fixtures in the area, and only then, the fine model
//! gives the full run's displacements to round-off. Meshes are built in code.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::*;
use simplesim_core::coords::Frame;
use simplesim_core::fine_results::{BoxSide, ItemId, ItemInArea};
use simplesim_core::run::{FeMesh, FreePartsUsed, Point, RunControl};
use simplesim_core::*;
use simplesim_solver::{
    AreaSetup, CutFace, FaceInArea, FaceShare, FinePiece, FineRun, FullRun, RunError, SolveError,
    SolveInput, SolvedFields, loads_in_area, run_fine_model, run_study, solve_fine_model,
    solve_with_settings,
};
use std::collections::BTreeMap;

const PART: PartId = PartId(1);
const Y1: FaceId = FaceId(4);
const Z1: FaceId = FaceId(6);
const SIDES: [BoxSide; 6] = BoxSide::ALL;

/// A meshed piece with its own data.
struct Piece {
    mesh: FeMesh,
    cut: Vec<CutFace>,
    faces: BTreeMap<FaceId, FaceShare>,
    low: Point,
    high: Point,
}

impl Piece {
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

/// The piece of the box part 0..`part` between `low` and `high`. Faces as in [`box_mesh`]; a
/// side inside the part is a cut face, numbered from 101.
fn box_piece(part: Point, low: Point, high: Point, cells: [usize; 3], quadratic: bool) -> Piece {
    let size: Point = std::array::from_fn(|k| high[k] - low[k]);
    let mut mesh = box_mesh(size, cells, quadratic, 0.0);
    for p in &mut mesh.nodes {
        *p = std::array::from_fn(|k| p[k] + low[k]);
    }
    // Side 0..6 of the box: x low, x high, y low, ...
    let on_part = |side: usize| {
        let k = side / 2;
        if side.is_multiple_of(2) {
            low[k] == 0.0
        } else {
            high[k] == part[k]
        }
    };
    let (mut cut, mut faces) = (Vec::new(), BTreeMap::new());
    for (side, name) in SIDES.into_iter().enumerate() {
        let id = FaceId(side as u32 + 1);
        let [a, b] = [(side / 2 + 1) % 3, (side / 2 + 2) % 3];
        let whole_area = part[a] * part[b];
        let mut area = 0.0;
        if on_part(side) {
            area = size[a] * size[b];
        } else {
            let tris = mesh.face_tris.remove(&id).unwrap();
            let new = FaceId(101 + side as u32);
            mesh.face_tris.insert(new, tris);
            cut.push(CutFace {
                id: new,
                side: name,
            });
        }
        let place = if area == 0.0 {
            FaceInArea::Outside
        } else if area == whole_area {
            FaceInArea::Whole
        } else {
            FaceInArea::Partly
        };
        faces.insert(
            id,
            FaceShare {
                place,
                area,
                whole_area,
            },
        );
    }
    // An edge of the piece is one of the part when both of its sides are.
    for (id, axis, at) in BOX_EDGES {
        let others: Vec<usize> = (0..3).filter(|k| *k != axis).collect();
        if !(0..2).all(|i| on_part(2 * others[i] + at[i])) {
            mesh.edge_lines.remove(&PartEdgeId(id));
        }
    }
    Piece {
        mesh,
        cut,
        faces,
        low,
        high,
    }
}

/// 40 × 10 × 20 mm.
const BLOCK: Point = [40.0, 10.0, 20.0];

fn block(quadratic: bool) -> FeMesh {
    box_mesh(BLOCK, [8, 2, 4], quadratic, 0.0)
}

/// The half of the block with x under 20, of the block's own elements.
fn half(quadratic: bool) -> Piece {
    box_piece(BLOCK, [0.0; 3], [20.0, 10.0, 20.0], [4, 2, 4], quadratic)
}

fn block_faces() -> Vec<Face> {
    (1..=6)
        .map(|i| Face {
            id: FaceId(i),
            kind: FaceKind::Plane,
            area: 1.0,
            centroid: Vec3::default(),
            normal: None,
            axis: None,
            radius: None,
            fingerprint: format!("f{i}"),
        })
        .collect()
}

struct Setup {
    material: Material,
    faces: Vec<Face>,
    systems: Vec<CoordinateSystem>,
    groups: Vec<FaceGroup>,
}

impl Setup {
    fn new(faces: Vec<Face>) -> Self {
        // x along global Y, y along global Z, z along global X, from (3, 1, 2).
        let frame = Frame::from_directions(
            Vec3::new(3.0, 1.0, 2.0),
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
        )
        .unwrap();
        Self {
            material: steel(),
            faces,
            systems: vec![CoordinateSystem {
                id: CsId(9),
                name: "Turned".into(),
                definition: CsDefinition::Typed {
                    origin: Vec3::default(),
                    angles_deg: [0.0; 3],
                },
                frame,
            }],
            groups: vec![FaceGroup {
                id: FaceGroupId(5),
                name: "Top and wall".into(),
                part: PART,
                faces: vec![Z1, X0],
            }],
        }
    }

    fn input<'a>(
        &'a self,
        mesh: &'a FeMesh,
        fixtures: &'a [Fixture],
        loads: &'a [Load],
    ) -> SolveInput<'a> {
        SolveInput {
            mesh,
            material: &self.material,
            material_orientation: None,
            fixtures,
            loads,
            face_groups: &self.groups,
            dimension: Dimension::Solid3d,
            edge_groups: &[],
            part_faces: &self.faces,
            coordinate_systems: &self.systems,
        }
    }

    /// The loads and fixtures in the half block.
    fn in_half(&self, fixtures: &[Fixture], loads: &[Load]) -> Result<AreaSetup, SolveError> {
        let mesh = block(false);
        loads_in_area(
            &self.input(&mesh, fixtures, loads),
            None,
            &half(false).get(),
        )
    }
}

fn load(name: &str, faces: &[FaceId], kind: LoadKind) -> Load {
    let mut l = force(name, PART, faces, [0.0; 3]);
    l.kind = kind;
    l
}

fn body(name: &str, kind: LoadKind) -> Load {
    Load {
        target: Target::Body,
        ..load(name, &[], kind)
    }
}

fn per_face(mut l: Load) -> Load {
    if let LoadKind::Force { distribution, .. } = &mut l.kind {
        *distribution = ForceDistribution::PerFace;
    }
    l
}

fn equation(text: &str, system: Option<CsId>) -> Magnitude {
    Magnitude::Equation {
        text: text.into(),
        system,
    }
}

fn line(origin: Point, direction: Point) -> Axis {
    let v = |p: Point| Vec3::new(p[0], p[1], p[2]);
    Axis {
        origin: v(origin),
        direction: v(direction),
    }
}

fn size(a: Point) -> f64 {
    a.iter().map(|v| v * v).sum::<f64>().sqrt()
}
fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|k| a[k] - b[k])
}

fn refusal<T: std::fmt::Debug>(r: Result<T, SolveError>) -> String {
    match r {
        Err(SolveError::NotSupported(why)) => why,
        other => panic!("not refused: {other:?}"),
    }
}

fn full_solve(input: &SolveInput, free: FreeParts) -> SolvedFields {
    let settings = SolverSettings { free_parts: free };
    solve_with_settings(input, &settings, &RunControl::new()).unwrap()
}

fn fine_solve(input: &SolveInput, whole: &SolvedFields, piece: &Piece) -> FineRun {
    let full = FullRun {
        mesh: input.mesh,
        displacement: &whole.displacement,
        stress: &whole.stress,
        free_parts: whole.checks.free_parts,
    };
    solve_fine_model(input, &full, &piece.get(), &RunControl::new()).unwrap()
}

/// Solves the whole and then the piece, whose elements are the whole's own, and checks that
/// the displacements agree to 1e-9 of the largest (set before the first run; the solves meet
/// their equations to about 1e-12).
fn same_elements(input: &SolveInput, free: FreeParts, piece: &Piece, what: &str) -> FineRun {
    let whole = full_solve(input, free);
    let r = fine_solve(input, &whole, piece);
    let top = whole
        .displacement
        .iter()
        .map(|u| size(*u))
        .fold(0.0, f64::max);
    let mut worst = 0.0_f64;
    for (p, u) in piece.mesh.nodes.iter().zip(&r.solved.fields.displacement) {
        let n = nearest(input.mesh, *p);
        assert!(
            size(sub(input.mesh.nodes[n], *p)) < 1e-9,
            "not the same elements"
        );
        worst = worst.max(size(sub(whole.displacement[n], *u)));
    }
    println!(
        "{what}: off by {:.1e} of the largest displacement",
        worst / top
    );
    assert!(
        top > 0.0 && worst < 1e-9 * top,
        "{what}: {worst:e} of {top:e}"
    );
    assert!(
        r.solved.fields.checks.all_ok(),
        "{:?}",
        r.solved.fields.checks
    );
    r
}

fn what(s: &AreaSetup, i: usize) -> ItemInArea {
    s.items[i].what
}

/// The force the loads in the area put on the half block.
fn applied(loads: &[Load]) -> Point {
    let setup = Setup::new(block_faces());
    let mesh = block(true);
    let wall = [fixture("Wall", PART, &[X0])];
    let input = setup.input(&mesh, &wall, loads);
    let whole = full_solve(&input, FreeParts::Stop);
    fine_solve(&input, &whole, &half(true))
        .solved
        .fields
        .applied_total
}

fn close(a: Point, b: Point, tol: f64) {
    assert!(size(sub(a, b)) < tol, "{a:?} is not {b:?}");
}

/// A total force on the top, half of which is in the area, gives half the force. With the
/// wall (200 mm², all in) next to the top (400 mm², half in) it is 400 / 600 of it.
#[test]
fn a_total_force_keeps_its_force_per_area() {
    let f = [30.0, -60.0, 90.0];
    close(
        applied(&[force("Top", PART, &[Z1], f)]),
        f.map(|v| v / 2.0),
        1e-9,
    );
    let mut both = force("Both", PART, &[Z1, X0], f);
    close(
        applied(std::slice::from_ref(&both)),
        f.map(|v| v * 2.0 / 3.0),
        1e-9,
    );
    // The same through a group.
    both.target = Target::FaceGroup {
        group: FaceGroupId(5),
    };
    close(applied(&[both]), f.map(|v| v * 2.0 / 3.0), 1e-9);
    // Along a coordinate system: its x, y, z are global Y, Z, X.
    let turned = load(
        "Turned",
        &[Z1],
        LoadKind::Force {
            direction: ForceDirection::Vector {
                force: Vec3::new(10.0, 20.0, 30.0),
                system: Some(CsId(9)),
            },
            distribution: ForceDistribution::Total,
        },
    );
    close(applied(&[turned]), [15.0, 5.0, 10.0], 1e-9);
    // Along the normal, pushing in.
    let push = load(
        "Push",
        &[Z1],
        LoadKind::Force {
            direction: ForceDirection::Normal { magnitude: 80.0 },
            distribution: ForceDistribution::Total,
        },
    );
    close(applied(&[push]), [0.0, 0.0, -40.0], 1e-9);

    let s = Setup::new(block_faces());
    let got = s.in_half(&[], &[force("Top", PART, &[Z1], f)]).unwrap();
    assert_eq!(what(&got, 0), ItemInArea::Scaled(0.5));
    assert_eq!(got.items[0].id, ItemId::Load(LoadId(2)));
    assert_eq!(got.notes.len(), 1);
    assert!(
        got.notes[0].contains("'Top'") && got.notes[0].contains("50.0 %"),
        "{:?}",
        got.notes
    );
}

/// A force on each face: the wall carries all of its own, the top half of its own.
#[test]
fn a_force_on_each_face_is_scaled_face_by_face() {
    let f = [30.0, -60.0, 90.0];
    let each = per_face(force("Each", PART, &[Z1, X0, X1], f));
    close(
        applied(std::slice::from_ref(&each)),
        f.map(|v| 1.5 * v),
        1e-9,
    );
    let s = Setup::new(block_faces()).in_half(&[], &[each]).unwrap();
    assert_eq!(s.loads.len(), 2);
    assert_eq!(what(&s, 0), ItemInArea::Scaled(0.5));
}

/// Pressures and forces per area are unchanged on what is left of their faces.
/// p = 0.1 + 0.02 z' with z' = x − 3 along the turned system: over x in 0..20 and 10 mm of y
/// its force is 10 (0.1·20 + 0.02 (200 − 60)) = 48 N.
#[test]
fn loads_per_area_are_unchanged() {
    let p = |value| load("P", &[Z1], LoadKind::Pressure { value });
    close(applied(&[p(0.5.into())]), [0.0, 0.0, -100.0], 1e-9);
    let sloped = p(equation("0.1 + 0.02*z", Some(CsId(9))));
    close(
        applied(std::slice::from_ref(&sloped)),
        [0.0, 0.0, -48.0],
        1e-9,
    );
    let sideways = load(
        "Drag",
        &[Z1],
        LoadKind::ForcePerArea {
            value: equation("0.1 + 0.02*z", Some(CsId(9))),
            direction: AreaDirection::Vector {
                direction: Vec3::new(2.0, 0.0, 0.0),
                system: Some(CsId(9)),
            },
        },
    );
    close(applied(&[sideways]), [0.0, 48.0, 0.0], 1e-9);
    let s = Setup::new(block_faces());
    let got = s.in_half(&[], std::slice::from_ref(&sloped)).unwrap();
    assert_eq!(what(&got, 0), ItemInArea::PartInArea);
    assert_eq!(got.loads, [sloped]);
}

/// Gravity and spinning act on the piece; the spin axis is that of a face of the whole part
/// that is not in the area. Volume 4000 mm³, middle at x = 10: gravity ρ V g, spinning about
/// the line x = 40, y = 5 along Z gives ρ V ω² (10 − 40) along X.
#[test]
fn gravity_and_spinning_act_on_the_piece() {
    let rho_v = 7.85e-9 * 4000.0;
    let g = body("Weight", LoadKind::standard_gravity());
    close(applied(&[g]), [0.0, 0.0, -9806.65 * rho_v], 1e-12);

    let mut faces = block_faces();
    faces[1].kind = FaceKind::Cylinder;
    faces[1].axis = Some(line([40.0, 5.0, 0.0], [0.0, 0.0, 1.0]));
    let setup = Setup::new(faces);
    let spin = [body(
        "Spin",
        LoadKind::Centrifugal {
            rpm: 3000.0,
            axis: SpinAxis::Face {
                part: PART,
                face: X1,
            },
            angular_acceleration: 0.0,
        },
    )];
    let mesh = block(true);
    let wall = [fixture("Wall", PART, &[X0])];
    let input = setup.input(&mesh, &wall, &spin);
    let whole = full_solve(&input, FreeParts::Stop);
    let r = fine_solve(&input, &whole, &half(true));
    let omega = 3000.0 * std::f64::consts::TAU / 60.0;
    let want = [rho_v * omega * omega * -30.0, 0.0, 0.0];
    close(r.solved.fields.applied_total, want, 1e-9 * size(want));
    assert!(r.outcome.items.iter().all(|i| i.what == ItemInArea::Whole));
}

fn torque(faces: &[FaceId], axis: Axis) -> Load {
    load(
        "Twist",
        faces,
        LoadKind::Torque {
            value: 1000.0,
            axis,
        },
    )
}

/// The share of a torque is J' / J. About the line x = 10, y = 5 along Z, the top (40 × 10)
/// has J = 10 (30³ + 10³)/3 + 40·10³/12 and its half with x under 20 has
/// 10 (10³ + 10³)/3 + 20·10³/12.
#[test]
fn a_torque_keeps_its_force_per_area() {
    let s = Setup::new(block_faces());
    let about = line([10.0, 5.0, 70.0], [0.0, 0.0, -3.0]);
    let got = s.in_half(&[], &[torque(&[Z1], about)]).unwrap();
    let j = 10.0 * 28_000.0 / 3.0 + 40_000.0 / 12.0;
    let inside = 10.0 * 2000.0 / 3.0 + 20_000.0 / 12.0;
    let ItemInArea::Scaled(share) = what(&got, 0) else {
        panic!("{got:?}");
    };
    assert!((share - inside / j).abs() < 1e-12, "{share}");
    let LoadKind::Torque { value, axis } = &got.loads[0].kind else {
        panic!("{got:?}");
    };
    assert!((value - 1000.0 * share).abs() < 1e-9 && *axis == about);
}

/// A 90 degree sector of a tube, 10 mm long, as a piece of the tube 20 mm long round Z.
fn sector(quadratic: bool) -> Piece {
    let mut mesh = tube_mesh(10.0, 20.0, 10.0, 90.0, [4, 24, 4], quadratic);
    let ring = std::f64::consts::PI * 300.0;
    let mut faces = BTreeMap::new();
    let mut add = |id: u32, share: f64, whole_area: f64| {
        faces.insert(
            FaceId(id),
            FaceShare {
                place: if share > 0.0 {
                    FaceInArea::Partly
                } else {
                    FaceInArea::Outside
                },
                area: share * whole_area,
                whole_area,
            },
        );
    };
    add(1, 0.125, std::f64::consts::TAU * 10.0 * 20.0);
    add(2, 0.125, std::f64::consts::TAU * 20.0 * 20.0);
    add(5, 0.25, ring);
    add(6, 0.0, ring);
    let mut cut = Vec::new();
    for (id, side) in [(3, BoxSide::YLow), (4, BoxSide::XLow), (6, BoxSide::ZHigh)] {
        let tris = mesh.face_tris.remove(&FaceId(id)).unwrap();
        mesh.face_tris.insert(FaceId(100 + id), tris);
        cut.push(CutFace {
            id: FaceId(100 + id),
            side,
        });
    }
    Piece {
        mesh,
        cut,
        faces,
        low: [0.0; 3],
        high: [20.0, 20.0, 10.0],
    }
}

/// On a cylinder round the torque's axis the share is that of the area, however coarse the
/// mesh of the full run. On the end of the tube it needs a mesh that has the circles; a draft
/// one is refused. The share is a quarter by symmetry; tolerance 1 %, from `AREA_MISMATCH`.
#[test]
fn the_share_of_a_torque_on_round_faces() {
    let s = Setup::new(tube_faces(10.0, 20.0));
    let z = line([0.0; 3], [0.0, 0.0, 1.0]);
    let go = |cells, quadratic, face| {
        let full = tube_mesh(10.0, 20.0, 20.0, 360.0, cells, quadratic);
        let loads = [torque(&[face], z)];
        loads_in_area(&s.input(&full, &[], &loads), None, &sector(true).get())
    };
    let share = |r: Result<AreaSetup, SolveError>| match what(&r.unwrap(), 0) {
        ItemInArea::Scaled(share) => share,
        other => panic!("{other:?}"),
    };
    let outside = share(go([1, 12, 2], false, X1));
    assert!((outside - 0.125).abs() < 1e-12, "{outside}");
    let end = share(go([2, 16, 2], true, Z0));
    println!("end of the tube, 16 Tet10 round: {end}");
    assert!((end - 0.25).abs() < 0.01 * 0.25, "{end}");
    let why = refusal(go([2, 12, 2], false, Z0));
    assert!(
        why.contains("'Twist'") && why.contains("too coarse"),
        "{why}"
    );
}

/// Bearing and remote loads: unchanged with all faces inside, left out with none, else
/// refused by name; several refusals come at once.
#[test]
fn loads_without_a_simple_force_per_area() {
    let s = Setup::new(block_faces());
    let bearing = |name: &str, faces: &[FaceId]| {
        load(
            name,
            faces,
            LoadKind::Bearing {
                force: Vec3::new(1.0, 0.0, 0.0),
            },
        )
    };
    let remote = |name: &str, faces: &[FaceId], connection| {
        load(
            name,
            faces,
            LoadKind::Remote {
                point: Vec3::new(0.0, 0.0, 50.0),
                force: Vec3::new(0.0, 0.0, 1.0),
                moment: Vec3::default(),
                mass: None,
                connection,
            },
        )
    };
    let (rigid, flexible) = (RemoteConnection::Rigid, RemoteConnection::Flexible);
    let whole = [
        bearing("Pin", &[X0]),
        remote("Arm", &[X0], rigid),
        remote("Rope", &[X0], flexible),
    ];
    let got = s.in_half(&[], &whole).unwrap();
    assert_eq!(got.loads, whole);
    assert!(got.notes.is_empty());

    let none = [
        bearing("Pin", &[X1]),
        remote("Arm", &[X1], rigid),
        torque(&[X1], line([0.0; 3], [1.0, 0.0, 0.0])),
        force("Pull", PART, &[X1], [1.0; 3]),
        load("P", &[X1], LoadKind::Pressure { value: 1.0.into() }),
    ];
    let got = s.in_half(&[], &none).unwrap();
    assert!(got.loads.is_empty());
    assert!(got.items.iter().all(|i| i.what == ItemInArea::Outside));
    assert_eq!(got.notes.len(), none.len());
    assert!(
        got.notes[0].contains("'Pin' is outside the area"),
        "{:?}",
        got.notes
    );

    let part = [
        bearing("Pin", &[Z1]),
        // All of one face and none of the other is a part too.
        remote("Arm", &[X0, X1], rigid),
        remote("Rope", &[Z1], flexible),
        force("Pull", PART, &[Z1], [1.0; 3]),
    ];
    let why = refusal(s.in_half(&[], &part));
    for name in ["'Pin'", "'Arm'", "'Rope'"] {
        assert!(why.contains(name), "{why}");
    }
    assert!(!why.contains("'Pull'"), "{why}");
}

/// What cannot be understood is refused, not guessed; switched-off loads and fixtures are
/// left alone, also ones that would be refused.
#[test]
fn unknown_faces_and_suppressed_items() {
    let s = Setup::new(block_faces());
    let lost = force("Lost", PART, &[Z1, FaceId(77)], [1.0; 3]);
    assert!(refusal(s.in_half(&[], std::slice::from_ref(&lost))).contains("face 77"));
    let off = Load {
        suppressed: true,
        ..lost.clone()
    };
    let off_fixture = Fixture {
        suppressed: true,
        ..fixture("Off", PART, &[FaceId(77)])
    };
    let got = s.in_half(&[off_fixture], &[off]).unwrap();
    assert!(got.loads.is_empty() && got.fixtures.is_empty() && got.items.is_empty());
    // A load on an edge does not exist in 3D studies.
    let on_edge = Load {
        target: Target::PartEdges {
            part: PART,
            edges: vec![PartEdgeId(1)],
        },
        ..force("Line", PART, &[], [1.0; 3])
    };
    assert!(refusal(s.in_half(&[], &[on_edge])).contains("'Line'"));

    // A mesh that does not agree with the shares.
    let mut piece = half(false);
    piece.mesh.face_tris.remove(&Z1);
    let mesh = block(false);
    let loads = [force("Top", PART, &[Z1], [1.0; 3])];
    let r = loads_in_area(&s.input(&mesh, &[], &loads), None, &piece.get());
    assert!(matches!(r, Err(SolveError::Numerical(_))), "{r:?}");
}

/// Fixtures on faces and on edges: whole, partly in, outside, unknown.
#[test]
fn fixtures_reach_the_area_through_what_is_in_it() {
    let s = Setup::new(block_faces());
    let set = FixtureKind::Displacement {
        x: None,
        y: Some(0.1),
        z: None,
        system: Some(CsId(9)),
    };
    let bed = FixtureKind::Elastic {
        stiffness_per_area: 3.0,
    };
    let all = [
        fixture("Wall", PART, &[X0]),
        support("Bed", PART, &[Z0], bed),
        support("End", PART, &[X1], FixtureKind::Roller),
        // Edge 5 is that of x = 0, z = 0; edge 1 runs along X; edge 6 is at x = 40.
        edge_fixture("Line in", PART, &[5], FixtureKind::Fixed),
        edge_fixture("Line partly", PART, &[1], set.clone()),
        edge_fixture("Lines", PART, &[5, 6], FixtureKind::Fixed),
        edge_fixture("Line out", PART, &[6], FixtureKind::Fixed),
    ];
    let got = s.in_half(&all, &[]).unwrap();
    use ItemInArea::{Outside, PartInArea, Whole};
    let found: Vec<ItemInArea> = got.items.iter().map(|i| i.what).collect();
    let want = [
        Whole, PartInArea, Outside, Whole, PartInArea, PartInArea, Outside,
    ];
    assert_eq!(found, want);
    assert_eq!(got.notes.len(), 5);
    let names: Vec<&str> = got.fixtures.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["Wall", "Bed", "Line in", "Line partly", "Lines"]);
    // Nothing about them changed but the edges that are not there.
    assert_eq!(got.fixtures[1], all[1]);
    assert_eq!(got.fixtures[3], all[4]);
    let Target::PartEdges { edges, .. } = &got.fixtures[4].target else {
        panic!("{got:?}");
    };
    assert_eq!(edges, &[PartEdgeId(5)]);
    let lost = [edge_fixture("Gone", PART, &[5, 88], FixtureKind::Fixed)];
    assert!(refusal(s.in_half(&lost, &[])).contains("edge 88"));
}

/// Every kind of load and fixture that a cut may go through, all at once, on the full run's
/// own elements.
#[test]
fn the_same_elements_with_every_load() {
    for q in [false, true] {
        let setup = Setup::new(block_faces());
        let mesh = block(q);
        let fixtures = [
            support(
                "Bed",
                PART,
                &[Z0],
                FixtureKind::Elastic {
                    stiffness_per_area: 500.0,
                },
            ),
            support("Side", PART, &[Y0], FixtureKind::Roller),
            edge_fixture(
                "Line",
                PART,
                &[3],
                FixtureKind::Displacement {
                    x: None,
                    y: Some(0.002),
                    z: None,
                    system: Some(CsId(9)),
                },
            ),
            support("End", PART, &[X1], FixtureKind::Roller),
        ];
        let loads = [
            force("Top", PART, &[Z1, X0], [300.0, 50.0, -400.0]),
            per_face(force("Each", PART, &[Z1, X0], [100.0, 0.0, 200.0])),
            load(
                "P",
                &[Y1],
                LoadKind::Pressure {
                    value: equation("0.3 + 0.05*x", None),
                },
            ),
            load(
                "Drag",
                &[Z1],
                LoadKind::ForcePerArea {
                    value: 0.7.into(),
                    direction: AreaDirection::Normal,
                },
            ),
            torque(&[Z1], line([10.0, 5.0, 0.0], [0.0, 0.0, 1.0])),
            body("Weight", LoadKind::standard_gravity()),
            body(
                "Spin",
                LoadKind::Centrifugal {
                    rpm: 9000.0,
                    axis: SpinAxis::Global { axis: PartAxis::Y },
                    angular_acceleration: 5e5,
                },
            ),
            load(
                "Rope",
                &[X0],
                LoadKind::Remote {
                    point: Vec3::new(-30.0, 5.0, 40.0),
                    force: Vec3::new(-50.0, 20.0, 60.0),
                    moment: Vec3::new(100.0, 200.0, -300.0),
                    mass: Some(1e-4),
                    connection: RemoteConnection::Flexible,
                },
            ),
        ];
        let input = setup.input(&mesh, &fixtures, &loads);
        let r = same_elements(&input, FreeParts::Stop, &half(q), "every load");
        assert_eq!(r.outcome.items.len(), fixtures.len() + loads.len());
        assert_eq!(r.fixtures.len(), 3);
        assert_eq!(r.solved.fields.support_reactions.len(), 3);
    }
}

/// A rigid remote load wholly inside, away from the cut.
#[test]
fn the_same_elements_with_a_rigid_remote_load() {
    let setup = Setup::new(block_faces());
    let mesh = block(true);
    let fixtures = [fixture("End", PART, &[X1])];
    let loads = [load(
        "Arm",
        &[X0],
        LoadKind::Remote {
            point: Vec3::new(-30.0, 5.0, 40.0),
            force: Vec3::new(-50.0, 20.0, 60.0),
            moment: Vec3::new(100.0, 200.0, -300.0),
            mass: None,
            connection: RemoteConnection::Rigid,
        },
    )];
    let input = setup.input(&mesh, &fixtures, &loads);
    same_elements(&input, FreeParts::Stop, &half(true), "rigid remote load");
}

/// The lower half of a tube of the full run's own elements, or only its outer half.
fn tube_piece(outer_only: bool) -> Piece {
    let a = if outer_only { 15.0 } else { 10.0 };
    let cells = [if outer_only { 1 } else { 2 }, 16, 2];
    let mut mesh = tube_mesh(a, 20.0, 10.0, 360.0, cells, true);
    let mut cut = vec![CutFace {
        id: FaceId(106),
        side: BoxSide::ZHigh,
    }];
    let top = mesh.face_tris.remove(&Z1).unwrap();
    mesh.face_tris.insert(FaceId(106), top);
    if outer_only {
        let bore = mesh.face_tris.remove(&X0).unwrap();
        mesh.face_tris.insert(FaceId(101), bore);
        cut.push(CutFace {
            id: FaceId(101),
            side: BoxSide::XLow,
        });
    }
    let share = |place, area, whole_area| FaceShare {
        place,
        area,
        whole_area,
    };
    let (some, none) = (FaceInArea::Partly, FaceInArea::Outside);
    let bore = if outer_only {
        share(none, 0.0, 400.0)
    } else {
        share(some, 200.0, 400.0)
    };
    let faces = BTreeMap::from([
        (X0, bore),
        (X1, share(some, 400.0, 800.0)),
        (Z1, share(none, 0.0, 300.0)),
        (Z0, share(FaceInArea::Whole, 300.0, 300.0)),
    ]);
    Piece {
        mesh,
        cut,
        faces,
        low: [-20.0, -20.0, 0.0],
        high: [20.0, 20.0, 10.0],
    }
}

/// Hinge and cylindrical fixtures get their axis from the whole part. The first face of the
/// fixture says which way the axis points, also when it is outside the area: with the list cut
/// down to the faces inside, the given turn would go the other way here.
#[test]
fn round_fixtures_keep_the_axis_of_the_whole_part() {
    let mut faces = tube_faces(10.0, 20.0);
    // The same line, the other way.
    faces[0].axis = Some(line([0.0, 0.0, 5.0], [0.0, 0.0, -1.0]));
    let setup = Setup::new(faces);
    let mesh = tube_mesh(10.0, 20.0, 20.0, 360.0, [2, 16, 4], true);
    let given = |value| Movement::Given { value };
    let turned = [support(
        "Both",
        PART,
        &[X0, X1],
        FixtureKind::Cylindrical {
            radial: given(0.001),
            tangential: given(0.05),
            axial: given(0.002),
        },
    )];
    let pull = [force("End", PART, &[Z1], [500.0, 0.0, 900.0])];
    let input = setup.input(&mesh, &turned, &pull);
    let r = same_elements(
        &input,
        FreeParts::Stop,
        &tube_piece(true),
        "cylindrical fixture",
    );
    assert_eq!(r.fixtures, turned);
    assert!(r.outcome.fixture_difference.unwrap().value < 1e-12);

    let hinge = [
        support("Hinge", PART, &[X0], FixtureKind::Hinge),
        fixture("End", PART, &[Z1]),
    ];
    let twist = [torque(&[X1], line([0.0; 3], [0.0, 0.0, 2.0]))];
    let input = setup.input(&mesh, &hinge, &twist);
    same_elements(
        &input,
        FreeParts::Stop,
        &tube_piece(false),
        "hinge and torque",
    );
}

/// A full run held by inertia relief: its inertia forces act on the fine model too. Loads that
/// push and turn, so that the part speeds up in every way.
#[test]
fn inertia_relief_is_included() {
    for q in [false, true] {
        let setup = Setup::new(block_faces());
        let mesh = block(q);
        let loads = [
            force("End", PART, &[X1], [500.0, -200.0, 300.0]),
            force("Top", PART, &[Z1], [0.0, 400.0, -700.0]),
        ];
        let input = setup.input(&mesh, &[], &loads);
        let r = same_elements(&input, FreeParts::InertiaRelief, &half(q), "inertia relief");
        assert!(r.outcome.notes.iter().any(|n| n.contains("inertia")));
        assert_eq!(r.loads.len(), 3);
        // Only the study's own loads are told as items.
        assert_eq!(r.outcome.items.len(), 2);
    }
}

#[test]
fn soft_springs_and_bad_inertia_relief_are_refused() {
    let setup = Setup::new(block_faces());
    let mesh = block(false);
    let loads = [force("Top", PART, &[Z1], [0.0, 0.0, 1.0])];
    let input = setup.input(&mesh, &[], &loads);
    let go = |used: FreePartsUsed| refusal(loads_in_area(&input, Some(&used), &half(false).get()));
    let soft = go(FreePartsUsed::SoftSprings {
        spring_share: 0.0,
        rigid_motion: 0.0,
        elastic_motion: 1.0,
    });
    assert!(soft.contains("soft springs"), "{soft}");
    for support_share in [0.5, f64::NAN] {
        let bad = go(FreePartsUsed::InertiaRelief {
            support_share,
            acceleration: [1.0; 3],
            angular_acceleration: [0.0; 3],
        });
        assert!(bad.contains("inertia relief"), "{bad}");
    }
}

/// A study of a project: the same as the solver alone, a spin axis picked on an edge that is
/// outside the area, and results that are out of date.
#[test]
fn a_study_of_a_project() {
    let mut s = Session::new(Project::new("t"));
    let mut faces = block_faces();
    for (i, f) in faces.iter_mut().enumerate() {
        f.area = 1.0 + i as f64;
    }
    let edge = PartEdge {
        id: PartEdgeId(40),
        kind: EdgeKind::Arc,
        length: 6.0,
        start: Vec3::new(40.0, 5.0, 1.0),
        end: Vec3::new(40.0, 5.0, 1.0),
        midpoint: Vec3::new(40.0, 5.0, -1.0),
        fingerprint: "e40".into(),
        circle: Some(EdgeCircle {
            centre: Vec3::new(40.0, 5.0, 0.0),
            normal: Vec3::new(0.0, 0.0, 1.0),
            radius: 1.0,
        }),
    };
    let mut made = |c: Command| s.apply(c).unwrap().created.first().copied();
    let part = PartId(
        made(Command::AddPart {
            name: "Block".into(),
            step: StepFile::new("block.step", b"STEP".to_vec()),
            faces,
            edges: vec![edge],
        })
        .unwrap(),
    );
    let study = StudyId(
        made(Command::NewStudy {
            name: "Spin".into(),
            dimension: Dimension::Solid3d,
            part: Some(part),
            section: None,
        })
        .unwrap(),
    );
    let material = MaterialId(made(Command::AddMaterial { material: steel() }).unwrap());
    made(Command::SetStudyMaterial {
        study,
        material: Some(material),
    });
    made(Command::AddFixture {
        study,
        name: "Wall".into(),
        target: Target::Faces {
            part,
            faces: vec![X0],
        },
        kind: FixtureKind::Fixed,
    });
    made(Command::AddLoad {
        study,
        name: "Spin".into(),
        target: Target::Body,
        kind: LoadKind::Centrifugal {
            rpm: 3000.0,
            axis: SpinAxis::Edge {
                part,
                edge: PartEdgeId(40),
            },
            angular_acceleration: 0.0,
        },
    });
    let control = RunControl::new();
    let full = run_study(s.project(), study, |_, _, _| Ok(block(true)), &control).unwrap();
    let piece = half(true);
    let r = run_fine_model(s.project(), study, &full, &piece.get(), &control).unwrap();
    let omega = 3000.0 * std::f64::consts::TAU / 60.0;
    let want = [7.85e-9 * 4000.0 * omega * omega * -30.0, 0.0, 0.0];
    close(r.solved.fields.applied_total, want, 1e-9 * size(want));
    for (p, u) in piece.mesh.nodes.iter().zip(&r.solved.fields.displacement) {
        close(full.displacement[nearest(&full.mesh, *p)], *u, 1e-12);
    }

    // A draft run may not drive a fine model.
    let draft = run_study(s.project(), study, |_, _, _| Ok(block(false)), &control).unwrap();
    let out = run_fine_model(s.project(), study, &draft, &piece.get(), &control);
    let Err(RunError::Solve(e)) = out else {
        panic!("{out:?}");
    };
    assert!(refusal::<()>(Err(e)).contains("draft quality"));

    s.apply(Command::AddLoad {
        study,
        name: "Weight".into(),
        target: Target::Body,
        kind: LoadKind::standard_gravity(),
    })
    .unwrap();
    let old = run_fine_model(s.project(), study, &full, &piece.get(), &control);
    let Err(RunError::Solve(e)) = old else {
        panic!("{old:?}");
    };
    assert!(refusal::<()>(Err(e)).contains("out of date"));
}
