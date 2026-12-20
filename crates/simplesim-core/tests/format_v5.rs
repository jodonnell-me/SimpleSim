//! Acceptance tests for file format version 5 (issue #227): CAD edges of a 3D part
//! (`Part::edges`) and supports on them (`Target::PartEdges`), with their commands,
//! checks, re-import and migration.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use simplesim_core::reimport::{self, MatchHow};
use simplesim_core::run::study_inputs_hash;
use simplesim_core::*;
use std::io::{Cursor, Read};
use std::path::Path;

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn face(id: u32) -> Face {
    Face {
        id: FaceId(id),
        kind: FaceKind::Plane,
        area: 100.0,
        centroid: v(id as f64, 0.0, 0.0),
        normal: Some(UP),
        axis: None,
        radius: None,
        fingerprint: format!("plane {id}"),
    }
}

/// A straight edge from `a` to `b`, with the fingerprint `fp`.
fn line(id: u32, a: Vec3, b: Vec3, fp: &str) -> PartEdge {
    PartEdge {
        id: PartEdgeId(id),
        kind: EdgeKind::Line,
        length: b.minus(a).length(),
        start: a,
        end: b,
        midpoint: v((a.x + b.x) / 2.0, (a.y + b.y) / 2.0, (a.z + b.z) / 2.0),
        fingerprint: fp.into(),
        circle: None,
    }
}

/// Four edges of a 100 mm box: along X at y = 0 and y = 100 (z = 0), and along Y at
/// x = 0 and x = 100.
fn box_edges() -> Vec<PartEdge> {
    vec![
        line(1, v(0.0, 0.0, 0.0), v(100.0, 0.0, 0.0), "e1"),
        line(2, v(0.0, 100.0, 0.0), v(100.0, 100.0, 0.0), "e2"),
        line(3, v(0.0, 0.0, 0.0), v(0.0, 100.0, 0.0), "e3"),
        line(4, v(100.0, 0.0, 0.0), v(100.0, 100.0, 0.0), "e4"),
    ]
}

struct Setup {
    s: Session,
    part: PartId,
    study: StudyId,
}

fn setup() -> Setup {
    let mut s = Session::new(Project::new("Plate"));
    let part = PartId(
        s.apply(Command::AddPart {
            name: "Plate".into(),
            step: StepFile::new("plate.step", b"V1".to_vec()),
            faces: vec![face(1), face(2)],
            edges: box_edges(),
        })
        .unwrap()
        .created[0],
    );
    let study = StudyId(
        s.apply(Command::NewStudy {
            name: "Static".into(),
            dimension: Dimension::Solid3d,
            part: Some(part),
            section: None,
        })
        .unwrap()
        .created[0],
    );
    Setup { s, part, study }
}

fn edge_fixture(t: &mut Setup, name: &str, edges: &[u32], kind: FixtureKind) -> FixtureId {
    FixtureId(
        t.s.apply(Command::AddFixture {
            study: t.study,
            name: name.into(),
            target: Target::PartEdges {
                part: t.part,
                edges: edges.iter().map(|e| PartEdgeId(*e)).collect(),
            },
            kind,
        })
        .unwrap()
        .created[0],
    )
}

fn no_z() -> FixtureKind {
    FixtureKind::Displacement {
        x: None,
        y: None,
        z: Some(0.0),
        system: None,
    }
}

#[test]
fn add_part_stores_the_edges_and_a_fixture_on_edges_is_one_undo_step() {
    let mut t = setup();
    assert_eq!(
        t.s.project().parts[0].edges.as_slice(),
        box_edges().as_slice()
    );
    assert_eq!(
        t.s.project().parts[0].edge(PartEdgeId(3)).unwrap().length,
        100.0
    );
    let id = edge_fixture(&mut t, "Line", &[1, 2], no_z());
    let cell = t.s.project().study(t.study).unwrap().fixture_cell;
    let f = &t.s.project().fixture_cell(cell).unwrap().fixtures[0];
    assert_eq!(f.id, id);
    assert!(t.s.project().validate().is_empty());
    t.s.undo().unwrap();
    assert!(
        t.s.project()
            .fixture_cell(cell)
            .unwrap()
            .fixtures
            .is_empty()
    );
}

#[test]
fn only_fixed_and_set_movement_may_hold_edges() {
    let mut t = setup();
    edge_fixture(&mut t, "Fixed line", &[1], FixtureKind::Fixed);
    edge_fixture(&mut t, "No Z", &[2], no_z());
    for (kind, word) in [
        (FixtureKind::Roller, "roller"),
        (FixtureKind::Hinge, "hinge"),
        (
            FixtureKind::Elastic {
                stiffness_per_area: 1.0,
            },
            "elastic",
        ),
    ] {
        let err =
            t.s.apply(Command::AddFixture {
                study: t.study,
                name: "Bad".into(),
                target: Target::PartEdges {
                    part: t.part,
                    edges: vec![PartEdgeId(1)],
                },
                kind,
            })
            .unwrap_err()
            .to_string();
        assert!(err.contains("is on edges"), "{err}");
        assert!(err.contains(word), "{err}");
        assert!(err.contains("needs faces"), "{err}");
    }
}

#[test]
fn an_unknown_edge_another_part_a_load_or_a_mesh_control_on_edges_is_refused() {
    let mut t = setup();
    let err =
        t.s.apply(Command::AddFixture {
            study: t.study,
            name: "Ghost".into(),
            target: Target::PartEdges {
                part: t.part,
                edges: vec![PartEdgeId(99)],
            },
            kind: FixtureKind::Fixed,
        })
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("edge 99, which is not on part 'Plate'"),
        "{err}"
    );
    let err =
        t.s.apply(Command::AddFixture {
            study: t.study,
            name: "Nowhere".into(),
            target: Target::PartEdges {
                part: PartId(4242),
                edges: vec![PartEdgeId(1)],
            },
            kind: FixtureKind::Fixed,
        })
        .unwrap_err()
        .to_string();
    assert!(err.contains("part 4242, which does not exist"), "{err}");
    let err =
        t.s.apply(Command::AddLoad {
            study: t.study,
            name: "Line load".into(),
            target: Target::PartEdges {
                part: t.part,
                edges: vec![PartEdgeId(1)],
            },
            kind: LoadKind::Pressure {
                value: simplesim_core::Magnitude::Value(1.0),
            },
        })
        .unwrap_err()
        .to_string();
    assert!(err.contains("Loads go on faces"), "{err}");
    let mut settings = MeshSettings::default();
    settings.controls.push(MeshControl {
        region: MeshRegion::Target {
            target: Target::PartEdges {
                part: t.part,
                edges: vec![PartEdgeId(1)],
            },
        },
        size: 1.0,
        growth: 1.3,
    });
    let err =
        t.s.apply(Command::SetMeshSettings {
            study: t.study,
            settings,
        })
        .unwrap_err()
        .to_string();
    assert!(err.contains("is on edges of the part"), "{err}");
}

#[test]
fn a_part_with_unknown_edges_accepts_any_edge_id_like_faces() {
    // A part from a version 4 file has no edge facts; its edge ids are not checked
    // (as for faces and section edges that are not known).
    let mut t = setup();
    let part = PartId(
        t.s.apply(Command::AddPart {
            name: "Old".into(),
            step: StepFile::new("old.step", b"OLD".to_vec()),
            faces: vec![face(1)],
            edges: Vec::new(),
        })
        .unwrap()
        .created[0],
    );
    t.s.apply(Command::SetStudyPart {
        study: t.study,
        part: Some(part),
    })
    .unwrap();
    t.part = part;
    edge_fixture(&mut t, "Line", &[7], FixtureKind::Fixed);
    assert!(t.s.project().validate().is_empty());
}

#[test]
fn a_2d_study_refuses_a_fixture_on_part_edges() {
    let mut t = setup();
    edge_fixture(&mut t, "Line", &[1], FixtureKind::Fixed);
    let mut p = t.s.project().clone();
    p.study_mut(t.study).unwrap().dimension = Dimension::PlaneStrain;
    let problems: Vec<String> = p.validate().into_iter().map(|p| p.message).collect();
    assert!(
        problems
            .iter()
            .any(|m| m
                .contains("Fixture 'Line' is set on edges of the 3D part, but study 'Static' is")),
        "{problems:?}"
    );
}

#[test]
fn deleting_the_part_is_refused_while_an_edge_fixture_uses_it() {
    let mut t = setup();
    edge_fixture(&mut t, "Line", &[1], FixtureKind::Fixed);
    t.s.apply(Command::SetStudyPart {
        study: t.study,
        part: None,
    })
    .unwrap();
    let err =
        t.s.apply(Command::Delete { id: t.part.0 })
            .unwrap_err()
            .to_string();
    assert!(err.contains("fixture 'Line'"), "{err}");
}

#[test]
fn the_inputs_hash_follows_the_edges_but_not_their_order() {
    let mut t = setup();
    let id = edge_fixture(&mut t, "Line", &[1, 2], no_z());
    let h1 = study_inputs_hash(t.s.project(), t.study).unwrap();
    let update = |t: &mut Setup, edges: &[u32]| {
        t.s.apply(Command::UpdateFixture {
            id,
            name: "Line".into(),
            target: Target::PartEdges {
                part: t.part,
                edges: edges.iter().map(|e| PartEdgeId(*e)).collect(),
            },
            kind: no_z(),
        })
        .unwrap();
        study_inputs_hash(t.s.project(), t.study).unwrap()
    };
    assert_eq!(
        update(&mut t, &[2, 1, 2]),
        h1,
        "order and repeats do not matter"
    );
    assert_ne!(update(&mut t, &[1, 3]), h1, "other edges change the hash");
}

#[test]
fn the_ai_description_says_on_edges() {
    let mut t = setup();
    let before = t.s.project().clone();
    let cmd = Command::AddFixture {
        study: t.study,
        name: "Line".into(),
        target: Target::PartEdges {
            part: t.part,
            edges: vec![PartEdgeId(1), PartEdgeId(2)],
        },
        kind: no_z(),
    };
    let outcome = t.s.apply(cmd.clone()).unwrap();
    let text = assistant_summary::describe_command(&before, &cmd, t.s.project(), &outcome);
    assert!(text.contains("on 2 edges"), "{text}");
}

#[test]
fn replacing_the_part_follows_the_edges_by_fingerprint_and_position() {
    let mut t = setup();
    edge_fixture(&mut t, "Two lines", &[1, 2], no_z());
    edge_fixture(&mut t, "Lost line", &[4], FixtureKind::Fixed);
    // The new file numbers the edges differently: edge 1 keeps its fingerprint (now
    // id 11), edge 2 moved by 1 mm (now id 12, found by position), edge 4 is gone.
    let mut moved = line(12, v(0.0, 101.0, 0.0), v(100.0, 101.0, 0.0), "moved");
    moved.fingerprint = "moved".into();
    let new_edges = vec![
        line(11, v(0.0, 0.0, 0.0), v(100.0, 0.0, 0.0), "e1"),
        moved,
        line(13, v(0.0, 0.0, 0.0), v(0.0, 100.0, 0.0), "e3"),
    ];
    let step = StepFile::new("plate.step", b"V2".to_vec());
    let report = reimport::plan(
        t.s.project(),
        t.part,
        &step,
        &[face(1), face(2)],
        &new_edges,
        &[],
    )
    .unwrap();
    assert_eq!(report.edges_changed.len(), 1);
    assert_eq!(report.edges_changed[0].who, "Fixture 'Lost line'");
    assert!(report.edges_changed[0].lost_all());
    assert!(!report.nothing_lost());
    let lines = report.lines().join("\n");
    assert!(
        lines.contains("Fixture 'Lost line' lost all its edges"),
        "{lines}"
    );
    let m = reimport::match_edges(&box_edges(), &new_edges);
    assert_eq!(
        m.pairs[&PartEdgeId(1)],
        (PartEdgeId(11), MatchHow::Fingerprint)
    );
    assert!(matches!(
        m.pairs[&PartEdgeId(2)],
        (PartEdgeId(12), MatchHow::Nearest { distance }) if (distance - 1.0).abs() < 1e-12
    ));
    assert_eq!(m.new_id(PartEdgeId(4)), None);

    t.s.apply(Command::ReplacePartGeometry {
        part: t.part,
        step,
        faces: vec![face(1), face(2)],
        edges: new_edges.clone(),
        sections: Vec::new(),
    })
    .unwrap();
    let p = t.s.project();
    assert_eq!(p.parts[0].edges.as_slice(), new_edges.as_slice());
    let cell = p.study(t.study).unwrap().fixture_cell;
    let fx = &p.fixture_cell(cell).unwrap().fixtures;
    assert_eq!(
        fx[0].target,
        Target::PartEdges {
            part: t.part,
            edges: vec![PartEdgeId(11), PartEdgeId(12)]
        }
    );
    assert_eq!(
        fx[1].target,
        Target::PartEdges {
            part: t.part,
            edges: vec![]
        }
    );
    // Kept, valid, and marked "needs edges".
    assert!(p.validate().is_empty(), "{:?}", p.validate());
    let warnings: Vec<String> = p.warnings().into_iter().map(|w| w.message).collect();
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("Fixture 'Lost line' needs edges")),
        "{warnings:?}"
    );
}

#[test]
fn edges_far_away_resized_or_of_another_kind_are_not_matched() {
    let old = box_edges();
    let far = line(21, v(0.0, 50.0, 0.0), v(100.0, 50.0, 0.0), "far"); // 50 mm away
    let long = line(22, v(-60.0, 0.0, 0.0), v(160.0, 0.0, 0.0), "long"); // 2.2 x as long
    let mut arc = line(23, v(0.0, 0.0, 0.0), v(100.0, 0.0, 0.0), "arc");
    arc.kind = EdgeKind::Arc;
    let m = reimport::match_edges(&old[..1], &[far, long, arc]);
    assert_eq!(m.new_id(PartEdgeId(1)), None, "{m:?}");
}

#[test]
fn an_old_part_without_edge_facts_keeps_its_edge_ids_only_for_the_same_file() {
    for (bytes, kept) in [(b"OLD".to_vec(), true), (b"NEW".to_vec(), false)] {
        let mut t = setup();
        let part = PartId(
            t.s.apply(Command::AddPart {
                name: "Old".into(),
                step: StepFile::new("old.step", b"OLD".to_vec()),
                faces: vec![face(1)],
                edges: Vec::new(),
            })
            .unwrap()
            .created[0],
        );
        t.s.apply(Command::SetStudyPart {
            study: t.study,
            part: Some(part),
        })
        .unwrap();
        t.part = part;
        edge_fixture(&mut t, "Line", &[3], FixtureKind::Fixed);
        t.s.apply(Command::ReplacePartGeometry {
            part,
            step: StepFile::new("old.step", bytes),
            faces: vec![face(1)],
            edges: box_edges(),
            sections: Vec::new(),
        })
        .unwrap();
        let cell = t.s.project().study(t.study).unwrap().fixture_cell;
        let fx = &t.s.project().fixture_cell(cell).unwrap().fixtures[0];
        let want = if kept { vec![PartEdgeId(3)] } else { vec![] };
        assert_eq!(fx.target, Target::PartEdges { part, edges: want });
    }
}

fn project_json(bytes: &[u8]) -> String {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut e = z.by_name("project.json").unwrap();
    let mut s = String::new();
    e.read_to_string(&mut s).unwrap();
    s
}

#[test]
fn edges_and_edge_fixtures_round_trip_in_a_version_5_file() {
    let mut t = setup();
    edge_fixture(&mut t, "Line", &[1, 2], no_z());
    let p = t.s.project().clone();
    let bytes = file::to_bytes(&p).unwrap();
    let json = project_json(&bytes);
    assert!(json.contains(&format!("\"format_version\": {FORMAT_VERSION}")));
    assert!(json.contains("\"type\": \"part_edges\""));
    assert!(json.contains("\"fingerprint\": \"e3\""));
    assert_eq!(file::from_bytes(&bytes).unwrap(), p);
}

/// `format_v4_sample.ssim` was saved by format version 4 (before part edges): the
/// `full()` project of `tests/file.rs` named "Format 4 sample", with an orthotropic
/// steel, soft springs on "Static 3D" and a flexible remote load "Handle". Frozen:
/// never regenerate it.
fn v4_sample() -> Project {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/format_v4_sample.ssim");
    file::open(&path).unwrap()
}

#[test]
fn format_v4_sample_opens_with_no_part_edges() {
    let p = v4_sample();
    assert_eq!(p.format_version, FORMAT_VERSION);
    const { assert!(FORMAT_VERSION >= 5) };
    assert_eq!(p.name, "Format 4 sample");
    assert_eq!(p.parts.len(), 2);
    assert!(p.parts.iter().all(|part| part.edges.is_empty()));
    assert_eq!(p.parts[1].step.bytes.len(), 5000);
    assert_eq!(p.next_id, 23);
    assert!(p.materials[0].orthotropic.is_some());
    assert_eq!(
        p.studies[0].solver_settings.free_parts,
        FreeParts::SoftSprings
    );
    assert!(p.validate().is_empty(), "{:?}", p.validate());
    let saved = file::to_bytes(&p).unwrap();
    let json = project_json(&saved);
    assert!(json.contains(&format!("\"format_version\": {FORMAT_VERSION}")));
    assert!(json.contains("\"edges\": []"));
    assert_eq!(file::from_bytes(&saved).unwrap(), p);
}

/// The inputs hash of every study of the version 4 sample is exactly what the version 4
/// code gave for the same file (computed once with that code), so results made before
/// version 5 do not show as out of date.
#[test]
fn format_v4_sample_keeps_its_inputs_hashes() {
    let p = v4_sample();
    let hash = |name: &str| {
        let s = p.studies.iter().find(|s| s.name == name).unwrap();
        study_inputs_hash(&p, s.id).unwrap()
    };
    assert_eq!(
        hash("Static 3D"),
        "4648919c4b109522a13fa982792fe36b436f0269d83d670ba50736029b5d1f39"
    );
    assert_eq!(
        hash("Static plane"),
        "2511da653c399a30f3c196b79a54c5891c62ef22803b3efcf9756d072e4bff7d"
    );
    assert_eq!(
        hash("Static axi"),
        "6b3adfb2893de088871bd95c31173124b3c953bfefd6d5a23af16243f092e60f"
    );
}

/// A hand-written version 4 `project.json` with one part and no `edges` key migrates to
/// version 5 with an empty edge list.
#[test]
fn hand_written_v4_json_migrates_to_version_5() {
    let p = v4_sample();
    let bytes = file::to_bytes(&p).unwrap();
    let mut value: serde_json::Value = serde_json::from_str(&project_json(&bytes)).unwrap();
    value["format_version"] = 4.into();
    for part in value["parts"].as_array_mut().unwrap() {
        part.as_object_mut().unwrap().remove("edges").unwrap();
    }
    let json = serde_json::to_string_pretty(&value).unwrap();
    // Rebuild the archive with the edited project.json and the same STEP files.
    let mut z = zip::ZipArchive::new(Cursor::new(&bytes[..])).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    for i in 0..z.len() {
        let mut e = z.by_index(i).unwrap();
        let name = e.name().to_owned();
        let mut buf = Vec::new();
        e.read_to_end(&mut buf).unwrap();
        if name == "project.json" {
            buf = json.clone().into_bytes();
        }
        out.start_file(name, opts).unwrap();
        std::io::Write::write_all(&mut out, &buf).unwrap();
    }
    let v4 = out.finish().unwrap().into_inner();
    let back = file::from_bytes(&v4).unwrap();
    assert_eq!(back.format_version, FORMAT_VERSION);
    assert!(back.parts.iter().all(|part| part.edges.is_empty()));
    assert_eq!(back, p);
}
