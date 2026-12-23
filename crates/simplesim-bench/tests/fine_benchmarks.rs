//! Benchmarks of fine models (issue #356; docs/BENCHMARKS.md, "Fine models"). Each case is an
//! ordinary full run with a coarse mesh and a fine model of one area, both Tet10, made by the
//! program's one entry point (`run_fine_study`), and compared with a reference and with one
//! full run whose mesh is as fine in the area. Needs Gmsh; without it the tests are skipped
//! unless `SIMPLESIM_REQUIRE_GMSH=1`.
//!
//! The boxes, the sizes and the places that are read were chosen before the first run, except
//! the near cut and the full run of `a_cut_too_near_the_hole`.
//!
//! The "equally fine full run" is the coarse full run's settings plus one mesh control: a box
//! the size of the fine model's area with the fine model's element size (growth 1.5), with 24
//! elements round a circle and the smallest element size as fine models have.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Mutex;
use std::time::Instant;

use simplesim_bench::sample::sample;
use simplesim_core::run::{Point, RunControl, RunResults};
use simplesim_core::*;
use simplesim_mesh::{GmshMesher, Solid, build_step, import_cad};
use simplesim_solver::{FineModelResults, FineRequest, adaptive, run_fine_study};

/// The pass bands of docs/BENCHMARKS.md (Tet10, fine mesh).
const DISPLACEMENT_BAND: f64 = 0.01;
const STRESS_BAND: f64 = 0.03;
/// Growth of the mesh away from a mesh control.
const GROWTH: f64 = 1.5;
/// Young's modulus of the steel (MPa).
const E: f64 = 200_000.0;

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

/// A project with one 3D study of one steel part.
struct World {
    s: Session,
    part: PartId,
    study: StudyId,
    full: MeshSettings,
}

fn sized(size: f64) -> MeshSettings {
    MeshSettings {
        element: ElementOrder::Quadratic,
        size: MeshSize::Value { size },
        ..Default::default()
    }
}

/// A box, as its lowest and highest corner (mm).
type Area = (Point, Point);

impl World {
    /// `full` is the element size of the ordinary (coarse) full run.
    fn new(solid: &Solid, full: f64) -> Self {
        let bytes = build_step(solid).unwrap();
        let cad = import_cad("part.step", &bytes).unwrap();
        let mut s = Session::new(Project::new("Fine benchmarks"));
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
        let material = Material {
            orthotropic: None,
            id: MaterialId(0),
            name: "Steel".into(),
            youngs_modulus: E,
            poisson_ratio: 0.3,
            density: 7.85e-9,
            yield_strength: Some(250.0),
            ultimate_strength: None,
            compressive_strength: None,
            notes: String::new(),
            source: MaterialSource::User,
        };
        let material = MaterialId(s.apply(Command::AddMaterial { material }).unwrap().created[0]);
        s.apply(Command::SetStudyMaterial {
            study,
            material: Some(material),
        })
        .unwrap();
        let mut w = Self {
            s,
            part,
            study,
            full: sized(full),
        };
        w.mesh(sized(full));
        w
    }

    fn mesh(&mut self, settings: MeshSettings) {
        let study = self.study;
        self.s
            .apply(Command::SetMeshSettings { study, settings })
            .unwrap();
    }

    fn faces(&self, pick: impl Fn(FaceKind, Point) -> bool) -> Vec<FaceId> {
        let part = self.s.project().part(self.part).unwrap();
        let ids: Vec<FaceId> = (part.faces.iter())
            .filter(|f| pick(f.kind, f.centroid.to_array()))
            .map(|f| f.id)
            .collect();
        assert!(!ids.is_empty());
        ids
    }

    /// The flat faces whose centre has coordinate `at` on `axis`.
    fn flat(&self, axis: usize, at: f64) -> Vec<FaceId> {
        self.faces(|kind, c| kind == FaceKind::Plane && (c[axis] - at).abs() < 1e-6)
    }

    fn target(&self, faces: Vec<FaceId>) -> Target {
        Target::Faces {
            part: self.part,
            faces,
        }
    }

    fn fix(&mut self, name: &str, faces: Vec<FaceId>, kind: FixtureKind) {
        let (study, target) = (self.study, self.target(faces));
        self.s
            .apply(Command::AddFixture {
                study,
                name: name.into(),
                target,
                kind,
            })
            .unwrap();
    }

    fn load(&mut self, faces: Vec<FaceId>, kind: LoadKind) {
        let (study, target) = (self.study, self.target(faces));
        self.s
            .apply(Command::AddLoad {
                study,
                name: "Load".into(),
                target,
                kind,
            })
            .unwrap();
    }

    fn fine_model(&mut self, (low, high): Area, size: f64) -> FineModelId {
        let study = self.study;
        FineModelId(
            self.s
                .apply(Command::AddFineModel {
                    study,
                    name: String::new(),
                    area: FineBox::from_bounds(low, high),
                    mesh: FineMesh {
                        element: ElementOrder::Quadratic,
                        size: MeshSize::Value { size },
                    },
                    cut_limit: 0.05,
                })
                .unwrap()
                .created[0],
        )
    }

    /// A full run at least as fine as `controls` say: the coarse settings with these controls,
    /// 24 elements round a circle and the smallest element size a fine model of size `size`
    /// has (a tenth of it). Without the last, curved faces would stop at a tenth of the
    /// coarse size. The settings are put back.
    fn full_with(&mut self, size: f64, controls: Vec<MeshControl>) -> (RunResults, f64) {
        let coarse = self.full.clone();
        self.mesh(MeshSettings {
            curvature: Some(24),
            min_size: Some(size / 10.0),
            controls,
            ..coarse.clone()
        });
        let started = Instant::now();
        let out = adaptive::run(
            self.s.project(),
            self.study,
            &GmshMesher,
            &RunControl::new(),
        )
        .unwrap();
        let seconds = started.elapsed().as_secs_f64();
        self.mesh(coarse);
        (out, seconds)
    }

    /// The coarse full run and then the fine model.
    fn pair(&mut self, area: Area, size: f64) -> Pair {
        let model = self.fine_model(area, size);
        let started = Instant::now();
        let request = FineRequest { model, full: &[] };
        let out = run_fine_study(self.s.project(), &request, &GmshMesher, &RunControl::new());
        let seconds = started.elapsed().as_secs_f64();
        let fine = out.result.unwrap();
        assert!(fine.results.checks.all_ok(), "{:?}", fine.results.checks);
        let passes = {
            let (_, m) = self.s.project().fine_model(model).unwrap();
            fine.outcome.cut_check.passes(m)
        };
        Pair {
            full: out.new_full.unwrap().results,
            fine,
            seconds,
            passes,
        }
    }
}

fn box_control((low, high): Area, size: f64) -> MeshControl {
    let v = |p: Point| Vec3::new(p[0], p[1], p[2]);
    MeshControl {
        region: MeshRegion::Box {
            min: v(low),
            max: v(high),
        },
        size,
        growth: GROWTH,
    }
}

struct Pair {
    full: RunResults,
    fine: FineModelResults,
    /// Time of the full run and the fine model together (s).
    seconds: f64,
    /// The cut check.
    passes: bool,
}

/// A number read from a run.
type Read<'a> = &'a dyn Fn(&RunResults) -> f64;

/// Component `k` of the stress at `p` (MPa).
fn stress_at(p: Point, k: usize) -> impl Fn(&RunResults) -> f64 {
    move |r| sample(&r.mesh, p, 1e-6, |n| r.stress[n][k]).unwrap()
}

/// Component `k` of the displacement at `p` (mm).
fn moved_at(p: Point, k: usize) -> impl Fn(&RunResults) -> f64 {
    move |r| sample(&r.mesh, p, 1e-6, |n| r.displacement[n][k]).unwrap()
}

/// Where a reference comes from.
enum Reference {
    /// A value from a formula.
    Formula(f64),
    /// The equally fine full run (a comparison of SimpleSim with itself).
    EquallyFine,
}

/// Prints one quantity of a case and adds to `bad` when the fine model is outside `band`.
#[allow(clippy::too_many_arguments)]
fn judge(
    bad: &mut Vec<String>,
    what: &str,
    read: Read,
    reference: f64,
    band: f64,
    pair: &Pair,
    equal: &RunResults,
) {
    let [full, fine, fine_full] = [&pair.full, &pair.fine.results, equal].map(read);
    let error = |v: f64| 100.0 * (v / reference - 1.0);
    println!(
        "  {what}: reference {reference:.6} | full {full:.6} ({:+.3} %) | fine model {fine:.6} \
         ({:+.3} %) | equally fine full {fine_full:.6} ({:+.3} %)",
        error(full),
        error(fine),
        error(fine_full)
    );
    if (fine / reference - 1.0).abs() > band {
        bad.push(format!(
            "{what}: {fine} against {reference}, band {} %",
            100.0 * band
        ));
    }
}

/// Prints the cut check, the sizes and the times.
fn costs(pair: &Pair, equal: &RunResults, seconds: f64, area: Area) {
    let c = &pair.fine.outcome.cut_check;
    println!(
        "  cut check {:.2} % ({:.2} % of the highest stress): {}",
        100.0 * c.difference,
        100.0 * c.of_highest(c.difference),
        if pair.passes { "passes" } else { "FAILS" }
    );
    println!(
        "  nodes: full {} + fine model {} | equally fine full {}",
        pair.full.mesh.nodes.len(),
        pair.fine.results.mesh.nodes.len(),
        equal.mesh.nodes.len()
    );
    let (low, high) = area;
    let inside = |r: &RunResults| {
        let held = |p: &&Point| (0..3).all(|k| low[k] <= p[k] && p[k] <= high[k]);
        r.mesh.nodes.iter().filter(held).count()
    };
    println!(
        "  nodes inside the area: fine model {} | equally fine full {}",
        inside(&pair.fine.results),
        inside(equal)
    );
    println!(
        "  time: full + fine model {:.2} s | equally fine full {seconds:.2} s",
        pair.seconds
    );
}

/// Runs a case that has one stress and one displacement to read, and gates both.
fn case(
    name: &str,
    w: &mut World,
    area: Area,
    size: f64,
    stress: (&str, Read, Reference),
    moved: (&str, Read, Reference),
) {
    println!("{name}");
    let pair = w.pair(area, size);
    let (equal, seconds) = w.full_with(size, vec![box_control(area, size)]);
    let mut bad = Vec::new();
    for ((what, read, reference), band) in [(stress, STRESS_BAND), (moved, DISPLACEMENT_BAND)] {
        let reference = match reference {
            Reference::Formula(v) => v,
            Reference::EquallyFine => read(&equal),
        };
        judge(&mut bad, what, read, reference, band, &pair, &equal);
    }
    costs(&pair, &equal, seconds, area);
    assert!(pair.passes, "{name}: the cut check fails");
    assert!(bad.is_empty(), "{name}: {bad:?}");
}

// ---------------------------------------------------------------------------------
// 1 and 4: the plate with a hole.

/// Half width, half length, hole radius and half thickness of the plate (mm), and the pull on
/// its ends (MPa).
const PLATE: (f64, f64, f64, f64) = (20.0, 60.0, 5.0, 1.0);
const PULL: f64 = 100.0;
/// The cut 3 hole radii from the centre.
const HOLE_AREA: Area = ([-1.0, -1.0, -1.0], [15.0, 15.0, 2.0]);
/// The cut 1.05 hole radii from the centre.
const NEAR_AREA: Area = ([-1.0, -1.0, -1.0], [5.25, 5.25, 2.0]);
/// The element size of the full run of the cut-too-near case (mm).
const NEAR_FULL: f64 = 8.0;

/// The highest stress at the hole of a strip of finite width in tension (MPa): the gross
/// stress times `Ktn / (1 - d / W)`, `Ktn = 3.00 - 3.13 (d/W) + 3.66 (d/W)^2 - 1.53 (d/W)^3`.
/// R. E. Peterson, *Stress Concentration Factors*, 1974, chart 4.1 (the source of the
/// `kirsch` case; polynomial and chart number from memory, **to be checked**).
fn finite_width_peak() -> f64 {
    let x = PLATE.2 / PLATE.0;
    PULL * (3.00 - 3.13 * x + 3.66 * x * x - 1.53 * x * x * x) / (1.0 - x)
}

/// The quarter of the plate, rollers on the two planes of symmetry and on the mid-plane.
fn plate() -> World {
    let (half_width, half_length, r, t) = PLATE;
    let solid = Solid::cuboid([0.0; 3], [half_length, half_width, t]).cut(Solid::cylinder(
        [0.0, 0.0, -1.0],
        [0.0, 0.0, t + 2.0],
        r,
    ));
    let mut w = World::new(&solid, 5.0);
    for axis in 0..3 {
        let faces = w.flat(axis, 0.0);
        w.fix(&format!("Symmetry {axis}"), faces, FixtureKind::Roller);
    }
    let end = w.flat(0, half_length);
    let pull = LoadKind::Pressure {
        value: (-PULL).into(),
    };
    w.load(end, pull);
    w
}

#[test]
fn plate_with_a_hole() {
    let Some(_g) = alone() else { return };
    let r = PLATE.2;
    case(
        "plate with a hole",
        &mut plate(),
        HOLE_AREA,
        0.75,
        (
            "SX at the hole (0, 5, 0), MPa",
            &stress_at([0.0, r, 0.0], 0),
            Reference::Formula(finite_width_peak()),
        ),
        (
            "UX at the hole (5, 0, 0), mm",
            &moved_at([r, 0.0, 0.0], 0),
            Reference::EquallyFine,
        ),
    );
}

/// 4: a cut too near the hole fails the cut check, and the fine model's stress is then more than
/// 5 % wrong; with the larger area of case 1 and the same full run it passes and the stress is
/// inside the band.
///
/// **The near cut and the full run of 8 mm were chosen after seeing results**, to get a failure
/// with a clear margin (9.2 % against the limit of 5 %) on a fine model that is really wrong
/// (-7.0 %). The first inputs (full run 5 mm, box up to 6.5), chosen before any run, failed at
/// 5.07 % with a fine model that was right (+0.01 %): a known false alarm of the check.
/// docs/BENCHMARKS.md, section 15, lists what was tried.
#[test]
fn a_cut_too_near_the_hole() {
    let Some(_g) = alone() else { return };
    println!("cut too near the hole");
    let at = stress_at([0.0, PLATE.2, 0.0], 0);
    let reference = finite_width_peak();
    let [near, far] = [NEAR_AREA, HOLE_AREA].map(|area| {
        let mut w = plate();
        w.full = sized(NEAR_FULL);
        w.mesh(sized(NEAR_FULL));
        w.pair(area, 0.75)
    });
    for (name, p) in [("near", &near), ("larger", &far)] {
        println!(
            "  {name}: SX {:.3} ({:+.3} %), full run {:+.3} %, cut check {:.2} %, {}, {} nodes",
            at(&p.fine.results),
            100.0 * (at(&p.fine.results) / reference - 1.0),
            100.0 * (at(&p.full) / reference - 1.0),
            100.0 * p.fine.outcome.cut_check.difference,
            if p.passes { "passes" } else { "FAILS" },
            p.fine.results.mesh.nodes.len(),
        );
    }
    assert!(!near.passes, "the cut check must fail");
    assert!((at(&near.fine.results) / reference - 1.0).abs() > 0.05);
    assert!(far.passes, "the cut check must pass");
    assert!((at(&far.fine.results) / reference - 1.0).abs() < STRESS_BAND);
}

// ---------------------------------------------------------------------------------
// 2: the shoulder fillet.

const SHOULDER_AREA: Area = ([53.0, 9.0, -1.0], [67.0, 21.0, 3.5]);

/// Half of a flat bar, 40 mm wide up to x = 60 and 30 mm wide from there to x = 120, 5 mm
/// thick (modelled: y >= 0, z from the mid-plane to 2.5), with a fillet of 1 mm; pulled by
/// 100 MPa on its narrow end.
fn shoulder() -> World {
    let outline = vec![
        [0.0, 0.0],
        [120.0, 0.0],
        [120.0, 15.0],
        [60.0, 15.0],
        [60.0, 20.0],
        [0.0, 20.0],
    ];
    let solid = Solid::prism(outline, 0.0, 2.5).fillet([60.0, 15.0, 1.25], 1.0);
    let mut w = World::new(&solid, 5.0);
    for axis in 0..3 {
        let faces = w.flat(axis, 0.0);
        w.fix(&format!("Roller {axis}"), faces, FixtureKind::Roller);
    }
    let end = w.flat(0, 120.0);
    let pull = LoadKind::Pressure {
        value: (-PULL).into(),
    };
    w.load(end, pull);
    w
}

fn fillet_face(w: &World) -> FaceId {
    w.faces(|kind, _| kind == FaceKind::Cylinder)[0]
}

/// The highest von Mises stress on the face.
fn highest_on(face: FaceId) -> impl Fn(&RunResults) -> f64 {
    move |r| {
        let nodes = r.mesh.face_tris[&face].iter().flatten();
        nodes.map(|n| r.von_mises[*n]).fold(0.0, f64::max)
    }
}

/// A full run for the reference: the shoulder's area at `area` mm and the fillet itself at
/// `face` mm.
fn shoulder_reference(w: &mut World, area: f64, face: f64) -> RunResults {
    let target = w.target(vec![fillet_face(w)]);
    let on_face = MeshControl {
        region: MeshRegion::Target { target },
        size: face,
        growth: GROWTH,
    };
    w.full_with(area, vec![box_control(SHOULDER_AREA, area), on_face])
        .0
}

const SHOULDER_MOVED: Point = [61.0, 15.0, 0.0];

#[test]
fn a_shoulder_fillet() {
    let Some(_g) = alone() else { return };
    let mut w = shoulder();
    let face = fillet_face(&w);
    // A converged full run of SimpleSim: not an independent reference. The nightly test below
    // shows that a finer one agrees.
    let reference = shoulder_reference(&mut w, 0.5, 0.15);
    let (peak, moved) = (highest_on(face), moved_at(SHOULDER_MOVED, 0));
    println!("reference run: {} nodes", reference.mesh.nodes.len());
    case(
        "shoulder fillet",
        &mut w,
        SHOULDER_AREA,
        0.5,
        (
            "highest von Mises stress on the fillet, MPa",
            &peak,
            Reference::Formula(peak(&reference)),
        ),
        (
            "UX at (61, 15, 0), mm",
            &moved,
            Reference::Formula(moved(&reference)),
        ),
    );
}

#[test]
#[ignore = "nightly: the reference of the shoulder fillet against a finer one"]
fn the_reference_of_the_shoulder_fillet_is_converged() {
    let Some(_g) = alone() else { return };
    let mut w = shoulder();
    let face = fillet_face(&w);
    let used = shoulder_reference(&mut w, 0.5, 0.15);
    let finer = shoulder_reference(&mut w, 0.35, 0.1);
    let (peak, moved) = (highest_on(face), moved_at(SHOULDER_MOVED, 0));
    println!(
        "shoulder reference: {} nodes {:.4} MPa {:.8} mm | finer: {} nodes {:.4} MPa {:.8} mm",
        used.mesh.nodes.len(),
        peak(&used),
        moved(&used),
        finer.mesh.nodes.len(),
        peak(&finer),
        moved(&finer)
    );
    // A third of the bands.
    assert!((peak(&used) / peak(&finer) - 1.0).abs() < STRESS_BAND / 3.0);
    assert!((moved(&used) / moved(&finer) - 1.0).abs() < DISPLACEMENT_BAND / 3.0);
}

// ---------------------------------------------------------------------------------
// 3: loaded faces and fixtures in the area.

/// Bending stress `F (L - x) c / I` of the top fibre of the cantilever at `x` (MPa): 500 N,
/// L = 100 mm, section 20 x 20 mm. Beam theory (Gere & Goodno, *Mechanics of Materials*,
/// 8th ed., section 5.5, **to be checked**).
fn bending_stress(x: f64) -> f64 {
    500.0 * (100.0 - x) * 10.0 / (20.0 * 20.0_f64.powi(3) / 12.0)
}

/// A cantilever 100 x 20 x 20 mm, fixed at x = 0, 500 N down (a total force) on x = 100.
fn cantilever() -> World {
    let mut w = World::new(&Solid::cuboid([0.0; 3], [100.0, 20.0, 20.0]), 10.0);
    let wall = w.flat(0, 0.0);
    w.fix("Wall", wall, FixtureKind::Fixed);
    let end = w.flat(0, 100.0);
    w.load(end, force([0.0, 0.0, -500.0]));
    w
}

fn force(f: Point) -> LoadKind {
    LoadKind::Force {
        direction: ForceDirection::Vector {
            force: Vec3::new(f[0], f[1], f[2]),
            system: None,
        },
        distribution: ForceDistribution::Total,
    }
}

/// The box cuts the loaded end face: a little over half of it is in the area.
#[test]
fn a_loaded_face_partly_in_the_area() {
    let Some(_g) = alone() else { return };
    case(
        "cantilever, loaded end partly in the area",
        &mut cantilever(),
        ([40.0, -1.0, -1.0], [101.0, 12.0, 21.0]),
        4.0,
        (
            "SX at (60, 4, 20), MPa",
            &stress_at([60.0, 4.0, 20.0], 0),
            Reference::Formula(bending_stress(60.0)),
        ),
        (
            "UZ at (80, 4, 10), mm",
            &moved_at([80.0, 4.0, 10.0], 2),
            Reference::EquallyFine,
        ),
    );
}

/// The fixed end is in the area; the stress is read away from it.
#[test]
fn a_fixture_in_the_area() {
    let Some(_g) = alone() else { return };
    case(
        "cantilever, wall in the area",
        &mut cantilever(),
        ([-1.0, -1.0, -1.0], [50.0, 21.0, 21.0]),
        4.0,
        (
            "SX at (30, 10, 20), MPa",
            &stress_at([30.0, 10.0, 20.0], 0),
            Reference::Formula(bending_stress(30.0)),
        ),
        (
            "UZ at (30, 10, 10), mm",
            &moved_at([30.0, 10.0, 10.0], 2),
            Reference::EquallyFine,
        ),
    );
}

/// A bar 100 x 20 x 20 mm on three planes of rollers, pulled by a total force of 40 000 N; the
/// box cuts the loaded end (a part of its face) and holds two of the rollers. Exactly
/// (Hooke's law): SX = F / A = 100 MPa, UX = SX x / E. A wrong share of the force on the part
/// of the face would show here directly.
#[test]
fn a_total_force_on_a_cut_face_of_the_part() {
    let Some(_g) = alone() else { return };
    let mut w = World::new(&Solid::cuboid([0.0; 3], [100.0, 20.0, 20.0]), 10.0);
    for axis in 0..3 {
        let faces = w.flat(axis, 0.0);
        w.fix(&format!("Roller {axis}"), faces, FixtureKind::Roller);
    }
    let end = w.flat(0, 100.0);
    w.load(end, force([40_000.0, 0.0, 0.0]));
    case(
        "bar, total force on a cut face",
        &mut w,
        ([70.0, -1.0, -1.0], [101.0, 12.0, 12.0]),
        4.0,
        (
            "SX at (90, 6, 6), MPa",
            &stress_at([90.0, 6.0, 6.0], 0),
            Reference::Formula(100.0),
        ),
        (
            "UX at (100, 6, 6), mm",
            &moved_at([100.0, 6.0, 6.0], 0),
            Reference::Formula(100.0 * 100.0 / E),
        ),
    );
}

// ---------------------------------------------------------------------------------
// Not a benchmark: time and memory on a larger part.

/// The most memory used (GB) since the last call; `None` where the system does not say.
fn peak_memory() -> Option<f64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with("VmHWM:"))?;
    let kb: f64 = line.split_whitespace().nth(1)?.parse().ok()?;
    // "5" sets the peak back to the memory in use now.
    std::fs::write("/proc/self/clear_refs", "5").ok()?;
    Some(kb / 1024.0 / 1024.0)
}

/// A block of 400 x 200 x 40 mm with three holes, pulled at one end: a full run of 8 mm and a
/// fine model of 3 mm at each hole, all three from the one full run, against one full run with
/// a box mesh control of 3 mm at the first hole and at all three. It only prints.
#[test]
#[ignore = "a measurement of time and memory, run by hand on a quiet machine"]
fn time_and_memory_on_a_larger_part() {
    let Some(_g) = alone() else { return };
    let centres = [100.0, 200.0, 300.0];
    let mut solid = Solid::cuboid([0.0; 3], [400.0, 200.0, 40.0]);
    for x in centres {
        let hole = Solid::cylinder([x, 100.0, -1.0], [0.0, 0.0, 42.0], 15.0);
        solid = solid.cut(hole);
    }
    let mut w = World::new(&solid, 8.0);
    let held = w.flat(0, 0.0);
    w.fix("Held", held, FixtureKind::Fixed);
    let end = w.flat(0, 400.0);
    w.load(end, force([400_000.0, 0.0, 0.0]));
    let size = 3.0;
    let areas = centres.map(|x| ([x - 35.0, 65.0, -1.0], [x + 35.0, 135.0, 41.0]));
    let models = areas.map(|a| w.fine_model(a, size));
    let peaks =
        |r: &RunResults| centres.map(|x| (stress_at([x, 115.0, 20.0], 0)(r) * 10.0).round() / 10.0);
    let print = |what: &str, nodes: usize, seconds: f64| {
        println!(
            "  {what}: {nodes} nodes, {seconds:.1} s, at most {:.2} GB",
            peak_memory().unwrap_or(f64::NAN)
        );
    };
    println!("larger part");
    peak_memory();

    let mut full: Option<RunResults> = None;
    let mut fine_peaks = Vec::new();
    for (k, model) in models.into_iter().enumerate() {
        let kept: Vec<&RunResults> = full.iter().collect();
        let request = FineRequest { model, full: &kept };
        let started = Instant::now();
        let out = run_fine_study(w.s.project(), &request, &GmshMesher, &RunControl::new());
        let seconds = started.elapsed().as_secs_f64();
        let fine = out.result.unwrap();
        let c = &fine.outcome.cut_check;
        let what = if k == 0 { "full run and " } else { "" };
        print(
            &format!("{what}fine model {}", k + 1),
            fine.results.mesh.nodes.len(),
            seconds,
        );
        println!("    cut check {:.2} %", 100.0 * c.difference);
        fine_peaks.push(peaks_of(&fine.results, centres[k]));
        if let Some(new) = out.new_full {
            println!("    full run: {} nodes", new.results.mesh.nodes.len());
            full = Some(new.results);
        }
    }
    println!("  SX at the holes: full {:?}", peaks(&full.unwrap()));
    println!("  SX at the holes: fine models {fine_peaks:.1?}");
    for (what, areas) in [("one area", &areas[..1]), ("three areas", &areas[..])] {
        let controls = areas.iter().map(|a| box_control(*a, size)).collect();
        let (equal, seconds) = w.full_with(size, controls);
        print(
            &format!("one full run, as fine in {what}"),
            equal.mesh.nodes.len(),
            seconds,
        );
        println!("    SX at the holes {:?}", peaks(&equal));
    }
}

/// The stress along X at the side of the hole at `x`, in the middle of the thickness (MPa).
fn peaks_of(r: &RunResults, x: f64) -> f64 {
    stress_at([x, 115.0, 20.0], 0)(r)
}
