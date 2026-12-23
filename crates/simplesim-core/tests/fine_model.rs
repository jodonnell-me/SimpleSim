//! File format version 11 (issue #353): fine models of a study. The geometry here is
//! written by hand.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use simplesim_core::command::CellKind;
use simplesim_core::design::{DesignParameter, DesignValues};
use simplesim_core::fine_model::{fine_model_inputs_hash, refusal};
use simplesim_core::run::study_inputs_hash;
use simplesim_core::*;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------- the frozen v10 file

fn sample(version: u32) -> PathBuf {
    let name = format!("tests/data/format_v{version}_sample.ssim");
    Path::new(env!("CARGO_MANIFEST_DIR")).join(name)
}

/// Fingerprints written down when the sample was made, by the version 10 code.
const HASHES: [(&str, &str); 3] = [
    (
        "Together",
        "9aa817c0b0c95725d6344dcb9bf17c28b4615c7e8de3b42f59c7a5a99815b1bf",
    ),
    (
        "Base only",
        "f548ca5f293b9ebfc82a20ea54a014962c7413fadfdd3e2f18d016a54eba458d",
    ),
    (
        "Flat",
        "981de165e346f1ff66331d19538d35da63c48802a43fbcb9e4c928c7e8b839e0",
    ),
];

#[test]
fn format_v10_sample_opens_and_keeps_every_value() {
    let bytes = std::fs::read(sample(10)).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut raw: serde_json::Value =
        serde_json::from_reader(zip.by_name("project.json").unwrap()).unwrap();
    assert_eq!(raw["format_version"], 10);
    let p = file::open(&sample(10)).unwrap();
    assert_eq!(p.format_version, FORMAT_VERSION);
    const { assert!(FORMAT_VERSION >= 11) };
    // Written out again, only the version number differs: a project without fine models is
    // saved as before.
    raw["format_version"] = FORMAT_VERSION.into();
    assert_eq!(serde_json::to_value(&p).unwrap(), raw);
    assert!(p.studies.iter().all(|s| s.fine_models.is_empty()));
    let back = file::from_bytes(&file::to_bytes(&p).unwrap()).unwrap();
    assert_eq!(back, p);
    for (name, hash) in HASHES {
        let id = p.studies.iter().find(|s| s.name == name).unwrap().id;
        assert_eq!(study_inputs_hash(&p, id).unwrap(), hash, "{name}");
    }
    assert!(!design_table::is_out_of_date(&p, &p.design_studies[0]));
}

#[test]
fn a_file_of_every_older_version_still_opens() {
    for version in 1..=10 {
        let p = file::open(&sample(version)).unwrap();
        assert_eq!(p.format_version, FORMAT_VERSION, "version {version}");
        assert!(p.studies.iter().all(|s| s.fine_models.is_empty()));
    }
}

#[test]
fn fine_models_can_be_added_to_a_study_of_an_old_file() {
    let mut s = Session::new(file::open(&sample(10)).unwrap());
    let id = |s: &Session, name: &str| {
        let mut all = s.project().studies.iter();
        all.find(|x| x.name == name).unwrap().id
    };
    let (single, several, flat) = (id(&s, "Base only"), id(&s, "Together"), id(&s, "Flat"));
    s.apply(add_to(single, "A")).unwrap();
    let e = s.apply(add_to(several, "A")).unwrap_err().to_string();
    assert!(e.contains("has several parts"), "{e}");
    let e = s.apply(add_to(flat, "A")).unwrap_err().to_string();
    assert!(e.contains("is 2D"), "{e}");
    let back = file::from_bytes(&file::to_bytes(s.project()).unwrap()).unwrap();
    assert_eq!(&back, s.project());
}

// ---------------------------------------------------------------- a small project

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn area() -> FineBox {
    FineBox {
        centre: v(1.0, 2.0, 3.0),
        size: v(4.0, 5.0, 6.0),
    }
}

fn add_to(study: StudyId, name: &str) -> Command {
    Command::AddFineModel {
        study,
        name: name.into(),
        area: area(),
        mesh: FineMesh::default(),
        cut_limit: fine_model::DEFAULT_CUT_LIMIT,
    }
}

fn faces(z: f64) -> Vec<Face> {
    [(1, z, 1.0), (2, 0.0, -1.0)]
        .map(|(id, at, up)| Face {
            id: FaceId(id),
            kind: FaceKind::Plane,
            area: 100.0,
            centroid: v(5.0, 5.0, at),
            normal: Some(v(0.0, 0.0, up)),
            axis: None,
            radius: None,
            fingerprint: format!("plane {at} {up}"),
        })
        .to_vec()
}

fn step(text: &str) -> StepFile {
    StepFile::new("block.step", text.as_bytes().to_vec())
}

fn on(part: PartId, face: u32) -> Target {
    Target::Faces {
        part,
        faces: vec![FaceId(face)],
    }
}

struct World {
    s: Session,
    part: PartId,
    other: PartId,
    study: StudyId,
    load: LoadId,
    steel: MaterialId,
}

/// Two blocks, and a 3D study of the first with a fixture and a pressure.
fn world() -> World {
    let mut s = Session::new(Project::new("Fine"));
    let mut make = |c: Command| s.apply(c).unwrap().created[0];
    let steel = MaterialId(make(Command::AddMaterial {
        material: materials::starter_materials()[0].clone(),
    }));
    let mut part = |name: &str| {
        PartId(make(Command::AddPart {
            name: name.into(),
            step: step(name),
            faces: faces(10.0),
            edges: Vec::new(),
        }))
    };
    let (a, b) = (part("Block"), part("Lid"));
    let study = StudyId(make(Command::NewStudy {
        name: "Static".into(),
        dimension: Dimension::Solid3d,
        part: Some(a),
        section: None,
    }));
    make(Command::AddFixture {
        study,
        name: "Base".into(),
        target: on(a, 2),
        kind: FixtureKind::Fixed,
    });
    let load = LoadId(make(Command::AddLoad {
        study,
        name: "Press".into(),
        target: on(a, 1),
        kind: LoadKind::Pressure {
            value: Magnitude::Value(1.0),
        },
    }));
    let material = Some(steel);
    s.apply(Command::SetStudyMaterial { study, material })
        .unwrap();
    let mut w = World {
        s,
        part: a,
        other: b,
        study,
        load,
        steel,
    };
    w.done();
    w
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
        assert_eq!(self.s.undo().unwrap(), out.description);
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

    fn fine(&mut self, name: &str) -> FineModelId {
        FineModelId(self.ok(add_to(self.study, name)).created[0])
    }

    fn model(&self, id: FineModelId) -> &FineModel {
        self.p().fine_model(id).unwrap().1
    }

    /// (the full study's fingerprint, the fine model's)
    fn hashes(&self, id: FineModelId) -> (String, String) {
        (
            study_inputs_hash(self.p(), self.study).unwrap(),
            fine_model_inputs_hash(self.p(), id).unwrap(),
        )
    }

    /// Every study counts as run.
    fn done(&mut self) {
        let mut p = self.p().clone();
        for s in &mut p.studies {
            s.status = StudyStatus::UpToDate;
        }
        self.s = Session::new(p);
    }

    fn update(&self, id: FineModelId, change: impl FnOnce(&mut FineModel)) -> Command {
        let mut f = self.model(id).clone();
        change(&mut f);
        Command::UpdateFineModel {
            id,
            name: f.name,
            area: f.area,
            mesh: f.mesh,
            cut_limit: f.cut_limit,
        }
    }
}

// ---------------------------------------------------------------- the commands

#[test]
fn fine_models_are_added_changed_renamed_and_deleted() {
    let mut w = world();
    let out = w.ok(add_to(w.study, " Fillet "));
    assert_eq!(out.created.len(), 1);
    let a = FineModelId(out.created[0]);
    let f = w.model(a).clone();
    assert_eq!((f.name.as_str(), f.area), ("Fillet", area()));
    assert_eq!(f.mesh.element, ElementOrder::Quadratic);
    assert_eq!((f.mesh.size, f.cut_limit), (MeshSize::Auto, 0.05));
    assert_eq!(w.p().fine_model(a).unwrap().0.id, w.study);
    assert_eq!(w.p().name_of(a.0), Some("Fillet"));
    // Without a name they are numbered.
    let b = w.fine("");
    let c = w.fine("  ");
    assert_eq!(w.model(b).name, "Fine model 1");
    assert_eq!(w.model(c).name, "Fine model 2");

    let bigger = FineBox {
        size: v(8.0, 8.0, 8.0),
        ..area()
    };
    let change = w.update(b, |f| {
        f.name = "Corner".into();
        f.area = bigger;
        f.mesh.size = MeshSize::Value { size: 0.2 };
        f.mesh.element = ElementOrder::Linear;
        f.cut_limit = 0.1;
    });
    assert_eq!(w.ok(change).description, "Change fine model 'Corner'");
    assert_eq!((w.model(b).id, w.model(b).area), (b, bigger));
    assert_eq!(w.model(b).cut_limit, 0.1);
    assert_eq!(w.model(a), &f, "the others stay");

    let name = "Notch".to_string();
    w.ok(Command::Rename { id: a.0, name });
    assert_eq!(w.model(a).name, "Notch");
    let out = w.ok(Command::Delete { id: a.0 });
    assert_eq!(out.description, "Delete fine model 'Notch'");
    assert!(w.p().fine_model(a).is_none());
    let left: Vec<_> = w.st().fine_models.iter().map(|f| f.id).collect();
    assert_eq!(left, [b, c]);
    // The full study's results are untouched by all of it.
    assert_eq!(w.st().status, StudyStatus::UpToDate);
}

#[test]
fn a_command_may_leave_out_the_mesh_and_the_limit() {
    let text = r#"{"command": "add_fine_model", "study": 5, "name": "A", "area":
        {"centre": {"x": 1.0, "y": 2.0, "z": 3.0}, "size": {"x": 4.0, "y": 5.0, "z": 6.0}}}"#;
    let c: Command = serde_json::from_str(text).unwrap();
    assert_eq!(c, add_to(StudyId(5), "A"));
    let w = world();
    let all = serde_json::to_string(&add_to(w.study, "B")).unwrap();
    let back: Command = serde_json::from_str(&all).unwrap();
    assert_eq!(back, add_to(w.study, "B"));
}

#[test]
fn values_that_make_no_sense_are_refused() {
    let mut w = world();
    let id = w.fine("A");
    type Change = fn(&mut FineModel);
    let bad: [(&str, Change); 12] = [
        ("centre of its box", |f| f.area.centre.y = f64::NAN),
        ("lengths of its box", |f| f.area.size.x = 0.0),
        ("lengths of its box", |f| f.area.size.z = -1.0),
        ("lengths of its box", |f| f.area.size.z = f64::INFINITY),
        ("too far away or too small", |f| f.area.centre.x = 1e30),
        ("element size must be above zero", |f| {
            f.mesh.size = MeshSize::Value { size: 0.0 };
        }),
        ("element size must be above zero", |f| {
            f.mesh.size = MeshSize::Value { size: f64::NAN };
        }),
        ("above 0 % and at most 50 %", |f| f.cut_limit = 0.0),
        ("above 0 % and at most 50 %", |f| f.cut_limit = -0.1),
        ("above 0 % and at most 50 %", |f| f.cut_limit = 0.51),
        ("above 0 % and at most 50 %", |f| f.cut_limit = f64::NAN),
        ("Give the fine model a name", |f| f.name = " ".into()),
    ];
    for (why, change) in bad {
        let c = w.update(id, change);
        // Adding one with the same values is refused too (an empty name is numbered).
        if let Command::UpdateFineModel {
            name,
            area,
            mesh,
            cut_limit,
            ..
        } = &c
            && !name.trim().is_empty()
        {
            let e = w.no(Command::AddFineModel {
                study: w.study,
                name: name.clone(),
                area: *area,
                mesh: *mesh,
                cut_limit: *cut_limit,
            });
            assert!(e.contains(why), "{e}");
        }
        let e = w.no(c);
        assert!(e.contains(why), "{e}");
    }
    let c = w.update(id, |f| f.cut_limit = 0.5);
    w.ok(c);
    let name = String::new();
    let e = w.no(Command::Rename { id: id.0, name });
    assert_eq!(e, "Give the fine model a name.");
    let e = w.no(add_to(StudyId(999), "A"));
    assert_eq!(e, "There is no study with id 999.");
    let mut missing = w.update(id, |_| {});
    if let Command::UpdateFineModel { id, .. } = &mut missing {
        *id = FineModelId(999);
    }
    assert_eq!(w.no(missing), "There is no fine model with id 999.");
}

// ---------------------------------------------------------------- study types

fn spring(part: PartId) -> ConnectorKind {
    ConnectorKind::Spring(Spring {
        a: on(part, 1),
        b: None,
        stiffness: 100.0,
        sideways_stiffness: 0.0,
        turning_stiffness: 0.0,
        start_force: 0.0,
        direction: Some(v(0.0, 0.0, 1.0)),
    })
}

/// What makes the study of `w` one that cannot have fine models, with the reason.
fn changes_of_type(w: &World) -> Vec<(&'static str, Command)> {
    let study = w.study;
    vec![
        (
            "Study 'Static' is 2D.",
            Command::SetStudyDimension {
                study,
                dimension: Dimension::PlaneStrain,
                section: Some(w.p().sections[0].id),
            },
        ),
        (
            "Study 'Static' has several parts.",
            Command::SetStudyParts {
                study,
                parts: vec![w.part, w.other],
            },
        ),
        (
            "Study 'Static' has several parts.",
            Command::AddBodies {
                step: step("third"),
                bodies: vec![NewBody {
                    name: "Third".into(),
                    body: None,
                    faces: faces(10.0),
                    edges: Vec::new(),
                }],
                studies: vec![study],
            },
        ),
        (
            "Study 'Static' has connectors.",
            Command::AddConnector {
                study,
                name: "Spring".into(),
                kind: spring(w.part),
            },
        ),
    ]
}

/// [`world`] with a 2D shape of the part and no items on faces, so it can become 2D.
fn plain_world() -> World {
    let mut w = world();
    let items: Vec<u64> = (w.p().fixture_cells[0].fixtures.iter().map(|f| f.id.0))
        .chain(w.p().load_cells[0].loads.iter().map(|l| l.id.0))
        .collect();
    for id in items {
        w.ok(Command::Delete { id });
    }
    w.ok(Command::AddSection {
        name: "Cut".into(),
        part: w.part,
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
    });
    w
}

#[test]
fn only_a_3d_study_with_one_part_can_have_fine_models() {
    let w = plain_world();
    for (why, change) in changes_of_type(&w) {
        // Without fine models the change works, and then none can be added.
        let mut a = World {
            s: Session::new(w.p().clone()),
            ..w
        };
        assert_eq!(refusal(a.p(), a.st()), None);
        a.ok(change.clone());
        let e = a.no(add_to(a.study, "A"));
        assert!(e.starts_with(why) && e.contains("one part"), "{e}");
        assert_eq!(refusal(a.p(), a.st()), Some(e));
        // With them the change is refused, and works after deleting them.
        let mut b = World {
            s: Session::new(w.p().clone()),
            ..w
        };
        let ids = [b.fine("A"), b.fine("B")];
        let e = b.no(change.clone());
        assert!(e.contains(why), "{e}");
        assert!(e.contains("Delete the fine models 'A' and 'B' first."));
        for id in ids {
            b.ok(Command::Delete { id: id.0 });
        }
        b.ok(change);
    }
}

#[test]
fn linking_the_geometry_of_an_assembly_is_refused() {
    let mut w = world();
    let new = |name: &str, part| Command::NewStudy {
        name: name.into(),
        dimension: Dimension::Solid3d,
        part: Some(part),
        section: None,
    };
    let both = StudyId(w.ok(new("Both", w.part)).created[0]);
    w.ok(Command::SetStudyParts {
        study: both,
        parts: vec![w.part, w.other],
    });
    let id = w.fine("A");
    let link = Command::LinkCell {
        from_study: both,
        to_study: w.study,
        cell: CellKind::Geometry,
    };
    let e = w.no(link.clone());
    assert!(e.contains("'Static' has fine models"), "{e}");
    // The other cells can be shared as before; the fine models are not.
    w.ok(Command::LinkCell {
        from_study: w.study,
        to_study: both,
        cell: CellKind::Loads,
    });
    assert!(w.p().study(both).unwrap().fine_models.is_empty());
    w.ok(Command::Delete { id: id.0 });
    w.ok(link);
}

#[test]
fn a_study_without_a_part_gets_no_fine_model() {
    let mut w = world();
    let id = w.fine("A");
    // One that is there stays when the part is taken away, like loads and fixtures.
    w.ok(Command::SetStudyPart {
        study: w.study,
        part: None,
    });
    assert_eq!(w.model(id).area, area());
    let e = w.no(add_to(w.study, "B"));
    assert!(e.contains("has no part yet"), "{e}");
}

// ---------------------------------------------------------------- out of date

#[test]
fn a_fine_model_does_not_change_the_full_study() {
    let mut w = world();
    w.ok(Command::AddDesignStudy {
        name: "Sweep".into(),
        study: w.study,
        parameter: DesignParameter::MeshSize,
        values: DesignValues::List {
            values: vec![1.0, 2.0],
        },
    });
    let mut row = w.p().design_studies[0].table[0].clone();
    row.state = RowState::Done;
    row.inputs_hash = study_inputs_hash(w.p(), w.study);
    let id = w.p().design_studies[0].id;
    w.ok(Command::RecordDesignRow { id, index: 0, row });
    let without = study_inputs_hash(w.p(), w.study).unwrap();

    let a = w.fine("A");
    assert_eq!(w.hashes(a).0, without);
    let c = w.update(a, |f| f.area.size.x = 9.0);
    w.ok(c);
    assert_eq!(w.hashes(a).0, without);
    assert_eq!(w.st().status, StudyStatus::UpToDate);
    // Nor its design study: that one varies the full study only.
    let ds = &w.p().design_studies[0];
    assert!(!design_table::is_out_of_date(w.p(), ds));
    let mut scratch = w.p().clone();
    design::apply(&mut scratch, ds, &ds.table[1].value).unwrap();
    assert_eq!(
        scratch.study(w.study).unwrap().fine_models,
        w.st().fine_models
    );
    assert_ne!(fine_model_inputs_hash(&scratch, a).unwrap(), w.hashes(a).1);
    w.ok(Command::Delete { id: a.0 });
    assert_eq!(study_inputs_hash(w.p(), w.study).unwrap(), without);
    assert_eq!(w.st().status, StudyStatus::UpToDate);
}

#[test]
fn its_box_and_mesh_make_only_that_fine_model_out_of_date() {
    let mut w = world();
    let (a, b) = (w.fine("A"), w.fine("B"));
    let before = (w.hashes(a), w.hashes(b));
    // Equal boxes and meshes are the same calculation.
    assert_eq!(before.0, before.1);
    let changes: [fn(&mut FineModel); 4] = [
        |f| f.area.centre.x += 0.5,
        |f| f.area.size.z += 0.5,
        |f| f.mesh.size = MeshSize::Value { size: 0.3 },
        |f| f.mesh.element = ElementOrder::Linear,
    ];
    for change in changes {
        let c = w.update(a, change);
        w.ok(c);
        assert_eq!(w.hashes(a).0, before.0.0);
        assert_ne!(w.hashes(a).1, before.0.1);
        assert_eq!(w.hashes(b), before.1);
        assert_eq!(w.st().status, StudyStatus::UpToDate);
        w.s.undo().unwrap();
        assert_eq!(w.hashes(a), before.0);
    }
    assert_eq!(fine_model_inputs_hash(w.p(), FineModelId(999)), None);
}

#[test]
fn the_name_and_the_limit_leave_the_results_up_to_date() {
    let mut w = world();
    let a = w.fine("A");
    let before = w.hashes(a);
    let name = "Other".to_string();
    w.ok(Command::Rename { id: a.0, name });
    assert_eq!(w.hashes(a), before);
    // The measured value is judged again.
    assert!(w.model(a).cut_check_passes(0.05));
    assert!(!w.model(a).cut_check_passes(0.08));
    let c = w.update(a, |f| {
        f.name = "Third".into();
        f.cut_limit = 0.1;
    });
    w.ok(c);
    assert_eq!(w.hashes(a), before);
    assert!(w.model(a).cut_check_passes(0.08));
    assert!(!w.model(a).cut_check_passes(f64::NAN));
    assert_eq!(w.st().status, StudyStatus::UpToDate);
}

#[test]
fn every_change_to_the_full_study_makes_its_fine_models_out_of_date() {
    let mut w = world();
    let (a, b) = (w.fine("A"), w.fine("B"));
    w.done();
    let before = (w.hashes(a), w.hashes(b));
    let study = w.study;
    let mut steel = w.p().material(w.steel).unwrap().clone();
    steel.youngs_modulus *= 0.5;
    let mesh = MeshSettings {
        size: MeshSize::Value { size: 1.0 },
        ..MeshSettings::default()
    };
    let settings = SolverSettings {
        free_parts: FreeParts::SoftSprings,
    };
    let changes = [
        Command::UpdateLoad {
            id: w.load,
            name: "Press".into(),
            target: on(w.part, 1),
            kind: LoadKind::Pressure {
                value: Magnitude::Value(2.0),
            },
        },
        Command::SetSuppressed {
            id: w.load.0,
            suppressed: true,
        },
        Command::Delete {
            id: w.p().fixture_cells[0].fixtures[0].id.0,
        },
        Command::UpdateMaterial {
            id: w.steel,
            material: steel,
        },
        Command::SetMeshSettings {
            study,
            settings: mesh,
        },
        Command::SetSolverSettings { study, settings },
        Command::SetPartPlacement {
            part: w.part,
            placement: Some(Placement::moved(v(1.0, 0.0, 0.0))),
        },
        replace(&w),
    ];
    for c in changes {
        let what = c.describe_in(w.p());
        w.ok(c);
        for (id, old) in [(a, &before.0), (b, &before.1)] {
            let now = w.hashes(id);
            assert_ne!(now.0, old.0, "{what}");
            assert_ne!(now.1, old.1, "{what}");
            assert_eq!(w.model(id).area, area(), "{what}");
        }
        assert_eq!(w.st().status, StudyStatus::NeedsReRun, "{what}");
        w.s.undo().unwrap();
        assert_eq!((w.hashes(a), w.hashes(b)), before);
    }
}

// ---------------------------------------------------------------- copy, delete, new CAD file

fn replace(w: &World) -> Command {
    Command::ReplacePartGeometry {
        part: w.part,
        step: step("second version"),
        faces: faces(11.0),
        edges: Vec::new(),
        sections: Vec::new(),
    }
}

#[test]
fn a_duplicate_has_its_own_fine_models() {
    let mut w = world();
    let a = w.fine("A");
    let out = w.ok(Command::DuplicateStudy {
        study: w.study,
        name: "Copy".into(),
    });
    let copy = StudyId(out.created[0]);
    let of_copy = w.p().study(copy).unwrap().fine_models.clone();
    assert_eq!(of_copy.len(), 1);
    let twin = of_copy[0].id;
    assert_ne!(twin, a);
    assert!(out.created.contains(&twin.0));
    let same = FineModel {
        id: a,
        ..of_copy[0].clone()
    };
    assert_eq!(&same, w.model(a));
    // Independent from then on.
    let c = w.update(twin, |f| f.area.size.x = 1.0);
    w.ok(c);
    assert_eq!(w.model(a).area, area());
    // Deleting a study deletes its fine models and no others.
    w.ok(Command::Delete { id: w.study.0 });
    assert!(w.p().fine_model(a).is_none());
    assert!(w.p().fine_model(twin).is_some());
}

#[test]
fn a_new_cad_file_keeps_the_box_and_the_report_says_so() {
    let mut w = world();
    let a = w.fine("Fillet");
    let part = w.p().part(w.part).unwrap().clone();
    let plan = |p: &Project, step: &StepFile, faces: &[Face]| {
        reimport::plan(p, w.part, step, faces, &[], &[]).unwrap()
    };
    let same = plan(w.p(), &part.step, &part.faces);
    assert!(same.fine_models_kept.is_empty());
    let new = plan(w.p(), &step("second version"), &faces(11.0));
    assert_eq!(new.fine_models_kept, ["Fillet"]);
    let lines = new.lines();
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("Fine model 'Fillet' keeps its box at the same place.")),
        "{lines:?}"
    );
    let c = replace(&w);
    w.ok(c);
    assert_eq!(w.model(a).area, area());
}
