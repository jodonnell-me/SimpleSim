//! Acceptance tests for re-importing a changed CAD file (issue #121), with hand-made
//! faces. The same rules on real Gmsh parts are tested in `simplesim-mesh/tests/reimport.rs`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use simplesim_core::reimport::{MatchHow, plan};
use simplesim_core::*;

fn plane(id: u32, c: [f64; 3], n: [f64; 3], area: f64) -> Face {
    Face {
        id: FaceId(id),
        kind: FaceKind::Plane,
        area,
        centroid: Vec3::new(c[0], c[1], c[2]),
        normal: Some(Vec3::new(n[0], n[1], n[2])),
        axis: None,
        radius: None,
        fingerprint: format!("plane {c:?} {n:?} {area}"),
    }
}

fn hole(id: u32, x: f64, r: f64) -> Face {
    Face {
        id: FaceId(id),
        kind: FaceKind::Cylinder,
        area: 2.0 * std::f64::consts::PI * r * 10.0,
        centroid: Vec3::new(x, 25.0, 5.0),
        normal: None,
        axis: Some(Axis {
            origin: Vec3::new(x, 25.0, 0.0),
            direction: Vec3::new(0.0, 0.0, 1.0),
        }),
        radius: Some(r),
        fingerprint: format!("cylinder {x} {r}"),
    }
}

/// A 100 × 50 × 10 plate with an optional 20 mm hole at `hole_x`. Faces: 1 −X end,
/// 2 +X end, 3 −Y side, 4 +Y side, 5 bottom, 6 top, 7 hole. `first_id` shifts the ids,
/// as a CAD reader may number a changed file differently.
fn plate(hole_x: Option<f64>, first_id: u32) -> Vec<Face> {
    let a = 5000.0 - hole_x.map_or(0.0, |_| std::f64::consts::PI * 100.0);
    let cx = hole_x.map_or(50.0, |x| 50.0 - (x - 50.0) * 0.06);
    let mut v = vec![
        plane(1, [0.0, 25.0, 5.0], [-1.0, 0.0, 0.0], 500.0),
        plane(2, [100.0, 25.0, 5.0], [1.0, 0.0, 0.0], 500.0),
        plane(3, [50.0, 0.0, 5.0], [0.0, -1.0, 0.0], 1000.0),
        plane(4, [50.0, 50.0, 5.0], [0.0, 1.0, 0.0], 1000.0),
        plane(5, [cx, 25.0, 0.0], [0.0, 0.0, -1.0], a),
        plane(6, [cx, 25.0, 10.0], [0.0, 0.0, 1.0], a),
    ];
    if let Some(x) = hole_x {
        v.push(hole(7, x, 10.0));
    }
    for f in &mut v {
        f.id = FaceId(f.id.0 + first_id - 1);
    }
    v
}

const PART: PartId = PartId(1);

fn faces(ids: &[u32]) -> Target {
    Target::Faces {
        part: PART,
        faces: ids.iter().map(|i| FaceId(*i)).collect(),
    }
}

struct Setup {
    s: Session,
    study: StudyId,
    fixture: FixtureId,
    hole_load: LoadId,
    mixed_load: LoadId,
    group: FaceGroupId,
}

/// Part 1 (plate with hole at x = 50), study, a fixture on the −X end, a pressure on
/// the hole, a force on top + hole, and a face group with the hole.
fn setup() -> Setup {
    let mut s = Session::new(Project::new("Re-import"));
    s.apply(Command::AddPart {
        name: "Plate".into(),
        step: StepFile::new("plate.step", b"PLATE V1".to_vec()),
        faces: plate(Some(50.0), 1),
        edges: Vec::new(),
    })
    .unwrap();
    let study = StudyId(
        s.apply(Command::NewStudy {
            name: "Static 1".into(),
            dimension: Dimension::Solid3d,
            part: Some(PART),
            section: None,
        })
        .unwrap()
        .created[0],
    );
    let fixture = FixtureId(
        s.apply(Command::AddFixture {
            study,
            name: "Fixed end".into(),
            target: faces(&[1]),
            kind: FixtureKind::Fixed,
        })
        .unwrap()
        .created[0],
    );
    let hole_load = LoadId(
        s.apply(Command::AddLoad {
            study,
            name: "Pressure 1".into(),
            target: faces(&[7]),
            kind: LoadKind::Pressure {
                value: simplesim_core::Magnitude::Value(2.0),
            },
        })
        .unwrap()
        .created[0],
    );
    let mixed_load = LoadId(
        s.apply(Command::AddLoad {
            study,
            name: "Force 1".into(),
            target: faces(&[6, 7]),
            kind: LoadKind::Force {
                direction: ForceDirection::Normal { magnitude: 100.0 },
                distribution: ForceDistribution::Total,
            },
        })
        .unwrap()
        .created[0],
    );
    let group = FaceGroupId(
        s.apply(Command::AddFaceGroup {
            name: "Hole".into(),
            part: PART,
            faces: vec![FaceId(7)],
        })
        .unwrap()
        .created[0],
    );
    assert!(s.project().validate().is_empty());
    Setup {
        s,
        study,
        fixture,
        hole_load,
        mixed_load,
        group,
    }
}

fn replace(new_faces: Vec<Face>, bytes: &[u8]) -> Command {
    Command::ReplacePartGeometry {
        part: PART,
        step: StepFile::new("plate.step", bytes.to_vec()),
        faces: new_faces,
        sections: vec![],
        edges: Vec::new(),
    }
}

fn target_of_load(p: &Project, id: LoadId) -> Target {
    p.load_cells
        .iter()
        .flat_map(|c| &c.loads)
        .find(|l| l.id == id)
        .unwrap()
        .target
        .clone()
}

fn target_of_fixture(p: &Project, id: FixtureId) -> Target {
    p.fixture_cells
        .iter()
        .flat_map(|c| &c.fixtures)
        .find(|f| f.id == id)
        .unwrap()
        .target
        .clone()
}

#[test]
fn re_importing_the_identical_file_changes_nothing() {
    let Setup { mut s, .. } = setup();
    let before = s.project().clone();
    let report = plan(&before, PART, &any_step(), &plate(Some(50.0), 1), &[], &[]).unwrap();
    assert_eq!(report.matching.by_fingerprint(), 7);
    assert!(report.nothing_lost());
    assert_eq!(
        report.lines()[0],
        "7 of 7 faces found in the new file (7 unchanged, 0 found by position). \
         The new file has 7 faces."
    );
    s.apply(replace(plate(Some(50.0), 1), b"PLATE V1")).unwrap();
    assert_eq!(s.project(), &before);
}

#[test]
fn a_moved_hole_keeps_its_loads_under_new_ids() {
    let Setup {
        mut s,
        study,
        fixture,
        hole_load,
        mixed_load,
        group,
    } = setup();
    // Same plate, hole 5 mm along X, and the faces numbered from 11.
    let new = plate(Some(55.0), 11);
    let report = plan(s.project(), PART, &any_step(), &new, &[], &[]).unwrap();
    assert_eq!(report.matching.pairs.len(), 7);
    assert_eq!(report.matching.by_fingerprint(), 4);
    assert_eq!(report.matching.by_position(), 3);
    assert!(matches!(
        report.matching.pairs[&FaceId(7)],
        (FaceId(17), MatchHow::Nearest { distance }) if (distance - 5.0).abs() < 1e-9
    ));
    assert!(report.nothing_lost());

    s.apply(replace(new, b"PLATE V2")).unwrap();
    let p = s.project();
    assert_eq!(target_of_fixture(p, fixture), faces(&[11]));
    assert_eq!(target_of_load(p, hole_load), faces(&[17]));
    assert_eq!(target_of_load(p, mixed_load), faces(&[16, 17]));
    assert_eq!(p.face_group(group).unwrap().faces, vec![FaceId(17)]);
    assert_eq!(p.part(PART).unwrap().step.file_name, "plate.step");
    assert_eq!(p.part(PART).unwrap().faces.len(), 7);
    assert_eq!(p.study(study).unwrap().status, StudyStatus::NeedsReRun);
    assert!(p.validate().is_empty(), "{:?}", p.validate());
    assert!(p.warnings().is_empty());
}

#[test]
fn a_removed_hole_is_reported_lost_and_flagged_never_deleted() {
    let Setup {
        mut s,
        fixture,
        hole_load,
        mixed_load,
        group,
        ..
    } = setup();
    let new = plate(None, 1);
    let report = plan(s.project(), PART, &any_step(), &new, &[], &[]).unwrap();
    assert_eq!(report.matching.pairs.len(), 6);
    let lines = report.lines();
    assert_eq!(
        lines,
        vec![
            "6 of 7 faces found in the new file (4 unchanged, 2 found by position). \
             The new file has 6 faces."
                .to_string(),
            "Face group 'Hole' lost all its faces (was a round hole or pin, 20 mm across). \
             It is kept and marked \"needs faces\": pick its faces again or delete it."
                .to_string(),
            "Load 'Pressure 1' lost all its faces (was a round hole or pin, 20 mm across). \
             It is kept and marked \"needs faces\": pick its faces again or delete it."
                .to_string(),
            "Load 'Force 1' lost 1 of its 2 faces (was a round hole or pin, 20 mm across)."
                .to_string(),
        ]
    );

    s.apply(replace(new, b"PLATE NO HOLE")).unwrap();
    let p = s.project();
    assert_eq!(target_of_fixture(p, fixture), faces(&[1]));
    assert_eq!(target_of_load(p, hole_load), faces(&[]));
    assert_eq!(target_of_load(p, mixed_load), faces(&[6]));
    assert!(p.face_group(group).unwrap().faces.is_empty());
    assert!(p.validate().is_empty(), "still valid, so it can be saved");
    let warnings: Vec<String> = p.warnings().into_iter().map(|x| x.message).collect();
    assert_eq!(
        warnings,
        vec![
            "Face group 'Hole' needs faces: it has none. Pick its faces again, or delete it.",
            "Load 'Pressure 1' needs faces: it has none. Pick its faces again, or delete it.",
        ]
    );

    // A suppressed (switched-off) load is not checked before a run, so it is not listed.
    s.apply(Command::SetSuppressed {
        id: hole_load.0,
        suppressed: true,
    })
    .unwrap();
    let warnings: Vec<String> = s
        .project()
        .warnings()
        .into_iter()
        .map(|x| x.message)
        .collect();
    assert_eq!(
        warnings,
        vec!["Face group 'Hole' needs faces: it has none. Pick its faces again, or delete it."]
    );
}

#[test]
fn undo_restores_the_old_geometry_and_targets() {
    let Setup { mut s, .. } = setup();
    let before = s.project().clone();
    let out = s.apply(replace(plate(None, 3), b"PLATE NO HOLE")).unwrap();
    assert_eq!(out.description, "Replace the CAD file of part 'Plate'");
    assert_ne!(s.project(), &before);
    assert_eq!(s.undo().as_deref(), Some(out.description.as_str()));
    assert_eq!(s.project(), &before);
    assert_eq!(&**s.project().part(PART).unwrap().step.bytes, b"PLATE V1");
    s.redo();
    assert_eq!(
        &**s.project().part(PART).unwrap().step.bytes,
        b"PLATE NO HOLE"
    );
}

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

/// Adds a plane-strain study on a section cut on the top face (6) with edges a, b, c
/// and a fixture on edge b.
fn add_face_section(s: &mut Session) -> (SectionId, FixtureId) {
    let o = s
        .apply(Command::NewStudy2d {
            name: "Slice".into(),
            dimension: Dimension::PlaneStrain,
            part: PART,
            section_name: "Top".into(),
            source: SectionSource::FlatFace { face: FaceId(6) },
            axes: InPlaneAxes {
                u: Vec3::new(1.0, 0.0, 0.0),
                v: Vec3::new(0.0, 1.0, 0.0),
            },
            axis: None,
            edges: vec![edge(1, "a"), edge(2, "b"), edge(3, "c")],
        })
        .unwrap();
    let sec = SectionId(o.created[0]);
    let study = StudyId(o.created[1]);
    let f = s
        .apply(Command::AddFixture {
            study,
            name: "Edge fix".into(),
            target: Target::Edges {
                section: sec,
                edges: vec![EdgeId(2)],
            },
            kind: FixtureKind::Fixed,
        })
        .unwrap();
    (sec, FixtureId(f.created[0]))
}

#[test]
fn a_section_follows_its_face_and_takes_new_edges() {
    let Setup { mut s, .. } = setup();
    let (sec, fix) = add_face_section(&mut s);
    let new = plate(Some(55.0), 11);
    let report = plan(s.project(), PART, &any_step(), &new, &[], &[]).unwrap();
    assert_eq!(report.sections_kept, vec!["Top".to_string()]);
    assert!(
        report.lines().contains(
            &"Section 'Top' keeps the 2D shape of the old file. Change the section to update it."
                .to_string()
        )
    );
    assert!(
        plan(s.project(), PART, &any_step(), &new, &[], &[sec])
            .unwrap()
            .sections_kept
            .is_empty()
    );

    s.apply(Command::ReplacePartGeometry {
        part: PART,
        step: StepFile::new("plate.step", b"V2".to_vec()),
        faces: new,
        edges: Vec::new(),
        sections: vec![SectionEdges {
            section: sec,
            edges: vec![edge(5, "b"), edge(6, "c"), edge(7, "d")],
        }],
    })
    .unwrap();
    let p = s.project();
    let section = p.section(sec).unwrap();
    assert_eq!(section.source, SectionSource::FlatFace { face: FaceId(16) });
    assert_eq!(section.edges.len(), 3);
    assert_eq!(
        target_of_fixture(p, fix),
        Target::Edges {
            section: sec,
            edges: vec![EdgeId(5)]
        }
    );
    assert!(p.validate().is_empty(), "{:?}", p.validate());
}

#[test]
fn a_section_on_a_lost_face_keeps_its_plane() {
    let Setup { mut s, .. } = setup();
    let (sec, _) = add_face_section(&mut s);
    // The new plate is 2 mm thicker and twice as long: the top face is not found.
    let mut new = plate(None, 1);
    new.retain(|f| f.id != FaceId(6));
    new.push(plane(6, [100.0, 25.0, 12.0], [0.0, 0.0, 1.0], 10000.0));
    let report = plan(s.project(), PART, &any_step(), &new, &[], &[]).unwrap();
    assert_eq!(report.sections_to_plane, vec!["Top".to_string()]);
    s.apply(replace(new, b"BIGGER")).unwrap();
    let section = s.project().section(sec).unwrap();
    assert_eq!(
        section.source,
        SectionSource::Plane {
            origin: Vec3::new(50.0, 25.0, 10.0),
            normal: Vec3::new(0.0, 0.0, 1.0)
        }
    );
}

#[test]
fn lost_section_edges_in_use_refuse_the_whole_replacement() {
    let Setup { mut s, .. } = setup();
    let (sec, _) = add_face_section(&mut s);
    let before = s.project().clone();
    let err = s
        .apply(Command::ReplacePartGeometry {
            part: PART,
            step: StepFile::new("plate.step", b"V2".to_vec()),
            faces: plate(Some(55.0), 11),
            edges: Vec::new(),
            sections: vec![SectionEdges {
                section: sec,
                edges: vec![edge(5, "a"), edge(6, "c")],
            }],
        })
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "Fixture 'Edge fix' uses edges that the new 2D shape does not have. Change or delete it first."
    );
    assert_eq!(s.project(), &before);
}

#[test]
fn bad_parts_and_sections_are_refused() {
    let Setup { mut s, .. } = setup();
    let err = s
        .apply(Command::ReplacePartGeometry {
            part: PartId(999),
            step: StepFile::new("x.step", b"X".to_vec()),
            faces: vec![],
            sections: vec![],
            edges: Vec::new(),
        })
        .unwrap_err();
    assert_eq!(err.to_string(), "There is no part with id 999.");
    // A section of another part.
    s.apply(Command::AddPart {
        name: "Other".into(),
        step: StepFile::new("o.step", b"O".to_vec()),
        faces: plate(None, 1),
        edges: Vec::new(),
    })
    .unwrap();
    let other = PartId(s.project().next_id - 1);
    let sec = SectionId(
        s.apply(Command::AddSection {
            name: "Elsewhere".into(),
            part: other,
            source: SectionSource::Plane {
                origin: Vec3::default(),
                normal: Vec3::new(0.0, 0.0, 1.0),
            },
            axes: InPlaneAxes {
                u: Vec3::new(1.0, 0.0, 0.0),
                v: Vec3::new(0.0, 1.0, 0.0),
            },
            axis: None,
            edges: vec![],
        })
        .unwrap()
        .created[0],
    );
    let err = s
        .apply(Command::ReplacePartGeometry {
            part: PART,
            step: StepFile::new("x.step", b"X".to_vec()),
            faces: plate(None, 1),
            edges: Vec::new(),
            sections: vec![SectionEdges {
                section: sec,
                edges: vec![],
            }],
        })
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "Section 'Elsewhere' is not cut from part 'Plate'."
    );
    assert!(plan(s.project(), PartId(999), &any_step(), &[], &[], &[]).is_none());
}

#[test]
fn the_command_round_trips_as_json() {
    let cmd = replace(plate(Some(50.0), 1), b"V1");
    let json = serde_json::to_string(&cmd).unwrap();
    assert!(json.contains("\"command\":\"replace_part_geometry\""));
    let back: Command = serde_json::from_str(&json).unwrap();
    assert_eq!(serde_json::to_string(&back).unwrap(), json);
    // `sections` may be left out.
    let short = json.replace(",\"sections\":[]", "");
    assert_ne!(short, json);
    let back: Command = serde_json::from_str(&short).unwrap();
    assert_eq!(serde_json::to_string(&back).unwrap(), json);
}

#[test]
fn a_section_on_a_slightly_turned_face_is_refused_in_plain_english() {
    let Setup { mut s, .. } = setup();
    add_face_section(&mut s);
    let before = s.project().clone();
    let mut new = plate(Some(50.0), 1);
    // The top face turns by 0.5° (found by position, but the section axes no longer fit).
    let r = 0.5f64.to_radians();
    let top = new.iter_mut().find(|f| f.id == FaceId(6)).unwrap();
    top.normal = Some(Vec3::new(r.sin(), 0.0, r.cos()));
    top.fingerprint = "turned".into();
    let err = s.apply(replace(new, b"TURNED")).unwrap_err();
    assert_eq!(
        err.to_string(),
        "Section 'Top' is cut on a face that is turned slightly in the new file. Change the \
         section to a cutting plane first, then replace the part."
    );
    assert_eq!(s.project(), &before);
}

/// A CAD file for `plan` in tests without supports on edges (only used when old edge
/// facts are unknown).
fn any_step() -> StepFile {
    StepFile::new("any.step", Vec::new())
}
