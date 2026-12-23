//! Acceptance tests for commands and the session (issue #6).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use simplesim_core::*;

fn face(id: u32) -> Face {
    Face {
        id: FaceId(id),
        kind: FaceKind::Plane,
        area: 100.0,
        centroid: Vec3::new(id as f64, 0.0, 0.0),
        normal: Some(Vec3::new(0.0, 0.0, 1.0)),
        axis: None,
        radius: None,
        fingerprint: format!("plane-{id}"),
    }
}

fn steel() -> Material {
    Material {
        orthotropic: None,
        id: MaterialId(0),
        name: "Steel".into(),
        youngs_modulus: 200_000.0,
        poisson_ratio: 0.3,
        density: 7.85e-9,
        yield_strength: Some(250.0),
        ultimate_strength: None,
        compressive_strength: None,
        notes: String::new(),
        source: MaterialSource::User,
    }
}

fn add_part() -> Command {
    Command::AddPart {
        name: "Bracket".into(),
        step: StepFile::new("bracket.step", b"STEP DATA".to_vec()),
        faces: vec![face(1), face(2), face(3)],
        edges: Vec::new(),
    }
}

fn faces_target(part: PartId, f: u32) -> Target {
    Target::Faces {
        part,
        faces: vec![FaceId(f)],
    }
}

fn axes() -> InPlaneAxes {
    InPlaneAxes {
        u: Vec3::new(1.0, 0.0, 0.0),
        v: Vec3::new(0.0, 1.0, 0.0),
    }
}

fn section_source() -> SectionSource {
    SectionSource::Plane {
        origin: Vec3::default(),
        normal: Vec3::new(0.0, 0.0, 1.0),
    }
}

fn new_study(name: &str, part: PartId) -> Command {
    Command::NewStudy {
        name: name.into(),
        dimension: Dimension::Solid3d,
        part: Some(part),
        section: None,
    }
}

/// A session with one part (id 1), one material (2), studies A (3) and B (8).
fn base() -> Session {
    let mut s = Session::new(Project::new("Test"));
    s.apply(add_part()).unwrap();
    s.apply(Command::AddMaterial { material: steel() }).unwrap();
    s.apply(new_study("Static 1", PartId(1))).unwrap();
    s.apply(new_study("Static 2", PartId(1))).unwrap();
    s
}

const PART: PartId = PartId(1);
const MAT: MaterialId = MaterialId(2);
const A: StudyId = StudyId(3);
const B: StudyId = StudyId(8);

fn fixed(s: &mut Session, study: StudyId, name: &str) -> FixtureId {
    let o = s
        .apply(Command::AddFixture {
            study,
            name: name.into(),
            target: faces_target(PART, 1),
            kind: FixtureKind::Fixed,
        })
        .unwrap();
    FixtureId(o.created[0])
}

#[test]
fn base_ids_are_as_documented() {
    let s = base();
    assert_eq!(s.project().parts[0].id, PART);
    assert_eq!(s.project().materials[0].id, MAT);
    assert_eq!(s.project().studies[0].id, A);
    assert_eq!(s.project().studies[1].id, B);
    assert!(s.project().validate().is_empty());
}

/// Every command, in a sequence that builds up a rich project. After each one:
/// undo restores a project equal to the one before, redo one equal to the one after.
#[test]
fn every_command_undoes_and_redoes() {
    let mut s = base();
    let sec = SectionId(s.project().next_id);
    let group = EdgeGroupId(sec.0 + 1);
    let fg = FaceGroupId(group.0 + 1);
    let fixture = FixtureId(fg.0 + 1);
    let load = LoadId(fixture.0 + 1);
    let cmds: Vec<Command> = vec![
        Command::SetProjectName { name: "New".into() },
        Command::SetDisplayUnits {
            units: DisplayUnits::Si,
        },
        Command::ReplacePartGeometry {
            part: PART,
            step: StepFile::new("bracket-v2.step", b"NEW STEP DATA".to_vec()),
            faces: vec![face(1), face(2), face(3)],
            sections: vec![],
            edges: Vec::new(),
        },
        Command::AddSection {
            name: "Cut".into(),
            part: PART,
            source: section_source(),
            axes: axes(),
            axis: None,
            edges: vec![],
        },
        Command::AddEdgeGroup {
            name: "Edges".into(),
            section: sec,
            edges: vec![EdgeId(1)],
        },
        Command::AddFaceGroup {
            name: "Faces".into(),
            part: PART,
            faces: vec![FaceId(1)],
        },
        Command::AddFixture {
            study: A,
            name: "Base".into(),
            target: Target::FaceGroup { group: fg },
            kind: FixtureKind::Fixed,
        },
        Command::AddLoad {
            study: A,
            name: "Push".into(),
            target: faces_target(PART, 2),
            kind: LoadKind::Pressure {
                value: simplesim_core::Magnitude::Value(1.5),
            },
        },
        Command::SetFaceGroupFaces {
            id: fg,
            faces: vec![FaceId(1), FaceId(3)],
        },
        Command::UpdateFixture {
            id: fixture,
            name: "Base 2".into(),
            target: faces_target(PART, 3),
            kind: FixtureKind::Roller,
        },
        Command::UpdateLoad {
            id: load,
            name: "Push 2".into(),
            target: faces_target(PART, 3),
            kind: LoadKind::Pressure {
                value: simplesim_core::Magnitude::Value(2.0),
            },
        },
        Command::SetSuppressed {
            id: fixture.0,
            suppressed: true,
        },
        Command::SetSuppressed {
            id: load.0,
            suppressed: true,
        },
        Command::Rename {
            id: A.0,
            name: "Renamed".into(),
        },
        Command::UpdateMaterial {
            id: MAT,
            material: Material {
                name: "Steel 2".into(),
                ..steel()
            },
        },
        Command::SetStudyMaterial {
            study: A,
            material: Some(MAT),
        },
        Command::SetMeshSettings {
            study: A,
            settings: MeshSettings {
                element: ElementOrder::Quadratic,
                ..MeshSettings::default()
            },
        },
        Command::SetEdgeGroupEdges {
            id: group,
            edges: vec![EdgeId(1), EdgeId(2)],
        },
        Command::UpdateSection {
            id: sec,
            source: section_source(),
            axes: axes(),
            axis: Some(Axis {
                origin: Vec3::default(),
                direction: Vec3::new(0.0, 1.0, 0.0),
            }),
            edges: vec![],
        },
        Command::SetStudyDimension {
            study: B,
            dimension: Dimension::PlaneStrain,
            section: Some(sec),
        },
        Command::SetStudyDimension {
            study: B,
            dimension: Dimension::Solid3d,
            section: None,
        },
        Command::SetStudyPart {
            study: B,
            part: None,
        },
        Command::LinkCell {
            from_study: A,
            to_study: B,
            cell: CellKind::Fixtures,
        },
        Command::UnlinkCell {
            study: B,
            cell: CellKind::Fixtures,
        },
        Command::CopyCell {
            from_study: A,
            to_study: B,
            cell: CellKind::Loads,
        },
        Command::LinkCell {
            from_study: A,
            to_study: B,
            cell: CellKind::Geometry,
        },
        Command::Delete { id: fixture.0 },
        Command::Delete { id: load.0 },
        Command::Delete { id: group.0 },
        Command::Delete { id: fg.0 },
        Command::Delete { id: B.0 },
    ];
    for cmd in cmds {
        let before = s.project().clone();
        let out = s.apply(cmd.clone());
        let out = out.unwrap_or_else(|e| panic!("{cmd:?} failed: {e}"));
        assert!(!out.description.is_empty());
        let after = s.project().clone();
        assert_ne!(before, after, "{cmd:?} changed nothing");
        assert!(after.validate().is_empty());
        assert_eq!(s.undo().as_deref(), Some(out.description.as_str()));
        assert_eq!(s.project(), &before, "undo of {cmd:?}");
        assert_eq!(s.redo().as_deref(), Some(out.description.as_str()));
        assert_eq!(s.project(), &after, "redo of {cmd:?}");
    }
}

#[test]
fn add_part_stores_faces_and_bytes() {
    let mut s = Session::new(Project::new("T"));
    let o = s.apply(add_part()).unwrap();
    let p = &s.project().parts[0];
    assert_eq!(o.created, vec![p.id.0]);
    assert_eq!(p.faces.len(), 3);
    assert_eq!(p.step.bytes.as_slice(), b"STEP DATA");
}

#[test]
fn new_study_creates_its_cells() {
    let s = base();
    let p = s.project();
    let a = p.study(A).unwrap();
    assert_eq!(a.status, StudyStatus::NeedsReRun);
    assert_eq!(p.material_cells.len(), 2);
    assert_eq!(p.mesh_cells.len(), 2);
    assert_eq!(p.fixture_cells.len(), 2);
    assert_eq!(p.load_cells.len(), 2);
    assert_eq!(p.material_cell(a.material_cell).unwrap().name, "Material");
    assert_eq!(p.fixture_cell(a.fixture_cell).unwrap().name, "Fixtures");
}

#[test]
fn thousand_undos_and_redos() {
    let original = Project::new("Start");
    let mut s = Session::new(original.clone());
    for i in 0..1000 {
        s.apply(Command::SetProjectName {
            name: format!("Name {i}"),
        })
        .unwrap();
    }
    let last = s.project().clone();
    assert_eq!(s.history().count(), 1000);
    for _ in 0..1000 {
        assert!(s.undo().is_some());
    }
    assert!(!s.can_undo());
    assert_eq!(s.project(), &original);
    for _ in 0..1000 {
        assert!(s.redo().is_some());
    }
    assert!(!s.can_redo());
    assert_eq!(s.project(), &last);
}

#[test]
fn apply_after_undo_clears_redo() {
    let mut s = base();
    s.apply(Command::SetProjectName { name: "X".into() })
        .unwrap();
    s.undo();
    assert!(s.can_redo());
    assert_eq!(s.redo_description(), Some("Rename project to 'X'"));
    s.apply(Command::SetProjectName { name: "Y".into() })
        .unwrap();
    assert!(!s.can_redo());
    assert!(s.redo().is_none());
}

fn assert_refused(s: &mut Session, cmd: Command, expect: &str) {
    let before = s.project().clone();
    let depth = s.history().count();
    let err = s.apply(cmd).expect_err("should fail");
    assert!(
        err.to_string().contains(expect),
        "message was: {err}, wanted {expect}"
    );
    assert_eq!(s.project(), &before);
    assert_eq!(s.history().count(), depth);
}

#[test]
fn failing_commands_change_nothing() {
    let mut s = base();
    assert_refused(
        &mut s,
        Command::Delete { id: PART.0 },
        "Part 'Bracket' is used by study 'Static 1' and study 'Static 2'. Delete those studies first.",
    );
    assert_refused(
        &mut s,
        Command::Delete { id: 999 },
        "There is no item with id 999.",
    );
    assert_refused(
        &mut s,
        Command::AddLoad {
            study: StudyId(999),
            name: "x".into(),
            target: Target::Body,
            kind: LoadKind::standard_gravity(),
        },
        "There is no study with id 999.",
    );
    // 3D-only torque on a 2D study is caught by validation.
    s.apply(Command::AddSection {
        name: "Cut".into(),
        part: PART,
        source: section_source(),
        axes: axes(),
        axis: None,
        edges: vec![],
    })
    .unwrap();
    let sec = SectionId(s.project().next_id - 1);
    s.apply(Command::SetStudyDimension {
        study: B,
        dimension: Dimension::PlaneStrain,
        section: Some(sec),
    })
    .unwrap();
    assert_refused(
        &mut s,
        Command::AddLoad {
            study: B,
            name: "Twist".into(),
            target: Target::Body,
            kind: LoadKind::Torque {
                value: 1.0,
                axis: Axis {
                    origin: Vec3::default(),
                    direction: Vec3::new(0.0, 0.0, 1.0),
                },
            },
        },
        "only works in 3D",
    );
    assert_refused(
        &mut s,
        Command::AddFixture {
            study: B,
            name: "Wrong".into(),
            target: faces_target(PART, 1),
            kind: FixtureKind::Fixed,
        },
        "is 2D and needs edges",
    );
    assert_refused(
        &mut s,
        Command::UnlinkCell {
            study: A,
            cell: CellKind::Mesh,
        },
        "This cell is not linked.",
    );
    assert_refused(
        &mut s,
        Command::LinkCell {
            from_study: A,
            to_study: A,
            cell: CellKind::Mesh,
        },
        "two different studies",
    );
}

#[test]
fn delete_names_every_user() {
    let mut s = base();
    let fg = s
        .apply(Command::AddFaceGroup {
            name: "Faces".into(),
            part: PART,
            faces: vec![FaceId(1)],
        })
        .unwrap()
        .created[0];
    s.apply(Command::AddLoad {
        study: A,
        name: "Push".into(),
        target: Target::FaceGroup {
            group: FaceGroupId(fg),
        },
        kind: LoadKind::Pressure {
            value: simplesim_core::Magnitude::Value(1.0),
        },
    })
    .unwrap();
    assert_refused(
        &mut s,
        Command::Delete { id: fg },
        "Face group 'Faces' is used by load 'Push'.",
    );
    s.apply(Command::SetStudyMaterial {
        study: A,
        material: Some(MAT),
    })
    .unwrap();
    assert_refused(
        &mut s,
        Command::Delete { id: MAT.0 },
        "Material 'Steel' is used by material cell 'Material'.",
    );
}

#[test]
fn delete_study_removes_only_its_own_cells() {
    let mut s = base();
    s.apply(Command::LinkCell {
        from_study: A,
        to_study: B,
        cell: CellKind::Mesh,
    })
    .unwrap();
    // B's old mesh cell is gone; A and B share one.
    assert_eq!(s.project().mesh_cells.len(), 1);
    s.apply(Command::Delete { id: B.0 }).unwrap();
    assert_eq!(s.project().mesh_cells.len(), 1, "shared cell stays");
    assert_eq!(s.project().material_cells.len(), 1);
    assert_eq!(s.project().fixture_cells.len(), 1);
    assert_eq!(s.project().load_cells.len(), 1);
    s.apply(Command::Delete { id: A.0 }).unwrap();
    assert!(s.project().mesh_cells.is_empty());
    assert!(s.project().validate().is_empty());
}

#[test]
fn delete_fixture_removes_it_from_its_cell() {
    let mut s = base();
    let f = fixed(&mut s, A, "Base");
    s.apply(Command::Delete { id: f.0 }).unwrap();
    assert!(
        s.project()
            .fixture_cells
            .iter()
            .all(|c| c.fixtures.is_empty())
    );
}

#[test]
fn link_copy_unlink() {
    let mut s = base();
    let orphan = s.project().study(B).unwrap().fixture_cell;
    s.apply(Command::LinkCell {
        from_study: A,
        to_study: B,
        cell: CellKind::Fixtures,
    })
    .unwrap();
    // The orphaned cell is removed and the project is still valid.
    assert!(s.project().fixture_cell(orphan).is_none());
    assert!(s.project().validate().is_empty());
    assert_eq!(
        s.project().study(A).unwrap().fixture_cell,
        s.project().study(B).unwrap().fixture_cell
    );
    // Adding via A shows up in B.
    let f = fixed(&mut s, A, "Base");
    let b = s.project().study(B).unwrap();
    let cell = s.project().fixture_cell(b.fixture_cell).unwrap();
    assert!(cell.fixtures.iter().any(|x| x.id == f));
    assert_eq!(b.status, StudyStatus::NeedsReRun);
    assert_eq!(
        s.project().study(A).unwrap().status,
        StudyStatus::NeedsReRun
    );

    // Unlink B: independent copy with new ids.
    let o = s
        .apply(Command::UnlinkCell {
            study: B,
            cell: CellKind::Fixtures,
        })
        .unwrap();
    assert_eq!(o.created.len(), 2, "new cell plus one new fixture");
    let a_cell = s.project().study(A).unwrap().fixture_cell;
    let b_cell = s.project().study(B).unwrap().fixture_cell;
    assert_ne!(a_cell, b_cell);
    fixed(&mut s, A, "Only A");
    assert_eq!(s.project().fixture_cell(a_cell).unwrap().fixtures.len(), 2);
    assert_eq!(s.project().fixture_cell(b_cell).unwrap().fixtures.len(), 1);
    assert_ne!(
        s.project().fixture_cell(b_cell).unwrap().fixtures[0].id,
        f,
        "copied fixture gets a new id"
    );

    // Copy loads: independent from the start.
    s.apply(Command::AddLoad {
        study: A,
        name: "Push".into(),
        target: faces_target(PART, 2),
        kind: LoadKind::Pressure {
            value: simplesim_core::Magnitude::Value(1.0),
        },
    })
    .unwrap();
    s.apply(Command::CopyCell {
        from_study: A,
        to_study: B,
        cell: CellKind::Loads,
    })
    .unwrap();
    let al = s.project().study(A).unwrap().load_cell;
    let bl = s.project().study(B).unwrap().load_cell;
    assert_ne!(al, bl);
    assert_eq!(s.project().load_cell(bl).unwrap().loads.len(), 1);
    assert_eq!(
        s.project().load_cells.len(),
        2,
        "B's old load cell was removed"
    );
    assert!(s.project().validate().is_empty());
    // Geometry cannot be copied.
    assert_refused(
        &mut s,
        Command::CopyCell {
            from_study: A,
            to_study: B,
            cell: CellKind::Geometry,
        },
        "Use link instead",
    );
}

#[test]
fn status_rules() {
    // Studies start at NeedsReRun; a freshly loaded project could be UpToDate, so edit
    // the data directly to set up the test.
    fn all_up_to_date(s: &mut Session) {
        let mut p = s.project().clone();
        for st in &mut p.studies {
            st.status = StudyStatus::UpToDate;
        }
        *s = Session::new(p);
    }
    let mut s = base();
    all_up_to_date(&mut s);
    // Renames leave status alone.
    s.apply(Command::Rename {
        id: A.0,
        name: "Z".into(),
    })
    .unwrap();
    s.apply(Command::SetProjectName { name: "Q".into() })
        .unwrap();
    assert!(
        s.project()
            .studies
            .iter()
            .all(|x| x.status == StudyStatus::UpToDate)
    );
    // A fixture change affects only studies using that cell.
    let f = fixed(&mut s, A, "Base");
    assert_eq!(
        s.project().study(A).unwrap().status,
        StudyStatus::NeedsReRun
    );
    assert_eq!(s.project().study(B).unwrap().status, StudyStatus::UpToDate);
    all_up_to_date(&mut s);
    // Suppress counts.
    s.apply(Command::SetSuppressed {
        id: f.0,
        suppressed: true,
    })
    .unwrap();
    assert_eq!(
        s.project().study(A).unwrap().status,
        StudyStatus::NeedsReRun
    );
    all_up_to_date(&mut s);
    // A material edit affects studies whose material cell uses it.
    s.apply(Command::SetStudyMaterial {
        study: B,
        material: Some(MAT),
    })
    .unwrap();
    all_up_to_date(&mut s);
    s.apply(Command::UpdateMaterial {
        id: MAT,
        material: steel(),
    })
    .unwrap();
    assert_eq!(
        s.project().study(B).unwrap().status,
        StudyStatus::NeedsReRun
    );
    assert_eq!(s.project().study(A).unwrap().status, StudyStatus::UpToDate);
}

fn script() -> Vec<Command> {
    vec![
        add_part(),
        Command::AddMaterial { material: steel() },
        new_study("S1", PartId(1)),
        new_study("S2", PartId(1)),
        Command::AddFixture {
            study: StudyId(3),
            name: "F".into(),
            target: faces_target(PartId(1), 1),
            kind: FixtureKind::Fixed,
        },
        Command::CopyCell {
            from_study: StudyId(3),
            to_study: StudyId(8),
            cell: CellKind::Fixtures,
        },
    ]
}

#[test]
fn ids_are_deterministic() {
    let run = || {
        let mut s = Session::new(Project::new("D"));
        for c in script() {
            s.apply(c).unwrap();
        }
        s
    };
    let (a, b) = (run(), run());
    assert_eq!(a.project(), b.project());
}

#[test]
fn undo_redo_gives_the_same_fixture_id() {
    let mut s = base();
    let o = s
        .apply(Command::AddFixture {
            study: A,
            name: "F".into(),
            target: faces_target(PART, 1),
            kind: FixtureKind::Fixed,
        })
        .unwrap();
    s.undo();
    s.redo();
    let cell = s.project().study(A).unwrap().fixture_cell;
    let fixtures = &s.project().fixture_cell(cell).unwrap().fixtures;
    assert_eq!(fixtures[0].id.0, o.created[0]);
}

fn every_variant() -> Vec<Command> {
    let step = StepFile::new("a.step", vec![1, 2, 3]);
    vec![
        Command::SetProjectName { name: "n".into() },
        Command::SetDisplayUnits {
            units: DisplayUnits::MmNMpa,
        },
        Command::AddPart {
            name: "p".into(),
            step: step.clone(),
            faces: vec![face(1)],
            edges: Vec::new(),
        },
        Command::ReplacePartGeometry {
            part: PartId(1),
            step,
            faces: vec![face(1)],
            edges: Vec::new(),
            sections: vec![SectionEdges {
                section: SectionId(4),
                edges: vec![edge(1, "a")],
            }],
        },
        Command::Rename {
            id: 1,
            name: "n".into(),
        },
        Command::Delete { id: 1 },
        Command::SetSuppressed {
            id: 1,
            suppressed: true,
        },
        Command::AddFaceGroup {
            name: "g".into(),
            part: PartId(1),
            faces: vec![FaceId(1)],
        },
        Command::SetFaceGroupFaces {
            id: FaceGroupId(1),
            faces: vec![],
        },
        Command::AddMaterial { material: steel() },
        Command::UpdateMaterial {
            id: MaterialId(1),
            material: steel(),
        },
        new_study("s", PartId(1)),
        Command::SetStudyDimension {
            study: A,
            dimension: Dimension::PlaneStress { thickness: 2.0 },
            section: Some(SectionId(4)),
        },
        Command::SetStudyPart {
            study: A,
            part: None,
        },
        Command::SetStudyMaterial {
            study: A,
            material: Some(MAT),
        },
        Command::SetMeshSettings {
            study: A,
            settings: MeshSettings::default(),
        },
        Command::AddFixture {
            study: A,
            name: "f".into(),
            target: Target::Body,
            kind: FixtureKind::Fixed,
        },
        Command::UpdateFixture {
            id: FixtureId(1),
            name: "f".into(),
            target: Target::Body,
            kind: FixtureKind::Roller,
        },
        Command::AddLoad {
            study: A,
            name: "l".into(),
            target: Target::Body,
            kind: LoadKind::standard_gravity(),
        },
        Command::UpdateLoad {
            id: LoadId(1),
            name: "l".into(),
            target: Target::Body,
            kind: LoadKind::Pressure {
                value: simplesim_core::Magnitude::Value(1.0),
            },
        },
        Command::AddSection {
            name: "s".into(),
            part: PART,
            source: section_source(),
            axes: axes(),
            axis: None,
            edges: vec![],
        },
        Command::UpdateSection {
            id: SectionId(1),
            source: section_source(),
            axes: axes(),
            axis: None,
            edges: vec![],
        },
        Command::AddEdgeGroup {
            name: "e".into(),
            section: SectionId(1),
            edges: vec![EdgeId(1)],
        },
        Command::SetEdgeGroupEdges {
            id: EdgeGroupId(1),
            edges: vec![],
        },
        Command::LinkCell {
            from_study: A,
            to_study: B,
            cell: CellKind::Fixtures,
        },
        Command::CopyCell {
            from_study: A,
            to_study: B,
            cell: CellKind::Loads,
        },
        Command::UnlinkCell {
            study: A,
            cell: CellKind::Geometry,
        },
    ]
}

#[test]
fn commands_round_trip_with_snake_case_tag() {
    let cmds = every_variant();
    assert_eq!(cmds.len(), 27, "one per Command variant");
    for c in cmds {
        let json = serde_json::to_string(&c).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        let tag = value["command"].as_str().expect("tagged");
        assert!(
            tag.chars().all(|ch| ch.is_ascii_lowercase() || ch == '_'),
            "tag {tag} is not snake_case"
        );
        let back: Command = serde_json::from_str(&json).unwrap();
        // `bytes` is not serialized, so compare the JSON forms.
        assert_eq!(serde_json::to_string(&back).unwrap(), json);
    }
    let f = Command::AddFixture {
        study: A,
        name: "f".into(),
        target: Target::Body,
        kind: FixtureKind::Fixed,
    };
    assert!(
        serde_json::to_string(&f)
            .unwrap()
            .contains("\"command\":\"add_fixture\"")
    );
}

#[test]
fn deserialized_add_part_has_no_bytes() {
    let json = serde_json::to_string(&add_part()).unwrap();
    let Command::AddPart { step, .. } = serde_json::from_str(&json).unwrap() else {
        panic!("wrong variant");
    };
    assert!(step.bytes.is_empty());
    assert_eq!(step.file_name, "bracket.step");
}

#[test]
fn is_modified_follows_the_undo_position() {
    let mut s = Session::new(Project::new("M"));
    assert!(!s.is_modified());
    s.apply(Command::SetProjectName { name: "a".into() })
        .unwrap();
    assert!(s.is_modified());
    s.mark_saved();
    assert!(!s.is_modified());
    s.apply(Command::SetProjectName { name: "b".into() })
        .unwrap();
    assert!(s.is_modified());
    s.undo();
    assert!(!s.is_modified());
    s.undo();
    assert!(s.is_modified());
    s.redo();
    assert!(!s.is_modified());
    // Saved state lost once a different command replaces it in the redo branch.
    s.undo();
    s.apply(Command::SetProjectName { name: "c".into() })
        .unwrap();
    s.undo();
    assert!(s.is_modified());
}

#[test]
fn descriptions_are_plain_english() {
    let s = base();
    let mut all = every_variant();
    all.push(Command::SetSuppressed {
        id: 1,
        suppressed: false,
    });
    for c in &all {
        let d = c.description();
        assert!(!d.is_empty());
        for bad in [
            "Id(", "Id ", "Some(", "None", "{", "}", "::", "Fixed", "Solid3d",
        ] {
            assert!(!d.contains(bad), "'{d}' contains '{bad}'");
        }
        let named = c.describe_in(s.project());
        assert!(!named.contains("Id("), "{named}");
    }
    let add = Command::AddFixture {
        study: A,
        name: "Base".into(),
        target: Target::Body,
        kind: FixtureKind::Fixed,
    };
    assert_eq!(add.description(), "Add fixture 'Base'");
    let del = Command::Delete { id: A.0 };
    assert_eq!(del.describe_in(s.project()), "Delete study 'Static 1'");
    assert_eq!(del.description(), "Delete item 3");
}

#[test]
fn a_group_undoes_and_redoes_as_one_step() {
    let mut s = Session::new(Project::new("P"));
    let (part, study) = s
        .apply_group("Import part 'Bracket'", |g| {
            let part = PartId(g.apply(add_part())?.created[0]);
            let study = StudyId(
                g.apply(Command::NewStudy {
                    name: "Study 1".into(),
                    dimension: Dimension::Solid3d,
                    part: Some(part),
                    section: None,
                })?
                .created[0],
            );
            assert!(g.project().part(part).is_some());
            Ok((part, study))
        })
        .unwrap();
    let after = s.project().clone();
    assert_eq!(s.undo_description(), Some("Import part 'Bracket'"));
    assert!(s.is_modified());
    assert_eq!(s.undo().as_deref(), Some("Import part 'Bracket'"));
    assert!(s.project().parts.is_empty() && s.project().studies.is_empty());
    assert!(!s.can_undo());
    assert!(!s.is_modified());
    assert_eq!(s.redo().as_deref(), Some("Import part 'Bracket'"));
    assert_eq!(s.project(), &after);
    assert_eq!(s.project().study(study).and_then(|st| st.part), Some(part));
    assert_eq!(s.history().count(), 2);
}

#[test]
fn a_failing_group_changes_nothing() {
    let mut s = Session::new(Project::new("P"));
    let before = s.project().clone();
    let r = s.apply_group("Broken", |g| {
        g.apply(add_part())?;
        g.apply(Command::SetStudyPart {
            study: StudyId(999),
            part: None,
        })
    });
    assert!(r.is_err());
    assert_eq!(s.project(), &before);
    assert!(!s.can_undo());
    // An empty group adds no undo step.
    s.apply_group("Nothing", |_| Ok(())).unwrap();
    assert!(!s.can_undo());
}

#[test]
fn commands_appended_to_the_newest_step_undo_and_redo_with_it() {
    let mut s = Session::new(Project::new("P"));
    let empty = s.project().clone();
    s.apply(add_part()).unwrap();
    s.mark_saved();
    let step = s.last_step();
    let study = |name: &str| Command::NewStudy {
        name: name.into(),
        dimension: Dimension::Solid3d,
        part: None,
        section: None,
    };
    // Not the newest step: nothing changes.
    assert!(!s.append_to_step(Some(0), vec![study("No")]).unwrap());
    assert!(s.append_to_step(step, vec![study("Added")]).unwrap());
    assert_eq!(s.project().studies.len(), 1);
    assert_eq!(s.undo_len(), 1);
    assert!(s.is_modified(), "no longer what was saved");
    let after = s.project().clone();
    s.undo();
    assert_eq!(s.project(), &empty);
    s.redo();
    assert_eq!(s.project(), &after);
    // The redo history stays when something is appended after an undo.
    s.apply(study("Second")).unwrap();
    s.undo();
    let step = s.last_step();
    assert!(s.append_to_step(step, vec![study("Third")]).unwrap());
    assert!(s.can_redo());
    // A refused command leaves the project alone.
    let before = s.project().clone();
    let bad = Command::SetStudyPart {
        study: StudyId(999),
        part: None,
    };
    assert!(s.append_to_step(s.last_step(), vec![bad]).is_err());
    assert_eq!(s.project(), &before);
}

#[test]
fn a_one_command_group_keeps_its_label_and_groups_track_saves_and_redo() {
    let mut s = Session::new(Project::new("P"));
    s.apply_group("Import part 'Bracket'", |g| g.apply(add_part()))
        .unwrap();
    s.undo();
    assert_eq!(s.redo_description(), Some("Import part 'Bracket'"));
    assert_eq!(s.redo().as_deref(), Some("Import part 'Bracket'"));
    assert_eq!(s.undo_description(), Some("Import part 'Bracket'"));

    // Saved, then a group: modified; undoing it: not modified.
    s.mark_saved();
    assert!(!s.is_modified());
    s.apply_group("Rename twice", |g| {
        g.apply(Command::SetProjectName { name: "A".into() })?;
        g.apply(Command::SetProjectName { name: "B".into() })
    })
    .unwrap();
    assert!(s.is_modified());
    s.undo();
    assert!(!s.is_modified());
    assert!(s.can_redo());

    // A new group clears the redo stack.
    s.apply_group("Rename", |g| {
        g.apply(Command::SetProjectName { name: "C".into() })
    })
    .unwrap();
    assert!(!s.can_redo());
    assert_eq!(s.project().name, "C");
}

// ---------------------------------------------------------------------------------
// 2D studies (issue #104).

fn edge(id: u32, fingerprint: &str) -> SectionEdge {
    SectionEdge {
        id: EdgeId(id),
        kind: EdgeKind::Line,
        length: 10.0,
        start: Vec3::new(0.0, 0.0, 0.0),
        end: Vec3::new(10.0, 0.0, 0.0),
        midpoint: Vec3::new(5.0, 0.0, 0.0),
        fingerprint: fingerprint.into(),
    }
}

fn new_study_2d(dimension: Dimension, edges: Vec<SectionEdge>) -> Command {
    Command::NewStudy2d {
        name: "Plane 1".into(),
        dimension,
        part: PART,
        section_name: "Cut 1".into(),
        source: section_source(),
        axes: axes(),
        axis: None,
        edges,
    }
}

#[test]
fn new_study_2d_is_one_undo_step() {
    let mut s = base();
    let before = s.project().clone();
    let first = before.next_id;
    let o = s
        .apply(new_study_2d(
            Dimension::PlaneStress { thickness: 2.0 },
            vec![edge(1, "a"), edge(2, "b")],
        ))
        .unwrap();
    assert_eq!(o.description, "Add study 'Plane 1'");
    assert_eq!(o.created, (first..first + 6).collect::<Vec<_>>());
    let after = s.project().clone();
    let sec = after.section(SectionId(o.created[0])).unwrap();
    assert_eq!(sec.name, "Cut 1");
    assert_eq!(sec.part, PART);
    assert_eq!(sec.edges.len(), 2);
    let st = after.study(StudyId(o.created[1])).unwrap();
    assert_eq!(st.section, Some(sec.id));
    assert_eq!(st.part, Some(PART));
    assert_eq!(st.dimension, Dimension::PlaneStress { thickness: 2.0 });
    assert_eq!(st.material_cell.0, o.created[2]);
    assert_eq!(st.load_cell.0, o.created[5]);
    assert!(after.validate().is_empty());

    assert_eq!(s.undo().as_deref(), Some("Add study 'Plane 1'"));
    assert_eq!(s.project(), &before);
    s.redo().unwrap();
    assert_eq!(s.project(), &after);
}

#[test]
fn new_study_2d_is_refused_for_3d() {
    let mut s = base();
    assert_refused(
        &mut s,
        new_study_2d(Dimension::Solid3d, vec![]),
        "A 2D study needs a 2D type: plane stress, plane strain or axisymmetric.",
    );
}

#[test]
fn new_study_2d_axisymmetric_needs_good_axes() {
    let mut s = base();
    // Axis along v (Y) in the Z = 0 section plane: fine.
    let mut cmd = new_study_2d(Dimension::Axisymmetric, vec![]);
    if let Command::NewStudy2d { axis, .. } = &mut cmd {
        *axis = Some(Axis {
            origin: Vec3::default(),
            direction: Vec3::new(0.0, 2.0, 0.0),
        });
    }
    s.apply(cmd.clone()).unwrap();
    // Axis along u: refused.
    if let Command::NewStudy2d { axis, .. } = &mut cmd {
        *axis = Some(Axis {
            origin: Vec3::default(),
            direction: Vec3::new(1.0, 0.0, 0.0),
        });
    }
    assert_refused(
        &mut s,
        cmd,
        "the symmetry axis must point along the second in-plane direction (v)",
    );
}

/// A 2D study on a section with edges a, b, c (ids 1, 2, 3), a fixture on edge a,
/// a load on edge c and an edge group {b, c}. Returns (session, section, group).
fn two_d_setup() -> (Session, SectionId, EdgeGroupId, StudyId) {
    let mut s = base();
    let o = s
        .apply(new_study_2d(
            Dimension::PlaneStrain,
            vec![edge(1, "a"), edge(2, "b"), edge(3, "c")],
        ))
        .unwrap();
    let sec = SectionId(o.created[0]);
    let study = StudyId(o.created[1]);
    let g = s
        .apply(Command::AddEdgeGroup {
            name: "Bore".into(),
            section: sec,
            edges: vec![EdgeId(2), EdgeId(3)],
        })
        .unwrap();
    let group = EdgeGroupId(g.created[0]);
    s.apply(Command::AddFixture {
        study,
        name: "Fixed 1".into(),
        target: Target::Edges {
            section: sec,
            edges: vec![EdgeId(1)],
        },
        kind: FixtureKind::Fixed,
    })
    .unwrap();
    s.apply(Command::AddLoad {
        study,
        name: "Push".into(),
        target: Target::Edges {
            section: sec,
            edges: vec![EdgeId(3)],
        },
        kind: LoadKind::Pressure {
            value: simplesim_core::Magnitude::Value(1.0),
        },
    })
    .unwrap();
    (s, sec, group, study)
}

fn update_section(sec: SectionId, edges: Vec<SectionEdge>) -> Command {
    Command::UpdateSection {
        id: sec,
        source: section_source(),
        axes: axes(),
        axis: None,
        edges,
    }
}

#[test]
fn update_section_remaps_edges_by_fingerprint() {
    let (mut s, sec, group, study) = two_d_setup();
    let before = s.project().clone();
    s.apply(update_section(
        sec,
        vec![edge(10, "c"), edge(11, "a"), edge(12, "b"), edge(13, "new")],
    ))
    .unwrap();
    let p = s.project();
    assert_eq!(p.section(sec).unwrap().edges.len(), 4);
    assert_eq!(
        p.edge_group(group).unwrap().edges,
        vec![EdgeId(12), EdgeId(10)]
    );
    let st = p.study(study).unwrap();
    let fixture = &p.fixture_cell(st.fixture_cell).unwrap().fixtures[0];
    assert_eq!(
        fixture.target,
        Target::Edges {
            section: sec,
            edges: vec![EdgeId(11)]
        }
    );
    let load = &p.load_cell(st.load_cell).unwrap().loads[0];
    assert_eq!(
        load.target,
        Target::Edges {
            section: sec,
            edges: vec![EdgeId(10)]
        }
    );
    assert!(p.validate().is_empty());
    s.undo();
    assert_eq!(s.project(), &before);
}

#[test]
fn update_section_refuses_and_names_users_of_lost_edges() {
    let (mut s, sec, _, _) = two_d_setup();
    // Edge "a" is gone: the fixture uses it.
    assert_refused(
        &mut s,
        update_section(sec, vec![edge(1, "b"), edge(2, "c")]),
        "Fixture 'Fixed 1' uses edges that the new 2D shape does not have. Change or delete it first.",
    );
    // Edge "c" is gone: the load and the edge group use it.
    let err = s
        .apply(update_section(sec, vec![edge(1, "a"), edge(2, "b")]))
        .unwrap_err()
        .to_string();
    assert!(err.contains("Load 'Push' uses edges that the new 2D shape does not have."));
    assert!(err.contains("Edge group 'Bore' uses edges that the new 2D shape does not have."));
    assert!(!err.contains("Fixed 1"));
}

#[test]
fn update_section_with_no_edges_clears_them_and_keeps_targets() {
    let (mut s, sec, group, _) = two_d_setup();
    s.apply(update_section(sec, vec![])).unwrap();
    let p = s.project();
    assert!(p.section(sec).unwrap().edges.is_empty());
    assert_eq!(
        p.edge_group(group).unwrap().edges,
        vec![EdgeId(2), EdgeId(3)]
    );
    // Once edges are known again, the old ids are kept where they exist.
    s.apply(update_section(
        sec,
        vec![edge(1, "x"), edge(2, "y"), edge(3, "z")],
    ))
    .unwrap();
    assert_eq!(
        s.project().edge_group(group).unwrap().edges,
        vec![EdgeId(2), EdgeId(3)]
    );
}

/// Commands appended while redo is kept take ids. Redo must still give back exactly the
/// undone state, not run its commands again on the shifted ids.
#[test]
fn redo_after_appended_commands_gives_back_the_same_state() {
    let mut s = Session::new(Project::new("P"));
    s.apply(add_part()).unwrap();
    let step_a = s.last_step();
    s.apply_group("Add and change", |g| {
        let id = MaterialId(g.apply(Command::AddMaterial { material: steel() })?.created[0]);
        let material = Material {
            name: "Changed".into(),
            ..steel()
        };
        g.apply(Command::UpdateMaterial { id, material })
    })
    .unwrap();
    s.mark_saved();
    let after_b = s.project().clone();
    s.undo();
    let other = Material {
        name: "Appended".into(),
        ..steel()
    };
    let command = Command::AddMaterial { material: other };
    assert!(s.append_to_step(step_a, vec![command]).unwrap());
    let after_a = s.project().clone();
    assert!(s.is_modified());
    for _ in 0..2 {
        assert_eq!(s.redo().as_deref(), Some("Add and change"));
        assert_eq!(s.project(), &after_b);
        assert!(!s.is_modified(), "the saved state again");
        s.undo();
        assert_eq!(s.project(), &after_a);
        assert!(s.is_modified());
    }
}
