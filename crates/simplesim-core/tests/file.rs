//! Acceptance tests for saving and opening `.ssim` files.
#![allow(clippy::unwrap_used)]

use simplesim_core::file::{self, FileError};
use simplesim_core::*;
use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn face(id: u32) -> Face {
    Face {
        id: FaceId(id),
        kind: FaceKind::Plane,
        area: 100.0,
        centroid: v(0.0, 0.0, 0.0),
        normal: Some(UP),
        axis: None,
        radius: None,
        fingerprint: "plane:100".into(),
    }
}

/// Builds a valid project with one of everything.
fn full() -> Project {
    let mut p = Project::new("Bracket");
    let part = PartId(p.allocate_id());
    p.parts.push(Part {
        body: None,
        placement: None,
        file_geometry: None,
        shell: None,
        id: part,
        name: "Bracket".into(),
        step: StepFile::new(
            "a.step",
            b"ISO-10303-21;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n".to_vec(),
        ),
        faces: Arc::new(vec![face(1), face(2)]),
        edges: Default::default(),
        division: None,
        split_lines: Vec::new(),
    });
    let part2 = PartId(p.allocate_id());
    p.parts.push(Part {
        body: None,
        placement: None,
        file_geometry: None,
        shell: None,
        id: part2,
        name: "Washer".into(),
        step: StepFile::new("b.step", (0..=255u8).cycle().take(5000).collect()),
        faces: Arc::new(vec![face(1)]),
        edges: Default::default(),
        division: None,
        split_lines: Vec::new(),
    });
    let fg = FaceGroupId(p.allocate_id());
    p.face_groups.push(FaceGroup {
        id: fg,
        name: "base".into(),
        part,
        faces: vec![FaceId(1)],
    });
    let mat = MaterialId(p.allocate_id());
    p.materials.push(Material {
        orthotropic: None,
        id: mat,
        name: "Steel".into(),
        youngs_modulus: 210000.0,
        poisson_ratio: 0.3,
        density: 7.85e-9,
        yield_strength: Some(250.0),
        ultimate_strength: None,
        compressive_strength: None,
        notes: String::new(),
        source: MaterialSource::BuiltIn {
            reference: "test".into(),
        },
    });
    let mc = MaterialCellId(p.allocate_id());
    p.material_cells.push(MaterialCell {
        orientation: MaterialOrientation::default(),
        id: mc,
        name: "mat".into(),
        material: Some(mat),
        own: Vec::new(),
        own_frames: Vec::new(),
    });
    let me = MeshCellId(p.allocate_id());
    p.mesh_cells.push(MeshCell {
        id: me,
        name: "mesh".into(),
        settings: MeshSettings {
            size: MeshSize::Value { size: 2.0 },
            controls: vec![MeshControl {
                region: MeshRegion::Sphere {
                    centre: v(0.0, 0.0, 0.0),
                    radius: 5.0,
                },
                size: 1.0,
                growth: 1.3,
            }],
            ..Default::default()
        },
    });
    let sec = SectionId(p.allocate_id());
    p.sections.push(Section {
        id: sec,
        name: "cut".into(),
        part,
        source: SectionSource::Plane {
            origin: v(0.0, 0.0, 0.0),
            normal: v(0.0, 1.0, 0.0),
        },
        axes: InPlaneAxes {
            u: v(1.0, 0.0, 0.0),
            v: v(0.0, 0.0, 1.0),
        },
        axis: Some(Axis {
            origin: v(0.0, 0.0, 0.0),
            direction: UP,
        }),
        edges: Default::default(),
        division: None,
        split_points: Vec::new(),
    });
    let eg = EdgeGroupId(p.allocate_id());
    p.edge_groups.push(EdgeGroup {
        id: eg,
        name: "left".into(),
        section: sec,
        edges: vec![EdgeId(0)],
    });

    // 3D cells
    let fc3 = FixtureCellId(p.allocate_id());
    let fx = FixtureId(p.allocate_id());
    p.fixture_cells.push(FixtureCell {
        id: fc3,
        name: "fix3d".into(),
        fixtures: vec![Fixture {
            id: fx,
            name: "Fixed base".into(),
            suppressed: false,
            target: Target::FaceGroup { group: fg },
            kind: FixtureKind::Fixed,
        }],
    });
    let lc3 = LoadCellId(p.allocate_id());
    let mut loads3 = Vec::new();
    for (name, target, kind) in [
        (
            "Pull",
            Target::Faces {
                part,
                faces: vec![FaceId(2)],
            },
            LoadKind::Force {
                direction: ForceDirection::Vector {
                    force: v(0.0, 0.0, 100.0),
                    system: None,
                },
                distribution: ForceDistribution::Total,
            },
        ),
        (
            "Push",
            Target::Faces {
                part,
                faces: vec![FaceId(2)],
            },
            LoadKind::Pressure {
                value: simplesim_core::Magnitude::Value(1.5),
            },
        ),
        ("Gravity", Target::Body, LoadKind::standard_gravity()),
    ] {
        loads3.push(Load {
            id: LoadId(p.allocate_id()),
            name: name.into(),
            suppressed: false,
            target,
            kind,
        });
    }
    p.load_cells.push(LoadCell {
        id: lc3,
        name: "loads3d".into(),
        loads: loads3,
    });
    // 2D cells
    let fc2 = FixtureCellId(p.allocate_id());
    let fx2 = FixtureId(p.allocate_id());
    p.fixture_cells.push(FixtureCell {
        id: fc2,
        name: "fix2d".into(),
        fixtures: vec![Fixture {
            id: fx2,
            name: "Roller".into(),
            suppressed: false,
            target: Target::EdgeGroup { group: eg },
            kind: FixtureKind::Roller,
        }],
    });
    let lc2 = LoadCellId(p.allocate_id());
    let l2 = LoadId(p.allocate_id());
    p.load_cells.push(LoadCell {
        id: lc2,
        name: "loads2d".into(),
        loads: vec![Load {
            id: l2,
            name: "Edge pressure".into(),
            suppressed: false,
            target: Target::Edges {
                section: sec,
                edges: vec![EdgeId(1)],
            },
            kind: LoadKind::Pressure {
                value: simplesim_core::Magnitude::Value(2.0),
            },
        }],
    });
    for (name, dim, fc, lc, section) in [
        ("Static 3D", Dimension::Solid3d, fc3, lc3, None),
        (
            "Static plane",
            Dimension::PlaneStress { thickness: 5.0 },
            fc2,
            lc2,
            Some(sec),
        ),
        ("Static axi", Dimension::Axisymmetric, fc2, lc2, Some(sec)),
    ] {
        let id = StudyId(p.allocate_id());
        p.studies.push(Study {
            id,
            name: name.into(),
            kind: StudyKind::StaticStress,
            dimension: dim,
            section,
            part: Some(part),
            material_cell: mc,
            mesh_cell: me,
            fixture_cell: fc,
            load_cell: lc,
            solver_settings: SolverSettings::default(),
            status: StudyStatus::default(),
            assembly: Assembly::default(),
            fine_models: Vec::new(),
        });
    }
    p
}

/// Reads every entry of a zip, in order.
fn entries(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut z = ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..z.len())
        .map(|i| {
            let mut e = z.by_index(i).unwrap();
            let mut buf = Vec::new();
            e.read_to_end(&mut buf).unwrap();
            (e.name().to_owned(), buf)
        })
        .collect()
}

/// Builds a zip from entries.
fn make_zip(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut z = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in entries {
        z.start_file(name.as_str(), SimpleFileOptions::default())
            .unwrap();
        z.write_all(data).unwrap();
    }
    z.finish().unwrap().into_inner()
}

/// Saves `full()`, lets `edit` change the entries, and returns the new file bytes.
fn tampered(edit: impl FnOnce(&mut Vec<(String, Vec<u8>)>)) -> Vec<u8> {
    let mut e = entries(&file::to_bytes(&full()).unwrap());
    edit(&mut e);
    make_zip(&e)
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

#[test]
fn round_trip_is_identical() {
    let p = full();
    assert_eq!(p.parts.len(), 2);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.ssim");
    file::save(&p, &path).unwrap();
    let back = file::open(&path).unwrap();
    assert_eq!(back, p);
    assert_eq!(back.parts[1].step.bytes.len(), 5000);
    assert_eq!(file::from_bytes(&file::to_bytes(&p).unwrap()).unwrap(), p);
}

#[test]
fn zip_layout() {
    let p = full();
    let e = entries(&file::to_bytes(&p).unwrap());
    assert_eq!(e[0].0, "project.json");
    let json = String::from_utf8(e[0].1.clone()).unwrap();
    assert!(json.contains(&format!("\"format_version\": {FORMAT_VERSION}")));
    for part in &p.parts {
        let name = format!("parts/{}.step", part.id);
        let entry = e.iter().find(|(n, _)| *n == name).unwrap();
        assert_eq!(entry.1, *part.step.bytes);
    }
    assert_eq!(e.len(), 1 + p.parts.len());
}

#[test]
fn invalid_project_is_not_saved_and_old_file_survives() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.ssim");
    file::save(&full(), &path).unwrap();
    let before = fs::read(&path).unwrap();

    let mut bad = full();
    bad.studies[0].part = Some(PartId(777));
    assert!(matches!(
        file::save(&bad, &path),
        Err(FileError::Invalid(_))
    ));
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(names_in(dir.path()), vec!["a.ssim"]);

    // A STEP file that does not match its checksum is refused too.
    let mut bad = full();
    bad.parts[0].step.bytes = Arc::new(b"changed".to_vec());
    assert!(matches!(
        file::save(&bad, &path),
        Err(FileError::Damaged(_))
    ));
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn failed_replace_leaves_no_temp_file() {
    // The target is a folder, so the final rename must fail (on Linux and Windows).
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("a.ssim");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("keep.txt"), b"keep").unwrap();
    assert!(matches!(
        file::save(&full(), &target),
        Err(FileError::Io { .. })
    ));
    assert_eq!(names_in(dir.path()), vec!["a.ssim"]);
    assert_eq!(fs::read(target.join("keep.txt")).unwrap(), b"keep");
}

#[test]
fn saving_over_existing_file_replaces_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.ssim");
    file::save(&Project::new("First"), &path).unwrap();
    assert_eq!(file::open(&path).unwrap().name, "First");
    let p = full();
    file::save(&p, &path).unwrap();
    assert_eq!(file::open(&path).unwrap(), p);
    assert_eq!(names_in(dir.path()), vec!["a.ssim"]);
}

#[test]
fn newer_format_is_refused() {
    let bytes = tampered(|e| {
        let s = String::from_utf8(e[0].1.clone()).unwrap();
        e[0].1 = s
            .replace(
                &format!("\"format_version\": {FORMAT_VERSION}"),
                &format!("\"format_version\": {}", FORMAT_VERSION + 1),
            )
            .into_bytes();
    });
    let err = file::from_bytes(&bytes).unwrap_err();
    let newer = FORMAT_VERSION + 1;
    assert!(matches!(err, FileError::TooNew { found } if found == newer));
    assert_eq!(
        err.to_string(),
        format!(
            "This project was saved by a newer version of SimpleSim (file version {newer}). Please update SimpleSim to open it."
        )
    );
}

#[test]
fn missing_format_version_is_an_error() {
    let bytes = make_zip(&[("project.json".into(), b"{\"name\": \"x\"}".to_vec())]);
    assert!(matches!(
        file::from_bytes(&bytes),
        Err(FileError::Damaged(_))
    ));
}

#[test]
fn changed_step_is_damaged() {
    let p = full();
    let name = format!("parts/{}.step", p.parts[1].id);
    // Same length, different content.
    let bytes = tampered(|e| {
        let entry = e.iter_mut().find(|(n, _)| *n == name).unwrap();
        entry.1[10] ^= 0xff;
    });
    let err = file::from_bytes(&bytes).unwrap_err();
    assert!(matches!(err, FileError::Damaged(_)));
    assert!(err.to_string().contains("'Washer'"));
    assert!(err.to_string().contains("damaged"));
    // Different length.
    let bytes = tampered(|e| {
        let entry = e.iter_mut().find(|(n, _)| *n == name).unwrap();
        entry.1.push(0);
    });
    assert!(matches!(
        file::from_bytes(&bytes),
        Err(FileError::Damaged(m)) if m.contains("'Washer'")
    ));
}

#[test]
fn missing_step_names_the_part() {
    let p = full();
    let name = format!("parts/{}.step", p.parts[0].id);
    let bytes = tampered(|e| e.retain(|(n, _)| *n != name));
    let err = file::from_bytes(&bytes).unwrap_err();
    assert!(err.to_string().contains("'Bracket'"));
}

#[test]
fn not_a_zip_or_no_project_json() {
    assert!(matches!(
        file::from_bytes(b"hello, this is plain text"),
        Err(FileError::NotASimpleSimFile(_))
    ));
    let bytes = make_zip(&[("other.txt".into(), b"x".to_vec())]);
    assert!(matches!(
        file::from_bytes(&bytes),
        Err(FileError::NotASimpleSimFile(_))
    ));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("x.ssim");
    fs::write(&path, b"not a zip").unwrap();
    assert!(matches!(
        file::open(&path),
        Err(FileError::NotASimpleSimFile(_))
    ));
    assert!(matches!(
        file::open(&dir.path().join("missing.ssim")),
        Err(FileError::Io { .. })
    ));
}

#[test]
fn dangling_reference_is_invalid() {
    let bytes = tampered(|e| {
        let mut v: serde_json::Value = serde_json::from_slice(&e[0].1).unwrap();
        v["studies"][0]["part"] = serde_json::json!(777);
        e[0].1 = serde_json::to_vec_pretty(&v).unwrap();
    });
    let err = file::from_bytes(&bytes).unwrap_err();
    assert!(matches!(&err, FileError::Invalid(_)));
    assert!(err.to_string().contains("Study 'Static 3D' uses part 777"));
}

#[test]
fn unknown_entries_are_ignored() {
    let p = full();
    let bytes = tampered(|e| {
        e.push(("runs/1/mesh.bin".into(), vec![1, 2, 3]));
        e.push(("something/else.txt".into(), b"hi".to_vec()));
    });
    assert_eq!(file::from_bytes(&bytes).unwrap(), p);
}

fn sample_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/format_v1_sample.ssim")
}

/// Builds the project stored in `format_v1_sample.ssim`.
fn sample_project() -> Project {
    let mut p = full();
    p.name = "Format 1 sample".into();
    p
}

/// One-off helper that wrote `tests/data/format_v1_sample.ssim`. It must never be run
/// again: the file is a frozen record of what format version 1 looks like.
#[test]
#[ignore = "frozen sample: never regenerate"]
fn write_format_v1_sample() {
    file::save(&sample_project(), &sample_path()).unwrap();
}

#[test]
fn format_v1_sample_opens() {
    let p = file::open(&sample_path()).unwrap();
    // Opening upgrades the project to the current format (v1 -> v2 adds section edges).
    assert_eq!(p.format_version, FORMAT_VERSION);
    assert_eq!(p.sections.len(), 1);
    assert!(p.sections[0].edges.is_empty());
    assert_eq!(p.name, "Format 1 sample");
    assert_eq!(p.parts.len(), 2);
    assert_eq!(p.parts[0].name, "Bracket");
    assert_eq!(p.parts[1].step.bytes.len(), 5000);
    assert_eq!(p.studies.len(), 3);
    assert_eq!(p.studies[0].dimension, Dimension::Solid3d);
    assert_eq!(
        p.studies[1].dimension,
        Dimension::PlaneStress { thickness: 5.0 }
    );
    assert_eq!(p.studies[2].dimension, Dimension::Axisymmetric);
    assert_eq!(p.materials[0].youngs_modulus, 210000.0);
    assert_eq!(p.next_id, 22);
}

/// A version 1 `project.json`, written by hand: one part, a section with an axis, an
/// edge group, an edge-pressure load and a plane-strain study on the section.
fn v1_json(step: &StepFile) -> String {
    format!(
        r#"{{
  "format_version": 1,
  "name": "Hand-written v1",
  "display_units": "mm_n_mpa",
  "next_id": 12,
  "parts": [{{
    "id": 1, "name": "Washer",
    "step": {{"file_name": "w.step", "sha256": "{sha}", "size_bytes": {size}}},
    "faces": []
  }}],
  "face_groups": [],
  "materials": [],
  "material_cells": [{{"id": 4, "name": "Material", "material": null}}],
  "mesh_cells": [{{"id": 5, "name": "Mesh", "settings": {{"element": "linear",
    "size": {{"type": "auto"}}, "min_size": null, "curvature": null, "controls": []}}}}],
  "fixture_cells": [{{"id": 6, "name": "Fixtures", "fixtures": [{{"id": 8, "name": "Fixed 1",
    "suppressed": false, "target": {{"type": "edge_group", "group": 3}},
    "kind": {{"type": "fixed"}}}}]}}],
  "load_cells": [{{"id": 7, "name": "Loads", "loads": [{{"id": 9, "name": "Edge pressure",
    "suppressed": false, "target": {{"type": "edges", "section": 2, "edges": [4]}},
    "kind": {{"type": "pressure", "value": 2.0}}}}]}}],
  "sections": [{{
    "id": 2, "name": "Cut", "part": 1,
    "source": {{"type": "plane", "origin": {{"x": 0.0, "y": 0.0, "z": 0.0}},
                "normal": {{"x": 0.0, "y": 1.0, "z": 0.0}}}},
    "axes": {{"u": {{"x": 1.0, "y": 0.0, "z": 0.0}}, "v": {{"x": 0.0, "y": 0.0, "z": 1.0}}}},
    "axis": {{"origin": {{"x": 0.0, "y": 0.0, "z": 0.0}}, "direction": {{"x": 0.0, "y": 0.0, "z": 1.0}}}}
  }}],
  "edge_groups": [{{"id": 3, "name": "Bore", "section": 2, "edges": [1, 2]}}],
  "studies": [{{
    "id": 11, "name": "Plane strain", "kind": "static_stress",
    "dimension": {{"type": "plane_strain"}}, "section": 2, "part": 1,
    "material_cell": 4, "mesh_cell": 5, "fixture_cell": 6, "load_cell": 7,
    "solver_settings": {{}}, "status": "needs_re_run"
  }}]
}}"#,
        sha = step.sha256,
        size = step.size_bytes
    )
}

#[test]
fn hand_written_v1_file_migrates_to_current() {
    let step = StepFile::new("w.step", b"ISO-10303-21; washer".to_vec());
    let json = v1_json(&step);
    let bytes = make_zip(&[
        ("project.json".into(), json.into_bytes()),
        ("parts/1.step".into(), step.bytes.to_vec()),
    ]);
    let p = file::from_bytes(&bytes).unwrap();
    // v1 -> v2 -> v3 (and on to the current version).
    assert_eq!(p.format_version, FORMAT_VERSION);
    assert_eq!(p.sections.len(), 1);
    assert!(p.sections[0].edges.is_empty());
    assert_eq!(p.sections[0].name, "Cut");
    assert_eq!(p.edge_groups[0].edges, vec![EdgeId(1), EdgeId(2)]);
    assert_eq!(p.studies[0].dimension, Dimension::PlaneStrain);
    assert_eq!(p.studies[0].section, Some(SectionId(2)));
    assert!(p.validate().is_empty(), "{:?}", p.validate());

    // Saves as the current version with an "edges" list, and the round trip is equal.
    let saved = file::to_bytes(&p).unwrap();
    let json = String::from_utf8(entries(&saved)[0].1.clone()).unwrap();
    assert!(json.contains(&format!("\"format_version\": {FORMAT_VERSION}")));
    assert!(json.contains("\"edges\": []"));
    assert_eq!(file::from_bytes(&saved).unwrap(), p);
}

#[test]
fn section_edges_round_trip() {
    let mut p = full();
    let edge = |id: u32, fp: &str| SectionEdge {
        id: EdgeId(id),
        kind: EdgeKind::Line,
        length: 10.0,
        start: v(0.0, 0.0, 0.0),
        end: v(10.0, 0.0, 0.0),
        midpoint: v(5.0, 0.0, 0.0),
        fingerprint: fp.into(),
    };
    p.sections[0].edges = Arc::new(vec![edge(0, "line:10:a"), edge(1, "line:10:b")]);
    let back = file::from_bytes(&file::to_bytes(&p).unwrap()).unwrap();
    assert_eq!(back, p);
    assert_eq!(back.sections[0].edges.len(), 2);
}

/// A version 2 `project.json`, written by hand: one part, two materials (a steel with a
/// yield strength, a cast iron with only an ultimate strength), a 3D study using the
/// cast iron, and a section with one known edge.
fn v2_json(step: &StepFile) -> String {
    format!(
        r#"{{
  "format_version": 2,
  "name": "Hand-written v2",
  "display_units": "mm_n_mpa",
  "next_id": 14,
  "parts": [{{
    "id": 1, "name": "Bracket",
    "step": {{"file_name": "b.step", "sha256": "{sha}", "size_bytes": {size}}},
    "faces": []
  }}],
  "face_groups": [],
  "materials": [
    {{"id": 2, "name": "Steel", "youngs_modulus": 210000.0, "poisson_ratio": 0.3,
      "density": 7.85e-9, "yield_strength": 250.0, "ultimate_strength": 400.0,
      "notes": "", "source": {{"type": "user"}}}},
    {{"id": 3, "name": "Cast iron", "youngs_modulus": 100000.0, "poisson_ratio": 0.26,
      "density": 7.2e-9, "yield_strength": null, "ultimate_strength": 214.0,
      "notes": "brittle", "source": {{"type": "built_in", "reference": "test"}}}}
  ],
  "material_cells": [{{"id": 4, "name": "Material", "material": 3}}],
  "mesh_cells": [{{"id": 5, "name": "Mesh", "settings": {{"element": "quadratic",
    "size": {{"type": "auto"}}, "min_size": null, "curvature": null, "controls": []}}}}],
  "fixture_cells": [{{"id": 6, "name": "Fixtures", "fixtures": []}}],
  "load_cells": [{{"id": 7, "name": "Loads", "loads": []}}],
  "sections": [{{
    "id": 8, "name": "Cut", "part": 1,
    "source": {{"type": "plane", "origin": {{"x": 0.0, "y": 0.0, "z": 0.0}},
                "normal": {{"x": 0.0, "y": 1.0, "z": 0.0}}}},
    "axes": {{"u": {{"x": 1.0, "y": 0.0, "z": 0.0}}, "v": {{"x": 0.0, "y": 0.0, "z": 1.0}}}},
    "axis": null,
    "edges": [{{"id": 0, "kind": "line", "length": 10.0,
      "start": {{"x": 0.0, "y": 0.0, "z": 0.0}}, "end": {{"x": 10.0, "y": 0.0, "z": 0.0}},
      "midpoint": {{"x": 5.0, "y": 0.0, "z": 0.0}}, "fingerprint": "line:10"}}]
  }}],
  "edge_groups": [],
  "studies": [{{
    "id": 13, "name": "Static 1", "kind": "static_stress",
    "dimension": {{"type": "solid3d"}}, "section": null, "part": 1,
    "material_cell": 4, "mesh_cell": 5, "fixture_cell": 6, "load_cell": 7,
    "solver_settings": {{}}, "status": "needs_re_run"
  }}]
}}"#,
        sha = step.sha256,
        size = step.size_bytes
    )
}

#[test]
fn hand_written_v2_file_migrates_to_current() {
    let step = StepFile::new("b.step", b"ISO-10303-21; bracket".to_vec());
    let bytes = make_zip(&[
        ("project.json".into(), v2_json(&step).into_bytes()),
        ("parts/1.step".into(), step.bytes.to_vec()),
    ]);
    let p = file::from_bytes(&bytes).unwrap();
    assert_eq!(p.format_version, FORMAT_VERSION);
    assert_eq!(p.name, "Hand-written v2");
    // v2 -> v3: every material gets an unknown compressive strength; nothing else moves.
    assert_eq!(p.materials.len(), 2);
    assert!(p.materials.iter().all(|m| m.compressive_strength.is_none()));
    assert_eq!(p.materials[0].yield_strength, Some(250.0));
    assert_eq!(p.materials[0].ultimate_strength, Some(400.0));
    assert_eq!(p.materials[1].yield_strength, None);
    assert_eq!(p.materials[1].ultimate_strength, Some(214.0));
    assert_eq!(p.materials[1].notes, "brittle");
    assert_eq!(p.sections[0].edges.len(), 1);
    assert_eq!(p.sections[0].edges[0].fingerprint, "line:10");
    assert_eq!(p.studies[0].dimension, Dimension::Solid3d);
    assert!(p.validate().is_empty(), "{:?}", p.validate());

    // Saves as the current version with the new field, and the round trip is equal.
    let saved = file::to_bytes(&p).unwrap();
    let json = String::from_utf8(entries(&saved)[0].1.clone()).unwrap();
    assert!(json.contains(&format!("\"format_version\": {FORMAT_VERSION}")));
    assert!(json.contains("\"compressive_strength\": null"));
    assert_eq!(file::from_bytes(&saved).unwrap(), p);
}

#[test]
fn compressive_strength_round_trips_and_must_be_positive() {
    let mut p = full();
    p.materials[0].compressive_strength = Some(752.0);
    let back = file::from_bytes(&file::to_bytes(&p).unwrap()).unwrap();
    assert_eq!(back.materials[0].compressive_strength, Some(752.0));
    assert_eq!(back, p);
    p.materials[0].compressive_strength = Some(-752.0);
    let problems = p.validate();
    assert!(
        problems.iter().any(|q| q
            .message
            .contains("compressive strength must be above zero")),
        "{problems:?}"
    );
    assert!(file::to_bytes(&p).is_err());
}

/// `format_v2_sample.ssim` was saved by format version 2 (the `full()` project of that
/// version, named "Format 2 sample"). Frozen: never regenerate it.
#[test]
fn format_v2_sample_opens() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/format_v2_sample.ssim");
    let p = file::open(&path).unwrap();
    assert_eq!(p.format_version, FORMAT_VERSION);
    assert_eq!(p.name, "Format 2 sample");
    assert_eq!(p.parts.len(), 2);
    assert_eq!(p.studies.len(), 3);
    assert_eq!(p.materials.len(), 1);
    assert_eq!(p.materials[0].name, "Steel");
    assert_eq!(p.materials[0].yield_strength, Some(250.0));
    // v2 -> v3: the compressive strength is not known.
    assert_eq!(p.materials[0].compressive_strength, None);
    assert_eq!(p.next_id, 22);
}

/// `format_v3_sample.ssim` was saved by format version 3: the `full()` project of that
/// version named "Format 3 sample", with a compressive strength of 600 MPa on the steel
/// and a remote load "Remote pull" added to the 3D load cell. Frozen: never regenerate it.
#[test]
fn format_v3_sample_opens() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/format_v3_sample.ssim");
    let p = file::open(&path).unwrap();
    assert_eq!(p.format_version, FORMAT_VERSION);
    assert_eq!(p.name, "Format 3 sample");
    assert_eq!(p.parts.len(), 2);
    assert_eq!(p.studies.len(), 3);
    assert_eq!(p.next_id, 23);
    assert_eq!(p.materials[0].compressive_strength, Some(600.0));
    // v3 -> v4: same in every direction, default directions, rigid remote load, stop.
    assert_eq!(p.materials[0].orthotropic, None);
    assert_eq!(p.materials[0].youngs_modulus, 210000.0);
    assert!(
        p.material_cells
            .iter()
            .all(|c| c.orientation == MaterialOrientation::default())
    );
    let remote = p.load_cells[0]
        .loads
        .iter()
        .find(|l| l.name == "Remote pull")
        .unwrap();
    assert_eq!(
        remote.kind,
        LoadKind::Remote {
            point: v(0.0, 0.0, 50.0),
            force: v(10.0, 0.0, 0.0),
            moment: v(0.0, 0.0, 0.0),
            mass: Some(0.001),
            connection: RemoteConnection::Rigid,
        }
    );
    assert!(
        p.studies
            .iter()
            .all(|s| s.solver_settings.free_parts == FreeParts::Stop)
    );
    assert!(p.validate().is_empty(), "{:?}", p.validate());
    // Saved again it is a file of the current version, and the round trip is equal.
    let saved = file::to_bytes(&p).unwrap();
    let json = String::from_utf8(entries(&saved)[0].1.clone()).unwrap();
    assert!(json.contains(&format!("\"format_version\": {FORMAT_VERSION}")));
    // A rigid connection is the default and is left out, as `free_parts: stop` is.
    assert!(!json.contains("\"connection\""));
    assert_eq!(file::from_bytes(&saved).unwrap(), p);
}

/// The inputs hash of every study in the version 3 sample is exactly what the version 3
/// code gave (computed once with the version 3 code on this same file), so results
/// made before version 4 do not show as out of date. The 3D study has a remote load.
#[test]
fn format_v3_sample_keeps_its_inputs_hashes() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/format_v3_sample.ssim");
    let p = file::open(&path).unwrap();
    let hash = |name: &str| {
        let s = p.studies.iter().find(|s| s.name == name).unwrap();
        run::study_inputs_hash(&p, s.id).unwrap()
    };
    assert_eq!(
        hash("Static 3D"),
        "9c3c90da8139f5897a6211670beb43ff8aa578d39c18d5a1476ce4257ebcc658"
    );
    assert_eq!(
        hash("Static plane"),
        "2bec32761fa34bb09395a76e492fe5170be332e57bc8857760fbcf8be1bbbb8d"
    );
    assert_eq!(
        hash("Static axi"),
        "da272f0c52f2dfeefbdae2ee1007e0b770679c171db8bcf401a4cfbda0d3b48d"
    );
}

/// Every field added in format version 4 survives save and open.
#[test]
fn format_v4_fields_round_trip() {
    let mut p = full();
    let o = Orthotropic {
        e1: 11_000.0,
        e2: 900.0,
        e3: 900.0,
        g12: 700.0,
        g13: 650.0,
        g23: 60.0,
        nu12: 0.37,
        nu13: 0.42,
        nu23: 0.47,
    };
    p.materials[0].orthotropic = Some(o);
    p.materials[0].keep_in_step();
    let edge = orthotropic::resolve_orientation(
        &p,
        &OrientationSource::Edge {
            direction: v(1.0, 1.0, 0.0),
            stacked: PartAxis::Z,
        },
    )
    .unwrap();
    p.material_cells[0].orientation = edge;
    p.studies[0].solver_settings.free_parts = FreeParts::InertiaRelief;
    p.studies[1].solver_settings.free_parts = FreeParts::SoftSprings;
    let part = p.parts[0].id;
    let id = LoadId(p.allocate_id());
    p.load_cells[0].loads.push(Load {
        id,
        name: "Handle".into(),
        suppressed: false,
        target: Target::Faces {
            part,
            faces: vec![FaceId(2)],
        },
        kind: LoadKind::Remote {
            point: v(1.0, 2.0, 3.0),
            force: v(0.0, 0.0, -5.0),
            moment: v(0.0, 7.0, 0.0),
            mass: None,
            connection: RemoteConnection::Flexible,
        },
    });
    assert!(p.validate().is_empty(), "{:?}", p.validate());
    let saved = file::to_bytes(&p).unwrap();
    let back = file::from_bytes(&saved).unwrap();
    assert_eq!(back, p);
    let json = String::from_utf8(entries(&saved)[0].1.clone()).unwrap();
    assert!(json.contains(&format!("\"format_version\": {FORMAT_VERSION}")));
    assert!(json.contains("\"free_parts\": \"inertia_relief\""));
    assert!(json.contains("\"connection\": \"flexible\""));
    assert!(json.contains("\"g23\": 60.0"));

    // A face source with its face, and one whose face was lost, round trip too.
    let mut p = back;
    p.material_cells[0].orientation = orthotropic::resolve_orientation(
        &p,
        &OrientationSource::Face {
            part,
            face: Some(FaceId(1)),
            normal_is: NormalIs::Direction3,
            other: PartAxis::Y,
        },
    )
    .unwrap();
    assert_eq!(file::from_bytes(&file::to_bytes(&p).unwrap()).unwrap(), p);
    if let OrientationSource::Face { face, .. } = &mut p.material_cells[0].orientation.source {
        *face = None;
    }
    assert_eq!(file::from_bytes(&file::to_bytes(&p).unwrap()).unwrap(), p);
}

/// The default solver settings are written as `{}`.
#[test]
fn default_solver_settings_are_written_compactly() {
    let json = serde_json::to_string(&SolverSettings::default()).unwrap();
    assert_eq!(json, "{}");
    let back: SolverSettings = serde_json::from_str("{}").unwrap();
    assert_eq!(back, SolverSettings::default());
}
