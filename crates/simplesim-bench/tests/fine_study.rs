//! Fine models from the project to the results (issue #355), through the one entry point
//! `simplesim_solver::run_fine_study`, on real CAD pieces. Needs Gmsh; without it the tests are
//! skipped unless `SIMPLESIM_REQUIRE_GMSH=1`.
//!
//! What is checked against known answers: the hoop stress of a thick tube (Lamé, as in
//! `fine_model.rs`), force balance through the cut, and the full run itself where the fine
//! model may not differ from it.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use simplesim_core::adaptive::{SharpKind, SizeField, StudyMesher};
use simplesim_core::fine_model::{at_high_quality, results_are_current};
use simplesim_core::fine_piece::{AreaMesh, AreaToMesh};
use simplesim_core::fine_results::ItemInArea;
use simplesim_core::placement::Placement;
use simplesim_core::run::{
    FeMesh, Point, RunControl, RunResults, RunStep, Stage, study_inputs_hash,
};
use simplesim_core::stress::FosCriterion;
use simplesim_core::*;
use simplesim_mesh::{
    GmshMesher, LIMITED_NOTE, Solid, build_step, build_step_bodies, import_cad, read_bodies, split,
};
use simplesim_solver::{
    FineModelResults, FineRequest, FineStudyRun, FullRunKind, RunError, adaptive, run_fine_study,
};

/// One at a time: Gmsh is, and the solves use all processors.
fn alone() -> Option<std::sync::MutexGuard<'static, ()>> {
    static LOCK: Mutex<()> = Mutex::new(());
    if !simplesim_mesh::is_available() {
        assert!(
            !std::env::var("SIMPLESIM_REQUIRE_GMSH").is_ok_and(|v| v == "1"),
            "Gmsh is required (SIMPLESIM_REQUIRE_GMSH=1) but could not be loaded"
        );
        eprintln!("SKIPPED: the Gmsh library is not available");
        return None;
    }
    Some(LOCK.lock().unwrap_or_else(|e| e.into_inner()))
}

/// The mesher of the program; counts its meshes and does `then` before each one.
struct Watched<F> {
    parts: AtomicUsize,
    areas: AtomicUsize,
    /// Nodes of the full run's mesh that the last area was given.
    full_nodes: AtomicUsize,
    /// A note put on every area's mesh, twice.
    note: Option<&'static str>,
    then: F,
}

fn watched<F: Fn(&str, &RunControl) + Sync>(then: F) -> Watched<F> {
    Watched {
        parts: AtomicUsize::new(0),
        areas: AtomicUsize::new(0),
        full_nodes: AtomicUsize::new(0),
        note: None,
        then,
    }
}

impl<F: Fn(&str, &RunControl)> Watched<F> {
    /// (full runs' meshes, meshes of areas).
    fn count(&self) -> (usize, usize) {
        let of = |a: &AtomicUsize| a.load(Ordering::SeqCst);
        (of(&self.parts), of(&self.areas))
    }
}

impl<F: Fn(&str, &RunControl)> StudyMesher for Watched<F> {
    fn mesh_part(
        &self,
        part: &Part,
        settings: &MeshSettings,
        sizes: Option<&SizeField>,
        control: &RunControl,
    ) -> Result<FeMesh, String> {
        self.parts.fetch_add(1, Ordering::SeqCst);
        (self.then)("part", control);
        GmshMesher.mesh_part(part, settings, sizes, control)
    }

    fn mesh_section(
        &self,
        _: &Part,
        _: &Section,
        _: &MeshSettings,
        _: Option<&SizeField>,
        _: &RunControl,
    ) -> Result<FeMesh, String> {
        Err("not used".into())
    }

    fn mesh_area(
        &self,
        part: &Part,
        area: &AreaToMesh,
        control: &RunControl,
    ) -> Result<AreaMesh, String> {
        self.areas.fetch_add(1, Ordering::SeqCst);
        let nodes = area.full_mesh.map_or(0, |m| m.nodes.len());
        self.full_nodes.store(nodes, Ordering::SeqCst);
        (self.then)("area", control);
        let mut out = GmshMesher.mesh_area(part, area, control)?;
        let twice = self.note.iter().chain(&self.note);
        out.mesh.notes.extend(twice.map(|n| n.to_string()));
        Ok(out)
    }
}

/// A project with one 3D study.
struct World {
    s: Session,
    part: PartId,
    study: StudyId,
}

fn steel(yield_strength: Option<f64>) -> Material {
    Material {
        orthotropic: None,
        id: MaterialId(0),
        name: "Steel".into(),
        youngs_modulus: 200_000.0,
        poisson_ratio: 0.3,
        density: 7.85e-9,
        yield_strength,
        ultimate_strength: None,
        compressive_strength: None,
        notes: String::new(),
        source: MaterialSource::User,
    }
}

impl World {
    fn new(solid: &Solid, mesh: MeshSettings) -> Self {
        let bytes = build_step(solid).unwrap();
        let cad = import_cad("part.step", &bytes).unwrap();
        let mut s = Session::new(Project::new("Fine"));
        let part = PartId(
            s.apply(Command::AddPart {
                name: "Part".into(),
                step: StepFile::new("part.step", bytes),
                faces: cad.faces,
                edges: cad.edges,
            })
            .unwrap()
            .created[0],
        );
        Self::with_study(s, part, mesh)
    }

    fn with_study(mut s: Session, part: PartId, mesh: MeshSettings) -> Self {
        let study = StudyId(
            s.apply(Command::NewStudy {
                name: "Full".into(),
                dimension: Dimension::Solid3d,
                part: Some(part),
                section: None,
            })
            .unwrap()
            .created[0],
        );
        let mut w = Self { s, part, study };
        w.material(steel(Some(250.0)));
        w.mesh(mesh);
        w
    }

    /// The study and fine-model-ready project of an example file of the program.
    fn example(name: &str) -> Self {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples");
        let project = file::open(&std::path::Path::new(dir).join(name)).unwrap();
        let (part, study) = (project.parts[0].id, project.studies[0].id);
        Self {
            s: Session::new(project),
            part,
            study,
        }
    }

    fn made(&mut self, c: Command) -> u64 {
        let out = self.s.apply(c).unwrap();
        out.created.first().copied().unwrap_or(0)
    }

    fn p(&self) -> &Project {
        self.s.project()
    }

    fn part(&self) -> &Part {
        self.p().part(self.part).unwrap()
    }

    fn material(&mut self, material: Material) {
        let id = MaterialId(self.made(Command::AddMaterial { material }));
        let study = self.study;
        self.made(Command::SetStudyMaterial {
            study,
            material: Some(id),
        });
    }

    fn mesh(&mut self, settings: MeshSettings) {
        let study = self.study;
        self.made(Command::SetMeshSettings { study, settings });
    }

    /// The faces of `kind` whose centre `pick` accepts.
    fn faces(&self, kind: FaceKind, pick: impl Fn(Point) -> bool) -> Vec<FaceId> {
        let all = self.part().faces.iter().filter(|f| f.kind == kind);
        let ids: Vec<FaceId> = (all.filter(|f| pick(f.centroid.to_array())))
            .map(|f| f.id)
            .collect();
        assert!(!ids.is_empty());
        ids
    }

    fn flat(&self, axis: usize, at: f64) -> Vec<FaceId> {
        self.faces(FaceKind::Plane, |c| (c[axis] - at).abs() < 1e-6)
    }

    fn fix(&mut self, name: &str, faces: Vec<FaceId>, kind: FixtureKind) {
        let (study, part) = (self.study, self.part);
        self.made(Command::AddFixture {
            study,
            name: name.into(),
            target: Target::Faces { part, faces },
            kind,
        });
    }

    fn load(&mut self, name: &str, faces: Vec<FaceId>, kind: LoadKind) -> LoadId {
        let (study, part) = (self.study, self.part);
        LoadId(self.made(Command::AddLoad {
            study,
            name: name.into(),
            target: Target::Faces { part, faces },
            kind,
        }))
    }

    fn fine(&mut self, low: Point, high: Point, size: Option<f64>) -> FineModelId {
        let study = self.study;
        FineModelId(self.made(Command::AddFineModel {
            study,
            name: String::new(),
            area: FineBox::from_bounds(low, high),
            mesh: FineMesh {
                element: ElementOrder::Quadratic,
                size: size.map_or(MeshSize::Auto, |size| MeshSize::Value { size }),
            },
            cut_limit: 0.05,
        }))
    }

    fn full(&self) -> RunResults {
        adaptive::run(self.p(), self.study, &GmshMesher, &RunControl::new()).unwrap()
    }

    fn go(&self, model: FineModelId, full: &[&RunResults]) -> FineStudyRun {
        self.go_with(model, full, &GmshMesher, &RunControl::new())
    }

    fn go_with(
        &self,
        model: FineModelId,
        full: &[&RunResults],
        mesher: &dyn StudyMesher,
        control: &RunControl,
    ) -> FineStudyRun {
        run_fine_study(self.p(), &FineRequest { model, full }, mesher, control)
    }
}

fn sized(element: ElementOrder, size: f64) -> MeshSettings {
    MeshSettings {
        element,
        size: MeshSize::Value { size },
        ..Default::default()
    }
}

const HIGH: ElementOrder = ElementOrder::Quadratic;
const DRAFT: ElementOrder = ElementOrder::Linear;

fn force(f: Point) -> LoadKind {
    LoadKind::Force {
        direction: ForceDirection::Vector {
            force: Vec3::new(f[0], f[1], f[2]),
            system: None,
        },
        distribution: ForceDistribution::Total,
    }
}

/// A cantilever 100 × 20 × 20 mm, fixed at x = 0, 500 N down at x = 100.
fn cantilever(element: ElementOrder, size: f64) -> World {
    let mut w = World::new(
        &Solid::cuboid([0.0; 3], [100.0, 20.0, 20.0]),
        sized(element, size),
    );
    w.fix("Wall", w.flat(0, 0.0), FixtureKind::Fixed);
    w.load("Tip", w.flat(0, 100.0), force([0.0, 0.0, -500.0]));
    w
}

/// The L-shaped part of `adaptive.rs`: legs 60 mm, 20 wide, 10 thick, rollers, pulled along X
/// with 100 MPa. Its inside corner at (20, 20) is sharp.
fn notch(size: f64) -> World {
    let outline = vec![
        [0.0, 0.0],
        [60.0, 0.0],
        [60.0, 20.0],
        [20.0, 20.0],
        [20.0, 60.0],
        [0.0, 60.0],
    ];
    let mut w = World::new(&Solid::prism(outline, 0.0, 10.0), sized(HIGH, size));
    w.fix("X", w.flat(0, 0.0), FixtureKind::Roller);
    w.fix("Y", w.flat(1, 60.0), FixtureKind::Roller);
    w.fix("Z", w.flat(2, 0.0), FixtureKind::Roller);
    let pull = LoadKind::Pressure {
        value: (-100.0).into(),
    };
    w.load("Pull", w.flat(0, 60.0), pull);
    w
}

/// What must hold for every fine model that was solved.
fn sound(w: &World, r: &FineModelResults) {
    let (res, out) = (&r.results, &r.outcome);
    assert!(res.checks.all_ok(), "{:?}", res.checks);
    assert!(results_are_current(w.p(), r.model, res));
    assert_eq!(res.study, w.study);
    let n = res.mesh.nodes.len();
    assert_eq!(
        [
            res.displacement.len(),
            res.stress.len(),
            res.von_mises.len(),
            res.strain.len()
        ],
        [n; 4]
    );
    assert!(res.mesh_seconds > 0.0 && res.solve_seconds > 0.0);
    assert!(res.error_estimate.is_some());
    // The cut is no fixture of the user, and the loads balance only with it. The sizes of the
    // nodal forces are not known here; the limit is a share of the largest total.
    let total = |k: usize| res.applied_total[k] + res.reaction_total[k] + out.cut_force[k];
    let most = (res.applied_total.iter())
        .chain(&res.reaction_total)
        .chain(&out.cut_force)
        .fold(1.0, |m: f64, v| m.max(v.abs()));
    assert!((0..3).all(|k| total(k).abs() < 1e-6 * most), "{out:?}");
    let reactions = |k: usize| res.reactions.iter().map(|r| r.force[k]).sum::<f64>();
    assert!((0..3).all(|k| (reactions(k) - res.reaction_total[k]).abs() < 1e-6 * most));
    // Notes: each once, the mesher's among them.
    for (i, a) in out.notes.iter().enumerate() {
        assert!(!out.notes[..i].contains(a), "twice: {a}");
    }
    assert!(res.mesh.notes.iter().all(|n| out.notes.contains(n)));
    let c = &out.cut_check;
    assert!(c.reference_stress <= c.highest_stress && c.reference_stress > 0.0);
    // The lowest factors of safety are those of the plots of these results.
    for criterion in FosCriterion::ALL {
        let row = &out.numbers.safety_by(criterion).unwrap().values;
        match res.factor_of_safety_by(criterion) {
            Ok(all) => {
                let lowest = all.into_iter().fold(f64::INFINITY, f64::min);
                let fine = row.as_ref().unwrap().fine.unwrap();
                assert_eq!(fine.value, lowest, "{criterion:?}");
            }
            Err(why) => assert_eq!(row.as_ref().unwrap_err(), &why),
        }
    }
}

fn has(notes: &[String], what: &str) -> bool {
    notes.iter().any(|n| n.contains(what))
}

/// The full study runs when it has no results or old ones, and only then; nothing from before
/// a change passes for current.
#[test]
fn the_full_study_runs_first_when_it_must() {
    let Some(_g) = alone() else { return };
    let mut w = cantilever(HIGH, 10.0);
    let id = w.fine([30.0, -1.0, -1.0], [70.0, 21.0, 21.0], Some(5.0));
    let run = |w: &World, full: &[&RunResults]| {
        let mesher = watched(|_, _| {});
        let control = RunControl::new();
        let out = w.go_with(id, full, &mesher, &control);
        let p = control.progress();
        assert_eq!((p.stage, p.fraction), (Stage::Done, 1.0));
        let step = if out.new_full.is_some() {
            RunStep::FineModelSecond
        } else {
            RunStep::FineModelOnly
        };
        assert_eq!(p.step, Some(step));
        (out, mesher.count())
    };

    // No results yet.
    let (out, count) = run(&w, &[]);
    assert_eq!(count, (1, 1));
    assert!(out.message.unwrap().contains("had no results yet"));
    let (full, first) = (out.new_full.unwrap(), out.result.unwrap());
    sound(&w, &first);
    assert_eq!(full.kind, FullRunKind::Own);
    assert_eq!(
        Some(&full.results.inputs_hash),
        study_inputs_hash(w.p(), w.study).as_ref()
    );
    assert_eq!(first.full_inputs_hash, full.results.inputs_hash);
    // Neither passes for the other.
    assert_ne!(first.results.inputs_hash, full.results.inputs_hash);
    assert!(!results_are_current(w.p(), id, &full.results));
    let full = full.results;

    // Current results: only the fine model, with the same answer.
    let (out, count) = run(&w, &[&full]);
    assert_eq!((count, out.message), ((0, 1), None));
    let again = out.result.unwrap();
    assert_eq!(again.results.displacement, first.results.displacement);
    assert_eq!(again.outcome, first.outcome);

    // The name and the limit of the check are not inputs; the box is.
    let model = w.p().fine_model(id).unwrap().1.clone();
    let change = |w: &mut World, name: &str, area: FineBox, cut_limit: f64| {
        w.made(Command::UpdateFineModel {
            id,
            name: name.into(),
            area,
            mesh: model.mesh,
            cut_limit,
        });
    };
    change(&mut w, "Other", model.area, 0.2);
    assert!(results_are_current(w.p(), id, &first.results));
    let larger = FineBox::from_bounds([30.0, -1.0, -1.0], [75.0, 21.0, 21.0]);
    change(&mut w, "Other", larger, 0.2);
    assert!(!results_are_current(w.p(), id, &first.results));
    change(&mut w, "Other", model.area, 0.2);

    // A change of the study: its old results are not used, whatever else is offered.
    let tip = w.flat(0, 100.0);
    w.load("More", tip, force([0.0, 0.0, -500.0]));
    assert!(!results_are_current(w.p(), id, &first.results));
    let mut foreign = full.clone();
    foreign.study = StudyId(9999);
    let (out, count) = run(&w, &[&full, &first.results, &foreign]);
    assert_eq!(count, (1, 1));
    assert!(out.message.unwrap().contains("out of date"));
    let twice = out.result.unwrap();
    sound(&w, &twice);
    let highest = |r: &FineModelResults| r.outcome.numbers.highest_stress.fine.unwrap().value;
    assert!((highest(&twice) / highest(&first) - 2.0).abs() < 1e-6);
}

/// Cancel before the start, in the mesh and the solve of either run. A full run that was
/// finished is kept.
#[test]
fn cancel_works_at_every_stage() {
    let Some(_g) = alone() else { return };
    let mut w = cantilever(HIGH, 4.0);
    let id = w.fine([20.0, -1.0, -1.0], [80.0, 21.0, 21.0], Some(3.0));
    let cancelled = |mesher: &dyn StudyMesher, control: &RunControl| {
        let out = w.go_with(id, &[], mesher, control);
        assert!(
            matches!(out.result, Err(RunError::Cancelled)),
            "{:?}",
            out.result.err()
        );
        assert_eq!(out.new_full.is_some(), out.message.is_some());
        out.new_full.is_some()
    };
    let control = RunControl::new();
    control.cancel();
    let mesher = watched(|_, _| {});
    assert!(!cancelled(&mesher, &control));
    assert_eq!(mesher.count(), (0, 0));
    for (at, kept) in [("part", false), ("area", true)] {
        let stop = watched(|what, c: &RunControl| {
            if what == at {
                c.cancel();
            }
        });
        assert_eq!(cancelled(&stop, &RunControl::new()), kept, "{at}");
    }
    for (step, kept) in [
        (RunStep::FullStudyFirst, false),
        (RunStep::FineModelSecond, true),
    ] {
        let control = RunControl::new();
        let watch = control.clone();
        let hand = std::thread::spawn(move || {
            loop {
                let p = watch.progress();
                if p.stage == Stage::Solving && p.step == Some(step) {
                    watch.cancel();
                    // Half of the bar for each run.
                    let whole = if step == RunStep::FullStudyFirst {
                        0.0..0.5
                    } else {
                        0.5..1.0
                    };
                    assert!(whole.contains(&p.fraction), "{p:?}");
                }
                if watch.is_cancelled() || p.stage == Stage::Done {
                    return;
                }
                std::hint::spin_loop();
            }
        });
        assert_eq!(cancelled(&GmshMesher, &control), kept, "{step:?}");
        hand.join().unwrap();
    }
}

/// What cannot work says why; what can be known before is refused before anything runs.
#[test]
fn refusals() {
    let Some(_g) = alone() else { return };
    let mut w = cantilever(HIGH, 10.0);
    let inside = ([30.0, -1.0, -1.0], [70.0, 21.0, 21.0]);
    let id = w.fine(inside.0, inside.1, Some(5.0));
    let refused = |p: &Project, id: FineModelId, full: &[&RunResults]| {
        let mesher = watched(|_, _| {});
        let request = FineRequest { model: id, full };
        let out = run_fine_study(p, &request, &mesher, &RunControl::new());
        (out.result.unwrap_err(), mesher.count())
    };
    let (e, count) = refused(w.p(), FineModelId(9999), &[]);
    assert_eq!((e, count), (RunError::NoFineModel, (0, 0)));
    // Never saved like this, but a run must not rely on that.
    let mut flat = w.p().clone();
    flat.studies[0].dimension = Dimension::PlaneStress { thickness: 1.0 };
    let (e, count) = refused(&flat, id, &[]);
    assert!(e.to_string().contains("3D studies with one part"), "{e}");
    assert_eq!(count, (0, 0));
    let mut bad = w.p().clone();
    bad.studies[0].fine_models[0].area.size.x = -1.0;
    let (e, count) = refused(&bad, id, &[]);
    assert!(e.to_string().contains("above zero"), "{e}");
    assert_eq!(count, (0, 0));
    let mut soft = w.p().clone();
    soft.studies[0].solver_settings.free_parts = FreeParts::SoftSprings;
    let (e, count) = refused(&soft, id, &[]);
    assert!(e.to_string().contains("soft springs"), "{e}");
    assert_eq!(count, (0, 0));

    // Boxes: the full run is not made again for them, and is kept when it was.
    let full = w.full();
    let boxes = [
        ([200.0, 0.0, 0.0], [210.0, 10.0, 10.0], "misses the part"),
        ([-1.0; 3], [101.0, 21.0, 21.0], "holds the whole part"),
        ([30.0, 5.0, 5.0], [30.01, 9.0, 9.0], "too small"),
    ];
    for (low, high, text) in boxes {
        let id = w.fine(low, high, Some(5.0));
        let (e, count) = refused(w.p(), id, &[&full]);
        assert!(
            matches!(&e, RunError::FineArea(why) if why.contains(text)),
            "{e}"
        );
        assert_eq!(count, (0, 1));
    }
    let miss = w.fine([200.0, 0.0, 0.0], [210.0, 10.0, 10.0], None);
    let out = w.go(miss, &[]);
    assert!(out.result.is_err() && out.new_full.is_some() && out.message.is_some());

    // A load without a simple force per area, with the cut through its face.
    let top = w.flat(2, 20.0);
    let arm = LoadKind::Remote {
        point: Vec3::new(50.0, 10.0, 60.0),
        force: Vec3::new(10.0, 0.0, 0.0),
        moment: Vec3::default(),
        mass: None,
        connection: RemoteConnection::Flexible,
    };
    w.load("Arm", top, arm);
    let full = w.full();
    let (e, _) = refused(w.p(), id, &[&full]);
    assert!(e.to_string().contains("'Arm' is a remote load"), "{e}");
    // A study that cannot run says so itself.
    let mut free = w.p().clone();
    free.fixture_cells
        .iter_mut()
        .for_each(|c| c.fixtures.clear());
    let (e, _) = refused(&free, id, &[&full]);
    assert_eq!(e, RunError::NoFixtures);
}

/// A draft full study is run at high quality for the fine model only; its own results stay
/// what they are, and neither passes for the other.
#[test]
fn a_draft_full_study() {
    let Some(_g) = alone() else { return };
    let mut w = cantilever(DRAFT, 8.0);
    let id = w.fine([30.0, -1.0, -1.0], [70.0, 21.0, 21.0], Some(5.0));
    let own = w.full();
    let before = w.p().clone();

    // The study's own current draft results are not enough.
    let out = w.go(id, &[&own]);
    let message = out.message.unwrap();
    assert!(message.contains("set to draft quality") && message.contains("unchanged"));
    let (high, fine) = (out.new_full.unwrap(), out.result.unwrap());
    sound(&w, &fine);
    assert_eq!(*w.p(), before);
    assert_eq!(
        (high.kind, fine.full_run),
        (FullRunKind::HighQuality, FullRunKind::HighQuality)
    );
    let high = high.results;
    assert!(high.mesh.is_quadratic() && !own.mesh.is_quadratic());
    let study_hash = study_inputs_hash(w.p(), w.study).unwrap();
    assert_eq!(own.inputs_hash, study_hash);
    assert_ne!(high.inputs_hash, study_hash);
    let copy = at_high_quality(w.p(), w.study).unwrap();
    assert_eq!(
        Some(&high.inputs_hash),
        study_inputs_hash(&copy, w.study).as_ref()
    );
    assert_eq!(fine.full_inputs_hash, high.inputs_hash);
    assert!(has(
        &fine.outcome.notes,
        "not the study's own draft results"
    ));
    // The table compares with the high-quality run: its largest movement in the area is that
    // of its nodes at the end of the box, which the draft run (too stiff) does not reach.
    let row = fine
        .outcome
        .numbers
        .largest_displacement
        .full
        .unwrap()
        .value;
    let most = |r: &RunResults| {
        let at = r.mesh.nodes.iter().zip(r.displacement_magnitude());
        at.filter(|(p, _)| p[0] <= 70.0)
            .map(|(_, u)| u)
            .fold(0.0, f64::max)
    };
    assert!(row >= most(&high) && row > most(&own), "{row}");

    // Kept, it is used again, by another fine model of the study too.
    let other = w.fine([35.0, -1.0, -1.0], [75.0, 21.0, 21.0], Some(5.0));
    for model in [id, other] {
        let mesher = watched(|_, _| {});
        let out = w.go_with(model, &[&own, &high], &mesher, &RunControl::new());
        assert_eq!((mesher.count(), out.message), ((0, 1), None));
        let r = out.result.unwrap();
        assert!(has(&r.outcome.notes, "at high quality"));
        assert_eq!(r.results.stress == fine.results.stress, model == id);
    }

    // The study itself at high quality: that run is now its own, the fine model is old.
    w.mesh(sized(HIGH, 8.0));
    assert_eq!(study_inputs_hash(w.p(), w.study).unwrap(), high.inputs_hash);
    assert!(!results_are_current(w.p(), id, &fine.results));
    let out = w.go(id, &[&own, &high]);
    assert!(out.new_full.is_none());
    let same = out.result.unwrap();
    assert_eq!(same.full_run, FullRunKind::Own);
    assert_eq!(same.results.stress, fine.results.stress);
    assert!(!has(&same.outcome.notes, "draft"));
    // Another change: the kept run is as old as the study.
    w.mesh(sized(DRAFT, 8.0));
    let tip = w.flat(0, 100.0);
    w.load("More", tip, force([0.0, 0.0, -1.0]));
    let out = w.go(id, &[&own, &high]);
    assert!(out.new_full.is_some());
}

/// Meshes the study's draft, but nothing at high quality.
struct NoHighQuality;

impl StudyMesher for NoHighQuality {
    fn mesh_part(
        &self,
        part: &Part,
        settings: &MeshSettings,
        sizes: Option<&SizeField>,
        control: &RunControl,
    ) -> Result<FeMesh, String> {
        if settings.element == HIGH {
            return Err("it is too large.".into());
        }
        GmshMesher.mesh_part(part, settings, sizes, control)
    }

    fn mesh_section(
        &self,
        _: &Part,
        _: &Section,
        _: &MeshSettings,
        _: Option<&SizeField>,
        _: &RunControl,
    ) -> Result<FeMesh, String> {
        Err("not used".into())
    }

    fn mesh_area(&self, _: &Part, _: &AreaToMesh, _: &RunControl) -> Result<AreaMesh, String> {
        panic!("the fine model must not run")
    }
}

/// When the high-quality run fails, the fine model stops and says so; the draft results that
/// are at hand are not used.
#[test]
fn a_failed_high_quality_run_stops_the_fine_model() {
    let Some(_g) = alone() else { return };
    let mut w = cantilever(DRAFT, 8.0);
    let id = w.fine([30.0, -1.0, -1.0], [70.0, 21.0, 21.0], Some(5.0));
    let own = w.full();
    let out = w.go_with(id, &[&own], &NoHighQuality, &RunControl::new());
    assert!(out.new_full.is_none() && out.message.is_none());
    let RunError::HighQualityRun(text) = out.result.unwrap_err() else {
        panic!("not the refusal of a draft");
    };
    assert!(
        text.contains("did not finish") && text.contains("it is too large"),
        "{text}"
    );
    assert!(text.contains("The fine model was not run"), "{text}");
    // A study that is not a draft keeps its own message, and Cancel stays Cancel.
    w.mesh(sized(HIGH, 8.0));
    let e = w
        .go_with(id, &[&own], &NoHighQuality, &RunControl::new())
        .result;
    assert!(matches!(e, Err(RunError::Mesh(_))));
    w.mesh(sized(DRAFT, 8.0));
    let stop = watched(|_, c: &RunControl| c.cancel());
    let e = w.go_with(id, &[&own], &stop, &RunControl::new()).result;
    assert!(matches!(e, Err(RunError::Cancelled)));
}

/// The flat sides of a draft mesh of a round bar would miss points of the cut; the high-quality
/// run that is made instead does not. Pulled evenly: F / A away from the ends, within 1 %.
#[test]
fn a_round_bar_set_to_draft() {
    let Some(_g) = alone() else { return };
    let bar = Solid::cylinder([0.0; 3], [0.0, 0.0, 60.0], 10.0);
    let mut w = World::new(&bar, sized(DRAFT, 12.0));
    w.fix("Foot", w.flat(2, 0.0), FixtureKind::Fixed);
    w.load("Pull", w.flat(2, 60.0), force([0.0, 0.0, 1000.0]));
    let id = w.fine([-11.0, -11.0, 25.0], [11.0, 11.0, 45.0], Some(2.0));
    let r = w.go(id, &[]).result.unwrap();
    sound(&w, &r);
    let want = 1000.0 / (std::f64::consts::PI * 100.0);
    let highest = r.outcome.numbers.highest_stress.fine.unwrap().value;
    assert!((highest / want - 1.0).abs() < 0.01, "{highest} {want}");
}

/// At a sharp inside corner the highest stress keeps rising (by 37 % each time the elements
/// halve, see `adaptive::sharp`); what the cut check compares with settles (`fine_sharp`).
#[test]
fn the_reference_of_the_cut_check_settles() {
    let Some(_g) = alone() else { return };
    let mut w = notch(10.0);
    let full = w.full();
    let checks = [3.0, 1.5].map(|size| {
        let id = w.fine([5.0, 5.0, -1.0], [35.0, 35.0, 11.0], Some(size));
        let r = w.go(id, &[&full]).result.unwrap();
        sound(&w, &r);
        assert!(has(&r.outcome.notes, "a sharp inside corner"));
        r.outcome.cut_check
    });
    let rise =
        |f: fn(&simplesim_core::fine_results::CutCheck) -> f64| f(&checks[1]) / f(&checks[0]);
    assert!(rise(|c| c.highest_stress) > 1.15);
    assert!((rise(|c| c.reference_stress) - 1.0).abs() < 0.10);
    for c in &checks {
        let s = c.sharp.as_ref().unwrap();
        assert_eq!(s.kind, SharpKind::InsideCorner);
        assert!(f64::hypot(s.position[0] - 20.0, s.position[1] - 20.0) < 1e-6);
        // Both numbers; the one of the check is the stricter one.
        assert!(c.of_highest(c.difference) < c.difference);
    }
    // No such place in the area: the plain highest stress.
    let id = w.fine([30.0, -1.0, -1.0], [50.0, 21.0, 11.0], Some(3.0));
    let c = w.go(id, &[&full]).result.unwrap();
    let c = c.outcome.cut_check;
    assert_eq!((c.reference_stress, c.sharp), (c.highest_stress, None));
    // The box side along the edge of the corner: the piece itself has no inside corner there.
    let id = w.fine([5.0, -1.0, -1.0], [40.0, 20.0, 11.0], Some(3.0));
    let c = w.go(id, &[&full]).result.unwrap();
    assert!(c.outcome.cut_check.sharp.is_some());
}

/// A box side just short of a loaded face says so by name; notes of the mesher and of the
/// solver both arrive, each once.
#[test]
fn notes_reach_the_user_once() {
    let Some(_g) = alone() else { return };
    let mut w = cantilever(HIGH, 10.0);
    let full = w.full();
    let short = "stops just short of";
    for (x, said) in [(99.7, true), (95.0, false)] {
        let id = w.fine([60.0, -1.0, -1.0], [x, 21.0, 21.0], Some(5.0));
        let mut mesher = watched(|_, _| {});
        mesher.note = Some(LIMITED_NOTE);
        let r = w.go_with(id, &[&full], &mesher, &RunControl::new());
        let r = r.result.unwrap();
        sound(&w, &r);
        let notes = &r.outcome.notes;
        assert_eq!(notes.iter().filter(|n| *n == LIMITED_NOTE).count(), 1);
        assert!(has(notes, "Load 'Tip' is outside the area"));
        assert_eq!(has(notes, short), said, "{notes:?}");
        if said {
            let face = w.flat(0, 100.0)[0].0;
            let text = format!("high X side of the area {short} face {face} of load 'Tip'");
            assert!(has(notes, &text), "{notes:?}");
        }
        assert!(r.results.reactions.is_empty());
    }
}

const NOT_FINER: &str = "is not clearly finer than the mesh of the full study";
const DRAFT_MODEL: &str = "The fine model has a draft quality mesh";

/// A note when the fine mesh is not clearly finer than the full run's where the area is, or is of draft
/// quality; the sizes of the elements count, not the typed number.
#[test]
fn notes_on_the_mesh_of_the_fine_model() {
    let Some(_g) = alone() else { return };
    let mut w = cantilever(HIGH, 5.0);
    let full = w.full();
    let area = ([20.0, -1.0, -1.0], [60.0, 21.0, 21.0]);
    for (element, size, finer, draft) in [
        (HIGH, None, true, false),
        (HIGH, Some(2.5), true, false),
        (HIGH, Some(5.0), false, false),
        (DRAFT, Some(2.5), true, true),
        (DRAFT, Some(8.0), false, true),
    ] {
        let id = w.fine(area.0, area.1, size);
        if element == DRAFT {
            let (_, m) = w.p().fine_model(id).unwrap();
            let (name, area, cut_limit) = (m.name.clone(), m.area, m.cut_limit);
            let mesh = FineMesh {
                element,
                size: size.map_or(MeshSize::Auto, |size| MeshSize::Value { size }),
            };
            w.made(Command::UpdateFineModel {
                id,
                name,
                area,
                mesh,
                cut_limit,
            });
        }
        let r = w.go(id, &[&full]).result.unwrap();
        sound(&w, &r);
        assert_eq!(r.results.mesh.is_quadratic(), !draft);
        let notes = &r.outcome.notes;
        assert_eq!(has(notes, NOT_FINER), !finer, "{size:?}: {notes:?}");
        assert_eq!(has(notes, DRAFT_MODEL), draft, "{notes:?}");
    }
}

/// The fine model of an adaptive full study uses its last pass.
#[test]
fn an_adaptive_full_study() {
    let Some(_g) = alone() else { return };
    let mut w = notch(10.0);
    let id = w.fine([5.0, 5.0, -1.0], [35.0, 35.0, 11.0], Some(3.0));
    let mut settings = sized(HIGH, 10.0);
    settings.adaptive = Some(AdaptiveSettings {
        target_percent: 0.5,
        max_passes: 3,
        ..Default::default()
    });
    w.mesh(settings);
    let mesher = watched(|_, _| {});
    let out = w.go_with(id, &[], &mesher, &RunControl::new());
    let full = out.new_full.unwrap().results;
    let passes = &full.adaptive.as_ref().unwrap().passes;
    assert!(passes.len() > 1);
    assert_eq!(mesher.count(), (passes.len(), 1));
    assert_eq!(
        mesher.full_nodes.load(Ordering::SeqCst),
        passes.last().unwrap().nodes
    );
    let r = out.result.unwrap();
    sound(&w, &r);
    assert!(r.results.adaptive.is_none());
    // The adaptive run is as fine as the fine model where the stress is highest.
    assert!(has(&r.outcome.notes, NOT_FINER), "{:?}", r.outcome.notes);
    let again = w.go(id, &[&full]);
    assert!(again.new_full.is_none());
    assert_eq!(again.result.unwrap().results.stress, r.results.stress);
}

/// A bar pulled at one end and held by its inertia: σxx = F x / (L A), exactly (the body force
/// is even along the bar and Tet10 holds the displacement, which is quadratic).
#[test]
fn inertia_relief() {
    let Some(_g) = alone() else { return };
    let mut w = World::new(
        &Solid::cuboid([0.0; 3], [100.0, 20.0, 20.0]),
        sized(HIGH, 10.0),
    );
    w.load("Pull", w.flat(0, 100.0), force([4000.0, 0.0, 0.0]));
    let study = w.study;
    w.made(Command::SetSolverSettings {
        study,
        settings: SolverSettings {
            free_parts: FreeParts::InertiaRelief,
        },
    });
    let id = w.fine([30.0, 5.0, -1.0], [70.0, 21.0, 21.0], Some(4.0));
    let r = w.go(id, &[]).result.unwrap();
    sound(&w, &r);
    assert!(has(&r.outcome.notes, "inertia relief"));
    for (p, s) in r.results.mesh.nodes.iter().zip(&r.results.stress) {
        let want = [10.0 * p[0] / 100.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        assert!((0..6).all(|k| (s[k] - want[k]).abs() < 1e-3), "{p:?} {s:?}");
    }
    assert!(r.outcome.cut_check.difference < 1e-3);
}

/// An orthotropic bar pulled along its direction 1 (= X): σxx = 100, εxx = σ / E1,
/// εyy = −ν12 σ / E1, εzz = −ν13 σ / E1 (Hooke's law), exactly.
#[test]
fn an_orthotropic_material() {
    let Some(_g) = alone() else { return };
    let mut w = World::new(
        &Solid::cuboid([0.0; 3], [100.0, 20.0, 20.0]),
        sized(HIGH, 10.0),
    );
    let (e1, nu12, nu13) = (140_000.0, 0.3, 0.25);
    let mut layered = steel(Some(500.0));
    layered.orthotropic = Some(Orthotropic {
        e1,
        e2: 10_000.0,
        e3: 9_000.0,
        g12: 5_000.0,
        g13: 4_500.0,
        g23: 3_500.0,
        nu12,
        nu13,
        nu23: 0.4,
    });
    w.material(layered);
    w.fix("X", w.flat(0, 0.0), FixtureKind::Roller);
    w.fix("Y", w.flat(1, 0.0), FixtureKind::Roller);
    w.fix("Z", w.flat(2, 0.0), FixtureKind::Roller);
    let pull = LoadKind::Pressure {
        value: (-100.0).into(),
    };
    w.load("Pull", w.flat(0, 100.0), pull);
    let id = w.fine([40.0, -1.0, 6.0], [70.0, 12.0, 21.0], Some(4.0));
    let r = w.go(id, &[]).result.unwrap();
    sound(&w, &r);
    let e = 100.0 / e1;
    for (s, g) in r.results.stress.iter().zip(&r.results.strain) {
        assert!((s[0] - 100.0).abs() < 1e-4, "{s:?}");
        let want = [e, -nu12 * e, -nu13 * e];
        assert!((0..3).all(|k| (g[k] - want[k]).abs() < 1e-6 * e), "{g:?}");
    }
    let note = simplesim_solver::ORTHOTROPIC_CRITERIA_NOTE;
    assert_eq!(r.outcome.notes.iter().filter(|n| *n == note).count(), 1);
    assert_eq!(r.results.yield_strength, Some(500.0));
}

/// An example of the program: the bracket, its rounded inside corner cut out. Against a full
/// run with elements half as large: movement within 1 %, stress in the rounding within 5 %.
#[test]
fn the_bracket_example() {
    let Some(_g) = alone() else { return };
    let mut w = World::example("bracket.ssim");
    let id = w.fine([-1.0, 5.0, -1.0], [28.0, 35.0, 28.0], None);
    let out = w.go(id, &[]);
    let full = out.new_full.unwrap().results;
    let r = out.result.unwrap();
    sound(&w, &r);
    let what: Vec<ItemInArea> = r.outcome.items.iter().map(|i| i.what).collect();
    assert_eq!(what, [ItemInArea::PartInArea, ItemInArea::Outside]);
    let round = w.faces(FaceKind::Cylinder, |c| c[0] < 20.0 && c[2] < 20.0);
    let highest = |r: &RunResults| {
        let tris = round.iter().flat_map(|f| &r.mesh.face_tris[f]).flatten();
        let inner = tris.filter(|n| (10.0..=30.0).contains(&r.mesh.nodes[**n][1]));
        inner.map(|n| r.von_mises[*n]).fold(0.0, f64::max)
    };
    let mut finer = World::example("bracket.ssim");
    finer.mesh(sized(HIGH, 1.6));
    let finer = finer.full();
    let (got, want) = (highest(&r.results), highest(&finer));
    println!(
        "bracket: {} nodes, rounding {got:.2} MPa, full {:.2}, finer full {want:.2} ({} nodes),          cut {:.2} %, {:?}",
        r.results.mesh.nodes.len(),
        highest(&full),
        finer.mesh.nodes.len(),
        100.0 * r.outcome.cut_check.difference,
        r.outcome.notes
    );
    assert!((got / want - 1.0).abs() < 0.05, "{got} {want}");
    let moved = r.outcome.numbers.largest_displacement;
    assert!(moved.percent().unwrap().abs() < 1.0);
}

/// An example with free-form faces: NAFEMS LE10, σyy = −5.38 MPa at D = (2000, 0, 300)
/// (docs/BENCHMARKS.md has the source). Tolerance 3 %.
#[test]
fn a_free_form_example() {
    let Some(_g) = alone() else { return };
    let mut w = World::example("nafems-le10.ssim");
    let id = w.fine([1500.0, -1.0, -150.0], [2500.0, 600.0, 301.0], None);
    let out = w.go(id, &[]);
    let r = out.result.unwrap();
    sound(&w, &r);
    // The elliptic face (an "other" face) is partly in the area, without a load.
    let near = |mesh: &FeMesh| {
        let far = |p: &Point| (p[0] - 2000.0).hypot(p[1]).hypot(p[2] - 300.0);
        (0..mesh.nodes.len())
            .min_by(|a, b| far(&mesh.nodes[*a]).total_cmp(&far(&mesh.nodes[*b])))
            .unwrap()
    };
    let d = near(&r.results.mesh);
    let p = r.results.mesh.nodes[d];
    assert!((p[0] - 2000.0).abs() < 1e-3 && p[1].abs() < 1e-6 && (p[2] - 300.0).abs() < 1e-6);
    let s = r.results.stress[d][1];
    println!(
        "LE10: {s:.3} MPa with {} nodes, cut {:.2} %, {:?}",
        r.results.mesh.nodes.len(),
        100.0 * r.outcome.cut_check.difference,
        r.outcome.notes
    );
    assert!((s / -5.38 - 1.0).abs() < 0.03, "{s}");
}

/// One body of a file with two gives what the same solid gives in a file of its own.
#[test]
fn one_body_of_a_file() {
    let Some(_g) = alone() else { return };
    let hole = Solid::cylinder([20.0, 20.0, -1.0], [0.0, 0.0, 12.0], 5.0);
    let plate = Solid::cuboid([0.0; 3], [40.0, 40.0, 10.0]).cut(hole);
    let block = Solid::cuboid([0.0, 0.0, 10.0], [10.0, 40.0, 20.0]);
    let bytes = build_step_bodies(&[block, plate.clone()]).unwrap();
    let all = read_bodies("two.step", &bytes).unwrap();
    let mut s = Session::new(Project::new("Bodies"));
    let bodies = simplesim_mesh::new_bodies(s.project(), "two.step", &all, &[0, 1]);
    let step = StepFile::new("two.step", bytes);
    let add = Command::AddBodies {
        step,
        bodies,
        studies: vec![],
    };
    s.apply(add).unwrap();
    let round = |p: &&Part| p.faces.iter().any(|f| f.kind == FaceKind::Cylinder);
    let part = s.project().parts.iter().find(round).unwrap().id;
    let of_two = World::with_study(s, part, sized(HIGH, 5.0));
    assert!(of_two.part().body.is_some());
    let alone = World::new(&plate, sized(HIGH, 5.0));
    let [got, want] = [of_two, alone].map(|mut w| {
        w.fix("X", w.flat(0, 0.0), FixtureKind::Roller);
        w.fix("Y", w.flat(1, 0.0), FixtureKind::Roller);
        w.fix("Z", w.flat(2, 0.0), FixtureKind::Roller);
        w.load("Pull", w.flat(0, 40.0), force([4000.0, 0.0, 0.0]));
        let id = w.fine([11.0, 11.0, -1.0], [29.0, 29.0, 11.0], Some(1.5));
        let r = w.go(id, &[]).result.unwrap();
        sound(&w, &r);
        r.outcome.numbers.highest_stress.fine.unwrap().value
    });
    assert!((got / want - 1.0).abs() < 0.01, "{got} {want}");
}

/// A quarter of a thick tube with pressure in the bore, once with the bore divided by a split
/// line and the pressure on both halves, once moved and turned (the program refuses both
/// together): the hoop stress of Lamé (Timoshenko & Goodier §28, as in `fine_model.rs`, to be
/// checked there) within 1 % of the largest, 4 mm from the cut.
#[test]
fn split_lines_and_a_moved_part() {
    let Some(_g) = alone() else { return };
    let (a, b, l, p) = (50.0, 100.0, 20.0, 10.0);
    let round = |r: f64| Solid::cylinder([0.0; 3], [0.0, 0.0, l], r);
    let tube = round(b)
        .cut(round(a))
        .intersect(Solid::cuboid([0.0; 3], [2.0 * b, 2.0 * b, l]));
    let bore = |w: &World| {
        let own = (w.part().faces.iter()).filter(|f| f.kind == FaceKind::Cylinder);
        let bore = own.filter(|f| f.radius.is_some_and(|r| (r - a).abs() < 1e-6));
        bore.map(|f| f.id).collect::<Vec<_>>()
    };
    for is_moved in [false, true] {
        let mut w = World::new(&tube, sized(HIGH, 12.0));
        let part = w.part;
        // A quarter turn about Z and a move: (x, y, z) goes to (30 − y, 7 + x, z − 5).
        let place = Command::SetPartPlacement {
            part,
            placement: Some(Placement {
                offset: Vec3::new(30.0, 7.0, -5.0),
                angles_deg: [0.0, 0.0, 90.0],
            }),
        };
        if is_moved {
            w.made(place);
        } else {
            let plane = SplitPlane::Axis {
                axis: PartAxis::Z,
                position: 8.0,
            };
            let faces = bore(&w);
            let kind = SplitLineKind::Plane { faces, plane };
            let line = split::add_line(w.p(), part, "Line", kind).unwrap();
            w.made(line);
            // When this works one day, test both together.
            assert!(w.s.apply(place).is_err());
        }
        let bores = bore(&w);
        assert_eq!(bores.len(), if is_moved { 1 } else { 2 });
        let flat = w.faces(FaceKind::Plane, |_| true);
        w.fix("Rollers", flat, FixtureKind::Roller);
        w.load("Pressure", bores, LoadKind::Pressure { value: p.into() });
        // From 25 to 52 mm in the tube's own x and y.
        let id = if is_moved {
            w.fine([-22.0, 32.0, -6.0], [5.0, 59.0, 16.0], Some(3.0))
        } else {
            w.fine([25.0, 25.0, -1.0], [52.0, 52.0, 21.0], Some(3.0))
        };
        let r = w.go(id, &[]).result.unwrap();
        sound(&w, &r);
        let k = p * a * a / (b * b - a * a);
        let hoop = |r2: f64| k * (1.0 + b * b / r2);
        let mut seen = 0;
        for (q, s) in r.results.mesh.nodes.iter().zip(&r.results.stress) {
            // From the axis of the tube, in the world and in its own directions.
            let from = if is_moved {
                [q[0] - 30.0, q[1] - 7.0]
            } else {
                [q[0], q[1]]
            };
            let (x, y) = if is_moved {
                (from[1], -from[0])
            } else {
                (from[0], from[1])
            };
            if x.min(y) < 29.0 || x.max(y) > 48.0 {
                continue;
            }
            let r2 = x * x + y * y;
            let (cx, cy) = (-from[1] / r2.sqrt(), from[0] / r2.sqrt());
            let got = s[0] * cx * cx + s[1] * cy * cy + 2.0 * s[3] * cx * cy;
            assert!(
                (got - hoop(r2)).abs() < 0.01 * hoop(a * a),
                "{q:?}: {got} {}",
                hoop(r2)
            );
            seen += 1;
        }
        assert!(seen > 100, "{seen}");
    }
}

/// Time and memory of a fine model near the limit of 100 000 elements. Run by hand:
/// `cargo test --release -p simplesim-bench --test fine_study -- --ignored --nocapture timing`.
#[test]
#[ignore = "a measurement, run by hand"]
fn timing() {
    let Some(_g) = alone() else { return };
    let peak = || {
        let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
        let line = status
            .lines()
            .find(|l| l.starts_with("VmHWM"))
            .unwrap_or("");
        line.split_whitespace()
            .nth(1)
            .map_or(0.0, |v| v.parse().unwrap_or(0.0))
            / 1.0e6
    };
    let mut w = notch(5.0);
    let full = w.full();
    println!("before: peak memory {:.2} GB", peak());
    for size in [1.5, 1.0, 0.85, 0.7] {
        let id = w.fine([5.0, 5.0, -1.0], [35.0, 35.0, 11.0], Some(size));
        let started = std::time::Instant::now();
        let r = w.go(id, &[&full]).result.unwrap();
        println!(
            "{size} mm: {} elements, {} nodes: mesh {:.1} s, solve and checks {:.1} s, in all \
             {:.1} s; peak memory so far {:.2} GB",
            r.results.mesh.tets.len(),
            r.results.mesh.nodes.len(),
            r.results.mesh_seconds,
            r.results.solve_seconds,
            started.elapsed().as_secs_f64(),
            peak()
        );
    }
}

/// The growth of the highest stress with the fine mesh and what the check compares with
/// (`fine_sharp`): a cantilever cut out at its wall and an L-shaped part round its sharp inside
/// corner. Prints the table of the module; run by hand.
#[test]
#[ignore = "a measurement, run by hand"]
fn reference_table() {
    let Some(_g) = alone() else { return };
    let wall = ([-1.0, -1.0, -1.0], [40.0, 21.0, 21.0]);
    let wide = ([5.0, 5.0, -1.0], [35.0, 35.0, 11.0]);
    let tight = ([14.0, 14.0, -1.0], [26.0, 26.0, 11.0]);
    let long = [5.0, 2.5, 1.25];
    for (name, mut w, (low, high), sizes) in [
        (
            "cantilever at the wall, full run 10 mm",
            cantilever(HIGH, 10.0),
            wall,
            long,
        ),
        (
            "cantilever at the wall, full run 5 mm",
            cantilever(HIGH, 5.0),
            wall,
            long,
        ),
        ("notch, full run 10 mm", notch(10.0), wide, [3.0, 1.5, 0.75]),
        ("notch, full run 5 mm", notch(5.0), wide, [3.0, 1.5, 0.75]),
        (
            "notch, cut close, full run 10 mm",
            notch(10.0),
            tight,
            [1.6, 0.8, 0.4],
        ),
    ] {
        let full = w.full();
        println!("{name}");
        for size in sizes {
            let id = w.fine(low, high, Some(size));
            let r = w.go(id, &[&full]).result.unwrap();
            sound(&w, &r);
            let c = &r.outcome.cut_check;
            println!(
                "  {size:5} mm {:7} nodes | highest {:7.2} | reference {:7.2} | difference \
                 {:5.2} % of the reference, {:5.2} % of the highest | {:?}",
                r.results.mesh.nodes.len(),
                c.highest_stress,
                c.reference_stress,
                100.0 * c.difference,
                100.0 * c.of_highest(c.difference),
                c.sharp.as_ref().map(|s| s.kind),
            );
        }
    }
}
