//! Adaptive meshing on shells, alone and beside solids and beams (issue #369). docs/BENCHMARKS.md,
//! section 18, has the numbers.

use super::estimate::{Disc, Exact, compare, energies, exact_energy, plate_held_up};
use super::*;
use simplesim_core::adaptive::{
    AdaptiveOutcome, AdaptiveStop, BEAMS_LEFT_OUT, NO_DRAFT_SHELLS, SharpEvidence, SharpKind,
};
use std::time::Instant;

fn settings(target: f64, passes: u32, nodes: u64) -> AdaptiveSettings {
    AdaptiveSettings {
        target_percent: target,
        max_passes: passes,
        max_nodes: nodes,
    }
}

/// Turns adaptive meshing on, as the Mesh editor does.
fn improve(m: &Model, target: f64, passes: u32) {
    m.ok(Command::SetAdaptiveMeshing {
        study: m.study,
        adaptive: Some(settings(target, passes, 300_000)),
    });
}

fn outcome(r: &RunResults) -> &AdaptiveOutcome {
    r.adaptive.as_deref().unwrap()
}

fn say(a: &AdaptiveOutcome) {
    for p in &a.passes {
        println!(
            "pass {}: {} nodes, {:.2} % ({:.2} % with all), at the highest stress {:.1} %, {:.2} MPa, \
             {:.2} MPa elsewhere, {:.1} s",
            p.pass,
            p.nodes,
            p.error_percent,
            p.error_percent_all,
            p.peak_error_percent,
            p.max_von_mises,
            p.max_von_mises_elsewhere,
            p.seconds
        );
    }
    for t in a.messages(DisplayUnits::default()) {
        println!("  {t}");
    }
}

/// Runs with 1, 2, … passes: every run starts from the same mesh, so these are the passes of the
/// longest one. The true error falls every time, and the estimate stays near it.
fn converge(name: &str, m: &Model, exact: Exact, target: f64) {
    improve(m, target, 5);
    let mut before = f64::INFINITY;
    for passes in 1..=5 {
        m.mesh(|s| s.adaptive = Some(settings(target, passes, 300_000)));
        let start = Instant::now();
        let r = m.run();
        let time = start.elapsed().as_secs_f64();
        let a = outcome(&r);
        let [estimate, truth, ratio] = compare(m, &r, exact);
        println!(
            "| {name} | 6 | {passes} | {} | {truth:.2} % | {estimate:.2} % | {ratio:.2} | {time:.1} s |",
            r.mesh.nodes.len(),
        );
        assert_eq!(a.passes.len(), passes as usize);
        assert!(a.sharp_corners.is_empty(), "{:?}", a.sharp_corners);
        assert!((0.8..=1.25).contains(&ratio), "{name}: {ratio}");
        assert!(truth < before, "{name}: {truth} after {before}");
        before = truth;
        if a.stop == AdaptiveStop::TargetReached {
            assert!(truth < 1.1 * target);
            // An even mesh with as good an answer has many more nodes.
            return;
        }
        assert_eq!(a.stop, AdaptiveStop::PassLimit);
    }
    panic!("{name}: the target was not reached");
}

/// Draft elements are refused together with adaptive meshing, by the command and, in a project that was not
/// made with commands, by the solver: on other shapes than these their estimate is as low as 0.55 of the
/// truth, so "Target reached" would not be true. Without it their estimate is in the band on these, at the first
/// size and at a finer one, and the true error falls.
fn draft_is_for_one_run_only(name: &str, m: &Model, exact: Exact, sizes: [f64; 2]) {
    m.mesh(|s| s.adaptive = None);
    improve(m, 5.0, 5);
    let mut both = m.project().mesh_cells[0].settings.clone();
    both.draft_shells = true;
    let command = Command::SetMeshSettings {
        study: m.study,
        settings: both.clone(),
    };
    let refused = m.s.borrow_mut().apply(command).unwrap_err().to_string();
    assert_eq!(refused, NO_DRAFT_SHELLS);
    let mut p = m.project();
    p.mesh_cells[0].settings = both;
    let control = RunControl::new();
    let refused = simplesim_solver::adaptive::run(&p, m.study, &GmshMesher, &control).unwrap_err();
    assert!(
        refused.to_string().contains(NO_DRAFT_SHELLS),
        "{name}: {refused}"
    );

    let mut before = f64::INFINITY;
    for size in sizes {
        m.mesh(|s| {
            s.adaptive = None;
            s.draft_shells = true;
            s.size = MeshSize::Value { size };
        });
        let r = m.run();
        let [estimate, truth, ratio] = compare(m, &r, exact);
        println!(
            "| {name} | 3 | {size} | {} | {truth:.2} % | {estimate:.2} % | {ratio:.2} |",
            r.mesh.nodes.len()
        );
        let line = r.error_estimate.as_ref().unwrap().overall_line();
        assert!(line.contains("2 times as large or more"), "{line}");
        assert!((0.8..=1.25).contains(&ratio), "{name}: {ratio}");
        assert!(truth < before, "{name}: {truth} after {before}");
        before = truth;
    }
}

#[test]
fn the_true_error_of_flat_sheets_falls_to_the_target() {
    if !gmsh() {
        return;
    }
    // A small hole in a wide plate.
    let disc = |t: f64, spin: f64, q: f64| Disc {
        a: 3.0,
        b: 60.0,
        t,
        spin,
        q,
    };
    for (name, d) in [
        ("flat, pull", disc(2.0, 2e-3, 0.0)),
        ("flat, bending", disc(2.0, 0.0, 0.05)),
        ("flat, both", disc(3.0, 1e-3, 0.1)),
    ] {
        let m = d.model();
        m.size(12.0);
        let exact = |x: Point, z: f64| d.stress(x, z);
        converge(name, &m, &exact, 0.3);
        draft_is_for_one_run_only(name, &m, &exact, [12.0, 6.0]);
    }
}

#[test]
fn the_true_error_of_a_tube_falls_to_the_target() {
    if !gmsh() {
        return;
    }
    let (m, exact) = super::estimate::tube();
    m.size(15.0);
    converge("tube, fixed edge", &m, &exact, 1.0);
    draft_is_for_one_run_only("tube, fixed edge", &m, &exact, [15.0, 7.5]);
}

/// True overall error (%) from the energies; for loads only.
fn true_error(r: &RunResults, exact: f64) -> f64 {
    100.0 * (1.0 - energies(r).0 / exact).sqrt()
}

/// A plate with a layer at its edges that is a third of its thickness wide. The first meshes used to say that the
/// target was met, with 4.6 and 4.6 % for 6.7 and 10.4 %.
#[test]
fn a_plate_held_up_at_its_edges_meets_the_target_in_truth() {
    if !gmsh() {
        return;
    }
    let m = plate_held_up(1.0);
    let exact = exact_energy(&m, 4.0, 0.3);
    for size in [MeshSize::Auto, MeshSize::Value { size: 25.0 }] {
        for target in [5.0, 3.0] {
            m.mesh(|s| {
                s.size = size;
                s.adaptive = Some(settings(target, 5, 100_000));
            });
            let r = m.run();
            m.mesh(|s| s.adaptive = None);
            let a = outcome(&r);
            say(a);
            let (says, truth) = (a.last().unwrap().error_percent, true_error(&r, exact));
            println!("{size:?}, target {target} %: says {says:.2} %, true {truth:.2} %");
            assert_eq!(a.stop, AdaptiveStop::TargetReached);
            assert!(says <= target && truth < 1.05 * says);
            assert!(a.passes.len() <= 4 && r.mesh.nodes.len() < 20_000);
        }
    }
}

/// A thin tube pushed sideways at its free end, with a first mesh of 20 mm: it bends in bands 2 mm wide at both ends. The
/// first estimate is less than half of the truth, and the energy of the second mesh shows it.
#[test]
fn a_coarse_first_mesh_hides_no_error() {
    if !gmsh() {
        return;
    }
    let m = Model::new();
    let script = "Circle(1) = {0,0,0, 50, 0, 2*Pi}; Extrude {0,0,150} { Curve{1}; }";
    let p = m.surface("Tube", script, 0.1);
    m.fix(m.edges(p, |x| x[2] < 1e-6), FixtureKind::Fixed);
    m.force(m.edges(p, |x| x[2] > 149.9), [10.0, 0.0, 0.0]);
    let exact = exact_energy(&m, 2.5, 0.6);
    m.size(20.0);
    for target in [30.0, 10.0] {
        m.mesh(|s| s.adaptive = Some(settings(target, 6, 100_000)));
        let r = m.run();
        let a = outcome(&r);
        say(a);
        let (says, truth) = (a.last().unwrap().error_percent, true_error(&r, exact));
        println!("target {target} %: says {says:.2} %, true {truth:.2} %");
        assert_eq!(a.stop, AdaptiveStop::TargetReached);
        assert!(a.passes[0].error_percent < 30.0 && a.passes[1].error_percent > 40.0);
        assert!(says <= target && truth < 1.05 * says);
    }
    // Without room for a second look the target is not reached, whatever the first estimate says. (The node limit
    // is at least 1000.)
    m.mesh(|s| {
        s.size = MeshSize::Value { size: 12.0 };
        s.adaptive = None;
    });
    let first = m.run();
    let (nodes, says) = (
        first.mesh.nodes.len() as u64,
        first.error_estimate.as_ref().unwrap().overall_percent,
    );
    let truth = true_error(&first, exact);
    println!("{nodes} nodes: says {says:.2} %, true {truth:.2} %");
    assert!(truth > 1.25 * says && nodes > 1000);
    for (passes, limit, stop) in [
        (1, 100_000, AdaptiveStop::PassLimit),
        (5, nodes + 10, AdaptiveStop::NodeLimit),
    ] {
        m.mesh(|s| s.adaptive = Some(settings(1.02 * says, passes, limit)));
        let r = m.run();
        let a = outcome(&r);
        say(a);
        assert_eq!((a.passes.len(), &a.stop), (1, &stop));
        assert!(a.meets_target_uncertainly());
        let text = a.stop_text(DisplayUnits::default());
        assert!(text.contains("but that is not certain") && !text.contains("above the target"));
    }
    // An error just above the target is no reason to stop: this used to say that no area was left that
    // a finer mesh would improve.
    m.mesh(|s| {
        s.size = MeshSize::Value { size: 10.0 };
        s.adaptive = None;
    });
    let first = m.run().error_estimate.unwrap().overall_percent;
    m.mesh(|s| s.adaptive = Some(settings(0.99 * first, 5, 100_000)));
    let r = m.run();
    let a = outcome(&r);
    say(a);
    assert!(a.passes.len() > 1 && a.stop == AdaptiveStop::TargetReached);
    // The automatic mesh is fine enough at both ends.
    m.mesh(|s| *s = MeshSettings::default());
    let r = m.run();
    let truth = true_error(&r, exact);
    let says = r.error_estimate.as_ref().unwrap().overall_percent;
    println!(
        "automatic: {} nodes, says {says:.2} %, true {truth:.2} %",
        r.mesh.nodes.len()
    );
    assert!(says < 3.0 && truth < 3.0);
}

/// An L of 60 × 60 with arms 30 wide, held at one end and loaded at the other, with a rounding in the
/// inside corner or none.
fn angle(rounding: Option<f64>, load: Point) -> Model {
    let m = Model::new();
    let corner = match rounding {
        None => "Point(4) = {30,30,0};
Line(3) = {3,4};
Line(4) = {4,5};
Curve Loop(1) = {1,2,3,4,5,6};"
            .to_string(),
        Some(r) => format!(
            "Point(7) = {{{a},30,0}};
Point(8) = {{{a},{a},0}};
Point(9) = {{30,{a},0}};
Line(3) = {{3,7}};
Circle(7) = {{7,8,9}};
Line(4) = {{9,5}};
Curve Loop(1) = {{1,2,3,7,4,5,6}};",
            a = 30.0 + r
        ),
    };
    let script = format!(
        "Point(1) = {{0,0,0}};
Point(2) = {{60,0,0}};
Point(3) = {{60,30,0}};
Point(5) = {{30,60,0}};
Point(6) = {{0,60,0}};
Line(1) = {{1,2}};
Line(2) = {{2,3}};
Line(5) = {{5,6}};
Line(6) = {{6,1}};
{corner}
Plane Surface(1) = {{1}};"
    );
    let p = m.surface("Angle", &script, 3.0);
    m.fix(
        m.edges(p, |x| (x[1] - 60.0).abs() < 1e-6),
        FixtureKind::Fixed,
    );
    m.force(m.edges(p, |x| (x[0] - 60.0).abs() < 1e-6), load);
    m.size(8.0);
    m
}

/// The inside corner of a sheet is found, whether it is bent in its plane or across it, and left out
/// with a message. With a rounding there is no such place, and the stress settles.
#[test]
fn an_inside_corner_of_a_sheet_is_found_and_a_rounding_is_none() {
    if !gmsh() {
        return;
    }
    for load in [[0.0, -300.0, 0.0], [0.0, 0.0, 30.0]] {
        let m = angle(None, load);
        improve(&m, 1.0, 5);
        let r = m.run();
        let a = outcome(&r);
        say(a);
        let c = (a.sharp_corners.iter())
            .find(|c| c.kind == SharpKind::InsideCorner)
            .unwrap();
        assert!(norm(sub(c.position, [30.0, 30.0, 0.0])) < 1e-6);
        assert!(matches!(c.evidence, SharpEvidence::Passes { rate } if rate > 0.1));
        assert_eq!((c.part_edges.len(), c.edges.len()), (2, 0));
        assert!(!a.left_out.is_empty() && a.last().unwrap().left_out_percent < 5.0);
        let last = a.last().unwrap();
        assert!(last.error_percent < last.error_percent_all);
        let text = a.messages(DisplayUnits::default()).join(" ");
        assert!(text.contains("a sharp inside corner (X 30, Y 30, Z 0 mm) does not settle"));
        // The angle comes from the CAD edges.
        let at = nearest(&r, [30.0, 30.0, 0.0]);
        assert!((r.mesh.cad_angles.corners[&at] - 270.0).abs() < 1e-6);
        let outer = nearest(&r, [0.0, 0.0, 0.0]);
        assert!((r.mesh.cad_angles.corners[&outer] - 90.0).abs() < 1e-6);

        let m = angle(Some(5.0), load);
        improve(&m, 1.0, 5);
        let r = m.run();
        let a = outcome(&r);
        say(a);
        let found = |c: &&simplesim_core::adaptive::SharpCorner| c.kind == SharpKind::InsideCorner;
        assert!(!a.sharp_corners.iter().any(|c| found(&c)));
        // A load on the outline is an even stress there.
        assert!(
            a.sharp_corners
                .iter()
                .all(|c| c.kind == SharpKind::FixtureBorder)
        );
    }
}

/// A folded sheet: its fold and its fixture have a stress that settles, so nothing is reported there,
/// and a mesh is made finer at the fold on both sides.
#[test]
fn a_folded_sheet_is_refined() {
    if !gmsh() {
        return;
    }
    let m = Model::new();
    let script = "Rectangle(1) = {0,0,0, 50,40};
Extrude {0,0,40} { Curve{2}; }";
    let p = m.surface("Bracket", script, 2.0);
    m.fix(m.edges(p, |x| x[0].abs() < 1e-6), FixtureKind::Fixed);
    m.force(m.edges(p, |x| x[2] > 39.9), [30.0, 10.0, 0.0]);
    m.size(15.0);
    improve(&m, 1.0, 5);
    let r = m.run();
    let a = outcome(&r);
    say(a);
    assert!(a.passes.len() > 1);
    assert!(a.last().unwrap().error_percent < a.passes[0].error_percent);
    assert!(a.sharp_corners.iter().all(|c| c.kind != SharpKind::Fold));
    // The same input gives the same answer.
    let again = m.run();
    assert_eq!(r.mesh.nodes, again.mesh.nodes);
    assert_eq!(r.displacement, again.displacement);
}

/// A plate on a block, tied by a joint, with a frame beside them: solids and shells are refined
/// together, the area of the joint is left out and named, and the beams are told.
#[test]
fn solids_and_sheets_are_refined_together() {
    if !gmsh() {
        return;
    }
    let m = Model::new();
    let block = m.solid("Block", "Box(1) = {0,0,0, 30,40,30};");
    let plate = m.surface("Plate", "Rectangle(1) = {0,0,32, 120,40, 0};", 4.0);
    assert_eq!(m.joints().len(), 1);
    m.fix(
        m.faces(block, |f| f.centroid.z.abs() < 1e-6),
        FixtureKind::Fixed,
    );
    m.force(m.edges(plate, |x| x[0] > 119.9), [0.0, 0.0, -100.0]);
    let bar = m.section("Bar", SectionShape::RoundBar { diameter: 10.0 });
    let f = m.frame(
        "Arm",
        &[[0.0, 200.0, 0.0], [100.0, 200.0, 0.0]],
        vec![beam(1, 1, 2, bar)],
    );
    m.fix(points(f, &[1]), FixtureKind::Fixed);
    m.force(points(f, &[2]), [0.0, 0.0, -400.0]);
    m.size(15.0);
    improve(&m, 5.0, 4);
    let r = m.run();
    let a = outcome(&r);
    say(a);
    let (first, last) = (&a.passes[0], a.last().unwrap());
    assert!(a.passes.len() > 1 && last.error_percent < first.error_percent);
    let shells =
        |e: &usize| (r.mesh.tets.len()..r.mesh.tets.len() + r.mesh.shells.tris.len()).contains(e);
    let area = &r.assembly.as_ref().unwrap().unreliable[0];
    assert!(!area.shells.is_empty());
    assert!((area.shells.iter()).all(|e| a.left_out.contains(&r.mesh.shell_number(*e))));
    assert!((area.elements.iter()).all(|e| a.left_out.contains(e)));
    assert!(a.left_out.iter().any(shells) && a.left_out.iter().any(|e| !shells(e)));
    assert!(a.left_out_areas.iter().any(|t| t.contains("joint")));
    assert_eq!(a.beams_left_out, r.mesh.beams.elements.len());
    let text = a.messages(DisplayUnits::default());
    assert!(text.iter().any(|t| t == BEAMS_LEFT_OUT));
    // The highest stress is in the beam, 400 N × 100 mm over π d³/32; the error is that at the
    // highest of the rest.
    assert!((last.max_von_mises_at[1] - 200.0).abs() < 10.0);
    assert!(last.peak_error_percent > 0.0);
    // The two parts have an error of their own.
    for p in &r.assembly.as_ref().unwrap().parts {
        assert!(p.error_percent.unwrap() > 0.0, "{}", p.name);
    }
}

/// The node limit holds for every mesh that is solved, and Cancel works in every pass.
#[test]
fn limits_and_cancel() {
    use simplesim_core::adaptive::{SizeField, StudyMesher, StudyToMesh};
    use simplesim_core::run::FeMesh;
    use std::sync::Mutex;

    if !gmsh() {
        return;
    }
    let m = angle(None, [0.0, 0.0, 30.0]);
    improve(&m, 0.01, 5);
    let limit = 2500;
    m.mesh(|s| s.adaptive = Some(settings(0.01, 5, limit)));
    let r = m.run();
    let a = outcome(&r);
    say(a);
    assert_eq!(a.stop, AdaptiveStop::NodeLimit);
    assert!(a.passes.iter().all(|p| p.nodes as u64 <= limit));
    // The first mesh is never changed to fit.
    m.mesh(|s| {
        s.adaptive = Some(settings(0.01, 5, 1000));
        s.size = MeshSize::Value { size: 2.0 };
    });
    assert!(m.refused().contains("The first mesh has"));

    /// Presses Cancel while mesh `at` is made, or just after it.
    struct Stops<'a> {
        control: &'a RunControl,
        at: usize,
        during: bool,
        made: Mutex<usize>,
    }
    impl StudyMesher for Stops<'_> {
        fn mesh_part(
            &self,
            part: &Part,
            settings: &MeshSettings,
            sizes: Option<&SizeField>,
            control: &RunControl,
        ) -> Result<FeMesh, String> {
            GmshMesher.mesh_part(part, settings, sizes, control)
        }
        fn mesh_section(
            &self,
            _: &Part,
            _: &simplesim_core::Section,
            _: &MeshSettings,
            _: Option<&SizeField>,
            _: &RunControl,
        ) -> Result<FeMesh, String> {
            Err("no 2D here".into())
        }
        fn mesh_study(
            &self,
            study: &StudyToMesh,
            settings: &MeshSettings,
            sizes: Option<&SizeField>,
            control: &RunControl,
        ) -> Result<FeMesh, String> {
            let mut made = self.made.lock().unwrap();
            *made += 1;
            assert!(*made <= self.at, "a mesh after Cancel");
            assert_eq!(sizes.is_some(), *made > 1);
            if *made == self.at && self.during {
                self.control.cancel();
            }
            let mesh = GmshMesher.mesh_study(study, settings, sizes, control);
            if *made == self.at {
                self.control.cancel();
            }
            mesh
        }
    }
    m.size(8.0);
    m.mesh(|s| s.adaptive = Some(settings(0.01, 5, 300_000)));
    for at in 1..=3 {
        for during in [true, false] {
            let control = RunControl::new();
            let mesher = Stops {
                control: &control,
                at,
                during,
                made: Mutex::new(0),
            };
            let out = simplesim_solver::adaptive::run(&m.project(), m.study, &mesher, &control);
            assert_eq!(out.unwrap_err(), RunError::Cancelled, "{at} {during}");
        }
    }
}

/// A plate with an inner piece that has a pressure on it or is held. The stress along the edge of the
/// pressure settles, and along that of the held piece too, but not at its corners, where the plate
/// has 270° round a held corner.
#[test]
fn the_edges_of_loads_and_fixtures_inside_a_sheet() {
    if !gmsh() {
        return;
    }
    let script = "Rectangle(1) = {0,0,0, 100,80}; Rectangle(2) = {35,30,0, 30,20}; Coherence;";
    for held in [false, true] {
        let m = Model::new();
        let p = m.surface("Plate", script, 2.0);
        let inner = m.faces(p, |f| f.area < 700.0);
        let rim = m.edges(p, |x| {
            x[0] < 1e-6 || x[0] > 99.999 || x[1] < 1e-6 || x[1] > 79.999
        });
        if held {
            m.fix(inner, FixtureKind::Fixed);
            m.pressure(m.faces(p, |f| f.area > 700.0), 0.02);
        } else {
            m.fix(rim, FixtureKind::Fixed);
            m.pressure(inner, 0.2);
        }
        m.size(12.0);
        improve(&m, if held { 2.0 } else { 1.0 }, 5);
        let r = m.run();
        let a = outcome(&r);
        say(a);
        let last = a.last().unwrap();
        assert!(last.error_percent < 0.5 * a.passes[0].error_percent);
        assert!(
            a.sharp_corners
                .iter()
                .all(|c| c.kind != SharpKind::LoadBorder)
        );
        let corner = |x: Point| {
            let at = |a: f64, b: f64, x: f64| (x - a).abs() < 1e-6 || (x - b).abs() < 1e-6;
            at(35.0, 65.0, x[0]) && at(30.0, 50.0, x[1])
        };
        let found = (a.sharp_corners.iter())
            .filter(|c| c.kind == SharpKind::HeldCorner && corner(c.position));
        assert_eq!(found.count(), if held { 4 } else { 0 });
    }
}

/// A post on a plate: the finer mesh under its end stays in every pass, its area is left out of the
/// target and named, and the rest of the plate is refined.
#[test]
fn a_plate_with_a_post_is_refined() {
    if !gmsh() {
        return;
    }
    let m = Model::new();
    let p = m.surface("Plate", "Rectangle(1) = {0,0,0, 200,150, 0};", 4.0);
    let bar = m.section("Bar", SectionShape::RoundBar { diameter: 20.0 });
    let at = [[120.0, 75.0, 2.0], [120.0, 75.0, 102.0]];
    let f = m.frame("Post", &at, vec![beam(1, 1, 2, bar)]);
    assert_eq!(m.joints().len(), 1);
    m.fix(m.edges(p, |x| x[0] < 1e-6), FixtureKind::Fixed);
    m.force(points(f, &[2]), [50.0, 0.0, -100.0]);
    m.size(30.0);
    improve(&m, 2.0, 4);
    let r = m.run();
    let a = outcome(&r);
    say(a);
    let (first, last) = (&a.passes[0], a.last().unwrap());
    assert!(a.passes.len() > 1 && last.error_percent < first.error_percent);
    let area = &r.assembly.as_ref().unwrap().unreliable[0];
    assert!(!area.shells.is_empty());
    assert!((area.shells.iter()).all(|e| a.left_out.contains(e)));
    assert!(a.left_out_areas.iter().any(|t| t.contains("joint")));
    // As fine under the post as its joint needs, 20/6 mm, or finer.
    let x = |n: usize| r.mesh.nodes[n];
    let long = |t: &[usize; 3]| norm(sub(x(t[0]), x(t[1])));
    let near = |t: &&[usize; 3]| norm(sub(x(t[0]), [120.0, 75.0, 0.0])) < 8.0;
    let sizes: Vec<f64> = r.mesh.shells.tris.iter().filter(near).map(long).collect();
    let mean = sizes.iter().sum::<f64>() / sizes.len() as f64;
    println!("{mean:.2} mm under the post");
    assert!(mean < 1.2 * 20.0 / 6.0);
}
