//! Acceptance tests of the linear static solver (issue #16). Reference values cite their
//! sources; tolerances are those of the issue and are never loosened.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::*;
use simplesim_core::run::{FeMesh, RunControl};
use simplesim_core::*;
use simplesim_solver::{
    RunError, SolveError, SolveInput, SolvedFields, run_study, solve, solve_with_extra_constraints,
};

const PART: PartId = PartId(1);

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs()
}

/// Bar 100 x 10 x 10 mm, E = 200 000 MPa, nu = 0.3, F = 10 000 N on the end face.
fn bar(quadratic: bool, distort: f64, cells: [usize; 3]) -> (FeMesh, SolvedFields) {
    let mesh = box_mesh([100.0, 10.0, 10.0], cells, quadratic, distort);
    let mat = steel();
    let loads = [force("Pull", PART, &[X1], [10_000.0, 0.0, 0.0])];
    let input = SolveInput {
        material_orientation: None,
        mesh: &mesh,
        material: &mat,
        fixtures: &[],
        loads: &loads,
        face_groups: &[],
        dimension: simplesim_core::Dimension::Solid3d,
        edge_groups: &[],
        part_faces: &[],
        coordinate_systems: &[],
    };
    let extra = bar_constraints(&mesh, 10.0);
    let r = solve_with_extra_constraints(&input, &extra, &RunControl::new()).unwrap();
    (mesh, r)
}

/// Test 1. Patch test: uniform sigma_xx = 100 MPa on a distorted mesh. Exact solution
/// is the linear field u = (sigma/E) x, v = -nu (sigma/E) y, w = -nu (sigma/E) z
/// (Zienkiewicz & Taylor, 7th ed., ch. 10, the patch test: a linear field must be
/// reproduced exactly). Every nodal stress equals the exact value within 1e-8.
#[test]
fn patch_test_uniform_stress_tet4_and_tet10() {
    for quadratic in [false, true] {
        let (mesh, r) = bar(quadratic, 0.3, [6, 2, 2]);
        let mut worst = 0.0_f64;
        for s in &r.stress {
            worst = worst.max(rel(s[0], 100.0));
            for c in 1..6 {
                worst = worst.max(s[c].abs() / 100.0);
            }
        }
        println!(
            "patch test {}: worst relative error {worst:e}",
            mesh.element_name()
        );
        assert!(
            worst < 1e-8,
            "{} patch error {worst:e}",
            mesh.element_name()
        );
    }
}

/// Test 2. Bar in tension: delta = F L / (E A) = 10000 * 100 / (200000 * 100) = 0.05 mm,
/// sigma = F / A = 100 MPa (Hooke's law; Gere & Goodno, Mechanics of Materials, eq. 2-3).
/// The fixed end is held only axially plus the minimum to stop rigid motion (test-only
/// constraints), so Poisson contraction is free and the answer is exact.
#[test]
fn bar_in_tension_tet4_and_tet10() {
    for quadratic in [false, true] {
        let (mesh, r) = bar(quadratic, 0.0, [10, 2, 2]);
        let tip = nearest(&mesh, [100.0, 5.0, 5.0]);
        let err_u = rel(r.displacement[tip][0], 0.05);
        let mid = nearest(&mesh, [50.0, 5.0, 5.0]);
        let err_s = rel(r.stress[mid][0], 100.0);
        println!(
            "bar {}: ux error {err_u:e}, sigma error {err_s:e}",
            mesh.element_name()
        );
        assert!(err_u < 1e-3 && err_s < 1e-3);
    }
}

fn cantilever(quadratic: bool, cells: [usize; 3]) -> (FeMesh, SolvedFields) {
    let mesh = box_mesh([200.0, 20.0, 20.0], cells, quadratic, 0.0);
    let mat = steel();
    let fixtures = [fixture("Wall", PART, &[X0])];
    let loads = [force("Tip", PART, &[X1], [0.0, 0.0, -1000.0])];
    let input = SolveInput {
        material_orientation: None,
        mesh: &mesh,
        material: &mat,
        fixtures: &fixtures,
        loads: &loads,
        face_groups: &[],
        dimension: simplesim_core::Dimension::Solid3d,
        edge_groups: &[],
        part_faces: &[],
        coordinate_systems: &[],
    };
    let r = solve(&input, &RunControl::new()).unwrap();
    (mesh, r)
}

/// Timoshenko cantilever tip deflection: F L^3 / (3 E I) + F L / (kappa G A), with the
/// shear coefficient of a square section kappa = 10 (1 + nu) / (12 + 11 nu)
/// (G. R. Cowper, "The shear coefficient in Timoshenko's beam theory", J. Appl. Mech.
/// 33(2), 1966, 335-340; Timoshenko & Goodier, Theory of Elasticity, 3rd ed., for the
/// bending term). E I = 200000 * 20^4 / 12; G = E / (2 (1 + nu)).
fn timoshenko_tip() -> f64 {
    let (e, nu, l, w, f): (f64, f64, f64, f64, f64) = (200_000.0, 0.3, 200.0, 20.0, 1000.0);
    let i = w * w * w * w / 12.0;
    let a = w * w;
    let g = e / (2.0 * (1.0 + nu));
    let kappa = 10.0 * (1.0 + nu) / (12.0 + 11.0 * nu);
    f * l.powi(3) / (3.0 * e * i) + f * l / (kappa * g * a)
}

/// Tests 3 and 5. Cantilever 200 x 20 x 20 (L/h = 10), tip force 1000 N down.
/// Tet10 on a fine mesh: tip deflection within 2 % of Timoshenko, sigma_xx at the top
/// fibre at L/2 within 5 % of M c / I = 1000 * 100 * 10 / (20^4 / 12) = 75 MPa
/// (Gere & Goodno, flexure formula, eq. 5-13). Force balance: reaction = -applied
/// within 1e-6. Tet4 error is printed only (docs/BENCHMARKS.md: Tet4 is not gated).
#[test]
fn cantilever_tet10_and_tet4() {
    let want = timoshenko_tip();
    println!("Timoshenko tip deflection: {want} mm");
    let (m4, r4) = cantilever(false, [20, 2, 2]);
    let tip4 = nearest(&m4, [200.0, 10.0, 10.0]);
    println!(
        "cantilever Tet4 (not gated): tip error {:.2} %",
        100.0 * rel(-r4.displacement[tip4][2], want)
    );

    let (m, r) = cantilever(true, [40, 4, 4]);
    let tip = nearest(&m, [200.0, 10.0, 10.0]);
    let err_u = rel(-r.displacement[tip][2], want);
    let probe = nearest(&m, [100.0, 10.0, 20.0]);
    let err_s = rel(r.stress[probe][0], 75.0);
    println!(
        "cantilever Tet10: tip error {:.3} %, sigma(L/2) = {:.3} MPa (error {:.3} %)",
        100.0 * err_u,
        r.stress[probe][0],
        100.0 * err_s
    );
    assert!(err_u < 0.02, "tip deflection error {err_u}");
    assert!(err_s < 0.05, "bending stress error {err_s}");
    for k in 0..3 {
        let scale = r.applied_total[2].abs();
        assert!(
            (r.reaction_total[k] + r.applied_total[k]).abs() < 1e-6 * scale,
            "force balance component {k}"
        );
    }
    assert!((r.applied_total[2] + 1000.0).abs() < 1e-6 * 1000.0);
}

/// Test 4. No fixtures -> NoFixtures; a fixture on faces with no triangles -> EmptyTarget.
#[test]
fn free_part_and_empty_target() {
    let mesh = box_mesh([10.0, 10.0, 10.0], [1, 1, 1], false, 0.0);
    let mat = steel();
    let loads = [force("Pull", PART, &[X1], [1.0, 0.0, 0.0])];
    let mut input = SolveInput {
        material_orientation: None,
        mesh: &mesh,
        material: &mat,
        fixtures: &[],
        loads: &loads,
        face_groups: &[],
        dimension: simplesim_core::Dimension::Solid3d,
        edge_groups: &[],
        part_faces: &[],
        coordinate_systems: &[],
    };
    let c = RunControl::new();
    assert_eq!(solve(&input, &c).unwrap_err(), SolveError::NoFixtures);
    let fx = [fixture("Ghost", PART, &[FaceId(99)])];
    input.fixtures = &fx;
    assert_eq!(
        solve(&input, &c).unwrap_err(),
        SolveError::EmptyTarget("Ghost".into())
    );
    // A suppressed fixture is skipped.
    let mut suppressed = fixture("Wall", PART, &[X0]);
    suppressed.suppressed = true;
    let fx = [suppressed];
    input.fixtures = &fx;
    assert_eq!(solve(&input, &c).unwrap_err(), SolveError::NoFixtures);
    assert!(
        SolveError::FreeToMove
            .to_string()
            .starts_with("The part can move freely")
    );
}

/// Test 6. Pressure 1 MPa on a 10 x 10 mm face: 100 N, along -normal (into the face).
#[test]
fn pressure_total_and_direction() {
    for quadratic in [false, true] {
        let mesh = box_mesh([10.0, 10.0, 10.0], [2, 2, 2], quadratic, 0.0);
        let mat = steel();
        let fixtures = [fixture("Wall", PART, &[X0])];
        let loads = [Load {
            id: LoadId(2),
            name: "Push".into(),
            suppressed: false,
            target: Target::Faces {
                part: PART,
                faces: vec![X1],
            },
            kind: LoadKind::Pressure {
                value: simplesim_core::Magnitude::Value(1.0),
            },
        }];
        let input = SolveInput {
            material_orientation: None,
            mesh: &mesh,
            material: &mat,
            fixtures: &fixtures,
            loads: &loads,
            face_groups: &[],
            dimension: simplesim_core::Dimension::Solid3d,
            edge_groups: &[],
            part_faces: &[],
            coordinate_systems: &[],
        };
        let r = solve(&input, &RunControl::new()).unwrap();
        // The face at x = L has outward normal +x, so the load is -100 N in x.
        assert!(
            (r.applied_total[0] + 100.0).abs() < 1e-9,
            "{:?}",
            r.applied_total
        );
        assert!(r.applied_total[1].abs() < 1e-9 && r.applied_total[2].abs() < 1e-9);
        assert!((r.reaction_total[0] - 100.0).abs() < 1e-6);
    }
}

/// Force kinds: Normal pushes into the face; PerFace gives each face the full vector.
#[test]
fn normal_and_per_face_forces() {
    let mesh = box_mesh([10.0, 10.0, 10.0], [2, 2, 2], true, 0.0);
    let mat = steel();
    let fixtures = [fixture("Wall", PART, &[X0])];
    let mut normal = force("N", PART, &[X1], [0.0; 3]);
    normal.kind = LoadKind::Force {
        direction: ForceDirection::Normal { magnitude: 50.0 },
        distribution: ForceDistribution::Total,
    };
    let mut per_face = force("P", PART, &[X1, FaceId(3)], [0.0, 0.0, 7.0]);
    if let LoadKind::Force { distribution, .. } = &mut per_face.kind {
        *distribution = ForceDistribution::PerFace;
    }
    let loads = [normal, per_face];
    let input = SolveInput {
        material_orientation: None,
        mesh: &mesh,
        material: &mat,
        fixtures: &fixtures,
        loads: &loads,
        face_groups: &[],
        dimension: simplesim_core::Dimension::Solid3d,
        edge_groups: &[],
        part_faces: &[],
        coordinate_systems: &[],
    };
    let r = solve(&input, &RunControl::new()).unwrap();
    assert!((r.applied_total[0] + 50.0).abs() < 1e-9);
    assert!((r.applied_total[2] - 14.0).abs() < 1e-9);
}

/// Test 7. Cancelled before the call -> Cancelled.
#[test]
fn cancel_before_call() {
    let mesh = box_mesh([10.0, 10.0, 10.0], [1, 1, 1], false, 0.0);
    let mat = steel();
    let fixtures = [fixture("Wall", PART, &[X0])];
    let loads = [force("Pull", PART, &[X1], [1.0, 0.0, 0.0])];
    let input = SolveInput {
        material_orientation: None,
        mesh: &mesh,
        material: &mat,
        fixtures: &fixtures,
        loads: &loads,
        face_groups: &[],
        dimension: simplesim_core::Dimension::Solid3d,
        edge_groups: &[],
        part_faces: &[],
        coordinate_systems: &[],
    };
    let c = RunControl::new();
    c.cancel();
    assert_eq!(solve(&input, &c).unwrap_err(), SolveError::Cancelled);
}

/// Unsupported fixture / load kinds are refused in plain English.
#[test]
fn unsupported_kinds() {
    let mesh = box_mesh([10.0, 10.0, 10.0], [1, 1, 1], false, 0.0);
    let mat = steel();
    let mut fx = fixture("Spin", PART, &[X0]);
    fx.kind = FixtureKind::Hinge;
    let fixtures = [fx];
    let loads = [];
    let input = SolveInput {
        material_orientation: None,
        mesh: &mesh,
        material: &mat,
        fixtures: &fixtures,
        loads: &loads,
        face_groups: &[],
        dimension: simplesim_core::Dimension::Solid3d,
        edge_groups: &[],
        part_faces: &[],
        coordinate_systems: &[],
    };
    assert!(matches!(
        solve(&input, &RunControl::new()),
        Err(SolveError::NotSupported(_))
    ));
}

fn bar_project(with_material: bool) -> (Session, StudyId) {
    let mut s = Session::new(Project::new("Bar"));
    let faces: Vec<Face> = (1..=6)
        .map(|i| Face {
            id: FaceId(i),
            kind: FaceKind::Plane,
            area: 100.0,
            centroid: Vec3::default(),
            normal: Some(UP),
            axis: None,
            radius: None,
            fingerprint: format!("f{i}"),
        })
        .collect();
    let part = PartId(
        s.apply(Command::AddPart {
            name: "Bar".into(),
            step: StepFile::new("bar.step", b"STEP".to_vec()),
            faces,
            edges: Vec::new(),
        })
        .unwrap()
        .created[0],
    );
    let study = StudyId(
        s.apply(Command::NewStudy {
            name: "Pull".into(),
            dimension: Dimension::Solid3d,
            part: Some(part),
            section: None,
        })
        .unwrap()
        .created[0],
    );
    if with_material {
        let mat = MaterialId(
            s.apply(Command::AddMaterial { material: steel() })
                .unwrap()
                .created[0],
        );
        s.apply(Command::SetStudyMaterial {
            study,
            material: Some(mat),
        })
        .unwrap();
    }
    s.apply(Command::AddFixture {
        study,
        name: "Wall".into(),
        target: Target::Faces {
            part,
            faces: vec![X0],
        },
        kind: FixtureKind::Fixed,
    })
    .unwrap();
    s.apply(Command::AddLoad {
        study,
        name: "Pull".into(),
        target: Target::Faces {
            part,
            faces: vec![X1],
        },
        kind: LoadKind::Force {
            direction: ForceDirection::Vector {
                force: Vec3::new(10_000.0, 0.0, 0.0),
                system: None,
            },
            distribution: ForceDistribution::Total,
        },
    })
    .unwrap();
    (s, study)
}

/// Test 8. run_study on a project built with core commands and a test mesher returning
/// the bar mesh. The fixture is fully fixed (the app cannot release Poisson contraction
/// in M1), so the end is stiffer than in test 2: sigma_xx away from the wall (x = 50 mm,
/// five section heights from the wall: Saint-Venant) must still be 100 MPa within 0.1 %.
/// Pipeline identity: displacement, von Mises and reaction equal a direct `solve` on the
/// same mesh, material, fixtures and loads (same maths) to 1e-12 relative.
#[test]
fn run_study_matches_bar() {
    let (s, study) = bar_project(true);
    let control = RunControl::new();
    let mesh = box_mesh([100.0, 10.0, 10.0], [20, 2, 2], true, 0.0);
    let r = run_study(
        s.project(),
        study,
        |_part, _settings, _c| Ok(mesh.clone()),
        &control,
    )
    .unwrap();
    assert_eq!(
        Some(r.inputs_hash.clone()),
        simplesim_core::run::study_inputs_hash(s.project(), study)
    );
    assert_eq!(control.progress().stage, simplesim_core::run::Stage::Done);
    assert_eq!(r.yield_strength, Some(250.0));
    let tip = nearest(&r.mesh, [100.0, 5.0, 5.0]);
    let mid = nearest(&r.mesh, [50.0, 5.0, 5.0]);
    let ux = r.displacement[tip][0];
    let err_s = rel(r.stress[mid][0], 100.0);
    println!("run_study bar: tip ux = {ux}, sigma(mid) error {err_s:e}");
    assert!(err_s < 1e-3, "stress error {err_s}");
    assert!((r.reaction_total[0] + 10_000.0).abs() < 1e-6 * 10_000.0);
    // Per-fixture reactions (issue #155): one fixture, named, carrying the whole total;
    // its moment balances the pull's (100, 5, 5) × (10 000, 0, 0) = (0, 50 000, −50 000).
    assert_eq!(r.reactions.len(), 1);
    assert_eq!(r.reactions[0].name, "Wall");
    for k in 0..3 {
        assert!((r.reactions[0].force[k] - r.reaction_total[k]).abs() < 1e-9 * 10_000.0);
    }
    let m = r.reactions[0].moment;
    assert!(
        m[0].abs() < 1e-6 && (m[1] + 50_000.0).abs() < 1e-6 && (m[2] - 50_000.0).abs() < 1e-6,
        "{m:?}"
    );
    assert_eq!(r.strain.len(), r.mesh.nodes.len());

    let p = s.project();
    let st = p.study(study).unwrap();
    let material = p
        .material(p.material_cell(st.material_cell).unwrap().material.unwrap())
        .unwrap();
    let direct = solve(
        &SolveInput {
            material_orientation: None,
            mesh: &mesh,
            material,
            fixtures: &p.fixture_cell(st.fixture_cell).unwrap().fixtures,
            loads: &p.load_cell(st.load_cell).unwrap().loads,
            face_groups: &p.face_groups,
            dimension: simplesim_core::Dimension::Solid3d,
            edge_groups: &[],
            part_faces: &[],
            coordinate_systems: &[],
        },
        &RunControl::new(),
    )
    .unwrap();
    let close = |a: f64, b: f64| (a - b).abs() <= 1e-12 * a.abs().max(b.abs()).max(1e-300);
    for (a, b) in r.displacement.iter().zip(&direct.displacement) {
        assert!((0..3).all(|k| close(a[k], b[k])));
    }
    assert_eq!(r.displacement.len(), direct.displacement.len());
    assert!(
        r.von_mises
            .iter()
            .zip(&direct.von_mises)
            .all(|(a, b)| close(*a, *b))
    );
    assert!((0..3).all(|k| close(r.reaction_total[k], direct.reaction_total[k])));
}

#[test]
fn run_study_plain_english_errors() {
    let (s, study) = bar_project(false);
    let mesh = box_mesh([100.0, 10.0, 10.0], [2, 1, 1], false, 0.0);
    let c = RunControl::new();
    let err = run_study(s.project(), study, |_, _, _| Ok(mesh.clone()), &c).unwrap_err();
    assert_eq!(err, RunError::NoMaterial);
    assert_eq!(err.to_string(), "Pick a material for the part.");

    // No fixtures / no loads.
    let (mut s, study) = bar_project(true);
    let fx = s
        .project()
        .fixture_cell(s.project().study(study).unwrap().fixture_cell)
        .unwrap()
        .fixtures[0]
        .id;
    s.apply(Command::SetSuppressed {
        id: fx.0,
        suppressed: true,
    })
    .unwrap();
    let err = run_study(s.project(), study, |_, _, _| Ok(mesh.clone()), &c).unwrap_err();
    assert_eq!(err, RunError::NoFixtures);
    let (mut s, study) = bar_project(true);
    let ld = s
        .project()
        .load_cell(s.project().study(study).unwrap().load_cell)
        .unwrap()
        .loads[0]
        .id;
    s.apply(Command::SetSuppressed {
        id: ld.0,
        suppressed: true,
    })
    .unwrap();
    let err = run_study(s.project(), study, |_, _, _| Ok(mesh.clone()), &c).unwrap_err();
    assert_eq!(err, RunError::NoLoads);
    // Mesher failure and cancel.
    let (s, study) = bar_project(true);
    let err = run_study(s.project(), study, |_, _, _| Err("boom".into()), &c).unwrap_err();
    assert!(matches!(err, RunError::Mesh(_)));
    c.cancel();
    let err = run_study(s.project(), study, |_, _, _| Ok(mesh.clone()), &c).unwrap_err();
    assert_eq!(err, RunError::Cancelled);
}

#[test]
fn run_refuses_targets_on_another_part() {
    let (mut s, study) = bar_project(true);
    let o = s
        .apply(Command::AddPart {
            name: "Other".into(),
            step: StepFile::new("other.step", b"x".to_vec()),
            faces: vec![],
            edges: Vec::new(),
        })
        .unwrap();
    s.apply(Command::SetStudyPart {
        study,
        part: Some(PartId(o.created[0])),
    })
    .unwrap();
    let mesh = box_mesh([100.0, 10.0, 10.0], [2, 1, 1], false, 0.0);
    let err = run_study(
        s.project(),
        study,
        |_, _, _| Ok(mesh.clone()),
        &RunControl::new(),
    )
    .unwrap_err();
    assert!(matches!(err, RunError::WrongPart(_)), "{err}");
    assert!(
        err.to_string().contains("is on part '")
            && err.to_string().contains(
                "but this study analyses part 'Other'. Open the fixture and pick the faces on part 'Other' again."
            ),
        "{err}"
    );
}

/// A shell is never calculated as the solid it was made from, and beams are never left out: a
/// mesher for one solid gets neither. What is missing is said before anything is meshed.
#[test]
fn a_mesher_for_one_solid_gets_no_shell_and_no_frame() {
    use simplesim_core::{Beam, BeamId, BeamPoint, BeamPointId, ShellFace, Vec3};
    let run = |s: &Session, study| {
        let mesher = |_: &_, _: &_, _: &_| panic!("it must not be meshed");
        run_study(s.project(), study, mesher, &RunControl::new()).unwrap_err()
    };
    let wrong = "needs a mesher for them";
    let (mut s, study) = bar_project(true);
    let part = s.project().study(study).unwrap().part.unwrap();
    let shell = |typed| Command::SetPartShell {
        part,
        faces: vec![ShellFace {
            typed,
            ..ShellFace::new(FaceId(1))
        }],
        edges: Vec::new(),
    };
    s.apply(shell(None)).unwrap();
    let why = run(&s, study);
    assert!(matches!(why, RunError::Assembly(_)), "{why}");
    assert!(why.to_string().contains("no thickness"), "{why}");
    s.apply(shell(Some(2.0))).unwrap();
    let why = run(&s, study).to_string();
    assert!(why.contains(wrong), "{why}");
    s.apply(Command::SetPartSolid { part }).unwrap();
    let at = |id, x| BeamPoint {
        id: BeamPointId(id),
        position: Vec3::new(x, 0.0, 0.0),
    };
    // Without the part, which would be loose beside it.
    s.apply(Command::SetStudyPart { study, part: None })
        .unwrap();
    s.apply(Command::AddFrame {
        name: "Rack".into(),
        points: vec![at(1, 0.0), at(2, 100.0)],
        beams: vec![Beam::new(BeamId(1), BeamPointId(1), BeamPointId(2))],
        source: None,
        studies: vec![study],
    })
    .unwrap();
    let why = run(&s, study).to_string();
    assert!(
        why.contains("1 beam of beams 'Rack' has no cross-section"),
        "{why}"
    );
}

/// A study with several parts whose joints are not found, or with a loose part, is refused.
#[test]
fn run_refuses_a_study_with_several_parts() {
    let (mut s, study) = bar_project(true);
    let first = s.project().study(study).unwrap().part.unwrap();
    let mut other = s.project().part(first).unwrap().clone();
    let o = s
        .apply(Command::AddPart {
            name: "Other".into(),
            step: std::mem::replace(&mut other.step, StepFile::new("o.step", b"y".to_vec())),
            faces: other.faces.to_vec(),
            edges: Vec::new(),
        })
        .unwrap();
    s.apply(Command::SetStudyParts {
        study,
        parts: vec![first, PartId(o.created[0])],
    })
    .unwrap();
    let mesh = box_mesh([100.0, 10.0, 10.0], [2, 1, 1], false, 0.0);
    let run = |s: &Session| {
        let mesher = |_: &_, _: &_, _: &_| Ok(mesh.clone());
        run_study(s.project(), study, mesher, &RunControl::new()).unwrap_err()
    };
    let err = run(&s);
    assert!(matches!(err, RunError::Assembly(_)), "{err}");
    assert!(err.to_string().contains("Find the joints again"), "{err}");
    let found = simplesim_core::assembly::FoundJoints {
        key: simplesim_core::assembly::joints_key(s.project(), study).unwrap(),
        gap_limit: 0.01,
        pairs: Vec::new(),
        sheets: Vec::new(),
        by_hand: Vec::new(),
        overlaps: Vec::new(),
    };
    s.apply(Command::SetFoundJoints { study, found }).unwrap();
    let err = run(&s).to_string();
    assert!(
        err.contains("The part 'Other' is not held or joined."),
        "{err}"
    );
}
