//! Set-ups stored since file format 4 that this version cannot solve yet (issue #151):
//! each is refused with a plain message, never ignored.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::*;
use simplesim_core::run::RunControl;
use simplesim_core::*;
use simplesim_solver::{RunError, SolveError, SolveInput, run_study, solve};

/// A valid orthotropic example (a typical softwood; values to be checked, used only as
/// valid input, not as a reference).
fn wood() -> Material {
    let o = Orthotropic {
        e1: 11_000.0,
        e2: 900.0,
        e3: 900.0,
        g12: 700.0,
        g13: 700.0,
        g23: 700.0,
        nu12: 0.37,
        nu13: 0.42,
        nu23: 0.47,
    };
    Material {
        name: "Pine".into(),
        youngs_modulus: o.e1,
        poisson_ratio: o.nu12,
        density: 5e-10,
        orthotropic: Some(o),
        ..steel()
    }
}

/// A bar study built with commands: fixed at x = 0, pulled at x = L.
fn bar_study() -> (Session, StudyId, PartId) {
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
                force: Vec3::new(1000.0, 0.0, 0.0),
            },
            distribution: ForceDistribution::Total,
        },
    })
    .unwrap();
    (s, study, part)
}

/// Runs the study with a mesher that must not be called: every refusal comes before
/// meshing.
fn refusal(s: &Session, study: StudyId) -> String {
    let err = run_study(
        s.project(),
        study,
        |_, _, _| Err("the mesher must not be called".into()),
        &RunControl::new(),
    )
    .unwrap_err();
    match err {
        RunError::Solve(SolveError::NotSupported(m)) => m,
        other => panic!("expected a plain refusal, got {other:?}"),
    }
}

#[test]
fn the_plain_bar_still_runs() {
    let (s, study, _) = bar_study();
    let mesh = box_mesh([100.0, 10.0, 10.0], [4, 1, 1], false, 0.0);
    assert!(
        run_study(
            s.project(),
            study,
            |_, _, _| Ok(mesh.clone()),
            &RunControl::new()
        )
        .is_ok()
    );
}

#[test]
fn orthotropic_material_is_refused() {
    let (mut s, study, _) = bar_study();
    let mat = s
        .project()
        .material_cell(s.project().study(study).unwrap().material_cell)
        .unwrap()
        .material
        .unwrap();
    s.apply(Command::UpdateMaterial {
        id: mat,
        material: wood(),
    })
    .unwrap();
    assert_eq!(
        refusal(&s, study),
        "Material 'Pine' is orthotropic. Orthotropic materials cannot be solved in this version."
    );

    // The same refusal when solve is called directly, for a 3D and a 2D study (the
    // check comes before the 3D / 2D split).
    let mesh = box_mesh([10.0, 10.0, 10.0], [1, 1, 1], false, 0.0);
    let m = wood();
    let fixtures = [fixture("Wall", PartId(1), &[X0])];
    let loads = [force("Pull", PartId(1), &[X1], [1.0, 0.0, 0.0])];
    for dimension in [
        Dimension::Solid3d,
        Dimension::PlaneStress { thickness: 1.0 },
    ] {
        let input = SolveInput {
            mesh: &mesh,
            material: &m,
            fixtures: &fixtures,
            loads: &loads,
            face_groups: &[],
            dimension,
            edge_groups: &[],
            part_faces: &[],
        };
        match solve(&input, &RunControl::new()) {
            Err(SolveError::NotSupported(msg)) => {
                assert!(
                    msg.contains("Orthotropic materials cannot be solved"),
                    "{msg}"
                );
            }
            other => panic!("expected a refusal, got {other:?}"),
        }
    }
}

/// Since #157 soft springs and inertia relief are solved (tests in `free_parts.rs`), so
/// they are no longer refused here: the bar (fixed at x = 0) runs with soft springs and
/// says so in its checks; inertia relief is refused in plain English because the bar has
/// a fixture.
#[test]
fn soft_springs_run_and_inertia_relief_needs_a_part_without_fixtures() {
    let mesh = box_mesh([100.0, 10.0, 10.0], [4, 1, 1], false, 0.0);
    let (mut s, study, _) = bar_study();
    s.apply(Command::SetSolverSettings {
        study,
        settings: SolverSettings {
            free_parts: FreeParts::SoftSprings,
        },
    })
    .unwrap();
    let r = run_study(
        s.project(),
        study,
        |_, _, _| Ok(mesh.clone()),
        &RunControl::new(),
    )
    .unwrap();
    assert!(
        r.checks
            .lines()
            .iter()
            .any(|l| l.text.contains("Soft springs on")),
        "{:?}",
        r.checks.lines()
    );
    let (mut s, study, _) = bar_study();
    s.apply(Command::SetSolverSettings {
        study,
        settings: SolverSettings {
            free_parts: FreeParts::InertiaRelief,
        },
    })
    .unwrap();
    let err = run_study(
        s.project(),
        study,
        |_, _, _| Ok(mesh.clone()),
        &RunControl::new(),
    )
    .unwrap_err();
    match err {
        RunError::Solve(SolveError::NotSupported(m)) => {
            assert!(m.contains("for a part with no fixtures"), "{m}")
        }
        other => panic!("expected a plain refusal, got {other:?}"),
    }
}

/// Flexible remote loads are solved since issue #153 (the refusal of #151 is lifted):
/// the run goes through and the reactions balance the remote force.
#[test]
fn flexible_remote_load_runs() {
    let (mut s, study, part) = bar_study();
    s.apply(Command::AddLoad {
        study,
        name: "Handle".into(),
        target: Target::Faces {
            part,
            faces: vec![X1],
        },
        kind: LoadKind::Remote {
            point: Vec3::new(150.0, 5.0, 5.0),
            force: Vec3::new(0.0, 0.0, -100.0),
            moment: Vec3::default(),
            mass: None,
            connection: RemoteConnection::Flexible,
        },
    })
    .unwrap();
    let mesh = box_mesh([100.0, 10.0, 10.0], [4, 1, 1], false, 0.0);
    let r = run_study(
        s.project(),
        study,
        |_, _, _| Ok(mesh.clone()),
        &RunControl::new(),
    )
    .unwrap();
    assert!(
        (r.applied_total[2] + 100.0).abs() < 1e-9,
        "{:?}",
        r.applied_total
    );
    assert!(r.checks.all_ok(), "{:?}", r.checks);
}
