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
