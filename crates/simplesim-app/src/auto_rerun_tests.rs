//! Tests of the automatic re-run: the decision logic with a fake clock, the Run all queue
//! and a whole app with a small 3D study (needs Gmsh).
#![allow(clippy::unwrap_used)]

use std::time::Duration;

use simplesim_core::run::study_inputs_hash;
use simplesim_core::*;

use super::*;
use crate::app::SimpleSimApp;
use crate::results::store::test_results;
use crate::settings::UiSettings;

const S: StudyId = StudyId(1);

fn secs(s: f64) -> Duration {
    Duration::from_secs_f64(s)
}

/// A fake world: the study's inputs hash, its stored run, and what is running.
struct World {
    logic: AutoRerun,
    now: f64,
    enabled: bool,
    hash: String,
    stored: Option<(String, f64)>,
    running: Option<StudyId>,
}

impl World {
    /// Study 1 ran in `took` seconds and is up to date.
    fn ran(took: f64) -> Self {
        let mut w = World {
            logic: AutoRerun::new(),
            now: 0.0,
            enabled: true,
            hash: "v1".into(),
            stored: Some(("v1".into(), took)),
            running: None,
        };
        w.step();
        w
    }

    fn step(&mut self) -> Decision {
        let f = Frame {
            now: secs(self.now),
            enabled: self.enabled,
            active: Some(S),
            hash: Some(&self.hash),
            stored: self.stored.as_ref().map(|(h, t)| StoredInfo {
                hash: h,
                took: secs(*t),
            }),
            running: self.running,
        };
        self.logic.update(&f)
    }

    fn at(&mut self, t: f64) -> Decision {
        self.now = t;
        self.step()
    }

    fn change(&mut self, hash: &str) {
        self.hash = hash.into();
    }
}

#[test]
fn switched_off_never_runs() {
    let mut w = World::ran(3.0);
    w.enabled = false;
    w.change("v2");
    assert_eq!(w.at(0.1), Decision::Nothing);
    assert_eq!(w.at(5.0), Decision::Nothing);
}

#[test]
fn a_study_never_run_is_never_started() {
    let mut w = World::ran(3.0);
    w.stored = None;
    w.change("v2");
    assert_eq!(w.at(0.1), Decision::Nothing);
    assert_eq!(w.at(5.0), Decision::Nothing);
    assert!(!w.logic.is_rerunning(&Frame {
        now: secs(5.0),
        enabled: true,
        active: Some(S),
        hash: Some("v2"),
        stored: None,
        running: None,
    }));
}

#[test]
fn a_run_over_ten_seconds_is_never_started() {
    let mut w = World::ran(12.0);
    w.change("v2");
    assert_eq!(w.at(0.1), Decision::Nothing);
    assert_eq!(w.at(5.0), Decision::Nothing);
    // Exactly 10 s still counts as short.
    let mut w = World::ran(10.0);
    w.change("v2");
    w.at(0.1);
    assert_eq!(w.at(1.2), Decision::Start(S));
}

#[test]
fn a_short_run_starts_one_second_after_the_change() {
    let mut w = World::ran(3.0);
    w.now = 10.0;
    w.change("v2");
    assert_eq!(w.at(10.0), Decision::Nothing);
    assert_eq!(w.at(10.9), Decision::Nothing);
    assert_eq!(w.at(11.0), Decision::Start(S));
    // Only once.
    w.running = Some(S);
    assert_eq!(w.at(11.5), Decision::Nothing);
}

#[test]
fn two_changes_half_a_second_apart_make_one_run_a_second_after_the_second() {
    let mut w = World::ran(3.0);
    w.change("v2");
    assert_eq!(w.at(1.0), Decision::Nothing);
    w.change("v3");
    assert_eq!(w.at(1.5), Decision::Nothing);
    assert_eq!(
        w.at(2.4),
        Decision::Nothing,
        "the second change restarted the wait"
    );
    assert_eq!(w.at(2.5), Decision::Start(S));
    w.running = Some(S);
    assert_eq!(w.at(2.6), Decision::Nothing);
}

#[test]
fn a_change_during_an_automatic_run_cancels_it_and_starts_again_later() {
    let mut w = World::ran(3.0);
    w.change("v2");
    w.at(0.1);
    assert_eq!(w.at(1.1), Decision::Start(S));
    w.running = Some(S);
    assert_eq!(w.at(1.5), Decision::Nothing);
    w.change("v3");
    assert_eq!(w.at(2.0), Decision::Cancel);
    assert_eq!(w.at(2.1), Decision::Nothing, "cancel is asked once");
    // The worker is still stopping at 3.1: nothing starts until it has ended.
    assert_eq!(w.at(3.1), Decision::Nothing);
    w.running = None;
    assert!(w.logic.run_ended());
    assert_eq!(w.at(3.2), Decision::Start(S));
}

#[test]
fn a_manual_run_is_never_cancelled() {
    let mut w = World::ran(3.0);
    w.running = Some(S); // pressed Run by hand
    w.change("v2");
    assert_eq!(w.at(0.5), Decision::Nothing);
    assert_eq!(w.at(5.0), Decision::Nothing, "waits for the manual run");
    w.running = None;
    w.stored = Some(("v1".into(), 3.0)); // the manual run finished on older inputs
    assert_eq!(w.at(5.1), Decision::Start(S));
}

#[test]
fn a_rename_does_not_start_a_run() {
    let mut w = World::ran(3.0);
    // Names are not in the inputs hash, so a rename leaves the hash as it was.
    assert_eq!(w.at(0.5), Decision::Nothing);
    assert_eq!(w.at(5.0), Decision::Nothing);
}

#[test]
fn undo_and_redo_are_changes() {
    let mut w = World::ran(3.0);
    w.change("v2");
    w.at(0.1);
    assert_eq!(w.at(1.2), Decision::Start(S));
    w.running = Some(S);
    w.at(1.3);
    w.running = None;
    w.logic.run_ended();
    w.stored = Some(("v2".into(), 2.0));
    w.at(3.0);
    // Undo: the inputs are v1 again, the results are v2.
    w.change("v1");
    w.at(4.0);
    assert_eq!(w.at(5.0), Decision::Start(S));
}

#[test]
fn undoing_back_to_the_results_before_the_wait_ends_starts_nothing() {
    let mut w = World::ran(3.0);
    w.change("v2");
    w.at(0.1);
    w.change("v1");
    assert_eq!(w.at(0.3), Decision::Nothing);
    assert_eq!(w.at(3.0), Decision::Nothing);
}

#[test]
fn a_failed_automatic_run_is_not_retried_until_the_next_change() {
    let mut w = World::ran(3.0);
    w.change("v2");
    w.at(0.1);
    assert_eq!(w.at(1.2), Decision::Start(S));
    w.running = Some(S);
    w.at(1.3);
    w.running = None; // failed: no new results
    assert!(w.logic.run_ended());
    assert_eq!(w.at(2.0), Decision::Nothing);
    assert_eq!(w.at(30.0), Decision::Nothing);
    w.change("v3");
    w.at(31.0);
    assert_eq!(w.at(32.1), Decision::Start(S));
}

#[test]
fn switching_the_active_study_does_not_start_a_run() {
    let mut logic = AutoRerun::new();
    let stored = |h| {
        Some(StoredInfo {
            hash: h,
            took: secs(1.0),
        })
    };
    let frame = |now, active, hash, st| Frame {
        now: secs(now),
        enabled: true,
        active: Some(StudyId(active)),
        hash: Some(hash),
        stored: st,
        running: None,
    };
    logic.update(&frame(0.0, 1, "a", stored("a")));
    // Study 2 is stale since earlier; looking at it is not a change.
    logic.update(&frame(1.0, 2, "b2", stored("b1")));
    assert_eq!(
        logic.update(&frame(5.0, 2, "b2", stored("b1"))),
        Decision::Nothing
    );
}

// ---- Run all ----

fn app_with_studies() -> (SimpleSimApp, StudyId, StudyId, StudyId, StudyId) {
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    let part = |app: &mut SimpleSimApp, name: &str| {
        let out = app
            .doc
            .apply(Command::AddPart {
                name: name.into(),
                step: StepFile::new(format!("{name}.step"), name.as_bytes().to_vec()),
                faces: vec![],
                edges: Vec::new(),
            })
            .unwrap();
        PartId(out.created[0])
    };
    let p = part(&mut app, "bracket");
    let new_study = |app: &mut SimpleSimApp, name: &str, part: Option<PartId>| {
        StudyId(
            app.doc
                .apply(Command::NewStudy {
                    name: name.into(),
                    dimension: Dimension::Solid3d,
                    part,
                    section: None,
                })
                .unwrap()
                .created[0],
        )
    };
    let a = new_study(&mut app, "A", Some(p));
    let b = new_study(&mut app, "B", Some(p));
    let empty = new_study(&mut app, "No part", None);
    let c = new_study(&mut app, "C", Some(p));
    (app, a, b, empty, c)
}

#[test]
fn run_all_queues_only_studies_with_a_part_that_need_a_re_run_in_order() {
    let (app, a, b, empty, c) = app_with_studies();
    let mut store = ResultsStore::new();
    let hash = study_inputs_hash(app.doc.project(), b).unwrap();
    store.insert(b, test_results(b, &hash), Duration::from_secs(1));
    let mut queue = RunQueue::new();
    // The project's first study (made by Document::new) has no part; A, C need a run,
    // B is up to date, "No part" has nothing to run.
    let n = queue.fill(app.doc.project(), &store);
    assert_eq!(n, 2);
    assert_eq!(queue.take_next(), Some(a));
    assert_eq!(queue.progress_text().as_deref(), Some("Study 1 of 2"));
    assert_eq!(queue.len(), 1);
    assert_eq!(queue.take_next(), Some(c));
    assert!(queue.is_empty());
    let _ = empty;
}

#[test]
fn run_all_progress_says_which_study_is_running() {
    let (app, ..) = app_with_studies();
    let mut queue = RunQueue::new();
    queue.fill(app.doc.project(), &ResultsStore::new());
    assert_eq!(queue.len(), 3);
    queue.take_next();
    queue.take_next();
    assert_eq!(queue.progress_text().as_deref(), Some("Study 2 of 3"));
}

#[test]
fn stop_empties_the_queue() {
    let (mut app, ..) = app_with_studies();
    app.auto.queue.fill(app.doc.project(), &app.store);
    assert!(app.auto.queue.is_active());
    app.stop_run();
    assert!(app.auto.queue.is_empty());
}

#[test]
fn finished_text_is_plain_english() {
    assert_eq!(finished_text(secs(2.6)), "Re-ran automatically in 3 s");
    assert_eq!(finished_text(secs(0.2)), "Re-ran automatically in 1 s");
}

// ---- A whole app (Gmsh) ----

/// A 100 x 20 x 10 mm steel box, fixed at x = 0 with 1000 N pulling at x = 100.
fn box_app() -> (SimpleSimApp, StudyId, LoadId, Target) {
    let bytes = simplesim_mesh::testing::box_step([100.0, 20.0, 10.0]).unwrap();
    let part = simplesim_mesh::import_cad("box.step", &bytes).unwrap();
    let face = |nx: f64| {
        part.faces
            .iter()
            .find(|f| f.normal.is_some_and(|n| (n.x - nx).abs() < 1e-9))
            .unwrap()
            .id
    };
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    app.doc = crate::document::Document::from_recovered(Project::new("Box"));
    let part_id = PartId(
        app.doc
            .apply(Command::AddPart {
                name: "Box".into(),
                step: StepFile::new("box.step", bytes),
                faces: part.faces.clone(),
                edges: Vec::new(),
            })
            .unwrap()
            .created[0],
    );
    let study = StudyId(
        app.doc
            .apply(Command::NewStudy {
                name: "Study 1".into(),
                dimension: Dimension::Solid3d,
                part: Some(part_id),
                section: None,
            })
            .unwrap()
            .created[0],
    );
    let steel = starter_steel();
    let material = MaterialId(
        app.doc
            .apply(Command::AddMaterial { material: steel })
            .unwrap()
            .created[0],
    );
    app.doc
        .apply(Command::SetStudyMaterial {
            study,
            material: Some(material),
        })
        .unwrap();
    app.doc
        .apply(Command::AddFixture {
            study,
            name: "Wall".into(),
            target: Target::Faces {
                part: part_id,
                faces: vec![face(-1.0)],
            },
            kind: FixtureKind::Fixed,
        })
        .unwrap();
    let target = Target::Faces {
        part: part_id,
        faces: vec![face(1.0)],
    };
    let load = LoadId(
        app.doc
            .apply(Command::AddLoad {
                study,
                name: "Pull".into(),
                target: target.clone(),
                kind: force(1000.0),
            })
            .unwrap()
            .created[0],
    );
    (app, study, load, target)
}

fn starter_steel() -> Material {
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

fn force(newtons: f64) -> LoadKind {
    LoadKind::Force {
        direction: ForceDirection::Vector {
            force: Vec3::new(newtons, 0.0, 0.0),
            system: None,
        },
        distribution: ForceDistribution::Total,
    }
}

/// Runs frames until `done` or 90 s have passed.
fn frames_until(app: &mut SimpleSimApp, done: impl Fn(&SimpleSimApp) -> bool) -> bool {
    let ctx = egui::Context::default();
    let start = std::time::Instant::now();
    while start.elapsed() < Duration::from_secs(600) {
        app.run_frame(&ctx);
        if done(app) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

#[test]
fn changing_a_load_makes_the_results_fresh_again_without_pressing_run() {
    let _idle = crate::testing::WaitForGmsh;
    if !simplesim_mesh::is_available() {
        assert!(
            !std::env::var("SIMPLESIM_REQUIRE_GMSH").is_ok_and(|v| v == "1"),
            "Gmsh is required (SIMPLESIM_REQUIRE_GMSH=1) but could not be loaded"
        );
        eprintln!("SKIPPED: the Gmsh library is not available");
        return;
    }
    let (mut app, study, load, target) = box_app();
    app.start_run();
    assert!(frames_until(&mut app, |a| a
        .store
        .is_fresh(a.doc.project(), study)));
    let first = app.store.get(study).unwrap().results.clone();
    // Only a run of 10 s or less is repeated. How long this one took depends on what else the
    // machine does, which is not what is tested: record it as a short one.
    app.store
        .insert(study, first.clone(), Duration::from_secs(1));

    app.doc
        .apply(Command::UpdateLoad {
            id: load,
            name: "Pull".into(),
            target,
            kind: force(2000.0),
        })
        .unwrap();
    assert!(!app.store.is_fresh(app.doc.project(), study));
    assert!(frames_until(&mut app, |a| a
        .store
        .is_fresh(a.doc.project(), study)));
    let second = app.store.get(study).unwrap().results.clone();
    assert!(!std::sync::Arc::ptr_eq(&first, &second));
    assert!(
        app.status_note.starts_with("Re-ran automatically in "),
        "{}",
        app.status_note
    );
    assert!(!app.auto.rerunning);
}

/// Adaptive studies are never started by themselves (issue #328), however short the run.
#[test]
fn a_study_with_adaptive_meshing_never_runs_by_itself() {
    let _idle = crate::testing::WaitForGmsh;
    if !simplesim_mesh::is_available() {
        assert!(
            !std::env::var("SIMPLESIM_REQUIRE_GMSH").is_ok_and(|v| v == "1"),
            "Gmsh is required (SIMPLESIM_REQUIRE_GMSH=1) but could not be loaded"
        );
        eprintln!("SKIPPED: the Gmsh library is not available");
        return;
    }
    let (mut app, study, load, target) = box_app();
    assert!(may_rerun_by_itself(app.doc.project(), study));
    let set = |app: &mut SimpleSimApp, adaptive| {
        app.doc
            .apply(Command::SetAdaptiveMeshing { study, adaptive })
            .unwrap();
    };
    set(&mut app, Some(simplesim_core::AdaptiveSettings::default()));
    assert!(!may_rerun_by_itself(app.doc.project(), study));
    app.start_run();
    assert!(frames_until(&mut app, |a| a
        .store
        .is_fresh(a.doc.project(), study)));
    let first = app.store.get(study).unwrap().results.clone();
    assert!(first.adaptive.is_some(), "the Run button does the passes");
    // A run of more than 10 s never repeats by itself. On a busy computer the passes can
    // take that long, so the time is set: this test is about adaptive meshing only.
    app.store.insert(study, first, Duration::from_secs(1));
    app.doc
        .apply(Command::UpdateLoad {
            id: load,
            name: "Pull".into(),
            target,
            kind: force(2000.0),
        })
        .unwrap();
    // Three times the wait of a normal study: nothing starts, nothing says it will.
    let start = std::time::Instant::now();
    frames_until(&mut app, |a| {
        assert!(!a.run.is_running() && !a.auto.rerunning);
        start.elapsed() > 3 * DEBOUNCE
    });
    assert!(!app.store.is_fresh(app.doc.project(), study));
    // Off again: a change like any other, so it runs by itself.
    set(&mut app, None);
    assert!(frames_until(&mut app, |a| a
        .store
        .is_fresh(a.doc.project(), study)));
    assert!(app.store.get(study).unwrap().results.adaptive.is_none());
}

#[test]
fn another_study_does_not_read_as_re_running() {
    let mut w = World::ran(3.0);
    w.change("v2");
    w.at(0.1);
    assert_eq!(w.at(1.2), Decision::Start(S));
    let other = |active| Frame {
        now: secs(1.3),
        enabled: true,
        active: Some(StudyId(active)),
        hash: Some("b2"),
        stored: Some(StoredInfo {
            hash: "b1",
            took: secs(1.0),
        }),
        running: Some(S),
    };
    assert!(
        w.logic.is_rerunning(&other(1)),
        "study 1 is the one re-running"
    );
    assert!(
        !w.logic.is_rerunning(&other(2)),
        "study 2 only needs a re-run"
    );
}

#[test]
fn stop_cancels_a_re_run_that_is_only_waiting() {
    let mut w = World::ran(3.0);
    w.change("v2");
    w.at(0.1);
    w.logic.cancel_wait();
    assert_eq!(w.at(1.5), Decision::Nothing);
    assert_eq!(w.at(10.0), Decision::Nothing);
    w.change("v3");
    w.at(11.0);
    assert_eq!(
        w.at(12.1),
        Decision::Start(S),
        "the next change works as usual"
    );
}

#[test]
fn the_stop_button_cancels_the_wait() {
    let (mut app, ..) = app_with_studies();
    app.auto.logic.cancel_wait();
    app.stop_run();
    assert!(!app.auto.logic.is_rerunning(&Frame {
        now: secs(9.0),
        enabled: true,
        active: None,
        hash: None,
        stored: None,
        running: None,
    }));
}
