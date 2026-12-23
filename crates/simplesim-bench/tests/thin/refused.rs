//! What a study with shells and beams refuses, in plain words, and that progress and Cancel work.

use super::*;

#[track_caller]
fn says(m: &Model, what: &str) {
    let why = m.refused();
    println!("{why}");
    assert!(why.contains(what), "{why}");
}

const SQUARE: &str = "Rectangle(1) = {0,0,0, 100,100, 0};";

/// A plate that is held and loaded.
fn plate() -> (Model, PartId) {
    let m = Model::new();
    let p = m.surface("Plate", SQUARE, 2.0);
    m.fix(m.edges(p, |x| x[0].abs() < 1e-6), FixtureKind::Fixed);
    m.pressure(m.faces(p, |_| true), 0.01);
    (m, p)
}

/// An arm that is held and loaded.
fn arm(m: &Model, at: [Point; 2]) -> FrameId {
    let s = m.section("Bar", SectionShape::RoundBar { diameter: 10.0 });
    let f = m.frame("Arm", &at, vec![beam(1, 1, 2, s)]);
    m.fix(points(f, &[1]), FixtureKind::Fixed);
    m.force(points(f, &[2]), [0.0, 0.0, -10.0]);
    f
}

fn wood(m: &Model) -> MaterialId {
    let mut wood = m.project().materials[0].clone();
    wood.name = "Wood".into();
    wood.orthotropic = Some(Orthotropic {
        e1: 12_000.0,
        e2: 900.0,
        e3: 500.0,
        g12: 700.0,
        g13: 600.0,
        g23: 50.0,
        nu12: 0.4,
        nu13: 0.4,
        nu23: 0.5,
    });
    (wood.youngs_modulus, wood.poisson_ratio) = (12_000.0, 0.4);
    MaterialId(m.ok(Command::AddMaterial { material: wood })[0])
}

#[test]
fn what_is_missing_is_said() {
    if !gmsh() {
        return;
    }
    let (m, p) = plate();
    m.sheet(p, |f| f.typed = None);
    says(
        &m,
        "Part 'Plate' is calculated as a shell, and 1 of its faces has no thickness",
    );

    let m = Model::new();
    let bare = Beam::new(BeamId(1), BeamPointId(1), BeamPointId(2));
    let f = m.frame("Arm", &[[0.0; 3], [100.0, 0.0, 0.0]], vec![bare]);
    m.fix(points(f, &[1]), FixtureKind::Fixed);
    m.force(points(f, &[2]), [0.0, 0.0, -10.0]);
    says(&m, "1 beam of frame 'Arm' has no cross-section");

    let m = Model::new();
    arm(&m, [[0.0; 3], [100.0, 0.0, 0.0]]);
    let material = None;
    m.ok(Command::SetStudyMaterial {
        study: m.study,
        material,
    });
    says(&m, "Pick a material");
}

#[test]
fn what_does_not_work_yet_is_said() {
    if !gmsh() {
        return;
    }
    for frame in [false, true] {
        let m = if frame {
            let m = Model::new();
            arm(&m, [[0.0; 3], [100.0, 0.0, 0.0]]);
            m
        } else {
            plate().0
        };
        let material = Some(wood(&m));
        m.ok(Command::SetStudyMaterial {
            study: m.study,
            material,
        });
        says(&m, "is stiffer in one direction. That does not work yet");
    }
    let (m, _) = plate();
    m.ok(Command::SetAdaptiveMeshing {
        study: m.study,
        adaptive: Some(AdaptiveSettings::default()),
    });
    says(
        &m,
        "Adaptive meshing does not work with shells and beams yet",
    );
}

/// What touches gets a joint. With the joint switched off it is not joined: a note says so if it
/// holds by itself, and the run stops if not.
#[test]
fn things_that_touch_without_a_joint() {
    if !gmsh() {
        return;
    }
    let off = |m: &Model| {
        let list = m.joints();
        assert_eq!(list.len(), 1, "{list:?}");
        m.ok(Command::SetSuppressed {
            id: list[0].id.0,
            suppressed: true,
        });
    };
    let touch = "touch, but no joint holds them together";
    let noted = |r: &RunResults, what: &str| {
        assert!(
            r.mesh.notes.iter().any(|n| n.contains(what)),
            "{:?}",
            r.mesh.notes
        );
    };
    // A plate that stands on another one: its edge is on the surface of the first, 1 mm above the
    // middle. And the same with a gap of 0.5 mm, which has no joint.
    let web = |z: f64| {
        let (m, _) = plate();
        let script = format!(
            "Rectangle(1) = {{0,0,0, 60,40, 0}};
Rotate {{ {{1,0,0}}, {{0,0,0}}, Pi/2 }} {{ Surface{{1}}; }}
Translate {{ 20, 50, {z} }} {{ Surface{{1}}; }}"
        );
        let web = m.surface("Web", &script, 2.0);
        (m, web)
    };
    let (m, w) = web(1.5);
    assert!(m.joints().is_empty());
    says(&m, "The part 'Web' is not held or joined");
    m.fix(m.edges(w, |x| x[2] > 40.0), FixtureKind::Fixed);
    let r = m.run();
    assert_eq!(thin(&r).shells.len(), 2);
    noted(&r, "Nothing joins 'Plate' and 'Web' to each other");
    let (m, w) = web(1.0);
    let r = m.run();
    assert_eq!(r.assembly.as_deref().unwrap().joints.len(), 1);
    assert!(!r.mesh.notes.iter().any(|n| n.contains("Nothing joins")));
    off(&m);
    says(&m, "The part 'Web' is not held or joined");
    m.fix(m.edges(w, |x| x[2] > 40.0), FixtureKind::Fixed);
    noted(&m.run(), touch);
    // Beside each other in one plane they do not touch.
    let (m, _) = plate();
    let next = m.surface("Next", "Rectangle(1) = {100.5,0,0, 50,100, 0};", 2.0);
    m.fix(m.edges(next, |x| x[0] > 150.0), FixtureKind::Fixed);
    assert!(m.joints().is_empty());
    m.run();
    // The end of a beam on a sheet, and beams near it.
    let (m, _) = plate();
    arm(&m, [[50.0, 50.0, 200.0], [50.0, 50.0, 1.0]]);
    m.run();
    off(&m);
    noted(&m.run(), touch);
    let (m, _) = plate();
    arm(&m, [[50.0, 50.0, 200.0], [50.0, 50.0, 4.0]]);
    assert!(m.joints().is_empty());
    noted(&m.run(), "closer to each other than half the size");
    // A beam on a solid cannot be joined.
    let m = Model::new();
    let block = m.solid("Block", "Box(1) = {0,0,-30, 100,100,30};");
    m.fix(m.faces(block, |f| f.centroid.z < -29.0), FixtureKind::Fixed);
    arm(&m, [[50.0, 50.0, 200.0], [50.0, 50.0, 0.0]]);
    says(&m, "beams cannot be joined to a solid yet");
    // Two sheets of one part: the web and the flange of a T, picked on the solid.
    let m = Model::new();
    let tee = m.solid(
        "Tee",
        "Box(1) = {0,0,0, 60,40,3};
Box(2) = {28.5,0,3, 3,40,30};
BooleanUnion{ Volume{1}; Delete; }{ Volume{2}; Delete; }",
    );
    let sides = m.face_ids(tee, |f| {
        f.centroid.z < 1e-6
            || (f.normal.is_some_and(|n| n.x > 0.9) && f.centroid.z > 3.0 && f.centroid.x < 40.0)
    });
    assert_eq!(sides.len(), 2);
    m.shell_of(tee, &sides);
    let flange = m.edges(tee, |x| x[1].abs() < 1e-6 && x[2] < 1e-6);
    m.fix(flange, FixtureKind::Fixed);
    m.force(m.edges(tee, |x| x[2] > 32.0), [10.0, 0.0, 0.0]);
    m.run();
    off(&m);
    says(&m, "The part 'Tee (face");
}

/// Every piece must be held by itself.
#[test]
fn a_loose_piece_is_named() {
    if !gmsh() {
        return;
    }
    let (m, _) = plate();
    m.surface("Loose", "Rectangle(1) = {0,0,50, 100,100, 0};", 2.0);
    says(&m, "The part 'Loose' is not held or joined");
    // Two sheets of one part that do not touch.
    let m = Model::new();
    let two = "Rectangle(1) = {0,0,0, 100,100, 0};\nRectangle(2) = {0,0,50, 100,100, 0};";
    let p = m.surface("Two", two, 2.0);
    m.fix(
        m.edges(p, |x| x[0].abs() < 1e-6 && x[2] < 1.0),
        FixtureKind::Fixed,
    );
    m.pressure(m.faces(p, |_| true), 0.01);
    says(
        &m,
        "The part 'Two (face 2)' can slide in X, slide in Y, slide in Z",
    );
    // A plate on supports along one edge can swing about it.
    let m = Model::new();
    let p = m.surface("Plate", SQUARE, 2.0);
    m.hold(m.edges(p, |x| x[0].abs() < 1e-6), [true; 3]);
    m.pressure(m.faces(p, |_| true), 0.01);
    says(&m, "The part 'Plate' can turn about Y");
}

/// A moment on a point where all beams end in hinges turns that point only.
#[test]
fn a_moment_on_a_hinge() {
    let m = Model::new();
    let s = m.section("Rod", SectionShape::RoundBar { diameter: 10.0 });
    let at = [[0.0; 3], [100.0, 0.0, 0.0], [50.0, 0.0, 80.0]];
    let f = m.frame("Truss", &at, vec![rod(1, 1, 3, s), rod(2, 2, 3, s)]);
    m.fix(points(f, &[1, 2]), FixtureKind::Fixed);
    m.hold(points(f, &[3]), [false, true, false]);
    let load = m.load(points(f, &[3]), torque(100.0, [0.0; 3], [0.0, 1.0, 0.0]));
    says(
        &m,
        "Point 3 of frame 'Truss' can turn freely under the moment on it",
    );
    // Without the moment the same truss stands.
    m.ok(Command::Delete { id: load.0 });
    m.force(points(f, &[3]), [10.0, 0.0, 0.0]);
    m.run();
}

#[test]
fn progress_moves_on_and_cancel_stops() {
    if !gmsh() {
        return;
    }
    let (m, _) = plate();
    m.size(4.0);
    let p = m.project();
    let run = |c: &RunControl| simplesim_solver::adaptive::run(&p, m.study, &GmshMesher, c);
    let c = RunControl::new();
    c.cancel();
    assert_eq!(run(&c).unwrap_err(), RunError::Cancelled);
    // Cancelled as soon as the solver starts.
    let c = RunControl::new();
    let watch = c.clone();
    let seen = std::thread::spawn(move || {
        let mut last = 0.0;
        loop {
            let now = watch.progress();
            assert!(now.fraction >= last, "{} after {last}", now.fraction);
            last = now.fraction;
            if now.fraction > 0.30 {
                watch.cancel();
                return last;
            }
            std::thread::yield_now();
        }
    });
    assert_eq!(run(&c).unwrap_err(), RunError::Cancelled);
    println!("cancelled at {:.2}", seen.join().unwrap());
}

/// The results of shells and beams can be written to a file with all their elements; readings that
/// do not know them say so instead of "outside the part" or a wrong sum.
#[test]
fn results_are_written_or_refused_and_never_left_out() {
    use simplesim_core::results_sampling::{ResultField, sample_points};
    if !gmsh() {
        return;
    }
    let m = Model::new();
    let p = m.surface("Plate", "Rectangle(1) = {0,0,0, 60,40, 0};", 3.0);
    m.fix(m.edges(p, |x| x[0].abs() < 1e-6), FixtureKind::Fixed);
    m.pressure(m.faces(p, |_| true), 0.02);
    m.size(10.0);
    let s = m.section("Bar", SectionShape::RoundBar { diameter: 12.0 });
    let f = m.frame(
        "Arm",
        &[[0.0, 200.0, 0.0], [150.0, 200.0, 0.0]],
        vec![beam(1, 1, 2, s)],
    );
    m.fix(points(f, &[1]), FixtureKind::Fixed);
    m.force(points(f, &[2]), [0.0, 50.0, 0.0]);
    let r = m.run();
    let cells = simplesim_core::export::vtk_cells(&r.mesh);
    let of = |kind: u8| cells.iter().filter(|c| c.kind == kind).count();
    assert_eq!(of(22), r.mesh.shells.tris.len());
    assert_eq!(of(3), r.mesh.beams.elements.len());
    assert_eq!(cells.len(), of(22) + of(3));
    let why = sample_points(&r, ResultField::VonMises, &[[30.0, 20.0, 0.0]]).unwrap_err();
    assert!(
        why.contains("do not work for shells and beams yet"),
        "{why}"
    );
    let cut =
        simplesim_core::section_forces::section_forces(&r, [10.0, 20.0, 0.0], [50.0, 20.0, 0.0], 2);
    assert!(
        cut.unwrap_err()
            .contains("do not work in a study with shells or beams yet")
    );
}
