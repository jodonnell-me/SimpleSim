//! Acceptance tests for the data added in file format version 4 (issue #151):
//! orthotropic materials, material directions, a remote load's connection and the
//! "parts without enough fixtures" setting, with their commands.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use simplesim_core::cells::cell_summary;
use simplesim_core::run::study_inputs_hash;
use simplesim_core::*;

fn plane(id: u32, normal: Vec3, fingerprint: &str) -> Face {
    Face {
        id: FaceId(id),
        kind: FaceKind::Plane,
        area: 100.0,
        centroid: Vec3::new(id as f64, 0.0, 0.0),
        normal: Some(normal),
        axis: None,
        radius: None,
        fingerprint: fingerprint.into(),
    }
}

/// Faces of a part: 1 flat with normal +Z, 2 flat with normal tilted in the XZ plane,
/// 3 a cylinder.
fn faces() -> Vec<Face> {
    let s = 0.5f64.sqrt();
    vec![
        plane(1, Vec3::new(0.0, 0.0, 1.0), "top"),
        plane(2, Vec3::new(s, 0.0, s), "slope"),
        Face {
            id: FaceId(3),
            kind: FaceKind::Cylinder,
            area: 50.0,
            centroid: Vec3::default(),
            normal: None,
            axis: Some(Axis {
                origin: Vec3::default(),
                direction: UP,
            }),
            radius: Some(5.0),
            fingerprint: "hole".into(),
        },
    ]
}

/// A typical softwood (values to be checked; used only as a valid example).
fn wood_values() -> Orthotropic {
    Orthotropic {
        e1: 11_000.0,
        e2: 900.0,
        e3: 900.0,
        g12: 700.0,
        g13: 700.0,
        g23: 700.0,
        nu12: 0.37,
        nu13: 0.42,
        nu23: 0.47,
    }
}

fn material(name: &str, orthotropic: Option<Orthotropic>) -> Material {
    Material {
        id: MaterialId(0),
        name: name.into(),
        // Deliberately not E1 / ν12: the commands put those in.
        youngs_modulus: 1.0,
        poisson_ratio: 0.1,
        density: 5e-10,
        yield_strength: None,
        ultimate_strength: None,
        compressive_strength: None,
        notes: String::new(),
        source: MaterialSource::User,
        orthotropic,
    }
}

struct Setup {
    s: Session,
    part: PartId,
    study: StudyId,
    other: StudyId,
    cell: MaterialCellId,
    wood: MaterialId,
}

/// One part, two studies sharing one material cell with an orthotropic wood.
fn setup() -> Setup {
    let mut s = Session::new(Project::new("Wood"));
    let part = PartId(
        s.apply(Command::AddPart {
            name: "Shelf".into(),
            step: StepFile::new("shelf.step", b"STEP".to_vec()),
            faces: faces(),
            edges: Vec::new(),
        })
        .unwrap()
        .created[0],
    );
    let new_study = |s: &mut Session, name: &str| {
        StudyId(
            s.apply(Command::NewStudy {
                name: name.into(),
                dimension: Dimension::Solid3d,
                part: Some(part),
                section: None,
            })
            .unwrap()
            .created[0],
        )
    };
    let study = new_study(&mut s, "A");
    let other = new_study(&mut s, "B");
    s.apply(Command::LinkCell {
        from_study: study,
        to_study: other,
        cell: CellKind::Material,
    })
    .unwrap();
    let wood = MaterialId(
        s.apply(Command::AddMaterial {
            material: material("Pine", Some(wood_values())),
        })
        .unwrap()
        .created[0],
    );
    s.apply(Command::SetStudyMaterial {
        study,
        material: Some(wood),
    })
    .unwrap();
    let cell = s.project().study(study).unwrap().material_cell;
    Setup {
        s,
        part,
        study,
        other,
        cell,
        wood,
    }
}

fn mark_up_to_date(s: &mut Session) -> Project {
    let mut p = s.project().clone();
    for st in &mut p.studies {
        st.status = StudyStatus::UpToDate;
    }
    p
}

#[test]
fn add_and_update_material_keep_e_and_nu_in_step() {
    let mut t = setup();
    let m = t.s.project().material(t.wood).unwrap();
    assert_eq!(m.youngs_modulus, 11_000.0);
    assert_eq!(m.poisson_ratio, 0.37);
    let changed = Orthotropic {
        e1: 12_000.0,
        nu12: 0.3,
        ..wood_values()
    };
    t.s.apply(Command::UpdateMaterial {
        id: t.wood,
        material: material("Pine", Some(changed)),
    })
    .unwrap();
    let m = t.s.project().material(t.wood).unwrap();
    assert_eq!((m.youngs_modulus, m.poisson_ratio), (12_000.0, 0.3));
    assert_eq!(m.orthotropic, Some(changed));
    // An isotropic material keeps the values given.
    t.s.apply(Command::UpdateMaterial {
        id: t.wood,
        material: material("Plain", None),
    })
    .unwrap();
    let m = t.s.project().material(t.wood).unwrap();
    assert_eq!((m.youngs_modulus, m.poisson_ratio), (1.0, 0.1));
}

#[test]
fn validate_refuses_bad_orthotropic_values_and_accepts_wood() {
    let mut t = setup();
    assert!(t.s.project().validate().is_empty());
    let bad = |o: Orthotropic| Command::UpdateMaterial {
        id: MaterialId(0),
        material: material("Pine", Some(o)),
    };
    let negative = Orthotropic {
        e2: -900.0,
        ..wood_values()
    };
    let mut cmd = bad(negative);
    if let Command::UpdateMaterial { id, .. } = &mut cmd {
        *id = t.wood;
    }
    let err = t.s.apply(cmd).unwrap_err().to_string();
    assert!(err.contains("Material 'Pine'"), "{err}");
    assert!(err.contains("(E2) must be above zero"), "{err}");
    // ν12 = 4 with E2 / E1 = 900 / 11 000: 1 − ν12² E2/E1 < 0, not positive definite.
    let too_big = Orthotropic {
        nu12: 4.0,
        ..wood_values()
    };
    let err =
        t.s.apply(Command::UpdateMaterial {
            id: t.wood,
            material: material("Pine", Some(too_big)),
        })
        .unwrap_err()
        .to_string();
    assert!(err.contains("Material 'Pine'"), "{err}");
    assert!(err.contains("not possible"), "{err}");
    // A ν12 above 0.5 is fine for an orthotropic material when the matrix allows it.
    let high = Orthotropic {
        nu12: 0.6,
        ..wood_values()
    };
    t.s.apply(Command::UpdateMaterial {
        id: t.wood,
        material: material("Pine", Some(high)),
    })
    .unwrap();
    // E and ν out of step with E1 / ν12 (only possible by editing the file by hand).
    let mut p = t.s.project().clone();
    p.material_mut(t.wood).unwrap().youngs_modulus = 5.0;
    let problems = p.validate();
    assert!(
        problems
            .iter()
            .any(|x| x.message.contains("must equal E1 and ν12")),
        "{problems:?}"
    );
}

#[test]
fn set_solver_settings_is_undoable_and_needs_a_re_run() {
    let mut t = setup();
    let before = mark_up_to_date(&mut t.s);
    t.s = Session::new(before.clone());
    let hash = study_inputs_hash(t.s.project(), t.study).unwrap();
    t.s.apply(Command::SetSolverSettings {
        study: t.study,
        settings: SolverSettings {
            free_parts: FreeParts::SoftSprings,
        },
    })
    .unwrap();
    let p = t.s.project();
    assert_eq!(
        p.study(t.study).unwrap().solver_settings.free_parts,
        FreeParts::SoftSprings
    );
    assert_eq!(p.study(t.study).unwrap().status, StudyStatus::NeedsReRun);
    // Solver settings belong to the study, not to a shared cell.
    assert_eq!(p.study(t.other).unwrap().status, StudyStatus::UpToDate);
    let soft = study_inputs_hash(p, t.study).unwrap();
    assert_ne!(soft, hash);
    t.s.apply(Command::SetSolverSettings {
        study: t.study,
        settings: SolverSettings {
            free_parts: FreeParts::InertiaRelief,
        },
    })
    .unwrap();
    assert_ne!(study_inputs_hash(t.s.project(), t.study).unwrap(), soft);
    t.s.undo();
    t.s.undo();
    assert_eq!(t.s.project(), &before);
    assert_eq!(study_inputs_hash(t.s.project(), t.study).unwrap(), hash);
    t.s.redo();
    assert_eq!(
        t.s.project()
            .study(t.study)
            .unwrap()
            .solver_settings
            .free_parts,
        FreeParts::SoftSprings
    );
    assert!(
        t.s.apply(Command::SetSolverSettings {
            study: StudyId(999),
            settings: SolverSettings::default(),
        })
        .is_err()
    );
}

#[test]
fn set_material_orientation_resolves_vectors_and_is_undoable() {
    let mut t = setup();
    let before = mark_up_to_date(&mut t.s);
    t.s = Session::new(before.clone());
    let hash = study_inputs_hash(t.s.project(), t.study).unwrap();
    // Part axes: direction 1 along Y, layers stacked in X (2 = 3 × 1 = X × Y = Z).
    t.s.apply(Command::SetMaterialOrientation {
        cell: t.cell,
        orientation: OrientationSource::PartAxes {
            direction1: PartAxis::Y,
            stacked: PartAxis::X,
        },
    })
    .unwrap();
    let p = t.s.project();
    let o = &p.material_cell(t.cell).unwrap().orientation;
    assert_eq!(o.direction1, Vec3::new(0.0, 1.0, 0.0));
    assert_eq!(o.direction2, Vec3::new(0.0, 0.0, 1.0));
    assert_eq!(o.direction3, Vec3::new(1.0, 0.0, 0.0));
    // Both studies use the cell: both need a re-run, both hashes change.
    for st in [t.study, t.other] {
        assert_eq!(p.study(st).unwrap().status, StudyStatus::NeedsReRun);
    }
    let axes_hash = study_inputs_hash(p, t.study).unwrap();
    assert_ne!(axes_hash, hash);

    // A picked tilted face, normal = direction 3; direction 1 from X made square to it.
    t.s.apply(Command::SetMaterialOrientation {
        cell: t.cell,
        orientation: OrientationSource::Face {
            part: t.part,
            face: Some(FaceId(2)),
            normal_is: NormalIs::Direction3,
            other: PartAxis::X,
        },
    })
    .unwrap();
    let o =
        t.s.project()
            .material_cell(t.cell)
            .unwrap()
            .orientation
            .clone();
    let r = 0.5f64.sqrt();
    let close = |a: Vec3, b: Vec3| a.minus(b).length() < 1e-12;
    assert!(close(o.direction3, Vec3::new(r, 0.0, r)), "{o:?}");
    assert!(close(o.direction1, Vec3::new(r, 0.0, -r)), "{o:?}");
    assert!(close(o.direction2, Vec3::new(0.0, 1.0, 0.0)), "{o:?}");
    assert_ne!(
        study_inputs_hash(t.s.project(), t.study).unwrap(),
        axes_hash
    );

    // Refusals, in plain English; the project is unchanged.
    let now = t.s.project().clone();
    let refuse = |s: &mut Session, orientation| {
        s.apply(Command::SetMaterialOrientation {
            cell: t.cell,
            orientation,
        })
        .unwrap_err()
        .to_string()
    };
    let e = refuse(
        &mut t.s,
        OrientationSource::PartAxes {
            direction1: PartAxis::Z,
            stacked: PartAxis::Z,
        },
    );
    assert!(e.contains("both Z"), "{e}");
    let e = refuse(
        &mut t.s,
        OrientationSource::Face {
            part: t.part,
            face: Some(FaceId(3)),
            normal_is: NormalIs::Direction3,
            other: PartAxis::X,
        },
    );
    assert!(e.contains("not flat"), "{e}");
    let e = refuse(
        &mut t.s,
        OrientationSource::Face {
            part: t.part,
            face: Some(FaceId(1)),
            normal_is: NormalIs::Direction3,
            other: PartAxis::Z,
        },
    );
    assert!(e.contains("Choose another axis"), "{e}");
    let e = refuse(
        &mut t.s,
        OrientationSource::Edge {
            direction: Vec3::new(0.0, 0.0, 3.0),
            stacked: PartAxis::Z,
        },
    );
    assert!(e.contains("layer direction"), "{e}");
    assert_eq!(t.s.project(), &now);
    assert!(
        t.s.apply(Command::SetMaterialOrientation {
            cell: MaterialCellId(999),
            orientation: OrientationSource::PartAxes {
                direction1: PartAxis::X,
                stacked: PartAxis::Z,
            },
        })
        .is_err()
    );

    t.s.undo();
    t.s.undo();
    assert_eq!(t.s.project(), &before);
}

#[test]
fn hash_changes_with_orthotropic_values_and_remote_connection() {
    let mut t = setup();
    let h0 = study_inputs_hash(t.s.project(), t.study).unwrap();
    t.s.apply(Command::UpdateMaterial {
        id: t.wood,
        material: material(
            "Pine",
            Some(Orthotropic {
                g23: 650.0,
                ..wood_values()
            }),
        ),
    })
    .unwrap();
    let h1 = study_inputs_hash(t.s.project(), t.study).unwrap();
    assert_ne!(h1, h0);
    let load = |connection| LoadKind::Remote {
        point: Vec3::new(0.0, 0.0, 100.0),
        force: Vec3::new(10.0, 0.0, 0.0),
        moment: Vec3::default(),
        mass: None,
        connection,
    };
    let id = LoadId(
        t.s.apply(Command::AddLoad {
            study: t.study,
            name: "Handle".into(),
            target: Target::Faces {
                part: t.part,
                faces: vec![FaceId(1)],
            },
            kind: load(RemoteConnection::Rigid),
        })
        .unwrap()
        .created[0],
    );
    let h2 = study_inputs_hash(t.s.project(), t.study).unwrap();
    t.s.apply(Command::UpdateLoad {
        id,
        name: "Handle".into(),
        target: Target::Faces {
            part: t.part,
            faces: vec![FaceId(1)],
        },
        kind: load(RemoteConnection::Flexible),
    })
    .unwrap();
    assert_ne!(study_inputs_hash(t.s.project(), t.study).unwrap(), h2);
}

#[test]
fn default_orientation_and_settings_do_not_change_an_isotropic_hash() {
    // A study that uses none of the new fields hashes the same with or without them
    // (they are left out at their defaults), so a version 3 project keeps its hashes.
    let mut t = setup();
    t.s.apply(Command::UpdateMaterial {
        id: t.wood,
        material: material("Steel", None),
    })
    .unwrap();
    let before = mark_up_to_date(&mut t.s);
    t.s = Session::new(before.clone());
    let p = t.s.project();
    assert!(p.material_cell(t.cell).unwrap().orientation.is_default());
    let h0 = study_inputs_hash(p, t.study).unwrap();
    // A different direction for an isotropic material: same hash, no re-run needed.
    t.s.apply(Command::SetMaterialOrientation {
        cell: t.cell,
        orientation: OrientationSource::PartAxes {
            direction1: PartAxis::Z,
            stacked: PartAxis::Y,
        },
    })
    .unwrap();
    let p = t.s.project();
    assert!(!p.material_cell(t.cell).unwrap().orientation.is_default());
    assert_eq!(study_inputs_hash(p, t.study).unwrap(), h0);
    for st in [t.study, t.other] {
        assert_eq!(p.study(st).unwrap().status, StudyStatus::UpToDate);
    }
    // Explicit default settings and a rigid remote load hash as if the fields did not
    // exist (they are left out); a flexible one changes the hash.
    let remote = |connection| LoadKind::Remote {
        point: Vec3::new(0.0, 0.0, 100.0),
        force: Vec3::new(10.0, 0.0, 0.0),
        moment: Vec3::default(),
        mass: None,
        connection,
    };
    let rigid = serde_json::to_value(remote(RemoteConnection::Rigid)).unwrap();
    assert!(rigid.get("connection").is_none(), "{rigid}");
    assert_eq!(
        serde_json::to_value(remote(RemoteConnection::Flexible)).unwrap()["connection"],
        "flexible"
    );
    assert_eq!(
        serde_json::to_string(&SolverSettings::default()).unwrap(),
        "{}"
    );
}

#[test]
fn material_summary_mentions_the_direction() {
    let mut t = setup();
    let line = cell_summary(t.s.project(), t.study, CellKind::Material);
    assert_eq!(
        line,
        "Pine (orthotropic), direction 1 along X, layers stacked in Z"
    );
    t.s.apply(Command::SetMaterialOrientation {
        cell: t.cell,
        orientation: OrientationSource::Face {
            part: t.part,
            face: Some(FaceId(1)),
            normal_is: NormalIs::Direction3,
            other: PartAxis::X,
        },
    })
    .unwrap();
    let line = cell_summary(t.s.project(), t.study, CellKind::Material);
    assert_eq!(
        line,
        "Pine (orthotropic), direction 3 square to a picked face"
    );
    t.s.apply(Command::UpdateMaterial {
        id: t.wood,
        material: material("Steel", None),
    })
    .unwrap();
    assert_eq!(
        cell_summary(t.s.project(), t.study, CellKind::Material),
        "Steel"
    );
}

#[test]
fn a_part_whose_face_sets_a_direction_cannot_be_deleted() {
    let mut t = setup();
    t.s.apply(Command::SetMaterialOrientation {
        cell: t.cell,
        orientation: OrientationSource::Face {
            part: t.part,
            face: Some(FaceId(1)),
            normal_is: NormalIs::Direction1,
            other: PartAxis::X,
        },
    })
    .unwrap();
    // Point the studies away from the part, so only the direction still uses it.
    for st in [t.study, t.other] {
        t.s.apply(Command::SetStudyPart {
            study: st,
            part: None,
        })
        .unwrap();
    }
    let e =
        t.s.apply(Command::Delete { id: t.part.0 })
            .unwrap_err()
            .to_string();
    assert!(e.contains("material direction of material cell"), "{e}");
}

#[test]
fn a_face_direction_follows_a_re_import_and_is_kept_when_the_face_is_lost() {
    let mut t = setup();
    t.s.apply(Command::SetMaterialOrientation {
        cell: t.cell,
        orientation: OrientationSource::Face {
            part: t.part,
            face: Some(FaceId(2)),
            normal_is: NormalIs::Direction3,
            other: PartAxis::X,
        },
    })
    .unwrap();
    let kept =
        t.s.project()
            .material_cell(t.cell)
            .unwrap()
            .orientation
            .clone();

    // Renumbered faces: the sloping face is now face 7 (same fingerprint).
    let mut renumbered = faces();
    renumbered[1].id = FaceId(7);
    t.s.apply(Command::ReplacePartGeometry {
        part: t.part,
        step: StepFile::new("shelf.step", b"STEP v2".to_vec()),
        faces: renumbered,
        sections: Vec::new(),
        edges: Vec::new(),
    })
    .unwrap();
    let o =
        t.s.project()
            .material_cell(t.cell)
            .unwrap()
            .orientation
            .clone();
    assert!(matches!(
        o.source,
        OrientationSource::Face {
            face: Some(FaceId(7)),
            ..
        }
    ));
    assert_eq!(o.direction3, kept.direction3);
    assert!(t.s.project().warnings().is_empty());

    // The sloping face is gone: the vectors are kept and a warning says so.
    let v3 = StepFile::new("shelf.step", b"STEP v3".to_vec());
    let report = reimport::plan(t.s.project(), t.part, &v3, &faces()[..1], &[], &[]).unwrap();
    assert_eq!(report.orientations_kept, vec!["Material".to_string()]);
    assert!(
        report
            .lines()
            .iter()
            .any(|l| l.contains("keeps the same direction")),
        "{:?}",
        report.lines()
    );
    t.s.apply(Command::ReplacePartGeometry {
        part: t.part,
        step: StepFile::new("shelf.step", b"STEP v3".to_vec()),
        faces: faces()[..1].to_vec(),
        edges: Vec::new(),
        sections: Vec::new(),
    })
    .unwrap();
    let p = t.s.project();
    let o = &p.material_cell(t.cell).unwrap().orientation;
    assert!(matches!(
        o.source,
        OrientationSource::Face { face: None, .. }
    ));
    assert_eq!(
        (o.direction1, o.direction2, o.direction3),
        (kept.direction1, kept.direction2, kept.direction3)
    );
    assert!(p.validate().is_empty(), "{:?}", p.validate());
    let w = p.warnings();
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(
        w[0].message
            .contains("face that set the material direction is gone")
    );
}

#[test]
fn new_commands_round_trip_as_json() {
    let t = setup();
    for cmd in [
        Command::SetSolverSettings {
            study: t.study,
            settings: SolverSettings {
                free_parts: FreeParts::InertiaRelief,
            },
        },
        Command::SetMaterialOrientation {
            cell: t.cell,
            orientation: OrientationSource::Edge {
                direction: Vec3::new(1.0, 2.0, 0.0),
                stacked: PartAxis::Z,
            },
        },
    ] {
        let json = serde_json::to_string(&cmd).unwrap();
        let back: Command = serde_json::from_str(&json).unwrap();
        assert_eq!(back, cmd);
    }
    let json = serde_json::to_value(Command::SetMaterialOrientation {
        cell: t.cell,
        orientation: OrientationSource::PartAxes {
            direction1: PartAxis::X,
            stacked: PartAxis::Z,
        },
    })
    .unwrap();
    assert_eq!(json["command"], "set_material_orientation");
    assert_eq!(json["orientation"]["type"], "part_axes");
    assert_eq!(json["orientation"]["stacked"], "z");
}
