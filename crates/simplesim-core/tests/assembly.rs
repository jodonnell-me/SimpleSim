//! File format version 10 (issue #337): several parts in a study, joints, connectors, moved
//! parts and bodies of one CAD file. The geometry here is written by hand;
//! `simplesim-mesh` tests real CAD files.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use simplesim_core::assembly::{self, joints_current, joints_key, loose_parts, run_problems};
use simplesim_core::command::CellKind;
use simplesim_core::run::study_inputs_hash;
use simplesim_core::*;
use std::path::Path;

// ---------------------------------------------------------------- the frozen v9 file

fn sample_path() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/format_v9_sample.ssim")
}

/// Fingerprints written down when the sample was made, by the version 9 code.
const HASHES: [(&str, &str); 3] = [
    (
        "Solid",
        "a14956d5c8632d00027131129fe43dbd5b543228f7076f25b35ffd1f07bc5f4a",
    ),
    (
        "Flat",
        "9a4b9322eb60d98a47cf5a89d1dd3c048af9cc2fdf732aefe612e805dea2279f",
    ),
    (
        "Lid only",
        "fe5383ec301a93ab750d50fd5f5c7280ac13849fc6be9b2fa4a44487ad413952",
    ),
];

#[test]
fn format_v9_sample_opens_and_keeps_every_value() {
    let bytes = std::fs::read(sample_path()).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut raw: serde_json::Value =
        serde_json::from_reader(zip.by_name("project.json").unwrap()).unwrap();
    assert_eq!(raw["format_version"], 9);
    let p = file::open(&sample_path()).unwrap();
    assert_eq!(p.format_version, FORMAT_VERSION);
    // Written out again, only the version number differs: nothing was added or lost.
    raw["format_version"] = FORMAT_VERSION.into();
    assert_eq!(serde_json::to_value(&p).unwrap(), raw);
    assert!(p.studies.iter().all(|s| s.assembly.is_empty()));
    assert!(
        p.parts
            .iter()
            .all(|x| x.body.is_none() && x.placement.is_none())
    );
    assert!(p.material_cells.iter().all(|c| c.own.is_empty()));
    let back = file::from_bytes(&file::to_bytes(&p).unwrap()).unwrap();
    assert_eq!(back, p);
}

#[test]
fn format_v9_study_fingerprints_do_not_change() {
    let p = file::open(&sample_path()).unwrap();
    for (name, hash) in HASHES {
        let id = p.studies.iter().find(|s| s.name == name).unwrap().id;
        assert_eq!(study_inputs_hash(&p, id).unwrap(), hash, "{name}");
        assert!(run_problems(&p, id).is_empty());
    }
}

// ---------------------------------------------------------------- hand-made parts

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn flat(id: u32, c: Vec3, n: Vec3) -> Face {
    Face {
        id: FaceId(id),
        kind: FaceKind::Plane,
        area: 100.0,
        centroid: c,
        normal: Some(n),
        axis: None,
        radius: None,
        fingerprint: format!("plane {c:?} {n:?}"),
    }
}

const TOP: u32 = 1;
const BOTTOM: u32 = 2;
const SIDE: u32 = 3;
const HOLE: u32 = 4;
const TOP_EDGE: u32 = 1;
const BOTTOM_EDGE: u32 = 2;
const LINE: u32 = 3;

/// Some faces and edges of a 10 × 10 × 10 block standing on z = `z0`, with a hole of 9 mm
/// diameter along Z through its middle, seen as body `index` of a file.
fn block(name: &str, index: Option<u32>, z0: f64) -> NewBody {
    let (lo, hi) = (z0, z0 + 10.0);
    let ring = |id: u32, z: f64| PartEdge {
        id: PartEdgeId(id),
        kind: EdgeKind::Arc,
        length: 9.0 * std::f64::consts::PI,
        start: v(9.5, 5.0, z),
        end: v(9.5, 5.0, z),
        midpoint: v(0.5, 5.0, z),
        fingerprint: format!("ring {z}"),
        circle: Some(EdgeCircle {
            centre: v(5.0, 5.0, z),
            normal: v(0.0, 0.0, 1.0),
            radius: 4.5,
        }),
    };
    NewBody {
        name: name.into(),
        body: index.map(|index| PartBody {
            index,
            name: Some(name.into()),
        }),
        faces: vec![
            flat(TOP, v(5.0, 5.0, hi), v(0.0, 0.0, 1.0)),
            flat(BOTTOM, v(5.0, 5.0, lo), v(0.0, 0.0, -1.0)),
            flat(SIDE, v(0.0, 5.0, z0 + 5.0), v(-1.0, 0.0, 0.0)),
            Face {
                id: FaceId(HOLE),
                kind: FaceKind::Cylinder,
                area: 90.0 * std::f64::consts::PI,
                centroid: v(5.0, 5.0, z0 + 5.0),
                normal: None,
                axis: Some(Axis {
                    origin: v(5.0, 5.0, z0),
                    direction: v(0.0, 0.0, 1.0),
                }),
                radius: Some(4.5),
                fingerprint: format!("hole {z0}"),
            },
        ],
        edges: vec![
            ring(TOP_EDGE, hi),
            ring(BOTTOM_EDGE, lo),
            PartEdge {
                id: PartEdgeId(LINE),
                kind: EdgeKind::Line,
                length: 10.0,
                start: v(0.0, 0.0, lo),
                end: v(0.0, 10.0, lo),
                midpoint: v(0.0, 5.0, lo),
                fingerprint: format!("line {z0}"),
                circle: None,
            },
        ],
    }
}

fn step(text: &str) -> StepFile {
    StepFile::new("blocks.step", text.as_bytes().to_vec())
}

struct World {
    s: Session,
    a: PartId,
    b: PartId,
    c: PartId,
    study: StudyId,
    steel: MaterialId,
    alu: MaterialId,
}

/// Three blocks of one file standing on each other, all in one 3D study.
fn world() -> World {
    let mut s = Session::new(Project::new("Assembly"));
    let mut add = |i: usize| {
        let material = materials::starter_materials()[i].clone();
        let out = s.apply(Command::AddMaterial { material }).unwrap();
        MaterialId(out.created[0])
    };
    let (steel, alu) = (add(0), add(1));
    let new = Command::NewStudy {
        name: "Static".into(),
        dimension: Dimension::Solid3d,
        part: None,
        section: None,
    };
    let study = StudyId(s.apply(new).unwrap().created[0]);
    let bodies = vec![
        block("Base", Some(0), 0.0),
        block("Middle", Some(1), 10.0),
        block("Lid", Some(2), 20.0),
    ];
    let out = s
        .apply(Command::AddBodies {
            step: step("one"),
            bodies,
            studies: vec![study],
        })
        .unwrap();
    assert_eq!(out.description, "Add 3 parts");
    let id = |i: usize| PartId(out.created[i]);
    let (a, b, c) = (id(0), id(1), id(2));
    let material = Some(steel);
    s.apply(Command::SetStudyMaterial { study, material })
        .unwrap();
    World {
        s,
        a,
        b,
        c,
        study,
        steel,
        alu,
    }
}

fn on(part: PartId, faces: &[u32]) -> Target {
    Target::Faces {
        part,
        faces: faces.iter().map(|f| FaceId(*f)).collect(),
    }
}

fn ring(part: PartId, edge: u32) -> Target {
    Target::PartEdges {
        part,
        edges: vec![PartEdgeId(edge)],
    }
}

fn pair(a: PartId, b: PartId) -> FoundJoint {
    FoundJoint {
        a,
        a_faces: vec![FaceId(TOP)],
        b,
        b_faces: vec![FaceId(BOTTOM)],
        facts: JointFacts {
            area: 36.0,
            gap: 0.0,
            overlap: 0.0,
            length: None,
            distance: None,
        },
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

    fn found(&self, pairs: Vec<FoundJoint>) -> Command {
        Command::SetFoundJoints {
            study: self.study,
            found: FoundJoints {
                key: joints_key(self.p(), self.study).unwrap(),
                gap_limit: 0.01,
                pairs,
                sheets: Vec::new(),
                by_hand: Vec::new(),
                overlaps: Vec::new(),
            },
        }
    }

    fn find_all(&mut self) {
        let c = self.found(vec![pair(self.a, self.b), pair(self.b, self.c)]);
        self.ok(c);
    }

    fn joint(&self, name: &str) -> &Joint {
        let mut all = self.st().assembly.joints.iter();
        all.find(|j| j.name == name).unwrap()
    }

    fn fix(&mut self, part: PartId, faces: &[u32]) -> FixtureId {
        let c = Command::AddFixture {
            study: self.study,
            name: "Base support".into(),
            target: on(part, faces),
            kind: FixtureKind::Fixed,
        };
        FixtureId(self.ok(c).created[0])
    }

    fn connect(&mut self, name: &str, kind: ConnectorKind) -> ConnectorId {
        let c = Command::AddConnector {
            study: self.study,
            name: name.into(),
            kind,
        };
        ConnectorId(self.ok(c).created[0])
    }

    fn no_connector(&mut self, kind: ConnectorKind) -> String {
        self.no(Command::AddConnector {
            study: self.study,
            name: "X".into(),
            kind,
        })
    }

    fn hash(&self) -> String {
        study_inputs_hash(self.p(), self.study).unwrap()
    }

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

    fn parts(&mut self, parts: &[PartId]) {
        let c = Command::SetStudyParts {
            study: self.study,
            parts: parts.to_vec(),
        };
        self.ok(c);
    }

    fn move_up(&mut self, part: PartId, z: f64) {
        let placement = Some(Placement::moved(v(0.0, 0.0, z)));
        self.ok(Command::SetPartPlacement { part, placement });
    }
}

const JOINT_AB: &str = "Base \u{2013} Middle";
const JOINT_BC: &str = "Middle \u{2013} Lid";

fn bolt(w: &World) -> Bolt {
    Bolt {
        head: ring(w.c, TOP_EDGE),
        end: BoltEnd::Nut {
            edge: ring(w.a, BOTTOM_EDGE),
        },
        size: BoltSize::Metric { m: 8 },
        strength: BoltStrength::Class {
            class: StrengthClass::C8_8,
        },
        tightening: Tightening::Torque {
            torque: 20_000.0,
            friction_factor: 0.2,
        },
    }
}

fn pin(w: &World) -> Pin {
    Pin {
        holes: vec![on(w.a, &[HOLE]), on(w.b, &[HOLE])],
        diameter: None,
        material: Some(w.steel),
        stiff: false,
        hold_turning: false,
        hold_sliding: false,
    }
}

fn ground(part: PartId) -> Spring {
    Spring {
        a: on(part, &[SIDE]),
        b: None,
        stiffness: 100.0,
        sideways_stiffness: 0.0,
        turning_stiffness: 0.0,
        start_force: 0.0,
        direction: Some(v(-1.0, 0.0, 0.0)),
    }
}

// ---------------------------------------------------------------- parts and the file

#[test]
fn bodies_share_one_file_in_memory_and_on_disk() {
    let mut w = world();
    assert_eq!(w.st().parts(), [w.a, w.b, w.c]);
    let bytes = |id| w.p().part(id).unwrap().step.bytes.clone();
    assert!(std::sync::Arc::ptr_eq(&bytes(w.a), &bytes(w.b)));
    let saved = file::to_bytes(w.p()).unwrap();
    let zip = zip::ZipArchive::new(std::io::Cursor::new(&saved)).unwrap();
    let names: Vec<&str> = zip.file_names().collect();
    assert_eq!(names.iter().filter(|n| n.starts_with("parts/")).count(), 1);
    let back = file::from_bytes(&saved).unwrap();
    let bytes = |id| back.part(id).unwrap().step.bytes.clone();
    assert!(std::sync::Arc::ptr_eq(&bytes(w.a), &bytes(w.c)));
    // The part the file is stored with may go: the next one takes it over.
    w.parts(&[w.b, w.c]);
    w.ok(Command::Delete { id: w.a.0 });
    assert_eq!(w.p().parts.len(), 2);
}

#[test]
fn a_part_in_a_study_cannot_be_deleted() {
    let mut w = world();
    assert_eq!(
        w.no(Command::Delete { id: w.c.0 }),
        "Part 'Lid' is used by study 'Static'. Delete the study first."
    );
}

#[test]
fn what_does_not_work_with_several_parts_is_refused_both_ways() {
    let mut w = world();
    // A design study of an assembly study.
    let sweep = |study| Command::AddDesignStudy {
        name: "Sweep".into(),
        study,
        parameter: DesignParameter::MeshSize,
        values: DesignValues::List { values: vec![2.0] },
    };
    assert_eq!(
        w.no(sweep(w.study)),
        "Design study 'Sweep' uses study 'Static'. A design study does not work yet with \
         several parts."
    );
    w.parts(&[w.a]);
    w.ok(sweep(w.study));
    let e = w.no(Command::SetStudyParts {
        study: w.study,
        parts: vec![w.a, w.b],
    });
    assert!(e.contains("A design study does not work yet"), "{e}");
    w.s.undo().unwrap();

    // A 2D study.
    let two_d = Command::NewStudy2d {
        name: "Flat".into(),
        dimension: Dimension::PlaneStress { thickness: 1.0 },
        part: w.a,
        section_name: "Cut".into(),
        source: SectionSource::Plane {
            origin: v(0.0, 0.0, 5.0),
            normal: v(0.0, 0.0, 1.0),
        },
        axes: InPlaneAxes {
            u: v(1.0, 0.0, 0.0),
            v: v(0.0, 1.0, 0.0),
        },
        axis: None,
        edges: Vec::new(),
    };
    let out = w.ok(two_d);
    let flat = StudyId(out.created[1]);
    let e = w.no(Command::SetStudyParts {
        study: flat,
        parts: vec![w.a, w.b],
    });
    assert_eq!(
        e,
        "Study 'Flat' is 2D, and a 2D study works with one part only. Use a 3D study for \
         several parts."
    );
    let e = w.no(Command::AddConnector {
        study: flat,
        name: "S".into(),
        kind: ConnectorKind::Spring(ground(w.a)),
    });
    assert_eq!(e, "Connectors only work in 3D studies.");
    let e = w.no(Command::AddBodies {
        step: step("more"),
        bodies: vec![block("New", None, 40.0)],
        studies: vec![flat],
    });
    assert!(e.contains("works with one part only"), "{e}");
    // A part with a 2D shape stays where it is.
    let e = w.no(Command::SetPartPlacement {
        part: w.a,
        placement: Some(Placement::moved(v(1.0, 0.0, 0.0))),
    });
    assert!(e.contains("has 2D shapes cut from it ('Cut')"), "{e}");
}

#[test]
fn split_lines_and_several_parts_exclude_each_other() {
    // The sample's "Block" has a split line, "Lid" has none.
    let p = file::open(&sample_path()).unwrap();
    let id = |name: &str| p.parts.iter().find(|x| x.name == name).unwrap().id;
    let (cut, lid) = (id("Block"), id("Lid"));
    let study = p.studies.iter().find(|s| s.name == "Lid only").unwrap().id;
    let mut s = Session::new(p);
    let parts = vec![lid, cut];
    let e = s.apply(Command::SetStudyParts { study, parts });
    assert_eq!(
        e.unwrap_err().to_string(),
        "Part 'Block' has split lines, which do not work yet in a study with several parts \
         ('Lid only'). Delete the split lines, or use the part in a study of its own."
    );
    let placement = Some(Placement::moved(v(1.0, 0.0, 0.0)));
    let e = s.apply(Command::SetPartPlacement {
        part: cut,
        placement,
    });
    assert!(e.unwrap_err().to_string().contains("has split lines"));
}

// ---------------------------------------------------------------- moving

#[test]
fn a_moved_part_has_exact_facts_and_goes_back_exactly() {
    let mut w = world();
    let before = w.p().part(w.c).unwrap().clone();
    let hash = w.hash();
    w.done();
    let turn = Placement {
        offset: v(100.0, 0.0, 0.0),
        angles_deg: [90.0, 0.0, 0.0],
    };
    w.ok(Command::SetPartPlacement {
        part: w.c,
        placement: Some(turn),
    });
    assert!(w.needs_run());
    assert_ne!(w.hash(), hash);
    let c = w.p().part(w.c).unwrap();
    // About X by 90°: (x, y, z) → (x, −z, y); the top face looks along −Y now.
    let top = &c.faces[0];
    assert_eq!(top.centroid, v(105.0, -30.0, 5.0));
    assert_eq!(top.normal, Some(v(0.0, -1.0, 0.0)));
    assert_eq!(top.area, 100.0);
    assert_eq!(top.fingerprint, before.faces[0].fingerprint);
    assert_eq!(c.edges[0].circle.unwrap().centre, v(105.0, -30.0, 5.0));
    assert_eq!(c.file_faces(), &before.faces);
    // Many small moves do not add up rounding: each starts from the file.
    for i in 1..20 {
        let placement = Some(Placement {
            offset: v(0.1 * f64::from(i), 0.0, 0.0),
            angles_deg: [7.0 * f64::from(i), 3.0, 1.0],
        });
        let part = w.c;
        w.ok(Command::SetPartPlacement { part, placement });
    }
    w.ok(Command::SetPartPlacement {
        part: w.c,
        placement: Some(Placement::default()),
    });
    assert_eq!(w.p().part(w.c).unwrap(), &before);
    assert_eq!(w.hash(), hash);
    let e = w.no(Command::SetPartPlacement {
        part: w.c,
        placement: Some(Placement::moved(v(f64::NAN, 0.0, 0.0))),
    });
    assert_eq!(e, "The move and the angles must be numbers.");
}

#[test]
fn what_was_made_from_a_part_moves_with_it() {
    let mut w = world();
    let definition = CsDefinition::FaceEdge {
        part: w.c,
        face: FaceId(TOP),
        edge: PartEdgeId(LINE),
    };
    let out = w.ok(Command::AddCoordinateSystem {
        name: "Local".into(),
        definition,
    });
    let cs = CsId(out.created[0]);
    w.ok(Command::SetPartMaterial {
        study: w.study,
        part: w.c,
        material: Some(w.alu),
        orientation: Some(OrientationSource::Face {
            part: w.c,
            face: Some(FaceId(TOP)),
            normal_is: NormalIs::Direction3,
            other: PartAxis::X,
        }),
    });
    w.ok(Command::SetPartPlacement {
        part: w.c,
        placement: Some(Placement {
            offset: v(0.0, 0.0, 5.0),
            angles_deg: [90.0, 0.0, 0.0],
        }),
    });
    let frame = w.p().coordinate_system(cs).unwrap().frame;
    assert_eq!(frame.z, v(0.0, -1.0, 0.0));
    let now = |w: &World| w.p().part_directions(w.st(), w.c).unwrap();
    assert_eq!(now(&w).direction3, v(0.0, -1.0, 0.0));
    assert_eq!(now(&w).direction1, v(1.0, 0.0, 0.0));
    // The direction given by an axis turns with the part as well, so all three stay square.
    w.ok(Command::SetPartPlacement {
        part: w.c,
        placement: Some(Placement {
            offset: v(0.0, 0.0, 0.0),
            angles_deg: [0.0, 90.0, 0.0],
        }),
    });
    assert_eq!(now(&w).direction3, v(1.0, 0.0, 0.0));
    assert_eq!(now(&w).direction1, v(0.0, 0.0, -1.0));
}

/// Owner decision 2026-12-22: a typed material direction turns with its part, a part that
/// is only moved or stays keeps its own, and the texts say where it points now.
#[test]
fn a_typed_material_direction_turns_with_its_part() {
    use simplesim_core::orthotropic::describe_orientation_on;
    let mut w = world();
    let cell = w.st().material_cell;
    let typed = OrientationSource::PartAxes {
        direction1: PartAxis::Y,
        stacked: PartAxis::Z,
    };
    w.ok(Command::SetMaterialOrientation {
        cell,
        orientation: typed,
    });
    let stored = w.p().material_cells[0].clone();
    let now = |w: &World, part| w.p().part_directions(w.st(), part).unwrap();
    let text = |w: &World, part| {
        let (_, o) = w.p().part_material(w.st(), part).unwrap();
        describe_orientation_on(o, w.p().part(part))
    };
    assert_eq!(now(&w, w.b), stored.orientation);
    let plain = text(&w, w.b);
    assert_eq!(plain, "direction 1 along Y, layers stacked in Z");
    w.ok(Command::SetPartPlacement {
        part: w.b,
        placement: Some(Placement::moved(v(3.0, 0.0, 0.0))),
    });
    assert_eq!(now(&w, w.b), stored.orientation);
    assert_eq!(text(&w, w.b), plain);
    w.ok(Command::SetPartPlacement {
        part: w.b,
        placement: Some(Placement {
            offset: v(3.0, 0.0, 0.0),
            angles_deg: [0.0, 0.0, 90.0],
        }),
    });
    assert_eq!(now(&w, w.b).direction1, v(-1.0, 0.0, 0.0));
    assert_eq!(now(&w, w.b).direction3, v(0.0, 0.0, 1.0));
    // An edge picked where it lies now, back in the part's own axes.
    let b = w.p().part(w.b).unwrap();
    assert_eq!(b.own_direction(v(-1.0, 0.0, 0.0)), v(0.0, 1.0, 0.0));
    assert_eq!(
        text(&w, w.b),
        "direction 1 along Y, layers stacked in Z of the part, which is turned: direction 1 \
         now points along -X, direction 3 along Z"
    );
    // The other parts of the same cell, and what is stored, did not change.
    assert_eq!(now(&w, w.a), stored.orientation);
    assert_eq!(w.p().material_cells[0], stored);
    w.s.undo().unwrap();
    assert_eq!(now(&w, w.b), stored.orientation);
}

// ---------------------------------------------------------------- materials

/// A change of a material makes the results old wherever it is used: for the whole study,
/// for one part, or for a pin or bolt.
#[test]
fn a_changed_material_marks_every_study_that_uses_it() {
    let mut w = world();
    let id = w.alu;
    let change = |w: &mut World| {
        w.done();
        assert!(!w.needs_run());
        let hash = w.hash();
        let mut material = w.p().material(id).unwrap().clone();
        material.youngs_modulus += 1000.0;
        w.ok(Command::UpdateMaterial { id, material });
        assert_eq!(w.needs_run(), w.hash() != hash, "status and fingerprint");
        w.needs_run()
    };
    assert!(!change(&mut w), "used nowhere");
    let own = |material| Command::SetPartMaterial {
        study: w.study,
        part: w.b,
        material,
        orientation: None,
    };
    let (alu, back) = (own(Some(id)), own(None));
    w.ok(alu);
    assert!(change(&mut w), "of one part");
    w.ok(back);
    assert!(!change(&mut w), "no longer used");
    let p = Pin {
        material: Some(id),
        ..pin(&w)
    };
    let p = w.connect("Pin 1", ConnectorKind::Pin(p));
    assert!(change(&mut w), "of a pin");
    w.ok(Command::Delete { id: p.0 });
    let b = Bolt {
        strength: BoltStrength::Material { material: id },
        ..bolt(&w)
    };
    let b = w.connect("Bolt 1", ConnectorKind::Bolt(b));
    assert!(change(&mut w), "of a bolt");
    w.ok(Command::Delete { id: b.0 });
    assert!(!change(&mut w), "used nowhere again");
    let (study, material) = (w.study, Some(id));
    w.ok(Command::SetStudyMaterial { study, material });
    assert!(change(&mut w), "of the study");
}

#[test]
fn each_part_can_have_its_own_material() {
    let mut w = world();
    let name = |w: &World, part| {
        let (m, _) = w.p().part_material(w.st(), part).unwrap();
        m.id
    };
    assert_eq!(name(&w, w.b), w.steel);
    w.done();
    let hash = w.hash();
    let own = |material| Command::SetPartMaterial {
        study: w.study,
        part: w.b,
        material,
        orientation: None,
    };
    let (alu, back) = (own(Some(w.alu)), own(None));
    w.ok(alu);
    assert!(w.needs_run());
    assert_eq!((name(&w, w.a), name(&w, w.b)), (w.steel, w.alu));
    assert_ne!(w.hash(), hash);
    let summary = simplesim_core::cells::cell_summary(w.p(), w.study, CellKind::Material);
    assert_eq!(summary.split("; ").count(), 2, "{summary}");
    assert!(
        w.no(Command::Delete { id: w.alu.0 })
            .contains("is used by material cell 'Material'")
    );
    w.ok(back);
    assert_eq!(w.hash(), hash);
    // Alone in the study, the part takes the material that is chosen for the study.
    let c = Command::SetPartMaterial {
        study: w.study,
        part: w.b,
        material: Some(w.alu),
        orientation: None,
    };
    w.ok(c);
    w.parts(&[w.b]);
    assert_eq!(name(&w, w.b), w.alu);
    w.ok(Command::SetStudyMaterial {
        study: w.study,
        material: Some(w.steel),
    });
    assert_eq!(name(&w, w.b), w.steel);
}

// ---------------------------------------------------------------- joints

#[test]
fn automatic_joints_follow_the_parts_and_keep_the_users_changes() {
    let mut w = world();
    assert!(!joints_current(w.p(), w.study));
    let lines = run_problems(w.p(), w.study);
    assert_eq!(
        lines,
        ["The joints of study 'Static' do not match its parts any more. Find the joints again."]
    );
    w.find_all();
    assert!(joints_current(w.p(), w.study));
    let ab = w.joint(JOINT_AB).clone();
    assert_eq!((ab.kind, ab.by_hand), (JointKind::Bonded, false));

    // The user changes one joint.
    w.done();
    w.ok(Command::UpdateJoint {
        id: ab.id,
        name: ab.name.clone(),
        a: ab.a.clone(),
        b: ab.b.clone(),
        kind: JointKind::Sliding,
        gap_limit: None,
    });
    assert!(w.needs_run());
    assert!(joints_current(w.p(), w.study), "the type changes no search");

    // The lid moves away: its joint goes. The changed joint stays.
    w.move_up(w.c, 5.0);
    assert!(!joints_current(w.p(), w.study));
    let c = w.found(vec![pair(w.a, w.b)]);
    w.ok(c);
    assert_eq!(w.st().assembly.joints.len(), 1);
    assert_eq!(w.joint(JOINT_AB).kind, JointKind::Sliding);
    assert_eq!(w.joint(JOINT_AB).id, ab.id);

    // The base moves away as well: the user's choice is kept, without faces, and named.
    w.move_up(w.a, -5.0);
    let c = w.found(vec![]);
    w.ok(c);
    assert_eq!(w.joint(JOINT_AB).a, on(w.a, &[]));
    let warnings: Vec<String> = w.p().warnings().into_iter().map(|x| x.message).collect();
    assert!(
        warnings[0].contains("the two parts do not touch any more"),
        "{warnings:?}"
    );
    // It comes back with the choice.
    w.ok(Command::SetPartPlacement {
        part: w.a,
        placement: None,
    });
    let c = w.found(vec![pair(w.b, w.a)]);
    w.ok(c);
    assert_eq!(w.joint(JOINT_AB).kind, JointKind::Sliding);

    // Unticking a part keeps the changed joint for later and drops the others.
    w.parts(&[w.b, w.c]);
    assert_eq!(w.st().active_joints().count(), 0);
    assert_eq!(w.st().assembly.joints.len(), 1);
    // A renamed part names the joints the user did not rename.
    w.parts(&[w.b, w.c]);
    let c = w.found(vec![pair(w.b, w.c)]);
    w.ok(c);
    w.ok(Command::Rename {
        id: w.c.0,
        name: "Cover".into(),
    });
    assert!(joints_current(w.p(), w.study));
    w.joint("Middle \u{2013} Cover");
}

#[test]
fn an_old_search_is_refused() {
    let mut w = world();
    let c = w.found(vec![pair(w.a, w.b)]);
    w.move_up(w.b, 1.0);
    assert_eq!(
        w.no(c),
        "These joints were found for other parts or places. Find the joints again."
    );
    for limit in [Some(0.5), None] {
        w.find_all();
        let c = Command::SetGapLimit {
            study: w.study,
            gap_limit: limit,
        };
        w.ok(c);
        assert!(!joints_current(w.p(), w.study));
    }
    let e = w.no(Command::SetGapLimit {
        study: w.study,
        gap_limit: Some(0.0),
    });
    assert!(e.contains("must be above zero"), "{e}");
}

#[test]
fn a_joint_by_hand_replaces_the_automatic_one() {
    let mut w = world();
    w.find_all();
    let auto = w.joint(JOINT_AB).id;
    let e = w.no(Command::Delete { id: auto.0 });
    assert_eq!(
        e,
        "Joint 'Base \u{2013} Middle' was found automatically, so it would come back. Change \
         it to Not joined, or switch it off."
    );
    let add = |w: &World, a, b| Command::AddJoint {
        study: w.study,
        name: String::new(),
        a,
        b,
        kind: JointKind::Bonded,
        gap_limit: Some(0.2),
    };
    let e = w.no(add(&w, on(w.a, &[TOP]), on(w.a, &[SIDE])));
    assert_eq!(e, "A joint needs faces of two different parts.");
    let e = w.no(add(&w, on(w.a, &[TOP]), on(w.b, &[])));
    assert_eq!(e, "Pick at least one face on each of the two parts.");
    let c = add(&w, on(w.a, &[SIDE]), on(w.b, &[SIDE]));
    let hand = JointId(w.ok(c).created[0]);
    assert!(!joints_current(w.p(), w.study), "its gap must be measured");
    w.find_all();
    assert!(joints_current(w.p(), w.study));
    assert!(w.st().joint(auto).is_none());
    assert!(w.st().joint(hand).unwrap().by_hand);
    // No facts came back for it: its faces are too far apart.
    let lines = run_problems(w.p(), w.study);
    assert!(
        lines[0].contains("farther apart than the gap that counts as touching"),
        "{lines:?}"
    );
    // Without it, the automatic one comes back.
    w.ok(Command::Delete { id: hand.0 });
    assert!(!joints_current(w.p(), w.study));
    w.find_all();
    assert_eq!(w.st().assembly.joints.len(), 2);
    // Other faces make an automatic joint one by hand.
    let j = w.joint(JOINT_BC).clone();
    w.ok(Command::UpdateJoint {
        id: j.id,
        name: j.name.clone(),
        a: on(w.b, &[SIDE]),
        b: j.b.clone(),
        kind: j.kind,
        gap_limit: None,
    });
    assert!(w.joint(JOINT_BC).by_hand);
}

#[test]
fn an_overlap_stops_the_run_with_both_names_and_the_depth() {
    let mut w = world();
    let mut c = w.found(vec![pair(w.a, w.b), pair(w.b, w.c)]);
    if let Command::SetFoundJoints { found, .. } = &mut c {
        found.overlaps.push(PartOverlap {
            a: w.a,
            b: w.b,
            depth: 0.25,
            volume: 25.0,
        });
    }
    w.ok(c);
    let line = &run_problems(w.p(), w.study)[0];
    assert!(
        line.starts_with("The parts 'Base' and 'Middle' go into each other by 0.25 mm."),
        "{line}"
    );
}

// ---------------------------------------------------------------- loose parts

#[test]
fn a_loose_part_is_named() {
    let mut w = world();
    let base = w.fix(w.a, &[BOTTOM]);
    let c = w.found(vec![pair(w.a, w.b)]);
    w.ok(c);
    assert_eq!(
        run_problems(w.p(), w.study),
        [
            "The part 'Lid' is not held or joined. Add a joint, a connector or a fixture, or \
          remove it from this study."
        ]
    );
    w.ok(Command::SetSolverSettings {
        study: w.study,
        settings: SolverSettings {
            free_parts: FreeParts::SoftSprings,
        },
    });
    assert!(
        run_problems(w.p(), w.study).is_empty(),
        "soft springs hold it"
    );
    w.s.undo().unwrap();
    // A joint that does not hold, a switched-off joint and a switched-off fixture.
    w.find_all();
    assert!(run_problems(w.p(), w.study).is_empty());
    let bc = w.joint(JOINT_BC).clone();
    w.ok(Command::UpdateJoint {
        id: bc.id,
        name: bc.name,
        a: bc.a,
        b: bc.b,
        kind: JointKind::NotJoined,
        gap_limit: None,
    });
    assert_eq!(loose_parts(w.p(), w.study), [vec![w.c]]);
    w.s.undo().unwrap();
    let off = |id| Command::SetSuppressed {
        id,
        suppressed: true,
    };
    let ab = w.joint(JOINT_AB).id;
    w.ok(off(ab.0));
    assert_eq!(loose_parts(w.p(), w.study), [vec![w.b, w.c]]);
    let line = &run_problems(w.p(), w.study)[0];
    assert!(
        line.starts_with("The parts 'Middle' and 'Lid' are joined to each other but not held."),
        "{line}"
    );
    // A connector to the base holds both; so does a spring to the ground.
    let id = w.connect("Pin", ConnectorKind::Pin(pin(&w)));
    assert!(loose_parts(w.p(), w.study).is_empty());
    w.ok(off(id.0));
    let id = w.connect("Spring", ConnectorKind::Spring(ground(w.c)));
    assert!(loose_parts(w.p(), w.study).is_empty());
    w.ok(off(id.0));
    w.ok(off(base.0));
    assert_eq!(loose_parts(w.p(), w.study), [vec![w.a], vec![w.b, w.c]]);
}

// ---------------------------------------------------------------- connectors

#[test]
fn connectors_are_checked_and_placed() {
    let mut w = world();
    let b = bolt(&w);
    let place = assembly::bolt_place(w.p(), &b).unwrap();
    assert_eq!(
        (place.head, place.end),
        (v(5.0, 5.0, 30.0), v(5.0, 5.0, 0.0))
    );
    assert_eq!(place.direction, v(0.0, 0.0, -1.0));
    assert_eq!(place.head_hole, 9.0);
    assert_eq!(b.preload(), 12_500.0);
    assert_eq!(b.yield_strength(w.p()), Some(640.0));
    let id = w.connect("Bolt 1", ConnectorKind::Bolt(b.clone()));
    assert_eq!(w.p().name_of(id.0), Some("Bolt 1"));
    // Into a threaded hole.
    let mut t = b.clone();
    t.end = BoltEnd::Thread {
        hole: on(w.a, &[HOLE]),
    };
    let place = assembly::bolt_place(w.p(), &t).unwrap();
    assert_eq!(place.end, v(5.0, 5.0, 5.0));

    let mut big = b.clone();
    big.size = BoltSize::Metric { m: 10 };
    assert_eq!(
        w.no_connector(ConnectorKind::Bolt(big)),
        "This bolt cannot be made: M10 does not fit through the hole (9 mm across)."
    );
    let mut odd = b.clone();
    odd.size = BoltSize::Metric { m: 7 };
    assert!(
        w.no_connector(ConnectorKind::Bolt(odd))
            .contains("M3 to M36")
    );
    let mut faces = b.clone();
    faces.head = on(w.c, &[HOLE]);
    let e = w.no_connector(ConnectorKind::Bolt(faces));
    assert!(e.contains("round edge under its head"), "{e}");
    let mut line = b;
    line.head = ring(w.c, LINE);
    let e = w.no_connector(ConnectorKind::Bolt(line));
    assert!(e.contains("not round"), "{e}");

    let p = pin(&w);
    assert_eq!(assembly::pin_diameter(w.p(), &p), Some(9.0));
    let axis = assembly::pin_axis(w.p(), &p).unwrap();
    assert_eq!(axis.direction, v(0.0, 0.0, 1.0));
    let kind = ConnectorKind::Pin(p.clone());
    w.connect("Pin 1", kind);
    let mut none = p.clone();
    none.material = None;
    let e = w.no_connector(ConnectorKind::Pin(none.clone()));
    assert_eq!(e, "This pin cannot be made: a real pin needs a material.");
    none.stiff = true;
    w.connect("Stiff pin", ConnectorKind::Pin(none));
    let mut one = p.clone();
    one.holes.pop();
    assert!(
        w.no_connector(ConnectorKind::Pin(one))
            .contains("at least two parts")
    );
    let mut wrong = p;
    wrong.holes[1] = on(w.b, &[TOP]);
    assert!(
        w.no_connector(ConnectorKind::Pin(wrong))
            .contains("not round")
    );

    let mut s = ground(w.a);
    s.direction = None;
    let e = w.no_connector(ConnectorKind::Spring(s.clone()));
    assert!(e.contains("needs a direction"), "{e}");
    s.b = Some(on(w.b, &[SIDE]));
    let d = assembly::spring_direction(w.p(), &s).unwrap();
    assert_eq!(d, v(0.0, 0.0, 1.0));
    s.stiffness = 0.0;
    let e = w.no_connector(ConnectorKind::Spring(s));
    assert!(e.contains("stiffness above zero"), "{e}");
    let link = |a, b| ConnectorKind::RigidLink(RigidLink { a, b });
    let e = w.no_connector(link(on(w.a, &[SIDE]), on(w.a, &[TOP])));
    assert!(e.contains("different parts"), "{e}");
    let kind = link(on(w.a, &[SIDE]), on(w.b, &[SIDE]));
    let id = w.connect("Link", kind.clone());
    w.done();
    w.ok(Command::UpdateConnector {
        id,
        name: "Link 2".into(),
        kind,
    });
    assert!(w.needs_run());
    assert!(
        w.no(Command::Delete { id: w.steel.0 })
            .contains("connector 'Pin 1'")
    );
}

#[test]
fn a_moved_part_stops_a_pin_that_no_longer_fits_without_spoiling_the_project() {
    let mut w = world();
    w.fix(w.a, &[BOTTOM]);
    w.connect("Pin 1", ConnectorKind::Pin(pin(&w)));
    let placement = Some(Placement::moved(v(3.0, 0.0, 0.0)));
    w.ok(Command::SetPartPlacement {
        part: w.b,
        placement,
    });
    let line = "Connector 'Pin 1': its holes are not on one axis.";
    assert_eq!(w.p().warnings()[0].message, line);
    w.find_all();
    assert_eq!(run_problems(w.p(), w.study), [line]);
    // A connector on a part that is not in the study.
    w.parts(&[w.a, w.c]);
    let lines = simplesim_core::cells::foreign_part_problems(w.p(), w.study);
    assert!(
        lines[0].starts_with("Connector 'Pin 1' is on part 'Middle', which is not in this study."),
        "{lines:?}"
    );
}

#[test]
fn an_editor_can_offer_sliding_for_a_bolt() {
    let mut w = world();
    w.find_all();
    let kind = ConnectorKind::Pin(pin(&w));
    let ab = w.joint(JOINT_AB).id;
    assert_eq!(assembly::bonded_joints_of(w.p(), w.study, &kind), [ab]);
}

// ---------------------------------------------------------------- studies

#[test]
fn a_duplicate_has_its_own_joints_and_connectors() {
    let mut w = world();
    w.find_all();
    w.connect("Bolt 1", ConnectorKind::Bolt(bolt(&w)));
    let hash = w.hash();
    let out = w.ok(Command::DuplicateStudy {
        study: w.study,
        name: "Copy".into(),
    });
    let copy = StudyId(out.created[0]);
    let s = w.p().study(copy).unwrap();
    assert_eq!(s.parts(), w.st().parts());
    assert_eq!(s.assembly.joints.len(), 2);
    assert_ne!(s.assembly.joints[0].id, w.st().assembly.joints[0].id);
    assert_ne!(
        s.assembly.connectors[0].id,
        w.st().assembly.connectors[0].id
    );
    assert!(joints_current(w.p(), copy));
    assert_eq!(study_inputs_hash(w.p(), copy).unwrap(), hash);
    let id = s.assembly.connectors[0].id;
    w.ok(Command::Delete { id: id.0 });
    assert_eq!(w.st().assembly.connectors.len(), 1);
}

#[test]
fn linked_geometry_shares_the_parts_but_not_the_joints() {
    let mut w = world();
    w.find_all();
    let new = Command::NewStudy {
        name: "Other".into(),
        dimension: Dimension::Solid3d,
        part: Some(w.b),
        section: None,
    };
    let other = StudyId(w.ok(new).created[0]);
    w.fix(w.c, &[TOP]);
    let link = |cell| Command::LinkCell {
        from_study: w.study,
        to_study: other,
        cell,
    };
    let (fixtures, geometry) = (link(CellKind::Fixtures), link(CellKind::Geometry));
    let e = w.no(fixtures.clone());
    assert!(
        e.contains("on another part. Link the Geometry first."),
        "{e}"
    );
    w.ok(geometry);
    let s = w.p().study(other).unwrap();
    assert_eq!(s.parts(), [w.a, w.b, w.c]);
    assert!(s.assembly.joints.is_empty());
    assert!(!joints_current(w.p(), other));
    w.ok(fixtures);
    assert!(simplesim_core::cells::foreign_part_problems(w.p(), other).is_empty());
    let shared = simplesim_core::cells::shared_with(w.p(), w.study, CellKind::Geometry);
    assert_eq!(shared, [other]);
}

#[test]
fn geometry_of_one_part_replaces_an_assembly_and_undo_brings_it_back() {
    let mut w = world();
    w.find_all();
    let new = Command::NewStudy {
        name: "One".into(),
        dimension: Dimension::Solid3d,
        part: Some(w.b),
        section: None,
    };
    let one = StudyId(w.ok(new).created[0]);
    let before = w.p().clone();
    let link = |from_study, to_study| Command::LinkCell {
        from_study,
        to_study,
        cell: CellKind::Geometry,
    };
    // One part onto the assembly: no other part and no joint of them stays.
    w.ok(link(one, w.study));
    assert_eq!(w.st().parts(), [w.b]);
    assert!(!w.st().is_assembly());
    assert!(w.st().assembly.joints.is_empty());
    assert!(joints_current(w.p(), w.study));
    w.s.undo().unwrap();
    assert_eq!(w.p().studies, before.studies);
    // The assembly onto the one part: all parts, and its joints must be found.
    w.ok(link(w.study, one));
    let parts = w.p().study(one).unwrap().parts();
    assert_eq!(parts, [w.a, w.b, w.c]);
    assert!(simplesim_core::assembly::stale_studies(w.p()).contains(&one));
    w.s.undo().unwrap();
    assert_eq!(w.p().studies, before.studies);
    // Copying geometry is refused, so no other command gives a study's parts to another.
    let e = w.no(Command::CopyCell {
        from_study: w.study,
        to_study: one,
        cell: CellKind::Geometry,
    });
    assert!(e.contains("shared between studies, not copied"), "{e}");
}

#[test]
fn the_fingerprint_sees_every_input_of_an_assembly() {
    let mut w = world();
    w.find_all();
    let mut seen = vec![w.hash()];
    let mut new = |w: &World, what: &str| {
        let h = w.hash();
        assert!(!seen.contains(&h), "{what}");
        seen.push(h);
    };
    let fixture = w.fix(w.a, &[TOP]);
    new(&w, "a fixture");
    // The same face number on another part.
    w.ok(Command::UpdateFixture {
        id: fixture,
        name: "Base support".into(),
        target: on(w.b, &[TOP]),
        kind: FixtureKind::Fixed,
    });
    new(&w, "the part of a fixture");
    let j = w.joint(JOINT_AB).clone();
    let change = |kind| Command::UpdateJoint {
        id: j.id,
        name: "Renamed".into(),
        a: j.a.clone(),
        b: j.b.clone(),
        kind,
        gap_limit: None,
    };
    w.ok(change(JointKind::Sliding));
    new(&w, "the type of a joint");
    w.ok(change(JointKind::NotJoined));
    new(&w, "no joint");
    let id = w.connect("Bolt 1", ConnectorKind::Bolt(bolt(&w)));
    new(&w, "a connector");
    let before = w.hash();
    w.ok(Command::Rename {
        id: id.0,
        name: "Bolt 2".into(),
    });
    assert_eq!(w.hash(), before, "a name is no input");
    w.ok(Command::SetSuppressed {
        id: id.0,
        suppressed: true,
    });
    assert_ne!(w.hash(), before);
    w.parts(&[w.a, w.b]);
    new(&w, "the parts");
}

// ---------------------------------------------------------------- replacing the file

#[test]
fn a_changed_assembly_file_keeps_what_is_on_the_parts_it_finds() {
    let mut w = world();
    w.find_all();
    w.fix(w.a, &[BOTTOM]);
    w.connect("Bolt 1", ConnectorKind::Bolt(bolt(&w)));
    w.ok(Command::AddLoad {
        study: w.study,
        name: "Push".into(),
        target: on(w.c, &[TOP]),
        kind: LoadKind::Pressure { value: 1.0.into() },
    });
    w.move_up(w.b, 0.5);
    // In the new file the numbers of the base's faces are turned round, the lid is gone and
    // a foot is new.
    let mut base = block("Base v2", Some(1), 0.0);
    for f in &mut base.faces {
        f.id = FaceId(10 - f.id.0);
    }
    let parts = vec![
        BodyReplacement {
            part: w.a,
            now: Some(base),
        },
        BodyReplacement {
            part: w.b,
            now: Some(block("Middle", Some(0), 10.0)),
        },
        BodyReplacement {
            part: w.c,
            now: None,
        },
    ];
    let added = vec![block("Foot", Some(2), -10.0)];
    let report = bodies::plan(w.p(), &step("two"), &parts, &added, &[]).unwrap();
    assert_eq!(report.matched.len(), 2);
    assert!(report.matched.iter().all(|(_, r)| r.changed.is_empty()));
    assert_eq!(report.added, ["Foot"]);
    assert_eq!(report.missing[0].items[0], "Load 'Push'");
    assert!(
        report.missing[0]
            .items
            .contains(&"Connector 'Bolt 1'".into()),
        "{report:?}"
    );
    let before = w.p().clone();
    let out = w.ok(Command::ReplaceBodies {
        step: step("two"),
        parts,
        added,
        studies: vec![w.study],
        sections: Vec::new(),
    });
    let foot = PartId(out.created[0]);
    assert_eq!(w.st().parts(), [w.a, w.b, foot]);
    let a = w.p().part(w.a).unwrap();
    assert_eq!(a.name, "Base", "a part keeps its name");
    assert_eq!(a.body.as_ref().unwrap().index, 1);
    let cell = &w.p().fixture_cells[0];
    assert_eq!(cell.fixtures[0].target, on(w.a, &[10 - BOTTOM]));
    // The moved part stays moved.
    let b = w.p().part(w.b).unwrap();
    assert_eq!(b.placement, Some(Placement::moved(v(0.0, 0.0, 0.5))));
    assert_eq!(b.faces[0].centroid, v(5.0, 5.0, 20.5));
    assert_eq!(b.file_faces()[0].centroid, v(5.0, 5.0, 20.0));
    // Items on the lid are kept and need faces.
    assert!(w.p().part(w.c).is_some());
    let warnings: Vec<String> = w.p().warnings().into_iter().map(|x| x.message).collect();
    let has = |text: &str| warnings.iter().any(|x| x.contains(text));
    assert!(
        has("Load 'Push'") && has("Connector 'Bolt 1'"),
        "{warnings:?}"
    );
    assert!(!joints_current(w.p(), w.study));
    w.s.undo().unwrap();
    assert_eq!(w.p(), &before);
}
