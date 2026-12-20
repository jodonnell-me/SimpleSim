//! Acceptance tests for issue #121 on real CAD parts: re-import a changed STEP file and
//! keep fixtures and loads. Parts are built with `Solid` and read with `import_cad`,
//! like a user's file.
//!
//! Tests that need Gmsh are skipped with a note when it is missing, but fail when
//! `SIMPLESIM_REQUIRE_GMSH=1` (CI sets it).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use simplesim_core::reimport::{MatchHow, plan};
use simplesim_core::*;
use simplesim_mesh::{Solid, build_step, import_cad};

fn gmsh_ready() -> bool {
    if simplesim_mesh::is_available() {
        return true;
    }
    if std::env::var("SIMPLESIM_REQUIRE_GMSH").is_ok_and(|v| v == "1") {
        panic!("Gmsh is required (SIMPLESIM_REQUIRE_GMSH=1) but could not be loaded");
    }
    eprintln!("SKIPPED: the Gmsh library is not available");
    false
}

/// A 100 × 50 × 10 plate with a 16 mm through hole at (`hole_x`, 25), or none.
fn plate_step(hole_x: Option<f64>) -> Vec<u8> {
    let plate = Solid::cuboid([0.0; 3], [100.0, 50.0, 10.0]);
    let solid = match hole_x {
        Some(x) => plate.cut(Solid::cylinder([x, 25.0, -1.0], [0.0, 0.0, 12.0], 8.0)),
        None => plate,
    };
    build_step(&solid).unwrap()
}

fn faces_of(bytes: &[u8]) -> Vec<Face> {
    import_cad("plate.step", bytes).unwrap().faces
}

/// The id of the flat face whose outward normal is `n`.
fn plane_with_normal(faces: &[Face], n: [f64; 3]) -> FaceId {
    faces
        .iter()
        .find(|f| {
            f.kind == FaceKind::Plane
                && f.normal.is_some_and(|m| {
                    (m.x - n[0]).abs() < 1e-9
                        && (m.y - n[1]).abs() < 1e-9
                        && (m.z - n[2]).abs() < 1e-9
                })
        })
        .unwrap()
        .id
}

fn hole_faces(faces: &[Face]) -> Vec<FaceId> {
    faces
        .iter()
        .filter(|f| f.kind == FaceKind::Cylinder)
        .map(|f| f.id)
        .collect()
}

struct Setup {
    s: Session,
    part: PartId,
    fixture: FixtureId,
    pressure: LoadId,
    old: Vec<Face>,
}

/// The plate with its hole at x = 50; fixture on the −X end, pressure in the hole.
fn setup() -> Setup {
    let bytes = plate_step(Some(50.0));
    let old = faces_of(&bytes);
    let mut s = Session::new(Project::new("Plate"));
    let part = PartId(
        s.apply(Command::AddPart {
            name: "Plate".into(),
            step: StepFile::new("plate.step", bytes),
            faces: old.clone(),
            edges: Vec::new(),
        })
        .unwrap()
        .created[0],
    );
    let study = StudyId(
        s.apply(Command::NewStudy {
            name: "Study 1".into(),
            dimension: Dimension::Solid3d,
            part: Some(part),
            section: None,
        })
        .unwrap()
        .created[0],
    );
    let fixture = FixtureId(
        s.apply(Command::AddFixture {
            study,
            name: "Fixed end".into(),
            target: Target::Faces {
                part,
                faces: vec![plane_with_normal(&old, [-1.0, 0.0, 0.0])],
            },
            kind: FixtureKind::Fixed,
        })
        .unwrap()
        .created[0],
    );
    let holes = hole_faces(&old);
    assert!(!holes.is_empty());
    let pressure = LoadId(
        s.apply(Command::AddLoad {
            study,
            name: "Pressure 1".into(),
            target: Target::Faces { part, faces: holes },
            kind: LoadKind::Pressure {
                value: simplesim_core::Magnitude::Value(1.0),
            },
        })
        .unwrap()
        .created[0],
    );
    Setup {
        s,
        part,
        fixture,
        pressure,
        old,
    }
}

fn faces_target(p: &Project, owner: u64) -> Vec<FaceId> {
    let fixtures = p.fixture_cells.iter().flat_map(|c| &c.fixtures);
    let loads = p.load_cells.iter().flat_map(|c| &c.loads);
    let target = fixtures
        .map(|f| (f.id.0, &f.target))
        .chain(loads.map(|l| (l.id.0, &l.target)))
        .find(|(id, _)| *id == owner)
        .unwrap()
        .1;
    match target {
        Target::Faces { faces, .. } => faces.clone(),
        other => panic!("not a face target: {other:?}"),
    }
}

fn replace(part: PartId, bytes: Vec<u8>, faces: Vec<Face>) -> Command {
    Command::ReplacePartGeometry {
        part,
        step: StepFile::new("plate.step", bytes),
        faces,
        sections: vec![],
        edges: Vec::new(),
    }
}

#[test]
fn a_moved_hole_is_found_by_position_and_the_fixture_kept() {
    if !gmsh_ready() {
        return;
    }
    let Setup {
        mut s,
        part,
        fixture,
        pressure,
        old,
    } = setup();
    let bytes = plate_step(Some(55.0));
    let new = faces_of(&bytes);
    let report = plan(
        s.project(),
        part,
        &StepFile::new("any.step", Vec::new()),
        &new,
        &[],
        &[],
    )
    .unwrap();
    assert_eq!(
        report.matching.pairs.len(),
        old.len(),
        "{:?}",
        report.lines()
    );
    assert!(report.nothing_lost(), "{:?}", report.lines());
    // The fixture face (−X end) did not change: found by fingerprint.
    let end = plane_with_normal(&old, [-1.0, 0.0, 0.0]);
    assert!(matches!(
        report.matching.pairs[&end],
        (_, MatchHow::Fingerprint)
    ));
    // The hole moved 5 mm: found by kind and nearest position.
    for h in hole_faces(&old) {
        match report.matching.pairs[&h] {
            (n, MatchHow::Nearest { distance }) => {
                assert!((distance - 5.0).abs() < 1e-6, "moved {distance} mm");
                assert!(hole_faces(&new).contains(&n));
            }
            other => panic!("the hole should be found by position, got {other:?}"),
        }
    }
    s.apply(replace(part, bytes, new.clone())).unwrap();
    let p = s.project();
    assert_eq!(
        faces_target(p, fixture.0),
        vec![plane_with_normal(&new, [-1.0, 0.0, 0.0])]
    );
    let mut got = faces_target(p, pressure.0);
    got.sort();
    let mut want = hole_faces(&new);
    want.sort();
    assert_eq!(got, want);
    assert!(p.validate().is_empty() && p.warnings().is_empty());
}

#[test]
fn a_removed_hole_is_reported_lost_and_flagged() {
    if !gmsh_ready() {
        return;
    }
    let Setup {
        mut s,
        part,
        fixture,
        pressure,
        ..
    } = setup();
    let bytes = plate_step(None);
    let new = faces_of(&bytes);
    let report = plan(
        s.project(),
        part,
        &StepFile::new("any.step", Vec::new()),
        &new,
        &[],
        &[],
    )
    .unwrap();
    let lines = report.lines();
    assert!(
        lines.iter().any(|l| l.starts_with(
            "Load 'Pressure 1' lost all its faces (was a round hole or pin, 16 mm across"
        )),
        "{lines:?}"
    );
    assert!(!lines.iter().any(|l| l.contains("Fixed end")), "{lines:?}");
    s.apply(replace(part, bytes, new.clone())).unwrap();
    let p = s.project();
    assert_eq!(
        faces_target(p, fixture.0),
        vec![plane_with_normal(&new, [-1.0, 0.0, 0.0])]
    );
    assert!(faces_target(p, pressure.0).is_empty());
    assert!(p.validate().is_empty());
    let warnings: Vec<String> = p.warnings().into_iter().map(|w| w.message).collect();
    assert_eq!(
        warnings,
        vec!["Load 'Pressure 1' needs faces: it has none. Pick its faces again, or delete it."]
    );
}

#[test]
fn re_importing_the_identical_file_changes_nothing() {
    if !gmsh_ready() {
        return;
    }
    let Setup { mut s, part, .. } = setup();
    let before = s.project().clone();
    let bytes = plate_step(Some(50.0));
    let new = faces_of(&bytes);
    let report = plan(
        &before,
        part,
        &StepFile::new("any.step", Vec::new()),
        &new,
        &[],
        &[],
    )
    .unwrap();
    assert_eq!(report.matching.by_fingerprint(), new.len());
    assert_eq!(report.matching.by_position(), 0);
    // The same file read again: the faces (and fingerprints) are the same.
    s.apply(replace(
        part,
        before.part(part).unwrap().step.bytes.to_vec(),
        new,
    ))
    .unwrap();
    assert_eq!(s.project(), &before);
}

#[test]
fn undo_restores_the_old_geometry_and_targets() {
    if !gmsh_ready() {
        return;
    }
    let Setup { mut s, part, .. } = setup();
    let before = s.project().clone();
    let bytes = plate_step(None);
    let new = faces_of(&bytes);
    s.apply(replace(part, bytes, new)).unwrap();
    assert_ne!(s.project(), &before);
    s.undo();
    assert_eq!(s.project(), &before);
}

/// A plane-strain study on a section through the hole centre (plane y = 25; u = X,
/// v = Z), with a fixture on the section edge at the −X end. Returns the session, the
/// part, the section and the fixture.
fn section_setup() -> (Session, PartId, SectionId, FixtureId, Vec<SectionEdge>) {
    let Setup { mut s, part, .. } = setup();
    let source = SectionSource::Plane {
        origin: Vec3::new(0.0, 25.0, 0.0),
        normal: Vec3::new(0.0, -1.0, 0.0),
    };
    let axes = InPlaneAxes {
        u: Vec3::new(1.0, 0.0, 0.0),
        v: Vec3::new(0.0, 0.0, 1.0),
    };
    let shape =
        simplesim_mesh::section_shape(s.project().part(part).unwrap(), &source, &axes, None)
            .unwrap();
    let o = s
        .apply(Command::NewStudy2d {
            name: "Slice".into(),
            dimension: Dimension::PlaneStrain,
            part,
            section_name: "Mid".into(),
            source,
            axes,
            axis: None,
            edges: shape.edges.clone(),
        })
        .unwrap();
    let sec = SectionId(o.created[0]);
    let study = StudyId(o.created[1]);
    let end = edge_at_x(&shape.edges, 0.0);
    let fix = FixtureId(
        s.apply(Command::AddFixture {
            study,
            name: "Edge end".into(),
            target: Target::Edges {
                section: sec,
                edges: vec![end],
            },
            kind: FixtureKind::Fixed,
        })
        .unwrap()
        .created[0],
    );
    (s, part, sec, fix, shape.edges)
}

/// The straight section edge with both ends at x.
fn edge_at_x(edges: &[SectionEdge], x: f64) -> EdgeId {
    edges
        .iter()
        .find(|e| (e.start.x - x).abs() < 1e-6 && (e.end.x - x).abs() < 1e-6)
        .unwrap()
        .id
}

#[test]
fn sections_get_their_new_edges_and_edge_targets_follow() {
    if !gmsh_ready() {
        return;
    }
    let (mut s, part, sec, fix, old_edges) = section_setup();
    let bytes = plate_step(Some(55.0));
    let new = faces_of(&bytes);
    let step = StepFile::new("plate.step", bytes);
    let updates = simplesim_mesh::reimport_sections(s.project(), part, &step, &new);
    assert!(updates.kept.is_empty(), "{:?}", updates.kept);
    assert_eq!(updates.updated(), vec![sec]);
    let new_edges = updates.edges[0].edges.clone();
    assert_ne!(
        new_edges, old_edges,
        "the hole moved, so the 2D shape changed"
    );
    let report = plan(
        s.project(),
        part,
        &StepFile::new("any.step", Vec::new()),
        &new,
        &[],
        &updates.updated(),
    )
    .unwrap();
    assert!(report.sections_kept.is_empty());
    s.apply(Command::ReplacePartGeometry {
        part,
        step,
        faces: new,
        edges: Vec::new(),
        sections: updates.edges,
    })
    .unwrap();
    let p = s.project();
    assert_eq!(*p.section(sec).unwrap().edges, new_edges);
    let target = &p
        .fixture_cells
        .iter()
        .flat_map(|c| &c.fixtures)
        .find(|f| f.id == fix)
        .unwrap()
        .target;
    assert_eq!(
        *target,
        Target::Edges {
            section: sec,
            edges: vec![edge_at_x(&new_edges, 0.0)]
        }
    );
    assert!(p.validate().is_empty(), "{:?}", p.validate());
}

#[test]
fn a_section_whose_used_edge_is_lost_keeps_its_old_shape_with_a_reason() {
    if !gmsh_ready() {
        return;
    }
    let (mut s, part, sec, _, old_edges) = section_setup();
    // A pressure on the hole wall edge at x = 42 (hole radius 8 around x = 50).
    let study = s.project().studies.last().unwrap().id;
    s.apply(Command::AddLoad {
        study,
        name: "Bore push".into(),
        target: Target::Edges {
            section: sec,
            edges: vec![edge_at_x(&old_edges, 42.0)],
        },
        kind: LoadKind::Pressure {
            value: simplesim_core::Magnitude::Value(1.0),
        },
    })
    .unwrap();
    let bytes = plate_step(Some(55.0));
    let new = faces_of(&bytes);
    let step = StepFile::new("plate.step", bytes);
    let updates = simplesim_mesh::reimport_sections(s.project(), part, &step, &new);
    assert!(updates.edges.is_empty());
    assert_eq!(
        updates.kept,
        vec![
            "Section 'Mid' keeps its old 2D shape: Load 'Bore push' uses edges that the new 2D \
             shape does not have. Change or delete it first."
                .to_string()
        ]
    );
    let mut report = plan(
        s.project(),
        part,
        &StepFile::new("any.step", Vec::new()),
        &new,
        &[],
        &updates.updated(),
    )
    .unwrap();
    report.kept_reasons = updates.kept.clone();
    assert!(report.lines().contains(&updates.kept[0]));
    // The replacement still goes ahead; the section keeps its old edges.
    s.apply(Command::ReplacePartGeometry {
        part,
        step,
        faces: new,
        edges: Vec::new(),
        sections: updates.edges,
    })
    .unwrap();
    assert_eq!(*s.project().section(sec).unwrap().edges, old_edges);
}
