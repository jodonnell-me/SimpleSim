//! Adaptive meshing on the meshes the app makes (Gmsh), against known answers (issue
//! #328, docs/BENCHMARKS.md section 13).
//!
//! Exact solutions: Lamé's thick cylinder with ε_z = 0 and the thick sphere, both under
//! inner pressure (Timoshenko & Goodier, *Theory of Elasticity*, 3rd ed. — sections to be
//! checked; the same formulas as the `lame` and `sphere` cases), here with a small bore in
//! a thick wall so that the stress has a sharp peak; and Kirsch's hole (the `kirsch-2d`
//! case).
#![allow(clippy::unwrap_used)]

use std::sync::Mutex;

use simplesim_bench::case::{Case, EdgePick, FacePick, FixtureSpec, Geometry, LoadSpec};
use simplesim_bench::{cases, run::prepare};
use simplesim_core::adaptive::{
    AdaptiveOutcome, AdaptiveStop, SharpCorner, SharpEvidence, SharpKind, SizeField, StudyMesher,
};
use simplesim_core::run::{FeMesh, Point, RunControl, RunResults};
use simplesim_core::{
    AdaptiveSettings, Command, DisplayUnits, EdgeEnd, EdgeId, ElementOrder, FaceId, FaceKind,
    FixtureKind, LoadKind, Magnitude, MeshSettings, MeshSize, Part, Section, Session, SplitAt,
    SplitLineKind, SplitPointPlace, Target, Vec3,
};
use simplesim_mesh::{GmshMesher, Solid};
use simplesim_solver::{RunError, SolveInput, SolvedFields, energy_error_against};

/// Gmsh sessions do not run side by side.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn alone() -> std::sync::MutexGuard<'static, ()> {
    ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner())
}

const P: f64 = 100.0;
const NU: f64 = 0.3;
/// Bore and outside radius (mm).
const BORE: f64 = 2.0;
const WALL_2D: f64 = 40.0;
const WALL_3D: f64 = 20.0;

/// Lamé, ε_z = 0.
fn cylinder(p: Point) -> [f64; 6] {
    let (a, b) = (BORE, WALL_2D);
    let r = p[0].hypot(p[1]);
    let (c, s) = (p[0] / r, p[1] / r);
    let k = P * a * a / (b * b - a * a);
    let (sr, st) = (k * (1.0 - (b / r).powi(2)), k * (1.0 + (b / r).powi(2)));
    [
        sr * c * c + st * s * s,
        sr * s * s + st * c * c,
        NU * (sr + st),
        (sr - st) * c * s,
        0.0,
        0.0,
    ]
}

/// The same wall as an axisymmetric section: radius along X, hoop along Y.
fn ring(p: Point) -> [f64; 6] {
    let s = cylinder([p[0], 0.0, 0.0]);
    [s[0], s[1], s[2], 0.0, 0.0, 0.0]
}

/// σ_r = k (1 − b³/r³), σ_t = k (1 + b³/(2r³)), k = p a³/(b³ − a³).
fn sphere(p: Point) -> [f64; 6] {
    let (a, b) = (BORE, WALL_3D);
    let r = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
    let n = p.map(|v| v / r);
    let k = P * a.powi(3) / (b.powi(3) - a.powi(3));
    let q = (b / r).powi(3);
    let (sr, st) = (k * (1.0 - q), k * (1.0 + 0.5 * q));
    let at = |i: usize, j: usize| (sr - st) * n[i] * n[j] + if i == j { st } else { 0.0 };
    [at(0, 0), at(1, 1), at(2, 2), at(0, 1), at(1, 2), at(2, 0)]
}

/// `lame-plane-strain` with the small bore.
fn small_bore_2d() -> Case {
    let mut c = cases::lame_plane_strain();
    let l = 10.0;
    c.geometry = Geometry::Built(
        Solid::cylinder([0.0; 3], [0.0, 0.0, l], WALL_2D)
            .cut(Solid::cylinder([0.0, 0.0, -1.0], [0.0, 0.0, l + 2.0], BORE))
            .intersect(Solid::cuboid([0.0; 3], [WALL_2D, WALL_2D, l])),
    );
    c.two_d.as_mut().unwrap().loads[0].edges = vec![EdgePick::MidpointRadius {
        centre: [0.0, 0.0, l],
        radius: BORE,
    }];
    c
}

/// `lame-axisym` with the small bore.
fn small_bore_axisym() -> Case {
    let mut c = cases::lame_axisym();
    let l = 10.0;
    c.geometry = Geometry::Built(
        Solid::cylinder([0.0; 3], [0.0, 0.0, l], WALL_2D).cut(Solid::cylinder(
            [0.0, 0.0, -1.0],
            [0.0, 0.0, l + 2.0],
            BORE,
        )),
    );
    c.two_d.as_mut().unwrap().loads[0].edges = vec![EdgePick::OnPlane {
        normal: [1.0, 0.0, 0.0],
        offset: BORE,
    }];
    c
}

/// `sphere` with the small bore.
fn small_bore_3d() -> Case {
    let mut c = cases::sphere();
    c.geometry = Geometry::Built(
        Solid::sphere([0.0; 3], WALL_3D)
            .cut(Solid::sphere([0.0; 3], BORE))
            .intersect(Solid::cuboid([0.0; 3], [WALL_3D; 3])),
    );
    c.loads[0].faces = vec![FacePick {
        kind: Some(FaceKind::Sphere),
        radius: Some(BORE),
        ..FacePick::default()
    }];
    c
}

fn settings(element: ElementOrder, size: Option<f64>, target: f64, passes: u32) -> MeshSettings {
    MeshSettings {
        element,
        size: size.map_or(MeshSize::Auto, |size| MeshSize::Value { size }),
        adaptive: (target > 0.0).then_some(AdaptiveSettings {
            target_percent: target,
            max_passes: passes,
            max_nodes: 300_000,
        }),
        ..MeshSettings::default()
    }
}

fn run_with(
    case: &Case,
    mesh: MeshSettings,
    mesher: &dyn StudyMesher,
    control: &RunControl,
) -> Result<RunResults, RunError> {
    let mut prep = prepare(case).unwrap();
    prep.set_mesh_settings(mesh).unwrap();
    let project = prep.project();
    simplesim_solver::adaptive::run(project, project.studies[0].id, mesher, control)
}

fn run(case: &Case, mesh: MeshSettings) -> RunResults {
    run_with(case, mesh, &GmshMesher, &RunControl::new()).unwrap()
}

fn outcome(r: &RunResults) -> &AdaptiveOutcome {
    r.adaptive.as_ref().unwrap()
}

/// The true error in the energy norm (% of the exact energy) and the effectivity.
fn true_error(case: &Case, r: &RunResults, exact: fn(Point) -> [f64; 6]) -> (f64, f64) {
    let prep = prepare(case).unwrap();
    let project = prep.project();
    let study = &project.studies[0];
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
    let truth = energy_error_against(&input, &fields, &exact).unwrap();
    let est = r.error_estimate.as_ref().unwrap();
    let estimate: f64 = est.element_error_energy.iter().sum();
    let energy: f64 = est.element_energy.iter().sum();
    (
        100.0 * (truth / (energy + truth)).sqrt(),
        (estimate / truth).sqrt(),
    )
}

/// Runs `case` with 1, 2, ... passes (every run starts from the same mesh, so these are
/// the passes of the longest run) and checks that the true error falls in each and that
/// the estimate stays close to it. Returns the last result and its true error.
fn converge(
    case: &Case,
    element: ElementOrder,
    target: f64,
    exact: fn(Point) -> [f64; 6],
    first_band: (f64, f64),
) -> (RunResults, f64) {
    let mut last = f64::INFINITY;
    for passes in 1..=5 {
        let r = run(case, settings(element, Some(8.0), target, passes));
        let (truth, theta) = true_error(case, &r, exact);
        let a = outcome(&r);
        let row = a.last().unwrap();
        println!(
            "{} {element:?} pass {}: {} nodes, estimate {:.3} %, true {truth:.3} %, \
             effectivity {theta:.3}, highest {:.2} MPa, error there {:.2} %",
            case.name,
            row.pass,
            row.nodes,
            row.error_percent,
            row.max_von_mises,
            row.peak_error_percent
        );
        assert_eq!(row.nodes, r.mesh.nodes.len());
        assert_eq!(row.equations, r.mesh.equation_count());
        assert!(a.sharp_corners.is_empty(), "{:?}", a.sharp_corners);
        assert!(a.left_out.is_empty());
        assert!(
            truth < last,
            "the true error did not fall: {last} to {truth}"
        );
        last = truth;
        // The band of docs/BENCHMARKS.md, section 10; the first mesh is very coarse.
        let (low, high) = if passes == 1 { first_band } else { (0.8, 1.25) };
        assert!((low..=high).contains(&theta), "effectivity {theta}");
        if a.reached_target() {
            assert!(row.error_percent <= target);
            assert!(passes >= 3, "the case is too easy to show anything");
            return (r, truth);
        }
        assert_eq!(a.stop, AdaptiveStop::PassLimit);
    }
    panic!("the target was not reached in 5 passes");
}

/// An even mesh of `size` has more nodes and yet a larger true error.
fn beats_even(
    case: &Case,
    element: ElementOrder,
    size: f64,
    exact: fn(Point) -> [f64; 6],
    adaptive: &(RunResults, f64),
) {
    let r = run(case, settings(element, Some(size), 0.0, 1));
    let (truth, _) = true_error(case, &r, exact);
    println!(
        "{} {element:?} even {size} mm: {} nodes, true {truth:.3} % (adaptive {} nodes, {:.3} %)",
        case.name,
        r.mesh.nodes.len(),
        adaptive.0.mesh.nodes.len(),
        adaptive.1
    );
    assert!(r.mesh.nodes.len() > adaptive.0.mesh.nodes.len());
    assert!(truth > adaptive.1);
}

const BAND: (f64, f64) = (0.8, 1.25);

#[test]
fn small_bore_in_plane_strain_converges_with_fewer_nodes_than_an_even_mesh() {
    let _g = alone();
    let case = small_bore_2d();
    let high = converge(&case, ElementOrder::Quadratic, 0.2, cylinder, BAND);
    beats_even(&case, ElementOrder::Quadratic, 0.5, cylinder, &high);
    let draft = converge(&case, ElementOrder::Linear, 5.0, cylinder, BAND);
    beats_even(&case, ElementOrder::Linear, 0.5, cylinder, &draft);
}

#[test]
fn small_bore_axisymmetric_converges() {
    let _g = alone();
    let case = small_bore_axisym();
    converge(&case, ElementOrder::Quadratic, 0.2, ring, BAND);
}

#[test]
fn small_bore_in_a_ball_converges_with_fewer_nodes_than_an_even_mesh() {
    let _g = alone();
    let case = small_bore_3d();
    let high = converge(&case, ElementOrder::Quadratic, 1.0, sphere, BAND);
    beats_even(&case, ElementOrder::Quadratic, 1.0, sphere, &high);
    // The first draft mesh has one or two elements round the bore: the estimate is then
    // too low (0.70 measured, docs/BENCHMARKS.md, section 13).
    let draft = converge(&case, ElementOrder::Linear, 10.0, sphere, (0.65, 1.25));
    let even = run(&case, settings(ElementOrder::Linear, Some(0.8), 0.0, 1));
    let (truth, _) = true_error(&case, &even, sphere);
    println!(
        "even 0.8 mm draft: {} nodes, true {truth:.3} %",
        even.mesh.nodes.len()
    );
    assert!(even.mesh.nodes.len() > draft.0.mesh.nodes.len() && truth > draft.1);
}

/// Kirsch, plane stress: the peak stress itself, 3 σ = 300 MPa (the `kirsch-2d` case).
#[test]
fn kirsch_peak_stress_converges() {
    let _g = alone();
    let case = cases::all()
        .into_iter()
        .find(|c| c.name == "kirsch-2d")
        .unwrap();
    let mut last = f64::INFINITY;
    for passes in 1..=3 {
        let r = run(
            &case,
            settings(ElementOrder::Quadratic, Some(8.0), 0.1, passes),
        );
        let row = outcome(&r).last().unwrap();
        let n = r
            .mesh
            .nodes
            .iter()
            .position(|p| p[0].abs() < 1e-6 && (p[1] - 2.0).abs() < 1e-6);
        let error = (r.stress[n.unwrap()][0] - 300.0).abs() / 3.0;
        println!(
            "kirsch pass {passes}: {} nodes, estimate {:.3} %, SX off by {error:.2} %, error \
             at the highest stress {:.1} %",
            row.nodes, row.error_percent, row.peak_error_percent
        );
        assert!(error < last, "{last} to {error}");
        last = error;
        assert!(
            outcome(&r).sharp_corners.is_empty(),
            "a hole is not a sharp corner"
        );
    }
    // The gate of the `kirsch-2d` case (docs/BENCHMARKS.md).
    assert!(last < 2.0, "{last} %");
}

/// An L-shaped part, legs 60 mm, 20 mm wide, 10 mm thick, pulled along X at the end of the
/// lower leg. Held by rollers (cuts through a larger symmetric part: no sharp place of
/// their own), or with `fixed` at the top of the upright leg. The inside corner at (20, 20)
/// is sharp, or rounded with radius `fillet`.
fn l_part(fillet: Option<f64>, two_d: bool, fixed: bool) -> Case {
    let mut c = cases::all()
        .into_iter()
        .find(|c| c.name == "kirsch-2d")
        .unwrap();
    let t = 10.0;
    let mut solid = Solid::prism(
        vec![
            [0.0, 0.0],
            [60.0, 0.0],
            [60.0, 20.0],
            [20.0, 20.0],
            [20.0, 60.0],
            [0.0, 60.0],
        ],
        0.0,
        t,
    );
    if let Some(r) = fillet {
        solid = solid.fuse(Solid::cuboid([19.0, 19.0, 0.0], [1.0 + r, 1.0 + r, t]).cut(
            Solid::cylinder([20.0 + r, 20.0 + r, -1.0], [0.0, 0.0, t + 2.0], r),
        ));
    }
    c.name = format!("l-part {fillet:?}");
    c.geometry = Geometry::Built(solid);
    let on = |normal: [f64; 3], offset: f64| vec![EdgePick::OnPlane { normal, offset }];
    let face = |normal: [f64; 3], offset: f64| vec![FacePick::plane(normal, offset)];
    if two_d {
        let td = c.two_d.as_mut().unwrap();
        td.fixtures[0].edges = on([1.0, 0.0, 0.0], 0.0);
        td.fixtures[1].edges = on([0.0, 1.0, 0.0], 60.0);
        if fixed {
            td.fixtures.remove(0);
            td.fixtures[0].kind = FixtureKind::Fixed;
        }
        td.loads[0].edges = on([1.0, 0.0, 0.0], 60.0);
    } else {
        c.two_d = None;
        let hold = |name: &str, faces: Vec<FacePick>, kind: FixtureKind| FixtureSpec {
            name: name.into(),
            faces,
            kind,
        };
        c.fixtures = if fixed {
            vec![hold("Top", face([0.0, 1.0, 0.0], 60.0), FixtureKind::Fixed)]
        } else {
            vec![
                hold("X", face([-1.0, 0.0, 0.0], 0.0), FixtureKind::Roller),
                hold("Y", face([0.0, 1.0, 0.0], 60.0), FixtureKind::Roller),
                hold("Z", face([0.0, 0.0, -1.0], 0.0), FixtureKind::Roller),
            ]
        };
        c.loads = vec![LoadSpec {
            name: "Pull".into(),
            faces: face([1.0, 0.0, 0.0], 60.0),
            kind: LoadKind::Pressure {
                value: Magnitude::Value(-100.0),
            },
        }];
    }
    c
}

fn is_near(p: Point, x: f64, y: f64, reach: f64) -> bool {
    (p[0] - x).hypot(p[1] - y) <= reach
}

/// The one finding at the sharp corner, shown by the passes; the rest of the outcome.
fn check_sharp(r: &RunResults) {
    let a = outcome(r);
    let [c] = a.sharp_corners.as_slice() else {
        panic!("one sharp corner expected: {:?}", a.sharp_corners);
    };
    assert_eq!(c.kind, SharpKind::InsideCorner);
    // Exact: h^-0.4555 for 270° (Williams 1952, to be checked); a coarse mesh gives less.
    let SharpEvidence::Passes { rate } = c.evidence else {
        panic!("{:?}", c.evidence);
    };
    assert!((0.1..=0.6).contains(&rate), "{rate}");
    assert!(is_near(c.position, 20.0, 20.0, 1e-6), "{:?}", c.position);
    // A small area, reported; the true maximum is still there.
    let last = a.last().unwrap();
    assert!(last.left_out_percent > 0.0 && last.left_out_percent < 1.0);
    assert!(!a.left_out.is_empty());
    assert!(last.error_percent <= last.error_percent_all);
    let highest = r.von_mises.iter().copied().fold(0.0, f64::max);
    assert_eq!(last.max_von_mises, highest);
    assert!(last.max_von_mises_elsewhere < highest);
    assert!(a.maximum_is_unreliable());
    let text = a.messages(DisplayUnits::MmNMpa).join("\n");
    assert!(text.contains("sharp inside corner (X 20, Y 20"), "{text}");
    assert!(text.contains("Left out of the target error"), "{text}");
    println!(
        "sharp: rate {rate:.3}, left out {:.3} % of the volume, error {:.2} % (with all {:.2} %), \
         highest {highest:.1} MPa, elsewhere {:.1} MPa",
        last.left_out_percent,
        last.error_percent,
        last.error_percent_all,
        last.max_von_mises_elsewhere
    );
}

#[test]
fn a_sharp_inside_corner_is_found_and_a_rounded_one_is_not() {
    let _g = alone();
    for (two_d, element, target) in [
        (true, ElementOrder::Quadratic, 1.0),
        (true, ElementOrder::Linear, 1.5),
        (false, ElementOrder::Quadratic, 1.5),
        (false, ElementOrder::Linear, 3.0),
    ] {
        println!("2D {two_d}, {element:?}");
        check_sharp(&run(
            &l_part(None, two_d, false),
            settings(element, None, target, 5),
        ));
        // The same corner rounded, from small to large, with a target that needs passes.
        for (radius, size) in [(0.5, 8.0), (3.0, 8.0)] {
            if !two_d && radius < 1.0 {
                continue; // nightly: see the ignored test
            }
            rounded_is_quiet(radius, two_d, element, size, target / 3.0, 3);
        }
    }
}

fn rounded_is_quiet(
    radius: f64,
    two_d: bool,
    element: ElementOrder,
    size: f64,
    target: f64,
    passes: u32,
) {
    let mut mesh = settings(element, Some(size), target, passes);
    if let Some(a) = &mut mesh.adaptive {
        a.max_nodes = 40_000;
    }
    let r = run(&l_part(Some(radius), two_d, false), mesh);
    let a = outcome(&r);
    println!(
        "  radius {radius}: {} passes, {} nodes, highest {:?}",
        a.passes.len(),
        r.mesh.nodes.len(),
        a.passes
            .iter()
            .map(|p| p.max_von_mises.round())
            .collect::<Vec<_>>()
    );
    assert!(a.passes.len() >= 2, "{}", a.stop_text(DisplayUnits::MmNMpa));
    assert!(a.sharp_corners.is_empty(), "{:?}", a.sharp_corners);
    assert!(!a.maximum_is_unreliable());
}

/// Nightly: small roundings in 3D.
#[test]
#[ignore = "nightly: larger 3D meshes"]
fn small_roundings_in_3d_are_not_sharp_corners() {
    let _g = alone();
    for element in [ElementOrder::Quadratic, ElementOrder::Linear] {
        for radius in [0.5, 1.0] {
            rounded_is_quiet(radius, false, element, 8.0, 0.5, 3);
        }
    }
}

/// The owner's 5 % is often met by the first mesh. Nothing was made finer then, so the
/// passes cannot show the corner, but its shape does.
#[test]
fn a_sharp_corner_is_named_when_the_first_mesh_meets_the_target() {
    let _g = alone();
    for two_d in [true, false] {
        let r = run(
            &l_part(None, two_d, false),
            settings(ElementOrder::Quadratic, None, 5.0, 5),
        );
        let a = outcome(&r);
        assert_eq!((a.passes.len(), &a.stop), (1, &AdaptiveStop::TargetReached));
        let [c] = a.sharp_corners.as_slice() else {
            panic!("{:?}", a.sharp_corners);
        };
        assert_eq!(
            (c.kind, c.evidence),
            (SharpKind::InsideCorner, SharpEvidence::Shape)
        );
        assert!(is_near(c.position, 20.0, 20.0, 1e-6), "{:?}", c.position);
        // Nothing is left out, and the maximum is marked as unreliable.
        assert!(a.left_out.is_empty() && a.maximum_is_unreliable());
        assert!(a.last().unwrap().peak_error_percent > 5.0);
    }
}

/// Fixed end faces have a border where the stress has no limit; rollers do not.
#[test]
fn the_border_of_a_fixed_face_is_found() {
    let _g = alone();
    let r = run(
        &l_part(Some(3.0), true, true),
        settings(ElementOrder::Quadratic, None, 1.0, 5),
    );
    let found = &outcome(&r).sharp_corners;
    assert_eq!(found.len(), 2, "{found:?}");
    for c in found {
        assert_eq!(c.kind, SharpKind::FixtureBorder);
        assert!(is_near(c.position, 0.0, 60.0, 1e-6) || is_near(c.position, 20.0, 60.0, 1e-6));
    }
}

/// Off = exactly the normal run, bit for bit, in 2D and 3D; and the plain run functions
/// refuse a study that asks for adaptive meshing instead of ignoring it.
#[test]
fn off_changes_nothing() {
    let _g = alone();
    let control = RunControl::new();
    for case in [small_bore_2d(), l_part(None, false, true)] {
        let mut prep = prepare(&case).unwrap();
        for (target, refused) in [(0.0, false), (5.0, true)] {
            prep.set_mesh_settings(settings(ElementOrder::Quadratic, Some(8.0), target, 1))
                .unwrap();
            let project = prep.project();
            let id = project.studies[0].id;
            let plain = if project.studies[0].dimension.is_2d() {
                simplesim_solver::run_study_2d(
                    project,
                    id,
                    |p, s, m, c| {
                        simplesim_mesh::mesh_section(p, s, m, c).map_err(|e| e.to_string())
                    },
                    &control,
                )
            } else {
                simplesim_solver::run_study(
                    project,
                    id,
                    |p, m, c| simplesim_mesh::mesh_part(p, m, c).map_err(|e| e.to_string()),
                    &control,
                )
            };
            if refused {
                assert!(matches!(plain, Err(RunError::WrongMesher(_))));
                continue;
            }
            let plain = plain.unwrap();
            let one = simplesim_solver::adaptive::run(project, id, &GmshMesher, &control).unwrap();
            assert!(one.adaptive.is_none());
            assert_eq!(plain.mesh, one.mesh);
            assert_eq!(plain.displacement, one.displacement);
            assert_eq!(plain.stress, one.stress);
            assert_eq!(plain.von_mises, one.von_mises);
            assert_eq!(plain.error_estimate, one.error_estimate);
        }
    }
}

/// The first pass is the normal run on the study's own mesh, and the same input gives the
/// same answer every time.
#[test]
fn starts_from_the_studys_own_mesh_and_repeats_exactly() {
    let _g = alone();
    let case = small_bore_2d();
    let q = ElementOrder::Quadratic;
    let plain = run(&case, settings(q, Some(8.0), 0.0, 1));
    let first = run(&case, settings(q, Some(8.0), 0.2, 1));
    // Only the angles of the CAD shape, which adaptive meshing reads, are extra.
    let mut mesh = FeMesh::clone(&first.mesh);
    assert!(!mesh.cad_angles.corners.is_empty() && plain.mesh.cad_angles.corners.is_empty());
    mesh.cad_angles = Default::default();
    assert_eq!(*plain.mesh, mesh);
    assert_eq!(plain.stress, first.stress);
    let one = run(&case, settings(q, Some(8.0), 0.2, 3));
    let two = run(&case, settings(q, Some(8.0), 0.2, 3));
    assert_eq!(one.mesh, two.mesh);
    assert_eq!(one.stress, two.stress);
}

#[test]
fn the_node_limit_is_never_passed() {
    let _g = alone();
    // The first mesh is over the limit: nothing is solved and the message says what to do.
    let mut mesh = settings(ElementOrder::Quadratic, Some(1.0), 1.0, 5);
    mesh.adaptive.as_mut().unwrap().max_nodes = 1_000;
    let e = run_with(&small_bore_2d(), mesh, &GmshMesher, &RunControl::new()).unwrap_err();
    let RunError::Adaptive(text) = &e else {
        panic!("{e}");
    };
    assert!(text.contains("more than the limit of 1000"), "{text}");
    assert!(text.contains("Nothing was solved"), "{text}");
    // A later mesh: made to fit, solved, and the run says why it stopped.
    for (case, limit) in [(small_bore_2d(), 1_500), (small_bore_3d(), 3_000)] {
        let mut mesh = settings(ElementOrder::Linear, Some(8.0), 0.5, 10);
        mesh.adaptive.as_mut().unwrap().max_nodes = limit;
        let r = run(&case, mesh);
        let a = outcome(&r);
        println!(
            "{:?} {}",
            a.passes.iter().map(|p| p.nodes).collect::<Vec<_>>(),
            a.stop_text(DisplayUnits::MmNMpa)
        );
        assert_eq!(a.stop, AdaptiveStop::NodeLimit);
        assert!(a.passes.len() >= 2);
        assert!(a.passes.iter().all(|p| p.nodes as u64 <= limit));
        assert!(
            a.last().unwrap().nodes as u64 > limit / 2,
            "most of the limit is used"
        );
        assert!(
            a.stop_text(DisplayUnits::MmNMpa)
                .contains("above the target of 0.5 %")
        );
    }
}

#[test]
fn the_users_own_smallest_size_is_kept_and_named() {
    let _g = alone();
    let mut mesh = settings(ElementOrder::Quadratic, Some(8.0), 0.1, 5);
    mesh.min_size = Some(1.0);
    let r = run(&small_bore_2d(), mesh);
    let a = outcome(&r);
    println!(
        "{} {:?}",
        a.stop_text(DisplayUnits::MmNMpa),
        a.held_by_min_size
    );
    assert!(!a.reached_target());
    let text = a.messages(DisplayUnits::MmNMpa).join(" ");
    assert!(
        text.contains("mallest element size in the mesh settings (1 mm)"),
        "{text}"
    );
}

/// The mesher of the program with something done to every mesh after the first.
struct Later<F>(F);

impl<F: Fn(&RunControl) -> Result<(), String>> StudyMesher for Later<F> {
    fn mesh_part(
        &self,
        part: &Part,
        settings: &MeshSettings,
        sizes: Option<&SizeField>,
        control: &RunControl,
    ) -> Result<FeMesh, String> {
        if sizes.is_some() {
            (self.0)(control)?;
        }
        GmshMesher.mesh_part(part, settings, sizes, control)
    }

    fn mesh_section(
        &self,
        part: &Part,
        section: &Section,
        settings: &MeshSettings,
        sizes: Option<&SizeField>,
        control: &RunControl,
    ) -> Result<FeMesh, String> {
        if sizes.is_some() {
            (self.0)(control)?;
        }
        GmshMesher.mesh_section(part, section, settings, sizes, control)
    }
}

#[test]
fn a_later_pass_that_fails_leaves_the_pass_before() {
    let _g = alone();
    let mesh = settings(ElementOrder::Quadratic, Some(8.0), 0.2, 5);
    let first = run(
        &small_bore_2d(),
        settings(ElementOrder::Quadratic, Some(8.0), 0.0, 1),
    );
    let bad = Later(|_: &RunControl| Err("Meshing did not work.".to_string()));
    let r = run_with(&small_bore_2d(), mesh, &bad, &RunControl::new()).unwrap();
    let a = outcome(&r);
    assert!(
        matches!(&a.stop, AdaptiveStop::PassFailed { pass: 2, .. }),
        "{:?}",
        a.stop
    );
    assert_eq!(a.passes.len(), 1);
    assert_eq!(r.stress, first.stress);
    let text = a.stop_text(DisplayUnits::MmNMpa);
    assert!(text.contains("Pass 2 did not finish"), "{text}");
    assert!(text.contains("results of pass 1"), "{text}");
}

#[test]
fn cancel_works_in_a_later_pass_and_progress_names_the_pass() {
    let _g = alone();
    for case in [small_bore_2d(), small_bore_3d()] {
        let control = RunControl::new();
        let seen = Mutex::new(None);
        let cancel = Later(|c: &RunControl| {
            *seen.lock().unwrap() = c.progress().pass;
            c.cancel();
            Ok(())
        });
        let mesh = settings(ElementOrder::Linear, Some(8.0), 0.2, 4);
        let e = run_with(&case, mesh, &cancel, &control).unwrap_err();
        assert!(matches!(e, RunError::Cancelled), "{e}");
        assert_eq!(*seen.lock().unwrap(), Some((2, 4)));
    }
}

/// The finer meshes keep the user's local sizes: 0.5 mm round a point far from the bore.
#[test]
fn local_sizes_stay_as_fine_as_asked() {
    let _g = alone();
    let mut mesh = settings(ElementOrder::Linear, Some(8.0), 4.0, 5);
    let centre = [30.0, 5.0, 10.0];
    mesh.controls.push(simplesim_core::MeshControl {
        region: simplesim_core::MeshRegion::Sphere {
            centre: simplesim_core::Vec3 {
                x: centre[0],
                y: centre[1],
                z: centre[2],
            },
            radius: 3.0,
        },
        size: 0.5,
        growth: 1.3,
    });
    let r = run(&small_bore_2d(), mesh);
    assert!(outcome(&r).passes.len() >= 2);
    let area = 3f64.sqrt() / 4.0 * 0.25 * 1.3;
    let mut inside = 0;
    for t in &r.mesh.tris {
        let c: [f64; 2] =
            std::array::from_fn(|i| t.iter().map(|&n| r.mesh.nodes[n][i]).sum::<f64>() / 3.0);
        if is_near([c[0], c[1], 0.0], centre[0], centre[1], 2.5) {
            inside += 1;
        }
    }
    let least = std::f64::consts::PI * 2.5 * 2.5 / area;
    assert!(
        f64::from(inside) > least,
        "{inside} triangles, at least {least:.0} expected"
    );
}

/// The size field itself, on a disc whose plane is tilted: near one point 0.5 mm, 4 mm
/// elsewhere. Checks where the small elements are and how large they are, and gives the
/// size factors used in `adaptive/sizes.rs`.
#[test]
fn a_size_field_is_followed_on_a_tilted_plane_and_in_3d() {
    let _g = alone();
    let n = [1.0 / 3f64.sqrt(); 3];
    let disc = |r: f64, from: f64, height: f64| {
        Solid::cylinder(n.map(|v| v * from), n.map(|v| v * height), r)
    };
    let mut flat = small_bore_2d();
    flat.geometry = Geometry::Built(disc(30.0, 0.0, 5.0).cut(disc(5.0, -1.0, 7.0)));
    let td = flat.two_d.as_mut().unwrap();
    td.section.from =
        simplesim_bench::case::SectionFrom::FlatFace(FacePick::plane(n.map(|v| -v), 0.0));
    td.fixtures.truncate(1);
    td.fixtures[0].kind = FixtureKind::Fixed;
    let round = |radius: f64| {
        vec![EdgePick::MidpointRadius {
            centre: [0.0; 3],
            radius,
        }]
    };
    td.fixtures[0].edges = round(5.0);
    td.loads[0].edges = round(30.0);
    for case in [flat, small_bore_3d()] {
        let start = run(&case, settings(ElementOrder::Linear, Some(4.0), 0.0, 1));
        let two_d = start.mesh.is_2d();
        // A point on the outside: a node of the first mesh.
        let hot = *start
            .mesh
            .nodes
            .iter()
            .max_by(|a, b| (a[0] - a[1]).total_cmp(&(b[0] - b[1])))
            .unwrap();
        let away = |p: Point| {
            ((p[0] - hot[0]).powi(2) + (p[1] - hot[1]).powi(2) + (p[2] - hot[2]).powi(2)).sqrt()
        };
        let field = SizeField {
            node_size: start
                .mesh
                .nodes
                .iter()
                .map(|&p| (0.5 + 0.3 * (away(p) - 4.0).max(0.0)).min(4.0))
                .collect(),
            mesh: start.mesh.clone(),
            coarsest: 1.5,
        };
        let prep = prepare(&case).unwrap();
        let project = prep.project();
        let study = &project.studies[0];
        let part = &project.parts[0];
        let mesh_settings = settings(ElementOrder::Linear, Some(4.0), 0.0, 1);
        let control = RunControl::new();
        let mesh = if two_d {
            let section = project.section(study.section.unwrap()).unwrap();
            GmshMesher.mesh_section(part, section, &mesh_settings, Some(&field), &control)
        } else {
            GmshMesher.mesh_part(part, &mesh_settings, Some(&field), &control)
        }
        .unwrap();
        // The mean edge length near the point and far from it.
        let cells: Vec<Vec<usize>> = if two_d {
            mesh.tris.iter().map(|t| t.to_vec()).collect()
        } else {
            mesh.tets.iter().map(|t| t.to_vec()).collect()
        };
        let mean = |low: f64, high: f64| {
            let (mut sum, mut count) = (0.0, 0);
            for c in &cells {
                let p: Vec<Point> = c.iter().map(|&n| mesh.nodes[n]).collect();
                if !p.iter().all(|&q| (low..high).contains(&away(q))) {
                    continue;
                }
                for i in 0..p.len() {
                    for j in 0..i {
                        sum += (0..3)
                            .map(|k| (p[i][k] - p[j][k]).powi(2))
                            .sum::<f64>()
                            .sqrt();
                        count += 1;
                    }
                }
            }
            sum / f64::from(count)
        };
        let (near, far) = (mean(0.0, 3.5), mean(17.0, 60.0));
        println!("2D {two_d}: mean edge {near:.3} mm near (0.5 asked), {far:.3} mm far (4 asked)");
        assert!((0.4..=0.7).contains(&near), "{near}");
        assert!((2.4..=5.6).contains(&far), "{far}");
    }
}

/// Split lines and split points (issue #327) together with adaptive meshing: the L-part
/// held on the piece y > 40 mm of its long flat side only. The new meshes keep the pieces,
/// and the border of the fixture inside the flat side is a place where the stress has no
/// limit (a held face next to a free one, 180° of material).
#[test]
fn a_fixture_on_part_of_a_face_works_with_adaptive_meshing() {
    let _g = alone();
    for two_d in [true, false] {
        let case = l_part(Some(3.0), two_d, true);
        let prep = prepare(&case).unwrap();
        let mut s = Session::new(prep.project().clone());
        let study = s.project().studies[0].clone();
        let part = s.project().parts[0].clone();
        let (split, whole) = if two_d {
            let section = study.section.unwrap();
            let edges = &s.project().section(section).unwrap().edges;
            let on_side =
                |e: &&simplesim_core::SectionEdge| e.start.x.abs() < 1e-9 && e.end.x.abs() < 1e-9;
            let side = edges.iter().find(on_side).unwrap();
            let place = SplitPointPlace {
                edge: side.id,
                from: if side.start.y > 30.0 {
                    EdgeEnd::Start
                } else {
                    EdgeEnd::End
                },
                at: SplitAt::Distance { distance: 20.0 },
            };
            let side = side.id;
            let cmd = simplesim_mesh::split::add_point(s.project(), section, "S", place);
            (cmd, side.0)
        } else {
            let side = FacePick::plane([-1.0, 0.0, 0.0], 0.0);
            let side = part.faces.iter().find(|f| side.matches(f)).unwrap().id;
            let line = SplitLineKind::Line {
                face: side,
                from: Vec3::new(0.0, 40.0, 0.0),
                to: Vec3::new(0.0, 40.0, 10.0),
            };
            let cmd = simplesim_mesh::split::add_line(s.project(), part.id, "S", line);
            (cmd, side.0)
        };
        s.apply(split.unwrap()).unwrap();
        // Hold the upper piece only.
        let old = s
            .project()
            .fixture_cell(study.fixture_cell)
            .unwrap()
            .fixtures[0]
            .clone();
        let target = if two_d {
            let section = s.project().section(study.section.unwrap()).unwrap();
            let pieces = section.pieces_of(EdgeId(whole)).unwrap();
            let top = pieces
                .into_iter()
                .find(|id| {
                    let e = section.edges.iter().find(|e| e.id == *id).unwrap();
                    e.start.y.max(e.end.y) > 50.0
                })
                .unwrap();
            Target::Edges {
                section: section.id,
                edges: vec![top],
            }
        } else {
            let part = &s.project().parts[0];
            let pieces = part.pieces_of(FaceId(whole)).unwrap();
            let top = pieces
                .into_iter()
                .find(|id| {
                    part.faces
                        .iter()
                        .any(|f| f.id == *id && f.centroid.y > 40.0)
                })
                .unwrap();
            Target::Faces {
                part: part.id,
                faces: vec![top],
            }
        };
        s.apply(Command::UpdateFixture {
            id: old.id,
            name: old.name,
            target: target.clone(),
            kind: FixtureKind::Fixed,
        })
        .unwrap();
        let mut mesh = settings(ElementOrder::Quadratic, None, 1.0, 4);
        mesh.adaptive.as_mut().unwrap().max_nodes = 40_000;
        s.apply(Command::SetMeshSettings {
            study: study.id,
            settings: mesh,
        })
        .unwrap();
        let control = RunControl::new();
        let r =
            simplesim_solver::adaptive::run(s.project(), study.id, &GmshMesher, &control).unwrap();
        let a = outcome(&r);
        println!(
            "2D {two_d}: {:?} {}",
            a.passes.iter().map(|p| p.nodes).collect::<Vec<_>>(),
            a.stop_text(DisplayUnits::MmNMpa)
        );
        assert!(a.passes.len() >= 2);
        // The held piece has the right size in the last mesh, and only it is held.
        let held: Vec<usize> = match &target {
            Target::Edges { edges, .. } => r.mesh.edge_segs[&edges[0]]
                .iter()
                .flatten()
                .copied()
                .collect(),
            Target::Faces { faces, .. } => r.mesh.face_tris[&faces[0]]
                .iter()
                .flatten()
                .copied()
                .collect(),
            _ => unreachable!(),
        };
        let y = held.iter().map(|&n| r.mesh.nodes[n][1]);
        let (low, high) = y.fold((f64::INFINITY, 0.0_f64), |(l, h), y| (l.min(y), h.max(y)));
        assert!(
            (low - 40.0).abs() < 1e-6 && (high - 60.0).abs() < 1e-6,
            "{low} {high}"
        );
        assert!(
            a.sharp_corners
                .iter()
                .any(|c| c.kind == SharpKind::FixtureBorder && is_near(c.position, 0.0, 40.0, 1e-6)),
            "{:?}",
            a.sharp_corners
        );
        assert!(
            a.sharp_corners
                .iter()
                .all(|c| c.kind != SharpKind::InsideCorner)
        );
    }
}

/// A plate 60 x 60 x 10 mm with a round boss (radius 10, height 20 mm), fixed at the
/// bottom, 10 MPa pull on top of the boss. The junction at z = 10 is sharp, or has a
/// fillet: a ring-shaped (torus) face.
fn boss(fillet: Option<f64>) -> Case {
    let mut solid = Solid::cuboid([-30.0, -30.0, 0.0], [60.0, 60.0, 10.0]).fuse(Solid::cylinder(
        [0.0, 0.0, 10.0],
        [0.0, 0.0, 20.0],
        10.0,
    ));
    if let Some(r) = fillet {
        solid = solid.fillet([10.0, 0.0, 10.0], r);
    }
    let mut c = l_part(None, false, true);
    c.name = format!("boss {fillet:?}");
    c.geometry = Geometry::Built(solid);
    c.fixtures[0].faces = vec![FacePick::plane([0.0, 0.0, -1.0], 0.0)];
    c.loads[0].faces = vec![FacePick::plane([0.0, 0.0, 1.0], 30.0)];
    c.loads[0].kind = LoadKind::Pressure {
        value: Magnitude::Value(-10.0),
    };
    c
}

/// The findings at the junction of the boss (found in the review of issue #328): every element near the
/// ring at z = 10 mm that is called an inside corner.
fn boss_corners(fillet: Option<f64>, element: ElementOrder, size: f64) -> Vec<SharpCorner> {
    let mut mesh = settings(element, Some(size), 1.0, 3);
    if let Some(a) = &mut mesh.adaptive {
        a.max_nodes = 100_000;
    }
    let r = run(&boss(fillet), mesh);
    let a = outcome(&r);
    println!(
        "boss {fillet:?} {element:?} size {size}: {:?} nodes, highest {:.2?} MPa",
        a.passes.iter().map(|p| p.nodes).collect::<Vec<_>>(),
        a.passes.iter().map(|p| p.max_von_mises).collect::<Vec<_>>()
    );
    for c in &a.sharp_corners {
        println!("  {:?} {:?} {:.2?}", c.kind, c.evidence, c.position);
    }
    assert!(a.passes.len() >= 2);
    assert!(r.mesh.notes.is_empty(), "{:?}", r.mesh.notes);
    let mut found = a.sharp_corners.clone();
    found.retain(|c| c.kind == SharpKind::InsideCorner);
    found
}

/// A small ring-shaped fillet with one element across it looks like a corner in the mesh
/// (it was reported as one at size 5, rate 0.31), but the CAD faces meet smoothly.
#[test]
fn a_small_fillet_round_a_boss_is_not_a_sharp_corner_and_a_sharp_boss_is() {
    let _g = alone();
    let found = boss_corners(Some(1.0), ElementOrder::Quadratic, 5.0);
    assert!(found.is_empty(), "{found:?}");
    let found = boss_corners(None, ElementOrder::Quadratic, 8.0);
    assert!(!found.is_empty());
    for c in found {
        let p = c.position;
        assert!(
            (p[2] - 10.0).abs() < 1e-6 && (p[0].hypot(p[1]) - 10.0).abs() < 1e-6,
            "{p:?}"
        );
    }
}

/// Nightly: the same for more sizes.
#[test]
#[ignore = "nightly: larger 3D meshes"]
fn fillets_round_a_boss_are_not_sharp_corners() {
    let _g = alone();
    for element in [ElementOrder::Quadratic, ElementOrder::Linear] {
        for radius in [0.5, 1.0, 2.0] {
            for size in [8.0, 5.0] {
                let found = boss_corners(Some(radius), element, size);
                assert!(found.is_empty(), "{found:?}");
            }
        }
        assert!(!boss_corners(None, element, 5.0).is_empty());
    }
}

/// Faces are numbered within their part, so another part in the project (here round, with
/// the same face numbers) must not matter.
#[test]
fn another_part_in_the_project_changes_nothing() {
    let _g = alone();
    let mut prep = prepare(&l_part(None, false, true)).unwrap();
    let mut mesh = settings(ElementOrder::Quadratic, None, 1.0, 3);
    if let Some(a) = &mut mesh.adaptive {
        a.max_nodes = 40_000;
    }
    prep.set_mesh_settings(mesh).unwrap();
    let mut s = Session::new(prep.project().clone());
    let study = s.project().studies[0].id;
    let control = RunControl::new();
    let solve = |p: &simplesim_core::Project| {
        simplesim_solver::adaptive::run(p, study, &GmshMesher, &control).unwrap()
    };
    let alone = solve(s.project());
    let Geometry::Built(solid) = boss(Some(1.0)).geometry else {
        unreachable!()
    };
    let bytes = simplesim_mesh::build_step(&solid).unwrap();
    let other = simplesim_mesh::import_cad("other.step", &bytes).unwrap();
    s.apply(Command::AddPart {
        name: "Other".into(),
        step: simplesim_core::StepFile::new("other.step", bytes),
        faces: other.faces,
        edges: other.edges,
    })
    .unwrap();
    let both = solve(s.project());
    assert_eq!(alone.stress, both.stress);
    let (a, b) = (outcome(&alone), outcome(&both));
    assert!(!a.sharp_corners.is_empty());
    assert_eq!(a.sharp_corners, b.sharp_corners);
    assert_eq!((&a.stop, &a.left_out), (&b.stop, &b.left_out));
}
