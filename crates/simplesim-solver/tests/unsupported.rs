//! Set-ups stored since file format 4 (issue #151) that were refused at first and are
//! solved now: orthotropic materials (#158), parts without enough fixtures (#157) and
//! flexible remote loads (#153). Each must run, not be refused or ignored.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::*;
use simplesim_core::run::RunControl;
use simplesim_core::*;
use simplesim_solver::{RunError, SolveError, run_study};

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
                system: None,
            },
            distribution: ForceDistribution::Total,
        },
    })
    .unwrap();
    (s, study, part)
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

/// Orthotropic materials are solved since issue #158 (the refusal of #151 is lifted):
/// the study runs and its results carry the note that the stress criteria are
/// isotropic.
#[test]
fn orthotropic_material_runs_with_the_criteria_note() {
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
    let mesh = box_mesh([100.0, 10.0, 10.0], [4, 1, 1], false, 0.0);
    let r = run_study(
        s.project(),
        study,
        |_, _, _| Ok(mesh.clone()),
        &RunControl::new(),
    )
    .unwrap();
    assert!(
        r.mesh
            .notes
            .iter()
            .any(|n| n == simplesim_solver::ORTHOTROPIC_CRITERIA_NOTE)
    );
    assert!(r.checks.all_ok(), "{:?}", r.checks);
    moments_balance(&r.checks);
    // Once only, even when the mesher hands back a mesh that already carries it.
    let mut noted = mesh.clone();
    noted
        .notes
        .push(simplesim_solver::ORTHOTROPIC_CRITERIA_NOTE.to_string());
    let r = run_study(
        s.project(),
        study,
        |_, _, _| Ok(noted.clone()),
        &RunControl::new(),
    )
    .unwrap();
    let count = r
        .mesh
        .notes
        .iter()
        .filter(|n| *n == simplesim_solver::ORTHOTROPIC_CRITERIA_NOTE)
        .count();
    assert_eq!(count, 1);
    // An isotropic run has no such note.
    let (s, study, _) = bar_study();
    let r = run_study(
        s.project(),
        study,
        |_, _, _| Ok(mesh.clone()),
        &RunControl::new(),
    )
    .unwrap();
    assert!(r.mesh.notes.is_empty());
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
    moments_balance(&r.checks);
}
