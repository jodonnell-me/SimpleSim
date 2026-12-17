//! Tests for the run types: the study inputs hash.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use simplesim_core::run::study_inputs_hash;
use simplesim_core::*;

fn setup() -> (Session, StudyId, PartId) {
    let mut s = Session::new(Project::new("Test"));
    let part = s
        .apply(Command::AddPart {
            name: "Block".into(),
            step: StepFile::new("block.step", b"STEP".to_vec()),
            faces: vec![Face {
                id: FaceId(1),
                kind: FaceKind::Plane,
                area: 1.0,
                centroid: Vec3::default(),
                normal: Some(UP),
                axis: None,
                radius: None,
                fingerprint: "p".into(),
            }],
        })
        .unwrap()
        .created[0];
    let study = s
        .apply(Command::NewStudy {
            name: "Study 1".into(),
            dimension: Dimension::Solid3d,
            part: Some(PartId(part)),
            section: None,
        })
        .unwrap()
        .created[0];
    (s, StudyId(study), PartId(part))
}

#[test]
fn hash_ignores_renames_but_sees_loads() {
    let (mut s, study, part) = setup();
    let h0 = study_inputs_hash(s.project(), study).unwrap();
    s.apply(Command::Rename {
        id: study.0,
        name: "Renamed".into(),
    })
    .unwrap();
    assert_eq!(study_inputs_hash(s.project(), study).unwrap(), h0);
    s.apply(Command::AddLoad {
        study,
        name: "Push".into(),
        target: Target::Faces {
            part,
            faces: vec![FaceId(1)],
        },
        kind: LoadKind::Pressure { value: 1.0 },
    })
    .unwrap();
    let h1 = study_inputs_hash(s.project(), study).unwrap();
    assert_ne!(h1, h0);
    s.undo();
    s.undo();
    assert_eq!(study_inputs_hash(s.project(), study).unwrap(), h0);
}

#[test]
fn hash_of_missing_study_is_none() {
    let (s, _, _) = setup();
    assert!(study_inputs_hash(s.project(), StudyId(999)).is_none());
}

fn steel() -> Material {
    Material {
        id: MaterialId(0),
        name: "Steel".into(),
        youngs_modulus: 200_000.0,
        poisson_ratio: 0.3,
        density: 7.85e-9,
        yield_strength: Some(250.0),
        ultimate_strength: None,
        notes: String::new(),
        source: MaterialSource::User,
    }
}

#[test]
fn hash_sees_material_values_and_suppression_but_not_names() {
    let (mut s, study, part) = setup();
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
    let fix = s
        .apply(Command::AddFixture {
            study,
            name: "Base".into(),
            target: Target::Faces {
                part,
                faces: vec![FaceId(1)],
            },
            kind: FixtureKind::Fixed,
        })
        .unwrap()
        .created[0];
    let h0 = study_inputs_hash(s.project(), study).unwrap();

    // Renames of the material and the fixture do not count.
    s.apply(Command::Rename {
        id: mat.0,
        name: "Mild steel".into(),
    })
    .unwrap();
    s.apply(Command::Rename {
        id: fix,
        name: "Bottom".into(),
    })
    .unwrap();
    assert_eq!(study_inputs_hash(s.project(), study).unwrap(), h0);

    // Material values do.
    let mut stiffer = steel();
    stiffer.youngs_modulus = 210_000.0;
    s.apply(Command::UpdateMaterial {
        id: mat,
        material: stiffer,
    })
    .unwrap();
    assert_ne!(study_inputs_hash(s.project(), study).unwrap(), h0);
    s.undo();
    let mut stronger = steel();
    stronger.yield_strength = Some(300.0);
    s.apply(Command::UpdateMaterial {
        id: mat,
        material: stronger,
    })
    .unwrap();
    assert_ne!(study_inputs_hash(s.project(), study).unwrap(), h0);
    s.undo();
    assert_eq!(study_inputs_hash(s.project(), study).unwrap(), h0);

    // Suppression does.
    s.apply(Command::SetSuppressed {
        id: fix,
        suppressed: true,
    })
    .unwrap();
    assert_ne!(study_inputs_hash(s.project(), study).unwrap(), h0);
}

#[test]
fn hash_follows_used_face_groups_only() {
    let (mut s, study, part) = setup();
    let used = FaceGroupId(
        s.apply(Command::AddFaceGroup {
            name: "Used".into(),
            part,
            faces: vec![FaceId(1)],
        })
        .unwrap()
        .created[0],
    );
    let unused = FaceGroupId(
        s.apply(Command::AddFaceGroup {
            name: "Unused".into(),
            part,
            faces: vec![FaceId(1)],
        })
        .unwrap()
        .created[0],
    );
    s.apply(Command::AddLoad {
        study,
        name: "Push".into(),
        target: Target::FaceGroup { group: used },
        kind: LoadKind::Pressure { value: 1.0 },
    })
    .unwrap();
    let h0 = study_inputs_hash(s.project(), study).unwrap();
    s.apply(Command::SetFaceGroupFaces {
        id: unused,
        faces: vec![],
    })
    .unwrap();
    assert_eq!(study_inputs_hash(s.project(), study).unwrap(), h0);
    s.apply(Command::SetFaceGroupFaces {
        id: used,
        faces: vec![],
    })
    .unwrap();
    assert_ne!(study_inputs_hash(s.project(), study).unwrap(), h0);
}
