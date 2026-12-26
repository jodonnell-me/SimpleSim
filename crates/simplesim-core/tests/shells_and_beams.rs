//! File format version 12 (issue #362): parts calculated as shells, frames of beams and their
//! cross-sections, and their joints, loads and fixtures. The geometry here is written by hand.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use simplesim_core::assembly::{
    joints_current, joints_key, loose_items, run_problems, stale_studies,
};
use simplesim_core::command::CellKind;
use simplesim_core::run::study_inputs_hash;
use simplesim_core::*;
use std::path::Path;
use std::sync::Arc;

// ---------------------------------------------------------------- the frozen v10 file

fn sample_path() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/format_v10_bodies_sample.ssim")
}

/// Fingerprints written down when the sample was made, by the version 10 code.
const HASHES: [(&str, &str); 3] = [
    (
        "Static",
        "b1bebc3b99e630dcd0bd37fc45c97cb463b8132d1f1cdff3726a26f85a4a7484",
    ),
    (
        "Plain",
        "bcd6ce8c9b83d81ed65d05ba7d73cb12277701c782e2d11fdee96eba76be89a9",
    ),
    (
        "One body",
        "573117b8f633a7617857ae8692b9ebf10a916638f1452ce3acff6daab66346fb",
    ),
];
const JOINTS_KEY: &str = "1f8d368de98774d193c5b933a98dcbadb7624f619e86e5377a5382a0dbd396bc";

fn project_json(bytes: &[u8]) -> serde_json::Value {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    serde_json::from_reader(zip.by_name("project.json").unwrap()).unwrap()
}

#[test]
fn format_v10_sample_opens_and_solids_are_saved_as_before() {
    let bytes = std::fs::read(sample_path()).unwrap();
    let mut raw = project_json(&bytes);
    assert_eq!(raw["format_version"], 10);
    let p = file::from_bytes(&bytes).unwrap();
    assert_eq!(p.format_version, FORMAT_VERSION);
    assert_eq!(FORMAT_VERSION, 12);
    // Saved again, only the version number differs: nothing was added or lost.
    raw["format_version"] = FORMAT_VERSION.into();
    let saved = file::to_bytes(&p).unwrap();
    assert_eq!(project_json(&saved), raw);
    assert_eq!(file::from_bytes(&saved).unwrap(), p);
    assert!(p.frames.is_empty() && p.cross_sections.is_empty());
    assert!(p.parts.iter().all(|x| x.shell.is_none()));
    let glue = &p.studies[0].assembly.joints[0];
    assert_eq!(
        (glue.name.as_str(), glue.kind),
        ("Glue", JointKind::Sliding)
    );
}

#[test]
fn format_v10_fingerprints_and_joints_do_not_change() {
    let p = file::open(&sample_path()).unwrap();
    for (name, hash) in HASHES {
        let id = p.studies.iter().find(|s| s.name == name).unwrap().id;
        assert_eq!(study_inputs_hash(&p, id).unwrap(), hash, "{name}");
        assert_eq!(run_problems(&p, id), Vec::<String>::new());
    }
    let study = p.studies[0].id;
    assert_eq!(joints_key(&p, study).unwrap(), JOINTS_KEY);
    assert!(joints_current(&p, study));
}

/// Made by the 0.9.5 code: the version 10 sample of `tests/fine_model.rs` with two fine models.
/// The fingerprints are what that code gave for the study and for them.
#[test]
fn format_v11_sample_opens_and_keeps_every_value() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/format_v11_sample.ssim");
    let bytes = std::fs::read(path).unwrap();
    let mut raw = project_json(&bytes);
    assert_eq!(raw["format_version"], 11);
    let p = file::from_bytes(&bytes).unwrap();
    raw["format_version"] = FORMAT_VERSION.into();
    let saved = file::to_bytes(&p).unwrap();
    assert_eq!(project_json(&saved), raw);
    assert_eq!(file::from_bytes(&saved).unwrap(), p);
    let s = p.studies.iter().find(|s| s.name == "Base only").unwrap();
    assert_eq!(
        study_inputs_hash(&p, s.id).unwrap(),
        "f548ca5f293b9ebfc82a20ea54a014962c7413fadfdd3e2f18d016a54eba458d"
    );
    let fine: Vec<(&str, String)> = (s.fine_models.iter())
        .map(|f| {
            let hash = fine_model::fine_model_inputs_hash(&p, f.id).unwrap();
            (f.name.as_str(), hash)
        })
        .collect();
    let want = [
        (
            "Corner",
            "1ad4cd72b85f69660df9e5111c04e9d885e31f37880315f118dd8d0486524d24",
        ),
        (
            "Middle",
            "b479e060c93dd817c5422b577b9670144669e70fc5f082899408c559b76b56d3",
        ),
    ];
    assert_eq!(fine, want.map(|(n, h)| (n, h.to_string())));
}

// ---------------------------------------------------------------- a project to work with

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn flat(id: u32, area: f64, c: Vec3, n: Vec3) -> Face {
    Face {
        id: FaceId(id),
        kind: FaceKind::Plane,
        area,
        centroid: c,
        normal: Some(n),
        axis: None,
        radius: None,
        fingerprint: format!("plane {area} {c:?} {n:?}"),
    }
}

fn line(id: u32, start: Vec3, end: Vec3) -> PartEdge {
    let mid = v(
        (start.x + end.x) / 2.0,
        (start.y + end.y) / 2.0,
        (start.z + end.z) / 2.0,
    );
    PartEdge {
        id: PartEdgeId(id),
        kind: EdgeKind::Line,
        length: end.minus(start).length(),
        start,
        end,
        midpoint: mid,
        fingerprint: format!("line {start:?} {end:?}"),
        circle: None,
    }
}

fn hole_edge(id: u32, z: f64) -> PartEdge {
    let start = v(24.5, 20.0, z);
    PartEdge {
        id: PartEdgeId(id),
        kind: EdgeKind::Arc,
        length: 9.0 * std::f64::consts::PI,
        start,
        end: start,
        midpoint: v(15.5, 20.0, z),
        fingerprint: format!("ring {z}"),
        circle: Some(EdgeCircle {
            centre: v(20.0, 20.0, z),
            normal: v(0.0, 0.0, 1.0),
            radius: 4.5,
        }),
    }
}

const TOP: u32 = 1;
const BOTTOM: u32 = 2;
const WALL: u32 = 3;
const SIDE: u32 = 4;
const RING: u32 = 1;
const FOLD: u32 = 2;
const UNDER: u32 = 3;

/// Some faces and edges of a folded sheet 2 mm thick whose lower side is at z = `z`: a plate
/// of 100 × 40 mm with a hole, and a wall standing on it.
fn sheet(z: f64) -> (Vec<Face>, Vec<PartEdge>) {
    let faces = vec![
        flat(TOP, 4000.0, v(50.0, 20.0, z + 2.0), v(0.0, 0.0, 1.0)),
        flat(BOTTOM, 4000.0, v(50.0, 20.0, z), v(0.0, 0.0, -1.0)),
        flat(WALL, 1200.0, v(50.0, 0.0, z + 15.0), v(0.0, 1.0, 0.0)),
        flat(SIDE, 80.0, v(100.0, 20.0, z + 1.0), v(1.0, 0.0, 0.0)),
    ];
    let edges = vec![
        hole_edge(RING, z + 2.0),
        line(FOLD, v(0.0, 0.0, z + 2.0), v(100.0, 0.0, z + 2.0)),
        line(UNDER, v(0.0, 40.0, z), v(100.0, 40.0, z)),
    ];
    (faces, edges)
}

fn step(text: &str) -> StepFile {
    StepFile::new("sheet.step", text.as_bytes().to_vec())
}

fn measured(face: u32, t: f64) -> ShellFace {
    ShellFace {
        measured: Some(t),
        ..ShellFace::new(FaceId(face))
    }
}

struct World {
    s: Session,
    /// A folded sheet, and a second one 2 mm above it.
    a: PartId,
    b: PartId,
    study: StudyId,
    steel: MaterialId,
    alu: MaterialId,
    tube: CrossSectionId,
}

fn world() -> World {
    let mut s = Session::new(Project::new("Shells"));
    let mut add = |c: Command| s.apply(c).unwrap().created;
    let mut material = |i: usize| {
        let material = materials::starter_materials()[i].clone();
        MaterialId(add(Command::AddMaterial { material })[0])
    };
    let (steel, alu) = (material(0), material(1));
    let mut part = |name: &str, z: f64| {
        let (faces, edges) = sheet(z);
        PartId(
            add(Command::AddPart {
                name: name.into(),
                step: step(name),
                faces,
                edges,
            })[0],
        )
    };
    let (a, b) = (part("Bracket", 0.0), part("Cover", 2.0));
    let study = StudyId(
        add(Command::NewStudy {
            name: "Static".into(),
            dimension: Dimension::Solid3d,
            part: Some(a),
            section: None,
        })[0],
    );
    add(Command::SetStudyMaterial {
        study,
        material: Some(steel),
    });
    let tube = CrossSectionId(
        add(Command::AddCrossSection {
            name: "Tube 20".into(),
            shape: SectionShape::RoundTube {
                diameter: 20.0,
                wall: 2.0,
            },
        })[0],
    );
    World {
        s,
        a,
        b,
        study,
        steel,
        alu,
        tube,
    }
}

fn on(part: PartId, faces: &[u32]) -> Target {
    Target::Faces {
        part,
        faces: faces.iter().map(|f| FaceId(*f)).collect(),
    }
}

fn edges(part: PartId, edges: &[u32]) -> Target {
    Target::PartEdges {
        part,
        edges: edges.iter().map(|e| PartEdgeId(*e)).collect(),
    }
}

fn beams(frame: FrameId, beams: &[u32]) -> Target {
    Target::Beams {
        frame,
        beams: beams.iter().map(|b| BeamId(*b)).collect(),
    }
}

fn points(frame: FrameId, points: &[u32]) -> Target {
    Target::BeamPoints {
        frame,
        points: points.iter().map(|x| BeamPointId(*x)).collect(),
    }
}

fn point(id: u32, x: f64, y: f64, z: f64) -> BeamPoint {
    BeamPoint {
        id: BeamPointId(id),
        position: v(x, y, z),
    }
}

fn beam(id: u32, a: u32, b: u32) -> Beam {
    Beam::new(BeamId(id), BeamPointId(a), BeamPointId(b))
}

fn force(z: f64) -> LoadKind {
    LoadKind::Force {
        direction: ForceDirection::Vector {
            force: v(0.0, 0.0, z),
            system: None,
        },
        distribution: ForceDistribution::Total,
    }
}

fn touch(length: Option<f64>) -> JointFacts {
    JointFacts {
        area: if length.is_some() { 0.0 } else { 36.0 },
        gap: 0.0,
        overlap: 0.0,
        length,
        distance: Some(1.0),
    }
}

impl World {
    fn p(&self) -> &Project {
        self.s.project()
    }

    fn st(&self) -> &Study {
        self.p().study(self.study).unwrap()
    }

    /// Applies a command and checks that undo and redo give exactly the projects before
    /// and after it, and that the project survives being saved.
    fn ok(&mut self, c: Command) -> Outcome {
        let before = self.p().clone();
        // As the command log and MCP keep it (file contents are not in it).
        let json = serde_json::to_string(&c).unwrap();
        let again = serde_json::to_string(&serde_json::from_str::<Command>(&json).unwrap());
        assert_eq!(
            again.unwrap(),
            json,
            "a command survives being written down"
        );
        let out = self.s.apply(c).unwrap();
        let after = self.p().clone();
        self.s.undo().unwrap();
        assert_eq!(self.p(), &before, "undo");
        self.s.redo().unwrap();
        assert_eq!(self.p(), &after, "redo");
        let back = file::from_bytes(&file::to_bytes(&after).unwrap()).unwrap();
        assert_eq!(back, after, "saved and opened");
        out
    }

    fn no(&mut self, c: Command) -> String {
        let before = self.p().clone();
        let e = self.s.apply(c).unwrap_err().to_string();
        assert_eq!(self.p(), &before, "a refused command changes nothing");
        e
    }

    fn warnings(&self) -> Vec<String> {
        (self.p().warnings().into_iter())
            .map(|x| x.message)
            .collect()
    }

    fn hash(&self) -> String {
        study_inputs_hash(self.p(), self.study).unwrap()
    }

    /// Marks every study as run.
    fn done(&mut self) {
        let mut p = self.p().clone();
        for s in &mut p.studies {
            s.status = StudyStatus::UpToDate;
        }
        self.s = Session::new(p);
    }

    fn needs_run(&self) -> bool {
        self.st().status == StudyStatus::NeedsReRun
    }

    fn shell(part: PartId, faces: Vec<ShellFace>, edges: &[u32]) -> Command {
        Command::SetPartShell {
            part,
            faces,
            edges: edges.iter().map(|e| PartEdgeId(*e)).collect(),
        }
    }

    /// The bracket as a shell of its plate and wall.
    fn bracket_shell(&mut self) {
        let faces = vec![measured(TOP, 2.0), measured(WALL, 2.0)];
        self.ok(Self::shell(self.a, faces, &[RING, FOLD]));
    }

    fn both_shells(&mut self) {
        self.bracket_shell();
        self.ok(Self::shell(self.b, vec![measured(TOP, 2.0)], &[RING, FOLD]));
        self.ok(Command::SetStudyParts {
            study: self.study,
            parts: vec![self.a, self.b],
        });
    }

    fn load(&self, name: &str, target: Target, kind: LoadKind) -> Command {
        Command::AddLoad {
            study: self.study,
            name: name.into(),
            target,
            kind,
        }
    }

    fn fixture(&self, name: &str, target: Target, kind: FixtureKind) -> Command {
        Command::AddFixture {
            study: self.study,
            name: name.into(),
            target,
            kind,
        }
    }

    /// Four points on the corners of the plate's height and three beams, in the study.
    fn rack(&mut self) -> FrameId {
        let tube = Some(self.tube);
        let make = |id, a, b| Beam {
            section: tube,
            ..beam(id, a, b)
        };
        let c = Command::AddFrame {
            name: "Rack".into(),
            points: vec![
                point(1, 0.0, 20.0, 2.0),
                point(2, 0.0, 20.0, 300.0),
                point(3, 400.0, 20.0, 300.0),
                point(4, 400.0, 20.0, 2.0),
            ],
            beams: vec![make(1, 1, 2), make(2, 2, 3), make(3, 3, 4)],
            source: None,
            studies: vec![self.study],
        };
        FrameId(self.ok(c).created[0])
    }

    fn found(&self, pairs: Vec<FoundJoint>, sheets: Vec<FoundSheetJoint>) -> Command {
        Command::SetFoundJoints {
            study: self.study,
            found: FoundJoints {
                key: joints_key(self.p(), self.study).unwrap(),
                gap_limit: 0.01,
                pairs,
                sheets,
                by_hand: Vec::new(),
                overlaps: Vec::new(),
            },
        }
    }

    fn joint(&self, name: &str) -> &Joint {
        let mut all = self.st().assembly.joints.iter();
        all.find(|j| j.name == name).unwrap()
    }

    fn add_joint(&self, a: Target, b: Target, kind: JointKind) -> Command {
        Command::AddJoint {
            study: self.study,
            name: String::new(),
            a,
            b,
            kind,
            gap_limit: None,
        }
    }
}

// ---------------------------------------------------------------- shells

#[test]
fn a_solid_becomes_a_shell_and_a_solid_again() {
    let mut w = world();
    w.ok(w.load(
        "Push",
        on(w.a, &[TOP]),
        LoadKind::Pressure { value: 1.0.into() },
    ));
    w.ok(w.load("Both", on(w.a, &[TOP, SIDE]), force(5.0)));
    w.ok(w.fixture("Side", on(w.a, &[SIDE]), FixtureKind::Fixed));
    w.ok(w.fixture("Line", edges(w.a, &[UNDER]), FixtureKind::Fixed));
    let group = Command::AddFaceGroup {
        name: "Skin".into(),
        part: w.a,
        faces: vec![FaceId(TOP), FaceId(BOTTOM)],
    };
    w.ok(group);
    let solid = w.hash();
    w.done();
    let faces = vec![measured(WALL, 2.0), measured(TOP, 2.0)];
    let own = [PartEdgeId(RING), PartEdgeId(FOLD)];
    let plan = shell::plan(w.p(), w.a, &faces, &own).unwrap();
    assert_eq!(
        plan,
        [
            "Face group 'Skin' loses 1 of its 2 faces, which are not in the shell.",
            "Fixture 'Side' is on faces that are not in the shell. It is kept and marked \
             \"needs faces\": pick its faces again or delete it.",
            "Fixture 'Line' is on edges that are not in the shell. It is kept and marked \
             \"needs edges\": pick its edges again or delete it.",
            "Load 'Both' loses 1 of its 2 faces, which are not in the shell.",
        ]
    );
    let before = w.p().clone();
    let out = w.ok(World::shell(w.a, faces, &[RING, FOLD]));
    assert_eq!(out.description, "Set the shell of part 'Bracket'");
    assert!(w.needs_run());
    assert_ne!(w.hash(), solid);
    let loads = &w.p().load_cells[0].loads;
    assert_eq!(loads[0].target, on(w.a, &[TOP]), "the same face");
    assert_eq!(loads[1].target, on(w.a, &[TOP]));
    let warnings = w.warnings();
    assert!(warnings.iter().any(|x| x.contains("'Side' needs faces")));
    assert!(warnings.iter().any(|x| x.contains("'Line' needs edges")));
    // The part keeps all its faces, and the shell lies below the picked ones.
    let part = w.p().part(w.a).unwrap();
    assert_eq!(part.faces, before.part(w.a).unwrap().faces);
    let shell = part.shell.as_ref().unwrap();
    assert_eq!(shell.source, ShellSource::SolidFaces);
    let top = shell.face(FaceId(TOP)).unwrap();
    assert_eq!(shell.position(top), SurfacePosition::Top);
    assert_eq!(shell.position(top).middle_offset(2.0), -1.0);

    w.ok(Command::SetPartSolid { part: w.a });
    assert!(w.p().part(w.a).unwrap().shell.is_none());
    w.s.undo().unwrap();
    w.s.undo().unwrap();
    assert_eq!(
        w.p(),
        &before,
        "undo gives back the faces that were dropped"
    );
    assert_eq!(w.hash(), solid);
}

#[test]
fn a_typed_thickness_wins_and_a_missing_one_stops_a_run() {
    let mut w = world();
    let typed = |face, t| ShellFace {
        typed: Some(t),
        ..measured(face, 2.0)
    };
    assert_eq!(typed(TOP, 3.0).thickness(), Some(3.0));
    w.ok(World::shell(w.a, vec![measured(TOP, 2.0)], &[]));
    let measured_only = w.hash();
    w.ok(World::shell(w.a, vec![typed(TOP, 2.0)], &[]));
    assert_eq!(w.hash(), measured_only, "the same thickness");
    w.ok(World::shell(w.a, vec![typed(TOP, 3.0)], &[]));
    assert_ne!(w.hash(), measured_only);
    w.ok(World::shell(
        w.a,
        vec![typed(TOP, 3.0), ShellFace::new(FaceId(WALL))],
        &[],
    ));
    let line = "Part 'Bracket' is calculated as a shell, and 1 of its faces has no thickness. \
                Type the thickness.";
    assert!(w.warnings().contains(&line.to_string()));
    assert!(run_problems(w.p(), w.study).contains(&line.to_string()));
    for t in [0.0, -1.0] {
        let e = w.no(World::shell(w.a, vec![typed(TOP, t)], &[]));
        assert_eq!(
            e,
            "The shell of part 'Bracket': a thickness must be a number above zero."
        );
    }
    let bad = f64::NAN;
    let e = w.s.apply(World::shell(w.a, vec![typed(TOP, bad)], &[]));
    assert!(e.unwrap_err().to_string().contains("above zero"));
}

#[test]
fn a_shell_needs_faces_of_its_part() {
    let mut w = world();
    let e = w.no(World::shell(w.a, vec![], &[]));
    assert_eq!(e, "Pick at least one face for the shell.");
    let e = w.no(World::shell(w.a, vec![measured(77, 1.0)], &[]));
    assert!(e.contains("face 77, which is not on the part"), "{e}");
    let twice = vec![measured(TOP, 1.0), measured(TOP, 2.0)];
    assert!(w.no(World::shell(w.a, twice, &[])).contains("face 1 twice"));
    let at = |position| {
        vec![ShellFace {
            position: Some(position),
            ..measured(TOP, 2.0)
        }]
    };
    let e = w.no(World::shell(w.a, at(SurfacePosition::Middle), &[]));
    assert!(e.contains("always lies half the thickness below"), "{e}");
    // "Top" is what it is anyway.
    w.ok(World::shell(w.a, at(SurfacePosition::Top), &[]));
    let shell = w.p().part(w.a).unwrap().shell.clone().unwrap();
    assert_eq!(shell.faces[0].position, None);
}

#[test]
fn nothing_goes_on_faces_that_are_not_in_the_shell() {
    let mut w = world();
    w.bracket_shell();
    let e = w.no(w.load("Push", on(w.a, &[BOTTOM]), force(1.0)));
    assert_eq!(
        e,
        "Load 'Push' uses face 2 of part 'Bracket', which is not in its shell."
    );
    let e = w.no(w.fixture("Hold", edges(w.a, &[UNDER]), FixtureKind::Fixed));
    assert!(e.contains("uses edge 3 of part 'Bracket', which is not in its shell"));
    let e = w.no(Command::AddFaceGroup {
        name: "Skin".into(),
        part: w.a,
        faces: vec![FaceId(SIDE)],
    });
    assert!(e.contains("Face group 'Skin' uses face 4"), "{e}");
    // Without the shell's edges known, an edge is not checked.
    let faces = vec![measured(TOP, 2.0), measured(WALL, 2.0)];
    w.ok(World::shell(w.a, faces, &[]));
    w.ok(w.fixture("Hold", edges(w.a, &[UNDER]), FixtureKind::Fixed));
}

#[test]
fn a_file_with_surfaces_only_is_always_a_shell() {
    let mut w = world();
    let (faces, own_edges) = sheet(50.0);
    let out = w.ok(Command::AddSurfacePart {
        name: "Skin".into(),
        step: step("surfaces"),
        faces,
        edges: own_edges,
        studies: vec![w.study],
    });
    let skin = PartId(out.created[0]);
    assert_eq!(w.st().parts(), [w.a, skin]);
    let shell = w.p().part(skin).unwrap().shell.clone().unwrap();
    assert_eq!(shell.source, ShellSource::SurfaceFile);
    assert_eq!((shell.faces.len(), shell.edges.len()), (4, 3));
    assert_eq!(shell.position(&shell.faces[0]), SurfacePosition::Middle);
    let line = "Part 'Skin' is calculated as a shell, and 4 of its faces have no thickness. \
                Type the thickness.";
    assert!(w.warnings().contains(&line.to_string()));
    let before = w.hash();
    let position = Some(SurfacePosition::Bottom);
    let faces: Vec<ShellFace> = (shell.faces.iter())
        .map(|f| ShellFace {
            typed: Some(1.5),
            position,
            ..*f
        })
        .collect();
    w.ok(World::shell(skin, faces, &[]));
    assert_ne!(w.hash(), before);
    let shell = w.p().part(skin).unwrap().shell.clone().unwrap();
    assert_eq!(shell.source, ShellSource::SurfaceFile);
    assert_eq!(shell.position(&shell.faces[0]).middle_offset(1.5), 0.75);
    assert_eq!(
        w.no(Command::SetPartSolid { part: skin }),
        "Part 'Skin' comes from a file with surfaces only, so it can only be calculated as a \
         shell."
    );
    let e = w.no(Command::AddSurfacePart {
        name: "Nothing".into(),
        step: step("lines"),
        faces: vec![],
        edges: vec![],
        studies: vec![],
    });
    assert_eq!(e, "The file 'sheet.step' has no surfaces.");
}

fn flat_study(part: PartId) -> Command {
    Command::NewStudy2d {
        name: "Flat".into(),
        dimension: Dimension::PlaneStress { thickness: 1.0 },
        part,
        section_name: "Cut".into(),
        source: SectionSource::Plane {
            origin: v(0.0, 0.0, 1.0),
            normal: v(0.0, 0.0, 1.0),
        },
        axes: InPlaneAxes {
            u: v(1.0, 0.0, 0.0),
            v: v(0.0, 1.0, 0.0),
        },
        axis: None,
        edges: Vec::new(),
    }
}

#[test]
fn two_d_studies_refuse_shells_and_beams_both_ways() {
    let mut w = world();
    let flat = StudyId(w.ok(flat_study(w.a)).created[1]);
    let line = "Study 'Flat' is 2D, and shells only work in 3D. Calculate part 'Bracket' as a \
                solid, or use a 3D study.";
    let e = w.no(World::shell(w.a, vec![measured(TOP, 2.0)], &[]));
    assert_eq!(e, line);
    let frame = w.rack();
    let beams_line = "Study 'Flat' is 2D, and beams only work in 3D. Use a 3D study for them.";
    let e = w.no(Command::SetStudyFrames {
        study: flat,
        frames: vec![frame],
    });
    assert_eq!(e, beams_line);
    // The other way round.
    w.ok(Command::Delete { id: flat.0 });
    w.bracket_shell();
    assert_eq!(w.no(flat_study(w.a)), line);
    w.ok(Command::SetPartSolid { part: w.a });
    let section = SectionId(
        w.ok(Command::AddSection {
            name: "Cut".into(),
            part: w.a,
            source: SectionSource::Plane {
                origin: v(0.0, 0.0, 1.0),
                normal: v(0.0, 0.0, 1.0),
            },
            axes: InPlaneAxes {
                u: v(1.0, 0.0, 0.0),
                v: v(0.0, 1.0, 0.0),
            },
            axis: None,
            edges: Vec::new(),
        })
        .created[0],
    );
    let e = w.no(Command::SetStudyDimension {
        study: w.study,
        dimension: Dimension::PlaneStrain,
        section: Some(section),
    });
    assert!(e.contains("beams only work in 3D"), "{e}");
}

#[test]
fn split_lines_and_shells_exclude_each_other() {
    // The version 9 sample's "Block" has a split line.
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/format_v9_sample.ssim");
    let mut p = file::open(&path).unwrap();
    // Without its 2D study, which refuses a shell for its own reason.
    let flat = p.studies.iter().find(|s| s.name == "Flat").unwrap().id;
    p.studies.retain(|s| s.id != flat);
    p.links.clear();
    let block = p.parts.iter().find(|x| x.name == "Block").unwrap().clone();
    let command = World::shell(block.id, vec![measured(block.faces[0].id.0, 2.0)], &[]);
    let line = "Part 'Block' has split lines, which do not work yet on a part calculated as a \
                shell. Delete the split lines, or calculate the part as a solid.";
    let mut s = Session::new(p.clone());
    let e = s.apply(command.clone()).unwrap_err().to_string();
    assert!(e.contains(line), "{e}");
    // The other way round: a split line on a shell.
    let split = block.split_lines[0].clone();
    let whole = block.without_splits();
    for x in &mut p.parts {
        if x.id == block.id {
            *x = whole.clone();
        }
    }
    // Items on pieces would be in the way of this test.
    p.fixture_cells.iter_mut().for_each(|c| c.fixtures.clear());
    p.load_cells.iter_mut().for_each(|c| c.loads.clear());
    p.mesh_cells
        .iter_mut()
        .for_each(|c| c.settings.controls.clear());
    p.face_groups.clear();
    p.design_studies.clear();
    assert_eq!(p.validate(), []);
    let mut s = Session::new(p);
    let all = (whole.faces.iter()).map(|f| measured(f.id.0, 2.0));
    s.apply(World::shell(block.id, all.collect(), &[])).unwrap();
    let division = block.division.unwrap();
    let overlaps = (division.face_pieces.iter())
        .flat_map(|f| f.pieces.iter().map(|x| (f.face, x.id)))
        .collect();
    let e = s.apply(Command::AddSplitLine {
        part: block.id,
        name: "Split".into(),
        kind: split.kind,
        divided: DividedPart {
            faces: block.faces.to_vec(),
            edges: block.edges.to_vec(),
            whole_edges: Vec::new(),
            face_pieces: division.face_pieces.clone(),
            edge_pieces: division.edge_pieces.clone(),
            face_overlaps: overlaps,
            edge_overlaps: Vec::new(),
        },
    });
    let e = e.unwrap_err().to_string();
    assert!(e.contains(line), "{e}");
}

#[test]
fn a_shell_moves_with_its_part() {
    let mut w = world();
    w.bracket_shell();
    let (before, was) = (w.p().part(w.a).unwrap().shell.clone(), w.hash());
    let placement = Some(Placement {
        offset: v(5.0, 0.0, 0.0),
        angles_deg: [90.0, 0.0, 0.0],
    });
    w.ok(Command::SetPartPlacement {
        part: w.a,
        placement,
    });
    let part = w.p().part(w.a).unwrap();
    assert_eq!(part.shell, before, "faces, thickness and side stay");
    assert_eq!(part.faces[0].normal, Some(v(0.0, -1.0, 0.0)));
    assert_ne!(w.hash(), was);
}

#[test]
fn a_changed_file_keeps_the_shell_and_must_be_measured_again() {
    let mut w = world();
    let typed = ShellFace {
        typed: Some(3.0),
        ..measured(WALL, 2.0)
    };
    let faces = vec![measured(TOP, 2.0), typed];
    w.ok(World::shell(w.a, faces, &[RING, FOLD]));
    w.ok(w.load("Pull", edges(w.a, &[FOLD]), force(9.0)));
    let replace =
        |text: &str, new_faces: Vec<Face>, new_edges: Vec<PartEdge>| Command::ReplacePartGeometry {
            part: w.a,
            step: step(text),
            faces: new_faces,
            edges: new_edges,
            sections: Vec::new(),
        };
    // The identical file changes nothing.
    let before = w.p().clone();
    let (f, e) = sheet(0.0);
    let same = replace("Bracket", f, e);
    // Other numbers, and the wall is gone.
    let (mut f, mut e) = sheet(0.0);
    f.retain(|x| x.id != FaceId(WALL));
    f.iter_mut().for_each(|x| x.id.0 += 10);
    e.iter_mut().for_each(|x| x.id.0 += 10);
    let report = reimport::plan(w.p(), w.a, &step("new"), &f, &e, &[]).unwrap();
    assert_eq!(
        report.shell,
        [
            "The shell lost 1 of its 2 faces.",
            "The thickness of the shell must be measured again in the new file."
        ]
    );
    assert!(!report.nothing_lost());
    let new = replace("new", f, e);
    w.ok(same);
    assert_eq!(w.p().parts, before.parts);
    w.ok(new);
    let shell = w.p().part(w.a).unwrap().shell.clone().unwrap();
    assert_eq!(shell.faces, [ShellFace::new(FaceId(TOP + 10))]);
    assert_eq!(shell.edges, []);
    assert_eq!(
        w.p().load_cells[0].loads[0].target,
        edges(w.a, &[FOLD + 10])
    );
    assert!(w.warnings()[0].contains("no thickness"));
}

#[test]
fn a_new_face_in_a_surface_file_joins_the_shell_without_a_thickness() {
    let mut w = world();
    let (all, own_edges) = sheet(50.0);
    let some: Vec<Face> = all.iter().filter(|f| f.id.0 != WALL).cloned().collect();
    let part = PartId(
        w.ok(Command::AddSurfacePart {
            name: "Skin".into(),
            step: step("surfaces"),
            faces: some,
            edges: own_edges.clone(),
            studies: vec![],
        })
        .created[0],
    );
    let typed = |f: u32| ShellFace {
        typed: Some(1.0),
        ..ShellFace::new(FaceId(f))
    };
    // The user leaves the side out.
    w.ok(World::shell(part, vec![typed(TOP), typed(BOTTOM)], &[]));
    w.ok(Command::ReplacePartGeometry {
        part,
        step: step("more surfaces"),
        faces: all,
        edges: own_edges,
        sections: vec![],
    });
    let shell = w.p().part(part).unwrap().shell.clone().unwrap();
    assert_eq!(
        shell.faces,
        [typed(TOP), typed(BOTTOM), ShellFace::new(FaceId(WALL))]
    );
}

#[test]
fn shells_have_their_own_draft_setting() {
    let mut w = world();
    w.bracket_shell();
    assert!(!w.p().mesh_cells[0].settings.draft_shells);
    let before = w.hash();
    w.ok(Command::SetMeshSettings {
        study: w.study,
        settings: MeshSettings {
            draft_shells: true,
            ..MeshSettings::default()
        },
    });
    assert_ne!(w.hash(), before);
    w.ok(Command::SetAdaptiveMeshing {
        study: w.study,
        adaptive: Some(AdaptiveSettings::default()),
    });
    assert!(!w.p().mesh_cells[0].settings.draft_shells);

    // Draft elements for shells and adaptive meshing do not go together, whichever comes first.
    let on = w.p().mesh_cells[0].settings.clone();
    let both = MeshSettings {
        draft_shells: true,
        ..on.clone()
    };
    let before = w.p().clone();
    for off_first in [false, true] {
        if off_first {
            w.ok(Command::SetAdaptiveMeshing {
                study: w.study,
                adaptive: None,
            });
        }
        let now = w.p().clone();
        let set = Command::SetMeshSettings {
            study: w.study,
            settings: both.clone(),
        };
        let e = w.s.apply(set).unwrap_err().to_string();
        assert_eq!(
            e,
            "Adaptive meshing needs high-quality shell elements. Turn adaptive meshing off first to use \
             draft elements."
        );
        assert_eq!(*w.p(), now);
    }
    assert_ne!(*w.p(), before);
    // Without it they are allowed again.
    w.ok(Command::SetMeshSettings {
        study: w.study,
        settings: MeshSettings {
            adaptive: None,
            ..both
        },
    });
    assert!(w.p().mesh_cells[0].settings.draft_shells);
}

// ---------------------------------------------------------------- loads and fixtures

#[test]
fn each_target_says_which_loads_and_fixtures_it_takes() {
    let mut w = world();
    let frame = w.rack();
    let torque = LoadKind::Torque {
        value: 100.0,
        axis: Axis {
            origin: v(0.0, 0.0, 0.0),
            direction: v(0.0, 0.0, 1.0),
        },
    };
    let e = w.no(w.load("Pull", edges(w.a, &[FOLD]), force(1.0)));
    assert_eq!(
        e,
        "Load 'Pull' is on edges of the part. Loads go on faces: pick faces instead."
    );
    w.bracket_shell();
    let (edge, some_beams, corner) = (
        edges(w.a, &[FOLD]),
        beams(frame, &[1, 2]),
        points(frame, &[2]),
    );
    let pressure = LoadKind::Pressure { value: 1.0.into() };
    let square = LoadKind::Force {
        direction: ForceDirection::Normal { magnitude: 1.0 },
        distribution: ForceDistribution::Total,
    };
    let gravity = LoadKind::standard_gravity();
    let cases: [(&Target, &LoadKind, Option<&str>); 13] = [
        (&edge, &force(1.0), None),
        (&edge, &torque, None),
        (
            &edge,
            &pressure,
            Some("acts on an area, and an edge has none"),
        ),
        (&edge, &square, Some("Give the force a direction")),
        (&some_beams, &force(1.0), None),
        (&some_beams, &torque, Some("Put a torque on points")),
        (&some_beams, &pressure, Some("a beam has none")),
        (&some_beams, &gravity, Some("acts on the whole model")),
        (&corner, &force(1.0), None),
        (&corner, &torque, None),
        (&corner, &pressure, Some("a point has none")),
        (&corner, &square, Some("Give the force a direction")),
        (&corner, &gravity, Some("Do not pick anything")),
    ];
    for (target, kind, why) in cases {
        let c = w.load("L", target.clone(), kind.clone());
        match why {
            None => {
                w.ok(c);
            }
            Some(why) => {
                let e = w.no(c);
                assert!(e.starts_with("Load 'L' is ") && e.contains(why), "{e}");
            }
        }
    }
    // Held in place, free to turn: a set movement of 0.
    let held = FixtureKind::Displacement {
        x: Some(0.0),
        y: Some(0.0),
        z: Some(0.0),
        system: None,
    };
    for target in [&edge, &some_beams, &corner] {
        for kind in [&FixtureKind::Fixed, &held] {
            w.ok(w.fixture("F", target.clone(), kind.clone()));
        }
        for kind in [
            FixtureKind::Roller,
            FixtureKind::Hinge,
            FixtureKind::Elastic {
                stiffness_per_area: 1.0,
            },
            FixtureKind::Cylindrical {
                radial: Movement::Fixed,
                tangential: Movement::Free,
                axial: Movement::Free,
            },
        ] {
            let e = w.no(w.fixture("F", target.clone(), kind));
            assert!(e.contains("needs faces"), "{e}");
        }
    }
    // A mesh control does not go on beams.
    let settings = MeshSettings {
        controls: vec![MeshControl {
            region: MeshRegion::Target {
                target: some_beams.clone(),
            },
            size: 1.0,
            growth: 1.5,
        }],
        ..MeshSettings::default()
    };
    let e = w.no(Command::SetMeshSettings {
        study: w.study,
        settings,
    });
    assert!(e.contains("Mesh controls go on faces"), "{e}");
    // A load on an edge needs the shell.
    let e = w.no(Command::SetPartSolid { part: w.a });
    assert!(e.contains("is on edges of the part"), "{e}");
    let e = w.no(w.load("L", points(frame, &[9]), force(1.0)));
    assert_eq!(e, "Load 'L' uses point 9, which is not in beams 'Rack'.");
}

// ---------------------------------------------------------------- joints

fn sheet_joint(a: Target, b: Target) -> FoundSheetJoint {
    FoundSheetJoint {
        a,
        b,
        facts: touch(Some(100.0)),
    }
}

#[test]
fn sheets_of_one_part_are_joined_and_can_be_switched_off() {
    let mut w = world();
    assert!(joints_current(w.p(), w.study), "one solid has no joints");
    w.bracket_shell();
    assert!(!joints_current(w.p(), w.study));
    let fold = sheet_joint(edges(w.a, &[FOLD]), on(w.a, &[TOP]));
    let other = sheet_joint(on(w.a, &[WALL]), edges(w.a, &[RING]));
    let out = w.ok(w.found(vec![], vec![fold.clone(), other.clone()]));
    assert_eq!(out.created.len(), 2);
    assert!(joints_current(w.p(), w.study));
    let name = "Bracket: edge 2 \u{2013} face 1";
    let j = w.joint(name).clone();
    assert_eq!(j.facts.unwrap().distance, Some(1.0));
    assert_eq!(j.kind, JointKind::Bonded);
    let on_hash = w.hash();
    w.ok(Command::SetSuppressed {
        id: j.id.0,
        suppressed: true,
    });
    assert_ne!(w.hash(), on_hash);
    // Another thickness: the search is out of date. It finds the joint again by its picks,
    // with one more, and keeps it switched off.
    let faces = vec![measured(TOP, 4.0), measured(WALL, 2.0)];
    w.ok(World::shell(w.a, faces, &[RING, FOLD]));
    assert!(!joints_current(w.p(), w.study));
    let wider = sheet_joint(on(w.a, &[TOP]), edges(w.a, &[FOLD, RING]));
    let out = w.ok(w.found(vec![], vec![wider.clone()]));
    assert!(out.created.is_empty());
    let joints = &w.st().assembly.joints;
    assert_eq!(joints.len(), 1, "the other one is gone");
    assert_eq!((joints[0].id, joints[0].suppressed), (j.id, true));
    assert_eq!(joints[0].b, wider.b);
    // Its own gap is part of the stamp, also when the search changes its picks.
    w.ok(Command::UpdateJoint {
        id: j.id,
        name: "Fold".into(),
        a: wider.a.clone(),
        b: wider.b.clone(),
        kind: JointKind::Bonded,
        gap_limit: Some(0.5),
    });
    assert!(!joints_current(w.p(), w.study));
    w.ok(w.found(vec![], vec![fold.clone()]));
    assert!(joints_current(w.p(), w.study));
    // Not found: a joint that the user changed stays with its picks, and says so.
    w.ok(w.found(vec![], vec![]));
    let left = w.joint("Fold");
    assert_eq!((left.facts, &left.a), (None, &fold.a));
    // A place that a joint made by hand covers gets no automatic one.
    w.ok(w.add_joint(fold.a.clone(), fold.b.clone(), JointKind::NotJoined));
    w.ok(w.found(vec![], vec![fold.clone(), other]));
    let joints = &w.st().assembly.joints;
    assert_eq!(joints.iter().filter(|j| j.by_hand).count(), 1);
    assert_eq!(joints.len(), 2);
    // An automatic joint that is on the shell goes with it.
    let id = joints.iter().find(|j| j.by_hand).unwrap().id;
    let e = w.no(Command::SetPartSolid { part: w.a });
    assert!(e.contains("is on edges of part 'Bracket'"), "{e}");
    w.ok(Command::Delete { id: id.0 });
    w.ok(Command::SetPartSolid { part: w.a });
    assert!(w.st().assembly.is_empty());
}

#[test]
fn an_old_or_wrong_search_is_refused() {
    let mut w = world();
    w.both_shells();
    let good = sheet_joint(edges(w.a, &[FOLD]), on(w.b, &[TOP]));
    let old = w.found(vec![], vec![good.clone()]);
    let faces_of_two = sheet_joint(on(w.a, &[TOP]), on(w.b, &[TOP]));
    let empty = sheet_joint(edges(w.a, &[]), on(w.b, &[TOP]));
    for bad in [
        vec![good.clone(), good.clone()],
        vec![faces_of_two],
        vec![empty],
    ] {
        let e = w.no(w.found(vec![], bad));
        assert!(e.contains("do not fit the parts"), "{e}");
    }
    w.ok(Command::SetGapLimit {
        study: w.study,
        gap_limit: Some(0.2),
    });
    assert!(w.no(old).contains("Find the joints again"));
    // One joint of faces for two parts, beside those of edges.
    let pair = FoundJoint {
        a: w.a,
        a_faces: vec![FaceId(TOP)],
        b: w.b,
        b_faces: vec![FaceId(TOP)],
        facts: touch(None),
    };
    w.ok(w.found(vec![pair], vec![good]));
    let names: Vec<&str> = (w.st().assembly.joints.iter())
        .map(|j| j.name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "Bracket \u{2013} Cover",
            "Bracket edge 2 \u{2013} Cover face 1"
        ]
    );
}

#[test]
fn joints_that_cannot_work_are_refused() {
    let mut w = world();
    let frame = w.rack();
    w.ok(Command::SetStudyParts {
        study: w.study,
        parts: vec![w.a, w.b],
    });
    let (a, b) = (w.a, w.b);
    use JointKind::*;
    let no = |w: &mut World, x: Target, y: Target, kind, why: &str| {
        let e = w.no(w.add_joint(x, y, kind));
        assert!(e.contains(why), "{e}");
    };
    // Solids.
    let two = "faces of two different parts";
    no(&mut w, on(a, &[TOP]), on(a, &[WALL]), Bonded, two);
    let solid = "is on edges of part 'Bracket', which is a solid";
    no(&mut w, edges(a, &[FOLD]), on(b, &[TOP]), Bonded, solid);
    let e = w.no(w.add_joint(on(a, &[TOP]), points(frame, &[1]), Bonded));
    assert_eq!(
        e,
        "This joint is between beams and part 'Bracket', which is a solid. Beams can only be \
         joined to a part calculated as a shell."
    );
    w.bracket_shell();
    let twice = "the same face or edge on both sides";
    no(&mut w, on(a, &[TOP, WALL]), on(a, &[WALL]), Bonded, twice);
    let slide = "only faces on faces can slide";
    no(&mut w, edges(a, &[FOLD]), on(a, &[TOP]), Sliding, slide);
    no(&mut w, points(frame, &[1]), on(a, &[TOP]), Sliding, slide);
    let point = "Beams are joined where they end at the same point";
    no(
        &mut w,
        beams(frame, &[1]),
        beams(frame, &[2]),
        Bonded,
        point,
    );
    let faces = "pick faces instead of edges";
    no(
        &mut w,
        points(frame, &[1]),
        edges(a, &[FOLD]),
        Bonded,
        faces,
    );
    no(
        &mut w,
        points(frame, &[]),
        on(a, &[TOP]),
        Bonded,
        "both sides",
    );
    // What works: an edge of a shell on a solid, two sheets, beams on a shell.
    w.ok(w.add_joint(edges(a, &[FOLD]), on(b, &[BOTTOM]), Bonded));
    w.ok(w.add_joint(on(a, &[TOP]), on(a, &[WALL]), Sliding));
    w.ok(w.add_joint(points(frame, &[1]), on(a, &[TOP]), Bonded));
    w.ok(w.add_joint(beams(frame, &[2, 3]), on(a, &[TOP]), Bonded));
    assert_eq!(
        w.st().assembly.joints[2].name,
        "Beams 'Rack' point 1 \u{2013} Part 'Bracket' face 1"
    );
    let mut trial = w.p().clone();
    trial.studies[0].assembly.frames.clear();
    assert_eq!(trial.studies[0].active_joints().count(), 2);
    // Out of the study, the frame cannot be joined.
    w.s = Session::new(trial);
    let e = w.no(w.add_joint(points(frame, &[1]), on(a, &[TOP]), Bonded));
    assert_eq!(
        e,
        "Beams 'Rack' are not in study 'Static'. Add them to the study first."
    );
}

#[test]
fn bolts_and_pins_go_through_holes_in_sheets() {
    let mut w = world();
    w.both_shells();
    let bolt = Bolt {
        head: edges(w.b, &[RING]),
        end: BoltEnd::Nut {
            edge: edges(w.a, &[RING]),
        },
        size: BoltSize::Metric { m: 8 },
        strength: BoltStrength::Class {
            class: StrengthClass::C8_8,
        },
        tightening: Tightening::Force { force: 1000.0 },
    };
    let pin = Pin {
        holes: vec![edges(w.a, &[RING]), edges(w.b, &[RING])],
        diameter: None,
        material: None,
        stiff: true,
        hold_turning: false,
        hold_sliding: false,
    };
    assert_eq!(assembly::pin_diameter(w.p(), &pin), Some(9.0));
    let axis = assembly::pin_axis(w.p(), &pin).unwrap();
    assert_eq!((axis.origin.x, axis.origin.y), (20.0, 20.0));
    let connect = |w: &World, kind| Command::AddConnector {
        study: w.study,
        name: "C".into(),
        kind,
    };
    w.ok(connect(&w, ConnectorKind::Bolt(bolt.clone())));
    w.ok(connect(&w, ConnectorKind::Pin(pin.clone())));
    // Not round.
    let mut bad = pin.clone();
    bad.holes[1] = edges(w.b, &[FOLD]);
    let e = w.no(connect(&w, ConnectorKind::Pin(bad)));
    assert!(e.contains("a picked edge is not round"), "{e}");
    // A solid has the wall of the hole for a pin.
    w.s = Session::new({
        let mut p = w.p().clone();
        p.studies[0].assembly.connectors.clear();
        p
    });
    w.ok(Command::SetPartSolid { part: w.b });
    let e = w.no(connect(&w, ConnectorKind::Pin(pin)));
    assert!(
        e.contains("round edges of holes in a part calculated as a shell"),
        "{e}"
    );
    w.ok(connect(&w, ConnectorKind::Bolt(bolt)));
}

/// The holes are in the tops of two sheets of 2 mm at z = 2 and 4, so the middles are at 1 and 3; the head
/// and the nut are on the outsides, at 4 and 0. The bolt is as long as both sheets are thick.
#[test]
fn a_bolt_goes_from_outside_to_outside_of_its_sheets() {
    let mut w = world();
    w.both_shells();
    let bolt = Bolt {
        head: edges(w.b, &[RING]),
        end: BoltEnd::Nut {
            edge: edges(w.a, &[RING]),
        },
        size: BoltSize::Metric { m: 8 },
        strength: BoltStrength::Class {
            class: StrengthClass::C8_8,
        },
        tightening: Tightening::None,
    };
    let place = assembly::bolt_place(w.p(), &bolt).unwrap();
    assert_eq!(
        (place.head, place.end),
        (v(20.0, 20.0, 4.0), v(20.0, 20.0, 0.0))
    );
    assert_eq!(place.direction, v(0.0, 0.0, -1.0));
    // Nothing stops a study with it any more.
    w.ok(Command::AddConnector {
        study: w.study,
        name: "Bolt".into(),
        kind: ConnectorKind::Bolt(bolt.clone()),
    });
    let stops = run_problems(w.p(), w.study);
    assert!(!stops.iter().any(|t| t.contains("Connector")), "{stops:?}");
    // A sheet has no wall for a thread or a pin.
    let mut thread = bolt;
    thread.end = BoltEnd::Thread {
        hole: on(w.a, &[TOP]),
    };
    let no = |w: &mut World, kind| {
        w.no(Command::AddConnector {
            study: w.study,
            name: "C".into(),
            kind,
        })
    };
    let e = no(&mut w, ConnectorKind::Bolt(thread));
    assert!(e.contains("has no wall for a thread"), "{e}");
    let pin = Pin {
        holes: vec![on(w.a, &[TOP]), edges(w.b, &[RING])],
        diameter: None,
        material: None,
        stiff: true,
        hold_turning: false,
        hold_sliding: false,
    };
    let e = no(&mut w, ConnectorKind::Pin(pin));
    assert!(e.contains("given by its round edge"), "{e}");
}

#[test]
fn a_pin_can_go_through_two_sheets_of_one_surface_file() {
    let mut w = world();
    let (faces, mut own_edges) = sheet(0.0);
    own_edges.push(hole_edge(9, 8.0));
    let part = PartId(
        w.ok(Command::AddSurfacePart {
            name: "Skin".into(),
            step: step("surfaces"),
            faces,
            edges: own_edges,
            studies: vec![w.study],
        })
        .created[0],
    );
    let kind = ConnectorKind::Pin(Pin {
        holes: vec![edges(part, &[RING]), edges(part, &[9])],
        diameter: Some(8.0),
        material: Some(w.steel),
        stiff: false,
        hold_turning: false,
        hold_sliding: true,
    });
    w.ok(Command::AddConnector {
        study: w.study,
        name: "Pin".into(),
        kind,
    });
}

// ---------------------------------------------------------------- frames

#[test]
fn a_frame_is_drawn_and_changed() {
    let mut w = world();
    let frame = w.rack();
    assert_eq!(w.st().items().len(), 2);
    w.done();
    let f = w.p().frame(frame).unwrap().clone();
    assert_eq!((f.next_point().0, f.next_beam().0), (5, 4));
    // One click: a point and a beam to it.
    let out = w.ok(Command::AddBeams {
        frame,
        points: vec![point(5, 0.0, 200.0, 300.0)],
        beams: vec![beam(4, 2, 5)],
    });
    assert_eq!(out.description, "Add 1 beam and 1 point to beams 'Rack'");
    assert!(w.needs_run());
    let line = "1 beam of beams 'Rack' has no cross-section. Choose one.";
    assert!(w.warnings().contains(&line.to_string()));
    let hinged = Beam {
        section: Some(w.tube),
        direction: Some(v(1.0, 1.0, 0.0)),
        hinge_b: true,
        ..beam(4, 2, 5)
    };
    w.ok(Command::UpdateBeams {
        frame,
        beams: vec![hinged],
    });
    assert_eq!(w.warnings(), Vec::<String>::new());
    assert_eq!(w.p().frame(frame).unwrap().beam(BeamId(4)), Some(&hinged));
    // Along the beam now.
    let e = w.no(Command::MoveBeamPoints {
        frame,
        points: vec![point(5, 100.0, 120.0, 300.0)],
    });
    assert_eq!(
        e,
        "Beam 4 of beams 'Rack': the direction of its section points along the beam. Give one \
         across it."
    );
    let out = w.ok(Command::MoveBeamPoints {
        frame,
        points: vec![point(5, 0.0, 250.0, 300.0)],
    });
    assert_eq!(out.description, "Move 1 point of beams 'Rack'");
    // What makes no frame.
    let e = w.no(Command::AddBeams {
        frame,
        points: vec![],
        beams: vec![beam(5, 1, 1)],
    });
    assert!(e.contains("Beam 5 of beams 'Rack' has no length"), "{e}");
    let e = w.no(Command::AddBeams {
        frame,
        points: vec![point(1, 9.0, 9.0, 9.0)],
        beams: vec![beam(5, 1, 77)],
    });
    assert!(e.contains("point 1 twice"), "{e}");
    assert!(e.contains("ends at point 77, which does not exist"), "{e}");
    // Two points at one place are not joined.
    w.ok(Command::AddBeams {
        frame,
        points: vec![point(6, 400.0, 20.0, 300.0), point(7, 400.0, 90.0, 300.0)],
        beams: vec![beam(5, 6, 7)],
    });
    let line = "Points 3 and 6 of beams 'Rack' are at the same place, but the beams there are \
                not joined. Let the beams end at the same point.";
    assert!(w.warnings().contains(&line.to_string()));
    let e = w.no(Command::AddFrame {
        name: " ".into(),
        points: vec![],
        beams: vec![],
        source: None,
        studies: vec![],
    });
    assert_eq!(e, "Give the beams a name.");
    w.ok(Command::AddFrame {
        name: "Empty".into(),
        points: vec![],
        beams: vec![],
        source: None,
        studies: vec![],
    });
    assert!(
        w.warnings()
            .iter()
            .any(|x| x.contains("'Empty' have no lines"))
    );
}

#[test]
fn section_axes_are_right_handed_and_y_points_up() {
    let mut w = world();
    let frame = w.rack();
    let f = w.p().frame(frame).unwrap().clone();
    // Lying along X: y is up, z = x × y points along −Y.
    let axes = f.axes(f.beam(BeamId(2)).unwrap()).unwrap();
    assert_eq!(
        axes,
        [v(1.0, 0.0, 0.0), v(0.0, 0.0, 1.0), v(0.0, -1.0, 0.0)]
    );
    // Upright: y is along X.
    let axes = f.axes(f.beam(BeamId(1)).unwrap()).unwrap();
    assert_eq!(axes[1], v(1.0, 0.0, 0.0));
    // A typed direction is made square to the beam.
    let turned = Beam {
        direction: Some(v(5.0, 3.0, 0.0)),
        ..*f.beam(BeamId(2)).unwrap()
    };
    assert_eq!(f.axes(&turned).unwrap()[1], v(0.0, 1.0, 0.0));
}

#[test]
fn what_is_in_use_cannot_be_deleted() {
    let mut w = world();
    let frame = w.rack();
    w.bracket_shell();
    let e = w.no(Command::Delete { id: frame.0 });
    assert_eq!(
        e,
        "Beams 'Rack' are used by study 'Static'. Delete the study first."
    );
    let e = w.no(Command::Delete { id: w.tube.0 });
    assert_eq!(
        e,
        "Cross-section 'Tube 20' is used by beams 'Rack'. Remove those uses first."
    );
    let del = |b: &[u32], x: &[u32]| Command::DeleteBeams {
        frame,
        beams: b.iter().map(|i| BeamId(*i)).collect(),
        points: x.iter().map(|i| BeamPointId(*i)).collect(),
    };
    let e = w.no(del(&[], &[1]));
    assert_eq!(
        e,
        "Point 1 of beams 'Rack' is an end of beam 1. Delete that beam too."
    );
    assert_eq!(w.no(del(&[8], &[])), "There is no beam with id 8.");
    let load = w.ok(w.load("Push", beams(frame, &[1, 2]), force(-1.0)));
    let hold = w.ok(w.fixture("Foot", points(frame, &[1]), FixtureKind::Fixed));
    let e = w.no(del(&[1], &[]));
    assert_eq!(
        e,
        "Beam 1 of beams 'Rack' is used by load 'Push'. Remove that use first."
    );
    w.ok(Command::Delete {
        id: load.created[0],
    });
    let e = w.no(del(&[1], &[1]));
    assert!(e.contains("Point 1 of beams 'Rack' is used by fixture 'Foot'"));
    // Out of the study it is still used by the fixture; a run says where that is.
    w.ok(Command::SetStudyFrames {
        study: w.study,
        frames: vec![],
    });
    let e = w.no(Command::Delete { id: frame.0 });
    assert!(e.contains("used by fixture 'Foot'"), "{e}");
    let lines = cells::foreign_part_problems(w.p(), w.study);
    assert_eq!(
        lines,
        [
            "Fixture 'Foot' is on beams 'Rack', which is not in this study. Add the beams to \
             the study, or change, switch off or delete the fixture."
        ]
    );
    w.ok(Command::Delete {
        id: hold.created[0],
    });
    // An automatic joint does not keep a beam: it is found again.
    w.ok(Command::SetStudyFrames {
        study: w.study,
        frames: vec![frame],
    });
    w.ok(w.found(
        vec![],
        vec![sheet_joint(points(frame, &[1, 4]), on(w.a, &[TOP]))],
    ));
    w.ok(del(&[1], &[1]));
    assert_eq!(w.st().assembly.joints[0].a, points(frame, &[4]));
    assert!(!joints_current(w.p(), w.study));
    w.ok(Command::SetStudyFrames {
        study: w.study,
        frames: vec![],
    });
    w.ok(Command::Delete { id: frame.0 });
    w.ok(Command::Delete { id: w.tube.0 });
    assert!(w.p().frames.is_empty() && w.p().cross_sections.is_empty());
}

#[test]
fn a_study_of_shells_and_solids_names_both_mesh_qualities() {
    let mut w = world();
    w.bracket_shell();
    w.ok(Command::SetStudyParts {
        study: w.study,
        parts: vec![w.a, w.b],
    });
    assert_eq!(
        cells::cell_summary(w.p(), w.study, CellKind::Mesh),
        "Solids: Draft (Tet4); shells: High (Tri6)"
    );
}

#[test]
fn delete_frame_takes_beams_out_of_their_studies_and_names_what_uses_them() {
    let mut w = world();
    let frame = w.rack();
    w.bracket_shell();
    let delete = Command::DeleteFrame { frame };
    let load = w.ok(w.load("Push", beams(frame, &[1, 2]), force(-1.0)));
    assert_eq!(
        w.no(delete.clone()),
        "Beams 'Rack' are used by load 'Push'. Remove those uses first."
    );
    w.ok(Command::Delete {
        id: load.created[0],
    });
    let joint = w.ok(w.add_joint(points(frame, &[4]), on(w.a, &[TOP]), JointKind::Bonded));
    let e = w.no(delete.clone());
    assert!(e.contains("used by joint"), "{e}");
    w.ok(Command::Delete {
        id: joint.created[0],
    });
    // A joint that a search found goes with the beams.
    w.ok(w.found(
        vec![],
        vec![sheet_joint(points(frame, &[1, 4]), on(w.a, &[TOP]))],
    ));
    let before = w.hash();
    let out = w.ok(delete);
    assert_eq!(out.description, "Delete beams 'Rack'");
    assert!(w.p().frames.is_empty() && w.st().frames().is_empty());
    assert!(w.st().assembly.joints.is_empty());
    w.s.undo().unwrap();
    assert_eq!(w.hash(), before);
}

#[test]
fn delete_frame_is_refused_while_a_design_study_varies_its_section() {
    use simplesim_core::cross_section::SectionSize;
    let mut w = world();
    let frame = w.rack();
    let wall = DesignParameter::CrossSection {
        cross_section: w.tube,
        size: SectionSize::Wall,
    };
    w.sweep(wall, &[1.0, 2.0]);
    let e = w.no(Command::DeleteFrame { frame });
    assert!(e.contains("design study 'Sweep'"), "{e}");
}

#[test]
fn frames_have_the_studys_material_or_their_own() {
    let mut w = world();
    let frame = w.rack();
    let name = |w: &World| w.p().frame_material(w.st(), frame).unwrap().name.clone();
    assert_eq!(name(&w), w.p().material(w.steel).unwrap().name);
    let shared = w.hash();
    let own = |material| Command::SetFrameMaterial {
        study: w.study,
        frame,
        material,
    };
    let (alu, back) = (own(Some(w.alu)), own(None));
    w.ok(alu);
    assert_eq!(name(&w), w.p().material(w.alu).unwrap().name);
    assert_ne!(w.hash(), shared);
    // It counts as a use of the material, and a change of it as a change of the study.
    let e = w.no(Command::Delete { id: w.alu.0 });
    assert!(e.contains("used by material cell"), "{e}");
    w.done();
    let mut material = w.p().material(w.alu).unwrap().clone();
    material.youngs_modulus *= 2.0;
    w.ok(Command::UpdateMaterial {
        id: w.alu,
        material,
    });
    assert!(w.needs_run());
    assert!(cells::cell_summary(w.p(), w.study, CellKind::Material).contains("; "));
    w.ok(back);
    assert_eq!(w.hash(), shared);
    let e = w.no(Command::SetFrameMaterial {
        study: w.study,
        frame: FrameId(999),
        material: None,
    });
    assert!(e.contains("is not in study"), "{e}");
}

#[test]
fn the_fingerprint_sees_every_input_of_a_frame_and_no_names() {
    let mut w = world();
    let frame = w.rack();
    let mut seen = vec![w.hash()];
    let mut new = |w: &World, what: &str| {
        let h = w.hash();
        assert!(!seen.contains(&h), "{what}");
        seen.push(h);
    };
    w.ok(Command::MoveBeamPoints {
        frame,
        points: vec![point(3, 401.0, 20.0, 300.0)],
    });
    new(&w, "a point");
    let first = Beam {
        section: Some(w.tube),
        ..beam(1, 1, 2)
    };
    let direction = Some(v(0.0, 1.0, 0.0));
    let changes = [
        Beam {
            hinge_a: true,
            ..first
        },
        Beam {
            hinge_b: true,
            ..first
        },
        Beam { direction, ..first },
        Beam {
            section: None,
            ..first
        },
        Beam {
            a: first.b,
            b: first.a,
            ..first
        },
    ];
    for b in changes {
        w.ok(Command::UpdateBeams {
            frame,
            beams: vec![b],
        });
        new(&w, "a beam");
    }
    w.done();
    w.ok(Command::UpdateCrossSection {
        id: w.tube,
        shape: SectionShape::RoundBar { diameter: 20.0 },
    });
    assert!(w.needs_run());
    new(&w, "a cross-section");
    w.ok(w.load("L", points(frame, &[2]), force(1.0)));
    new(&w, "a load on a point");
    w.ok(w.load("L", beams(frame, &[2]), force(1.0)));
    new(&w, "a load on a beam");
    let before = w.hash();
    w.done();
    for id in [frame.0, w.tube.0] {
        w.ok(Command::Rename {
            id,
            name: "Other".into(),
        });
    }
    assert_eq!(w.hash(), before);
    assert!(!w.needs_run());
    assert_eq!(w.p().name_of(frame.0), Some("Other"));
    // Another section with the same sizes is the same input.
    let shape = SectionShape::RoundBar { diameter: 20.0 };
    let c = Command::AddCrossSection {
        name: "Same".into(),
        shape,
    };
    let same = CrossSectionId(w.ok(c).created[0]);
    let mut b = *w.p().frame(frame).unwrap().beam(BeamId(2)).unwrap();
    b.section = Some(same);
    w.ok(Command::UpdateBeams {
        frame,
        beams: vec![b],
    });
    assert_eq!(w.hash(), before);
    // A suppressed joint is no input; one that holds is.
    w.bracket_shell();
    let shell_only = w.hash();
    let j = w.ok(w.add_joint(points(frame, &[1]), on(w.a, &[TOP]), JointKind::Bonded));
    assert_ne!(w.hash(), shell_only);
    w.ok(Command::SetSuppressed {
        id: j.created[0],
        suppressed: true,
    });
    assert_eq!(w.hash(), shell_only);
}

#[test]
fn cross_sections_are_checked() {
    let mut w = world();
    let e = w.no(Command::UpdateCrossSection {
        id: w.tube,
        shape: SectionShape::RoundTube {
            diameter: 20.0,
            wall: 10.0,
        },
    });
    assert_eq!(
        e,
        "Cross-section 'Tube 20': the wall must be thinner than half the diameter."
    );
}

// ---------------------------------------------------------------- frames from a file

fn arc(id: u32) -> PartEdge {
    PartEdge {
        kind: EdgeKind::Arc,
        length: 157.0,
        midpoint: v(170.7, 29.3, 0.0),
        ..line(id, v(100.0, 0.0, 0.0), v(200.0, 100.0, 0.0))
    }
}

/// Line 1 straight, line 2 a curve of `pieces` beams, line 3 straight.
fn wire(pieces: u32, shift: f64) -> NewFrameFile {
    let mut points = vec![point(1, shift, 0.0, 0.0), point(2, 100.0, 0.0, 0.0)];
    let mut all = vec![Beam {
        line: Some(PartEdgeId(1)),
        ..beam(1, 1, 2)
    }];
    for i in 1..=pieces {
        let t = f64::from(i) / f64::from(pieces);
        points.push(point(2 + i, 100.0 + 100.0 * t, 100.0 * t * t, 0.0));
        all.push(Beam {
            line: Some(PartEdgeId(2)),
            ..beam(1 + i, 1 + i, 2 + i)
        });
    }
    let last = 2 + pieces;
    points.push(point(last + 1, 200.0, 300.0, 0.0));
    all.push(Beam {
        line: Some(PartEdgeId(3)),
        ..beam(last, last, last + 1)
    });
    NewFrameFile {
        step: StepFile::new("wire.step", format!("{pieces} {shift}").into_bytes()),
        lines: vec![
            line(1, v(shift, 0.0, 0.0), v(100.0, 0.0, 0.0)),
            arc(2),
            line(3, v(200.0, 100.0, 0.0), v(200.0, 300.0, 0.0)),
        ],
        points,
        beams: all,
    }
}

impl World {
    /// A frame of `wire(2, 0)` with the tube everywhere, in the study.
    fn wire(&mut self) -> FrameId {
        let mut new = wire(2, 0.0);
        for b in &mut new.beams {
            b.section = Some(self.tube);
        }
        let c = Command::AddFrame {
            name: "Wire".into(),
            points: new.points,
            beams: new.beams,
            source: Some(FrameSource {
                step: new.step,
                lines: Arc::new(new.lines),
            }),
            studies: vec![self.study],
        };
        FrameId(self.ok(c).created[0])
    }

    fn beams_of(&self, frame: FrameId, line: u32) -> Vec<u32> {
        let f = self.p().frame(frame).unwrap();
        let list = f.beams_of_line(PartEdgeId(line));
        list.iter().map(|b| b.id.0).collect()
    }
}

#[test]
fn a_changed_cad_file_keeps_what_was_set_on_the_beams() {
    let mut w = world();
    let frame = w.wire();
    assert_eq!(w.beams_of(frame, 2), [2, 3]);
    w.ok(w.load("Line", beams(frame, &[1]), force(1.0)));
    w.ok(w.load("Curve", beams(frame, &[2, 3]), force(1.0)));
    w.ok(w.load("Half", beams(frame, &[2]), force(1.0)));
    w.ok(w.fixture("Start", points(frame, &[1]), FixtureKind::Fixed));
    w.ok(w.fixture("Inside", points(frame, &[3]), FixtureKind::Fixed));
    let hinge = Beam {
        section: Some(w.tube),
        hinge_a: true,
        ..beam(1, 1, 2)
    };
    w.ok(Command::UpdateBeams {
        frame,
        beams: vec![hinge],
    });
    // A drawn beam at the free end.
    w.ok(Command::AddBeams {
        frame,
        points: vec![point(9, 0.0, 0.0, 50.0)],
        beams: vec![beam(9, 1, 9)],
    });
    let replace = |file: &NewFrameFile| Command::ReplaceFrameFile {
        frame,
        file: file.clone(),
    };
    let before = w.p().clone();
    w.ok(replace(&wire(2, 0.0)));
    assert_eq!(w.p(), &before, "the identical file changes nothing");

    // The start moved by 3 mm: the same beams at a new place, and the drawn one follows.
    w.done();
    w.ok(replace(&wire(2, 3.0)));
    assert!(w.needs_run());
    let f = w.p().frame(frame).unwrap();
    assert_eq!(f.point(BeamPointId(1)).unwrap().position, v(3.0, 0.0, 0.0));
    let first = f.beam(BeamId(1)).unwrap();
    assert!(first.hinge_a && first.section == Some(w.tube));
    assert_eq!(f.beam(BeamId(9)), Some(&beam(9, 1, 9)));
    assert_eq!((f.beams.len(), &w.p().load_cells), (5, &before.load_cells));

    // The curve in three pieces.
    let new = wire(3, 0.0);
    let report = beams::plan(w.p(), frame, &new).unwrap();
    assert_eq!(
        report.lines(),
        [
            "3 of 3 lines found in the new file, which has 3 lines.",
            "Fixture 'Inside' lost all its points. It is kept and marked \"needs points\": \
             pick its points again or delete it.",
            "Load 'Half' lost all its beams. It is kept and marked \"needs beams\": pick its \
             beams again or delete it.",
        ]
    );
    w.ok(replace(&new));
    assert_eq!(w.beams_of(frame, 2), [10, 11, 12]);
    let f = w.p().frame(frame).unwrap();
    assert!(
        f.beams_of_line(PartEdgeId(2))
            .iter()
            .all(|b| b.section == Some(w.tube))
    );
    let loads = &w.p().load_cells[0].loads;
    assert_eq!(loads[0].target, beams(frame, &[1]));
    assert_eq!(loads[1].target, beams(frame, &[10, 11, 12]));
    assert_eq!(loads[2].target, beams(frame, &[]));
    let warnings = w.warnings();
    assert!(warnings.iter().any(|x| x.contains("'Half' needs beams")));
    assert!(warnings.iter().any(|x| x.contains("'Inside' needs points")));
}

#[test]
fn lines_that_go_come_or_were_redrawn() {
    let mut w = world();
    let frame = w.wire();
    // Moving the free end of line 3 makes its beam a drawn one.
    w.ok(Command::MoveBeamPoints {
        frame,
        points: vec![point(5, 250.0, 300.0, 0.0)],
    });
    assert!(w.beams_of(frame, 3).is_empty());
    // Deleting half of the curve makes the other half a drawn one.
    w.ok(Command::DeleteBeams {
        frame,
        beams: vec![BeamId(3)],
        points: vec![],
    });
    assert!(w.beams_of(frame, 2).is_empty());
    let mut new = wire(2, 3.0);
    new.lines
        .push(line(4, v(0.0, 0.0, 90.0), v(0.0, 80.0, 90.0)));
    new.points.push(point(20, 0.0, 0.0, 90.0));
    new.points.push(point(21, 0.0, 80.0, 90.0));
    new.beams.push(Beam {
        line: Some(PartEdgeId(4)),
        ..beam(20, 20, 21)
    });
    let replace = |file: NewFrameFile| Command::ReplaceFrameFile { frame, file };
    let report = beams::plan(w.p(), frame, &new).unwrap();
    assert_eq!((report.lines_left_out, report.lines_new), (2, 1));
    w.ok(replace(new));
    let f = w.p().frame(frame).unwrap();
    let ids: Vec<u32> = f.beams.iter().map(|b| b.id.0).collect();
    assert_eq!(ids, [1, 2, 4, 5], "line 1, two drawn ones and the new line");
    assert_eq!(f.beam(BeamId(5)).unwrap().section, None);
    assert_eq!(
        f.point(BeamPointId(5)).unwrap().position,
        v(250.0, 300.0, 0.0),
        "a drawn beam stays where the user put it"
    );
    // Line 1 is gone: its beam and its own point go, the shared point stays.
    let mut fewer = wire(2, 0.0);
    fewer.step = StepFile::new("wire.step", b"fewer".to_vec());
    fewer.lines.remove(0);
    fewer.beams.remove(0);
    let report = beams::plan(w.p(), frame, &fewer).unwrap();
    assert_eq!(report.beams_removed, 2, "line 1 and the new line 4");
    w.ok(replace(fewer));
    let f = w.p().frame(frame).unwrap();
    assert!(f.point(BeamPointId(1)).is_none());
    assert!(f.point(BeamPointId(2)).is_some());
    // A file whose beams do not fit its lines is refused, and so is a drawn frame.
    let mut wrong = wire(3, 1.0);
    wrong.beams[2].a = BeamPointId(1);
    let e = w.no(replace(wrong));
    assert!(e.contains("do not fit the lines"), "{e}");
    let rack = w.rack();
    let e = w.no(Command::ReplaceFrameFile {
        frame: rack,
        file: wire(2, 0.0),
    });
    assert!(e.contains("was drawn here"), "{e}");
}

#[test]
fn a_line_drawn_the_other_way_keeps_its_ends() {
    let mut w = world();
    let frame = w.wire();
    let old = w.p().frame(frame).unwrap().clone();
    let mut new = wire(2, 0.0);
    new.step = StepFile::new("wire.step", b"turned".to_vec());
    // The curve from its end to its start.
    let l = &mut new.lines[1];
    std::mem::swap(&mut l.start, &mut l.end);
    l.fingerprint = "turned".into();
    new.beams.swap(1, 2);
    for b in &mut new.beams[1..3] {
        std::mem::swap(&mut b.a, &mut b.b);
    }
    w.ok(Command::ReplaceFrameFile { frame, file: new });
    let now = w.p().frame(frame).unwrap();
    assert_eq!(now.points, old.points);
    assert_eq!(now.beams, old.beams, "the sections are not mirrored");
}

#[test]
fn the_file_of_a_frame_is_stored_once() {
    let mut w = world();
    let frame = w.wire();
    let entries = |p: &Project| -> Vec<String> {
        let bytes = file::to_bytes(p).unwrap();
        let zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        zip.file_names().map(str::to_string).collect()
    };
    assert!(entries(w.p()).contains(&format!("frames/{frame}.step")));
    // A part and a frame from one file.
    let source = w.p().frame(frame).unwrap().source.clone().unwrap();
    let (faces, own_edges) = sheet(0.0);
    w.ok(Command::AddPart {
        name: "Same file".into(),
        step: source.step.clone(),
        faces,
        edges: own_edges,
    });
    assert!(!entries(w.p()).iter().any(|n| n.starts_with("frames/")));
    let back = file::from_bytes(&file::to_bytes(w.p()).unwrap()).unwrap();
    let again = back.frame(frame).unwrap().source.clone().unwrap();
    assert_eq!(again.step.bytes, source.step.bytes);
    assert!(!again.step.bytes.is_empty());
}

// ---------------------------------------------------------------- studies

#[test]
fn a_study_of_beams_only() {
    let mut w = world();
    let frame = w.rack();
    w.ok(Command::SetStudyPart {
        study: w.study,
        part: None,
    });
    assert_eq!(w.st().items(), [StudyItem::Frame(frame)]);
    assert_eq!(
        cells::cell_summary(w.p(), w.study, CellKind::Geometry),
        "1 set of beams"
    );
    assert!(joints_current(w.p(), w.study));
    w.ok(w.fixture("Loose", points(frame, &[1]), FixtureKind::Fixed));
    w.ok(Command::AddBeams {
        frame,
        points: vec![point(9, 0.0, 0.0, 0.0)],
        beams: vec![],
    });
    w.ok(w.load("Air", points(frame, &[9]), force(1.0)));
    let lines = run_problems(w.p(), w.study);
    assert_eq!(
        lines,
        ["Load 'Air' is on point 9 of beams 'Rack', where no beam ends."]
    );
    // The study's material is the frame's.
    let before = w.hash();
    w.ok(Command::SetStudyMaterial {
        study: w.study,
        material: Some(w.alu),
    });
    assert_ne!(w.hash(), before);
}

/// Joints on shells and beams run once the search has measured them. One that is switched off joins
/// nothing. A shell of several faces is searched for joints like several parts.
#[test]
fn joints_with_a_shell_or_beams_run() {
    let mut w = world();
    w.bracket_shell();
    assert_eq!(stale_studies(w.p()), [w.study]);
    w.ok(w.found(vec![], vec![]));
    assert!(stale_studies(w.p()).is_empty());
    assert_eq!(run_problems(w.p(), w.study), Vec::<String>::new());
    let frame = w.rack();
    w.ok(w.fixture("Foot", points(frame, &[2]), FixtureKind::Fixed));
    w.ok(w.add_joint(points(frame, &[1]), on(w.a, &[TOP]), JointKind::Bonded));
    let lines = run_problems(w.p(), w.study);
    assert!(lines[0].contains("Find the joints again"), "{lines:?}");
    let mut w = world();
    w.bracket_shell();
    let frame = w.rack();
    w.ok(w.fixture("Foot", points(frame, &[2]), FixtureKind::Fixed));
    let found = sheet_joint(points(frame, &[1]), on(w.a, &[TOP]));
    w.ok(w.found(vec![], vec![found]));
    assert_eq!(run_problems(w.p(), w.study), Vec::<String>::new());
    let id = w.p().study(w.study).unwrap().assembly.joints[0].id.0;
    w.ok(Command::SetSuppressed {
        id,
        suppressed: true,
    });
    let lines = run_problems(w.p(), w.study);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("is not held or joined"), "{lines:?}");
}

#[test]
fn a_part_or_frame_that_nothing_holds_is_named() {
    let mut w = world();
    let frame = w.rack();
    w.bracket_shell();
    w.ok(w.fixture("Foot", points(frame, &[2]), FixtureKind::Fixed));
    assert_eq!(loose_items(w.p(), w.study), [[StudyItem::Part(w.a)]]);
    w.ok(w.add_joint(points(frame, &[1]), on(w.a, &[TOP]), JointKind::Bonded));
    assert!(loose_items(w.p(), w.study).is_empty());
    let id = w.p().fixture_cells[0].fixtures[0].id;
    w.ok(Command::Delete { id: id.0 });
    let lines = assembly::loose_part_problems(w.p(), w.study);
    assert_eq!(
        lines,
        [
            "The parts and beams 'Bracket' and 'Rack' are joined to each other but not held. \
             Add a fixture, or join one of them to a part that is held."
        ]
    );
}

#[test]
fn copied_and_linked_studies_take_their_frames_along() {
    let mut w = world();
    let frame = w.rack();
    w.bracket_shell();
    w.ok(w.found(
        vec![],
        vec![sheet_joint(points(frame, &[1]), on(w.a, &[TOP]))],
    ));
    w.ok(w.load("Push", points(frame, &[2]), force(1.0)));
    let c = Command::DuplicateStudy {
        study: w.study,
        name: "Copy".into(),
    };
    let copy = StudyId(w.ok(c).created[0]);
    let study = w.p().study(copy).unwrap();
    assert_eq!(study.frames(), [frame]);
    assert_ne!(study.assembly.joints[0].id, w.st().assembly.joints[0].id);
    assert_eq!(study_inputs_hash(w.p(), copy).unwrap(), w.hash());
    // A study of the plain part.
    let c = Command::NewStudy {
        name: "Other".into(),
        dimension: Dimension::Solid3d,
        part: Some(w.b),
        section: None,
    };
    let other = StudyId(w.ok(c).created[0]);
    assert_eq!(
        cells::shared_with(w.p(), w.study, CellKind::Geometry),
        [copy]
    );
    let link = |cell| Command::LinkCell {
        from_study: w.study,
        to_study: other,
        cell,
    };
    let (loads, geometry) = (link(CellKind::Loads), link(CellKind::Geometry));
    assert_eq!(
        w.no(loads.clone()),
        "These loads are on another part. Link the Geometry first."
    );
    w.ok(geometry);
    assert_eq!(w.p().study(other).unwrap().frames(), [frame]);
    assert_eq!(
        cells::cell_summary(w.p(), other, CellKind::Geometry),
        "1 part, 1 set of beams"
    );
    w.ok(loads);
    // The same part without the frame is other geometry.
    w.ok(Command::SetStudyFrames {
        study: other,
        frames: vec![],
    });
    assert!(cells::shared_with(w.p(), other, CellKind::Geometry).is_empty());
}

#[test]
fn a_design_study_of_a_shell_and_a_frame_is_possible() {
    let mut w = world();
    w.rack();
    w.bracket_shell();
    w.ok(Command::AddDesignStudy {
        name: "Sweep".into(),
        study: w.study,
        parameter: DesignParameter::MeshSize,
        values: DesignValues::List { values: vec![2.0] },
    });
}

impl World {
    fn sweep(&mut self, parameter: DesignParameter, values: &[f64]) -> DesignStudyId {
        let c = Command::AddDesignStudy {
            name: "Sweep".into(),
            study: self.study,
            parameter,
            values: DesignValues::List {
                values: values.to_vec(),
            },
        };
        DesignStudyId(self.ok(c).created[0])
    }

    /// The project with a value of a design study, or why that is not possible.
    fn with_value(&self, id: DesignStudyId, value: f64) -> Result<Project, String> {
        let mut p = self.p().clone();
        let d = p.design_study(id).unwrap().clone();
        design::apply(&mut p, &d, &design::DesignValue::Number { value })?;
        assert!(p.validate().is_empty());
        Ok(p)
    }
}

fn thickness(part: PartId, faces: Option<&[u32]>) -> DesignParameter {
    DesignParameter::Thickness {
        part,
        faces: faces.map(|f| f.iter().map(|f| FaceId(*f)).collect()),
    }
}

#[test]
fn a_design_study_of_a_thickness() {
    let mut w = world();
    // A solid has none.
    let id = w.sweep(thickness(w.a, None), &[1.0]);
    let e = w.with_value(id, 1.0).unwrap_err();
    assert!(e.contains("part 'Bracket' is a solid"), "{e}");
    assert!(w.warnings().iter().any(|x| x.contains("is a solid")));
    w.s.undo().unwrap();

    w.bracket_shell();
    let key = joints_key(w.p(), w.study).unwrap();
    let whole = w.sweep(thickness(w.a, None), &[1.0, 2.5]);
    let wall = w.sweep(thickness(w.a, Some(&[WALL])), &[1.0, 2.5]);
    assert!(!w.warnings().iter().any(|x| x.contains("Design study")));
    let of = |p: &Project| -> Vec<Option<f64>> {
        let shell = p.part(w.a).unwrap().shell.clone().unwrap();
        shell.faces.iter().map(ShellFace::thickness).collect()
    };
    let p = w.with_value(whole, 2.5).unwrap();
    assert_eq!(of(&p), [Some(2.5), Some(2.5)]);
    assert_ne!(
        joints_key(&p, w.study).unwrap(),
        key,
        "to be searched again"
    );
    assert!(!joints_current(&p, w.study));
    let p = w.with_value(wall, 2.5).unwrap();
    assert_eq!(of(&p), [Some(2.0), Some(2.5)]);
    // The same project as when the user types it.
    let typed = ShellFace {
        typed: Some(2.5),
        ..measured(WALL, 2.0)
    };
    w.ok(World::shell(
        w.a,
        vec![measured(TOP, 2.0), typed],
        &[RING, FOLD],
    ));
    assert_eq!(p.parts, w.p().parts);
    w.s.undo().unwrap();

    // Names, in the display units, and how it is written in the file.
    let label = |id| {
        let d = w.p().design_study(id).unwrap();
        design_table::parameter_label(w.p(), d, DisplayUnits::Ips)
    };
    assert_eq!(label(whole), "Part 'Bracket' thickness (in)");
    assert_eq!(label(wall), "Part 'Bracket' thickness of face 3 (in)");
    let json = |id| serde_json::to_value(&w.p().design_study(id).unwrap().parameter).unwrap();
    assert_eq!(
        json(whole),
        serde_json::json!({"type": "thickness", "part": w.a.0})
    );
    assert_eq!(
        json(wall),
        serde_json::json!({"type": "thickness", "part": w.a.0, "faces": [3]})
    );
    let e = w.no(Command::AddDesignStudy {
        name: "Bad".into(),
        study: w.study,
        parameter: thickness(w.a, None),
        values: DesignValues::List {
            values: vec![1.0, 0.0],
        },
    });
    assert_eq!(e, "Design study 'Bad': a thickness must be above zero.");
}

/// Faces that leave the shell or the file leave the design study too, and it never varies all others
/// instead.
#[test]
fn a_design_study_follows_the_faces_of_the_shell() {
    let mut w = world();
    w.bracket_shell();
    let id = w.sweep(thickness(w.a, Some(&[WALL])), &[1.0]);
    let plate = World::shell(w.a, vec![measured(TOP, 2.0)], &[RING, FOLD]);
    let out = w.ok(plate);
    assert!(
        out.notes
            .iter()
            .any(|n| n.starts_with("Design study 'Sweep' is on faces")),
        "{:?}",
        out.notes
    );
    let parameter = |w: &World| w.p().design_study(id).unwrap().parameter.clone();
    assert_eq!(parameter(&w), thickness(w.a, Some(&[])));
    assert!(w.with_value(id, 1.0).unwrap_err().contains("are gone"));
    assert!(w.warnings().iter().any(|x| x.contains("are gone")));
    w.s.undo().unwrap();
    // Another CAD file with other numbers.
    let (mut f, mut e) = sheet(0.0);
    f.iter_mut().for_each(|x| x.id.0 += 10);
    e.iter_mut().for_each(|x| x.id.0 += 10);
    w.ok(Command::ReplacePartGeometry {
        part: w.a,
        step: step("new"),
        faces: f,
        edges: e,
        sections: Vec::new(),
    });
    assert_eq!(parameter(&w), thickness(w.a, Some(&[WALL + 10])));
    // The part cannot go while the design study has it.
    let other = w.p().studies[0].id;
    w.ok(Command::SetStudyParts {
        study: other,
        parts: vec![w.b],
    });
    let e = w.no(Command::Delete { id: w.a.0 });
    assert!(e.contains("design study 'Sweep'"), "{e}");
    assert!(w.warnings().iter().any(|x| x.contains("is not in study")));
}

#[test]
fn a_design_study_of_a_size_of_a_cross_section() {
    use simplesim_core::cross_section::SectionSize;
    let mut w = world();
    let of = |size| DesignParameter::CrossSection {
        cross_section: w.tube,
        size,
    };
    let (wall, web) = (of(SectionSize::Wall), of(SectionSize::Web));
    let id = w.sweep(wall, &[1.0, 12.0]);
    let e = w.with_value(id, 1.0).unwrap_err();
    assert!(
        e.contains("no beam of study 'Static' has cross-section 'Tube 20'"),
        "{e}"
    );
    let rack = w.rack();
    let p = w.with_value(id, 1.0).unwrap();
    let shape = SectionShape::RoundTube {
        diameter: 20.0,
        wall: 1.0,
    };
    assert_eq!(p.cross_section(w.tube).unwrap().shape, shape);
    assert_eq!(
        w.with_value(id, 12.0).unwrap_err(),
        "with this wall thickness, the wall must be thinner than half the diameter"
    );
    let bad = w.sweep(web, &[1.0]);
    let e = w.with_value(bad, 1.0).unwrap_err();
    assert!(e.contains("(round tube) has no web thickness"), "{e}");
    w.s.undo().unwrap();
    assert_eq!(
        serde_json::to_value(&w.p().design_study(id).unwrap().parameter).unwrap(),
        serde_json::json!({"type": "cross_section", "cross_section": w.tube.0, "size": "wall"})
    );
    // The cross-section cannot go while only the design study has it.
    w.ok(Command::SetStudyFrames {
        study: w.study,
        frames: vec![],
    });
    w.ok(Command::Delete { id: rack.0 });
    let e = w.no(Command::Delete { id: w.tube.0 });
    assert!(e.contains("design study 'Sweep'"), "{e}");
}

// ---------------------------------------------------------------- after the review of #362

impl World {
    fn rename(&mut self, id: u64, name: &str) {
        self.ok(Command::Rename {
            id,
            name: name.into(),
        });
    }

    /// The names of the study's automatic joint and of one made by hand, made the same.
    fn same_names(&mut self) -> (JointId, JointId) {
        let joints = &self.st().assembly.joints;
        let id = |by_hand| joints.iter().find(|j| j.by_hand == by_hand).unwrap().id;
        let (found, own) = (id(false), id(true));
        self.rename(own.0, "Same");
        self.rename(found.0, "Same");
        (found, own)
    }

    fn joint_by_id(&self, id: JointId) -> &Joint {
        self.st().joint(id).unwrap()
    }
}

fn delete_beams(frame: FrameId, list: &[u32], corners: &[u32]) -> Command {
    Command::DeleteBeams {
        frame,
        beams: list.iter().map(|b| BeamId(*b)).collect(),
        points: corners.iter().map(|x| BeamPointId(*x)).collect(),
    }
}

#[test]
fn a_joint_made_by_hand_keeps_its_beams_whatever_it_is_called() {
    let mut w = world();
    let frame = w.rack();
    w.bracket_shell();
    w.ok(w.add_joint(points(frame, &[4]), on(w.a, &[TOP]), JointKind::Bonded));
    w.ok(w.found(
        vec![],
        vec![sheet_joint(points(frame, &[1]), on(w.a, &[TOP]))],
    ));
    let (_, own) = w.same_names();
    assert_eq!(
        w.no(delete_beams(frame, &[3], &[4])),
        "Point 4 of beams 'Rack' is used by joint 'Same'. Remove that use first."
    );
    assert_eq!(w.joint_by_id(own).a, points(frame, &[4]));
}

#[test]
fn a_joint_made_by_hand_that_loses_picks_is_named_whatever_it_is_called() {
    // Faces that leave the shell.
    let mut w = world();
    w.both_shells();
    w.ok(w.add_joint(on(w.a, &[WALL]), on(w.a, &[TOP]), JointKind::Bonded));
    w.ok(w.found(
        vec![],
        vec![sheet_joint(edges(w.a, &[FOLD]), on(w.b, &[TOP]))],
    ));
    w.same_names();
    let faces = [measured(TOP, 2.0)];
    let own_edges = [PartEdgeId(RING), PartEdgeId(FOLD)];
    let plan = shell::plan(w.p(), w.a, &faces, &own_edges).unwrap();
    assert_eq!(
        plan,
        [
            "Joint 'Same' is on faces that are not in the shell. It is kept and marked \"needs \
             faces\": pick its faces again or delete it."
        ]
    );

    // Beams that a new CAD file does not have.
    let mut w = world();
    let frame = w.wire();
    w.bracket_shell();
    w.ok(w.add_joint(beams(frame, &[1]), on(w.a, &[TOP]), JointKind::Bonded));
    w.ok(w.found(
        vec![],
        vec![sheet_joint(points(frame, &[5]), on(w.a, &[TOP]))],
    ));
    w.same_names();
    let mut fewer = wire(2, 0.0);
    fewer.step = StepFile::new("wire.step", b"fewer".to_vec());
    fewer.lines.remove(0);
    fewer.beams.remove(0);
    let report = beams::plan(w.p(), frame, &fewer).unwrap();
    assert_eq!(
        report.items,
        [
            "Joint 'Same' lost all its beams. It is kept and marked \"needs beams\": pick its \
             beams again or delete it."
        ]
    );
}

#[test]
fn what_no_result_depends_on_is_not_in_the_fingerprint() {
    let mut w = world();
    let frame = w.rack();
    w.bracket_shell();
    let before = (w.hash(), joints_key(w.p(), w.study));
    w.done();
    // A point that nothing uses.
    w.ok(Command::AddBeams {
        frame,
        points: vec![point(9, 0.0, 0.0, 900.0)],
        beams: vec![],
    });
    assert_eq!((w.hash(), joints_key(w.p(), w.study)), before);
    w.ok(Command::MoveBeamPoints {
        frame,
        points: vec![point(9, 0.0, 0.0, 950.0)],
    });
    assert_eq!(w.hash(), before.0);
    assert!(!w.needs_run(), "the results still hold");
    // Used by a load, a joint or a beam it is an input.
    let load = w.ok(w.load("Air", points(frame, &[9]), force(1.0)));
    let with_load = w.hash();
    let up = |z| Command::MoveBeamPoints {
        frame,
        points: vec![point(9, 0.0, 0.0, z)],
    };
    w.done();
    w.ok(up(960.0));
    assert_ne!(w.hash(), with_load);
    assert!(w.needs_run());
    w.ok(Command::Delete {
        id: load.created[0],
    });
    assert_eq!(w.hash(), before.0);
    let joint = w.ok(w.add_joint(points(frame, &[9]), on(w.a, &[TOP]), JointKind::Bonded));
    let (with_joint, key) = (w.hash(), joints_key(w.p(), w.study));
    w.ok(up(970.0));
    assert_ne!(w.hash(), with_joint);
    assert_ne!(joints_key(w.p(), w.study), key);
    w.ok(Command::Delete {
        id: joint.created[0],
    });
    assert_eq!(w.hash(), before.0);
    w.ok(delete_beams(frame, &[], &[9]));
    assert_eq!(w.hash(), before.0);

    // Draft elements for shells in a study that has none.
    let mut w = world();
    let before = w.hash();
    let settings = MeshSettings {
        draft_shells: true,
        ..MeshSettings::default()
    };
    w.ok(Command::SetMeshSettings {
        study: w.study,
        settings,
    });
    assert_eq!(w.hash(), before);
    w.rack();
    let with_frame = w.hash();
    let settings = MeshSettings::default();
    w.ok(Command::SetMeshSettings {
        study: w.study,
        settings,
    });
    assert_eq!(w.hash(), with_frame);
}

#[test]
fn a_hinge_inside_a_line_that_is_cut_differently_is_named() {
    let mut w = world();
    let frame = w.wire();
    // At the start of the curve and between its two beams.
    let hinged = |id, a, b, hinge_b, tube| Beam {
        section: Some(tube),
        hinge_a: true,
        hinge_b,
        ..beam(id, a, b)
    };
    w.ok(Command::UpdateBeams {
        frame,
        beams: vec![
            hinged(2, 2, 3, true, w.tube),
            hinged(3, 3, 4, false, w.tube),
        ],
    });
    let new = wire(3, 0.0);
    let report = beams::plan(w.p(), frame, &new).unwrap();
    assert_eq!(
        report.lines(),
        [
            "3 of 3 lines found in the new file, which has 3 lines.",
            "The hinge of beam 2 at point 3 is gone, because its line is now cut into another \
             number of beams. Set it again where it must be.",
            "The hinge of beam 3 at point 3 is gone, because its line is now cut into another \
             number of beams. Set it again where it must be.",
        ]
    );
    // The same number of beams keeps them all.
    let report = beams::plan(w.p(), frame, &wire(2, 3.0)).unwrap();
    assert_eq!(report.lines().len(), 1);
    w.ok(Command::ReplaceFrameFile { frame, file: new });
    let f = w.p().frame(frame).unwrap();
    let ends: Vec<(bool, bool)> = (f.beams_of_line(PartEdgeId(2)).iter())
        .map(|b| (b.hinge_a, b.hinge_b))
        .collect();
    assert_eq!(ends, [(true, false), (false, false), (false, false)]);
}

#[test]
fn a_command_says_what_else_it_changed() {
    let mut w = world();
    let none: [String; 0] = [];
    w.ok(w.load("Both", on(w.a, &[TOP, SIDE]), force(5.0)));
    let faces = vec![measured(TOP, 2.0), measured(WALL, 2.0)];
    let out = w.ok(World::shell(w.a, faces, &[RING, FOLD]));
    let line = "Load 'Both' loses 1 of its 2 faces, which are not in the shell.";
    assert_eq!(out.notes, [line]);
    assert_eq!(
        out.text(),
        format!("Set the shell of part 'Bracket'. {line}")
    );
    // Back to a solid: an automatic joint of the shell goes, named if the user changed it.
    let fold = sheet_joint(edges(w.a, &[FOLD]), on(w.a, &[TOP]));
    let id = w.ok(w.found(vec![], vec![fold])).created[0];
    let solid = Command::SetPartSolid { part: w.a };
    assert_eq!(w.ok(solid.clone()).notes, none);
    w.s.undo().unwrap();
    w.rename(id, "Fold");
    assert_eq!(
        w.ok(solid).notes,
        ["Joint 'Fold' only works on a shell, so it is deleted, with what you changed on it."]
    );
    w.s.undo().unwrap();

    let frame = w.wire();
    let one = "Beam 4 of beams 'Wire' no longer follows its line in the CAD file: it stays as \
               it is when the file is replaced.";
    let moved = Command::MoveBeamPoints {
        frame,
        points: vec![point(5, 250.0, 300.0, 0.0)],
    };
    assert_eq!(w.ok(moved.clone()).notes, [one]);
    assert_eq!(w.ok(moved).notes, none, "it is a drawn beam already");
    w.s.undo().unwrap();
    w.s.undo().unwrap();
    let two = "Beams 2 and 3 of beams 'Wire' no longer follow their line in the CAD file: they \
               stay as they are when the file is replaced.";
    let turned = Command::UpdateBeams {
        frame,
        beams: vec![beam(2, 3, 2)],
    };
    assert_eq!(w.ok(turned).notes, [two]);
    w.s.undo().unwrap();
    // One beam of the curve goes, the other one is cut loose; with both there is nothing.
    let out = w.ok(delete_beams(frame, &[3], &[]));
    assert_eq!(
        out.notes,
        [two.replace("Beams 2 and 3", "Beam 2")
            .replace("no longer follow their", "no longer follows its")
            .replace("they stay as they are", "it stays as it is")]
    );
    w.s.undo().unwrap();
    assert_eq!(w.ok(delete_beams(frame, &[2, 3], &[])).notes, none);
    w.s.undo().unwrap();
    // An automatic joint that the user renamed says that it loses a point.
    let ends = sheet_joint(points(frame, &[1, 5]), on(w.a, &[TOP]));
    let c = w.found(vec![], vec![ends]);
    let created = w.ok(c).created;
    let id = *created.last().unwrap();
    w.rename(id, "Feet");
    let out = w.ok(delete_beams(frame, &[4], &[5]));
    assert_eq!(out.notes, ["Joint 'Feet' lost what is deleted."]);
    w.s.undo().unwrap();
    // A replaced file gives its whole report.
    let new = wire(3, 0.0);
    let report = beams::plan(w.p(), frame, &new).unwrap();
    let out = w.ok(Command::ReplaceFrameFile { frame, file: new });
    assert_eq!(out.notes, report.lines());
}

#[test]
fn commands_with_a_cad_file_are_refused_from_json() {
    let new = wire(2, 0.0);
    let source = FrameSource {
        step: new.step.clone(),
        lines: Arc::new(new.lines.clone()),
    };
    let frame = |source| Command::AddFrame {
        name: "F".into(),
        points: vec![],
        beams: vec![],
        source,
        studies: vec![],
    };
    let surface = Command::AddSurfacePart {
        name: "S".into(),
        step: step("s"),
        faces: vec![],
        edges: vec![],
        studies: vec![],
    };
    let replace = Command::ReplaceFrameFile {
        frame: FrameId(1),
        file: new,
    };
    for c in [surface, replace, frame(Some(source))] {
        // The JSON names the checksum of the file wherever the command holds one.
        assert!(serde_json::to_string(&c).unwrap().contains("sha256"));
        assert!(c.refused_from_json().unwrap().contains("JSON"), "{c:?}");
    }
    assert_eq!(frame(None).refused_from_json(), None);
}

#[test]
fn fine_models_and_shells_or_beams_exclude_each_other() {
    let fine = |study| Command::AddFineModel {
        study,
        name: String::new(),
        area: FineBox {
            centre: v(20.0, 20.0, 1.0),
            size: v(20.0, 20.0, 10.0),
        },
        mesh: Default::default(),
        cut_limit: 0.05,
    };
    let shell = |part| Command::SetPartShell {
        part,
        faces: vec![measured(TOP, 2.0)],
        edges: Vec::new(),
    };
    let frame = |studies| Command::AddFrame {
        name: "Post".into(),
        points: vec![point(1, 0.0, 0.0, 0.0), point(2, 0.0, 0.0, 90.0)],
        beams: vec![beam(1, 1, 2)],
        source: None,
        studies,
    };
    // First the fine model: the study cannot become one with a shell or a frame.
    let mut w = world();
    w.s.apply(fine(w.study)).unwrap();
    for (command, says) in [(shell(w.a), "shell"), (frame(vec![w.study]), "beams")] {
        let before = w.s.project().clone();
        let why = w.s.apply(command).unwrap_err().to_string();
        assert!(
            why.contains(says) && why.contains("Delete the fine model"),
            "{why}"
        );
        assert_eq!(*w.s.project(), before);
    }
    // First the shell or the frame: no fine model.
    let mut w = world();
    w.s.apply(shell(w.a)).unwrap();
    let why = w.s.apply(fine(w.study)).unwrap_err().to_string();
    assert!(why.contains("shell"), "{why}");
    let mut w = world();
    w.s.apply(frame(vec![w.study])).unwrap();
    let why = w.s.apply(fine(w.study)).unwrap_err().to_string();
    assert!(why.contains("beams"), "{why}");
}
