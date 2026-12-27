//! Studies with shells and frames of beams, run the way the program runs them (0.9.6, issues
//! #364 and #365): a project made with commands, Gmsh's mesh and `simplesim_solver::adaptive::run`.
//! Every reference value is derived where it is used, or is in the benchmark suite with its
//! source; docs/BENCHMARKS.md, section 16, lists the cases with their results.
//!
//! "Round-off" below is a relative 1e-8, as in the tests of assemblies.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod adaptive;
mod bars;
mod buried_ends;
mod coarse_tees;
mod connectors;
mod corner_joints;
mod covered_area;
mod design;
mod draft_folds;
mod estimate;
mod folds;
mod foot;
mod frames;
mod holes;
mod joints;
mod leaving_walls;
mod limits;
mod limits_solids;
mod loads;
mod mixed;
mod pressure;
mod real_side;
mod refused;
mod sheet_corners;
mod sheets;
mod sunk_sheets;
mod warping;

use simplesim_core::cross_section::SectionShape;
use simplesim_core::run::{Point, RunControl, RunResults};
use simplesim_core::shell::SurfacePosition;
use simplesim_core::thin_results::{
    BeamResult, FrameResult, SheetSide, SheetValue, ShellResult, ThinResults,
};
use simplesim_core::*;
use simplesim_mesh::testing::cad_of_script;
use simplesim_mesh::{
    GmshMesher, apply_with_joints, is_available, new_bodies, pick_shell, read_cad,
};
use simplesim_solver::RunError;

/// See the text of this file.
const ROUND_OFF: f64 = 1e-8;
/// Steel in all tests that do not say otherwise.
const E: f64 = 210_000.0;
const NU: f64 = 0.3;

fn gmsh() -> bool {
    if is_available() {
        return true;
    }
    assert!(
        std::env::var("SIMPLESIM_REQUIRE_GMSH").is_err(),
        "Gmsh is required but was not found"
    );
    eprintln!("skipped: Gmsh is not available");
    false
}

fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|k| a[k] - b[k])
}
fn norm(a: Point) -> f64 {
    a.iter().map(|v| v * v).sum::<f64>().sqrt()
}

/// Prints the error in % of `scale` and checks it.
#[track_caller]
fn within(what: &str, got: f64, want: f64, scale: f64, percent: f64) {
    let error = 100.0 * (got - want) / scale.abs();
    println!("{what}: {got:.6e}, reference {want:.6e}: {error:+.4} % (limit {percent} %)");
    assert!(
        error.abs() <= percent,
        "{what}: {got} instead of {want}: {error} %"
    );
}

/// The same against the size of the reference.
#[track_caller]
fn near(what: &str, got: f64, want: f64, percent: f64) {
    within(what, got, want, want, percent);
}

/// The checks that the program shows with every result, with its own limits.
#[track_caller]
fn solved(r: &RunResults) {
    let c = &r.checks;
    let moments = c.moment_balance.as_ref().map(|m| m.imbalance());
    println!(
        "residual {:.1e}, forces {:.1e}, moments {moments:?}",
        c.residual, c.force_balance
    );
    assert!(c.residual <= 1e-6 && c.force_balance <= 1e-6 && moments.is_none_or(|m| m <= 1e-6));
}

/// Three numbers to round-off of `scale`.
#[track_caller]
fn same3(what: &str, got: Point, want: Point, scale: f64) {
    let off = norm(sub(got, want)) / scale;
    assert!(
        off <= ROUND_OFF,
        "{what}: {got:?} instead of {want:?} ({off:e})"
    );
}

fn vec3(v: Point) -> Vec3 {
    Vec3::new(v[0], v[1], v[2])
}

/// A project with one 3D study.
#[derive(Clone)]
struct Model {
    s: std::rc::Rc<std::cell::RefCell<Session>>,
    study: StudyId,
}

impl Model {
    fn new() -> Self {
        let mut s = Session::new(Project::new("t"));
        let new = Command::NewStudy {
            name: "Static".into(),
            dimension: Dimension::Solid3d,
            part: None,
            section: None,
        };
        let study = StudyId(s.apply(new).unwrap().created[0]);
        let out = Self {
            s: std::rc::Rc::new(std::cell::RefCell::new(s)),
            study,
        };
        let steel = out.material("Steel", E, NU);
        out.ok(Command::SetStudyMaterial {
            study,
            material: Some(steel),
        });
        out
    }

    fn project(&self) -> Project {
        self.s.borrow().project().clone()
    }

    /// Applies a command as every front end does, with the joints kept up to date.
    fn ok(&self, c: Command) -> Vec<u64> {
        let (out, problems) = apply_with_joints(&mut self.s.borrow_mut(), vec![c]).unwrap();
        assert!(problems.is_empty(), "{problems:?}");
        out.into_iter().flat_map(|o| o.created).collect()
    }

    fn material(&self, name: &str, e: f64, nu: f64) -> MaterialId {
        let material = Material {
            id: MaterialId(0),
            name: name.into(),
            youngs_modulus: e,
            poisson_ratio: nu,
            density: 7.85e-9,
            yield_strength: Some(355.0),
            ultimate_strength: None,
            compressive_strength: None,
            notes: String::new(),
            source: MaterialSource::User,
            orthotropic: None,
        };
        MaterialId(self.ok(Command::AddMaterial { material })[0])
    }

    /// The solid of a script, as a part.
    fn solid(&self, name: &str, script: &str) -> PartId {
        let file = format!("{name}.step");
        let bytes = cad_of_script(script, "step").unwrap();
        let cad = read_cad(&file, &bytes).unwrap();
        let ticked: Vec<u32> = cad.bodies.iter().map(|b| b.index).collect();
        let bodies = new_bodies(&self.project(), &file, &cad.bodies, &ticked);
        self.part(Command::AddBodies {
            step: StepFile::new(file, bytes),
            bodies,
            studies: vec![self.study],
        })
    }

    /// The surfaces of a script as a shell with this thickness.
    fn surface(&self, name: &str, script: &str, thickness: f64) -> PartId {
        let file = format!("{name}.step");
        let bytes = cad_of_script(script, "step").unwrap();
        let cad = read_cad(&file, &bytes).unwrap();
        let step = StepFile::new(file, bytes.clone());
        let part = self.part(cad.surfaces.unwrap().add_part(name, step, vec![self.study]));
        self.sheet(part, |f| f.typed = Some(thickness));
        part
    }

    fn part(&self, c: Command) -> PartId {
        let created = self.ok(c);
        let p = self.project();
        let parts: Vec<PartId> = (created.into_iter().map(PartId))
            .filter(|id| p.part(*id).is_some())
            .collect();
        assert_eq!(parts.len(), 1);
        parts[0]
    }

    /// Changes every face of a shell.
    fn sheet(&self, part: PartId, change: impl Fn(&mut ShellFace)) {
        let mut shell = self.project().part(part).unwrap().shell.clone().unwrap();
        shell.faces.iter_mut().for_each(change);
        self.ok(Command::SetPartShell {
            part,
            faces: shell.faces,
            edges: shell.edges,
        });
    }

    fn position(&self, part: PartId, position: SurfacePosition) {
        self.sheet(part, |f| f.position = Some(position));
    }

    /// Makes a shell of picked faces of a thin solid, with the measured thickness.
    fn shell_of(&self, part: PartId, faces: &[FaceId]) {
        let p = self.project();
        let picked = pick_shell(
            p.part(part).unwrap(),
            faces,
            DisplayUnits::default(),
            &RunControl::default(),
        )
        .unwrap();
        self.ok(Command::SetPartShell {
            part,
            faces: picked.faces,
            edges: picked.edges,
        });
    }

    /// The faces of a part (of its shell, if it is one) that `is` accepts.
    fn face_ids(&self, part: PartId, is: impl Fn(&Face) -> bool) -> Vec<FaceId> {
        let p = self.project();
        let p = p.part(part).unwrap();
        let in_shell = |f: &Face| p.shell.as_ref().is_none_or(|s| s.face(f.id).is_some());
        let found: Vec<FaceId> = p
            .faces
            .iter()
            .filter(|f| in_shell(f) && is(f))
            .map(|f| f.id)
            .collect();
        assert!(!found.is_empty(), "no such face: {:#?}", p.faces);
        found
    }

    fn faces(&self, part: PartId, is: impl Fn(&Face) -> bool) -> Target {
        Target::Faces {
            part,
            faces: self.face_ids(part, is),
        }
    }

    /// The edges of a part whose ends and middle `is` accepts.
    fn edges(&self, part: PartId, is: impl Fn(Point) -> bool) -> Target {
        let p = self.project();
        let p = p.part(part).unwrap();
        let on = |e: &&PartEdge| {
            let in_shell = p.shell.as_ref().is_none_or(|s| s.has_edge(e.id));
            in_shell
                && [e.start, e.end, e.midpoint]
                    .iter()
                    .all(|x| is(x.to_array()))
        };
        let edges: Vec<PartEdgeId> = p.edges.iter().filter(on).map(|e| e.id).collect();
        assert!(!edges.is_empty(), "no such edge: {:#?}", p.edges);
        Target::PartEdges { part, edges }
    }

    fn fix(&self, target: Target, kind: FixtureKind) -> FixtureId {
        let count = self.project().fixture_cells[0].fixtures.len();
        FixtureId(
            self.ok(Command::AddFixture {
                study: self.study,
                name: format!("Fixture {}", count + 1),
                target,
                kind,
            })[0],
        )
    }

    /// Movements held at zero; the turns stay free.
    fn hold(&self, target: Target, [x, y, z]: [bool; 3]) -> FixtureId {
        let at = |held: bool| held.then_some(0.0);
        self.fix(
            target,
            FixtureKind::Displacement {
                x: at(x),
                y: at(y),
                z: at(z),
                system: None,
            },
        )
    }

    fn load(&self, target: Target, kind: LoadKind) -> LoadId {
        let count = self.project().load_cells[0].loads.len();
        LoadId(
            self.ok(Command::AddLoad {
                study: self.study,
                name: format!("Load {}", count + 1),
                target,
                kind,
            })[0],
        )
    }

    fn force(&self, target: Target, f: Point) -> LoadId {
        self.load(target, force(f))
    }

    fn pressure(&self, target: Target, value: f64) -> LoadId {
        let value = Magnitude::Value(value);
        self.load(target, LoadKind::Pressure { value })
    }

    /// An even pressure (MPa) that acts on the drawn surface itself, as theories of thin sheets have it: a
    /// force of p times its area, square to it. A pressure would act on the real side, with the thickness.
    fn pressure_on_the_middle(&self, target: Target, value: f64) -> LoadId {
        let Target::Faces { part, faces } = &target else {
            panic!("not on faces");
        };
        let project = self.project();
        let all = &project.part(*part).unwrap().faces;
        let area: f64 = all
            .iter()
            .filter(|f| faces.contains(&f.id))
            .map(|f| f.area)
            .sum();
        let direction = ForceDirection::Normal {
            magnitude: value * area,
        };
        let distribution = ForceDistribution::Total;
        self.load(
            target,
            LoadKind::Force {
                direction,
                distribution,
            },
        )
    }

    /// Changes a pressure (MPa).
    fn set_pressure(&self, id: LoadId, value: f64) {
        let value = Magnitude::Value(value);
        let project = self.project();
        let mut all = project.load_cells.iter().flat_map(|c| &c.loads);
        let load = all.find(|l| l.id == id).unwrap();
        self.ok(Command::UpdateLoad {
            id,
            name: load.name.clone(),
            target: load.target.clone(),
            kind: LoadKind::Pressure { value },
        });
    }

    fn mesh(&self, change: impl Fn(&mut MeshSettings)) {
        let mut settings = self.project().mesh_cells[0].settings.clone();
        change(&mut settings);
        self.ok(Command::SetMeshSettings {
            study: self.study,
            settings,
        });
    }

    fn size(&self, size: f64) {
        self.mesh(|m| m.size = MeshSize::Value { size });
    }

    fn section(&self, name: &str, shape: SectionShape) -> CrossSectionId {
        let name = name.into();
        CrossSectionId(self.ok(Command::AddCrossSection { name, shape })[0])
    }

    /// A frame of points, numbered from 1, and beams, numbered from 1.
    fn frame(&self, name: &str, points: &[Point], beams: Vec<Beam>) -> FrameId {
        let points = (points.iter().zip(1..))
            .map(|(p, id)| BeamPoint {
                id: BeamPointId(id),
                position: vec3(*p),
            })
            .collect();
        FrameId(
            self.ok(Command::AddFrame {
                name: name.into(),
                points,
                beams,
                source: None,
                studies: vec![self.study],
            })[0],
        )
    }

    fn joints(&self) -> Vec<simplesim_core::assembly::Joint> {
        let p = self.project();
        p.study(self.study).unwrap().assembly.joints.clone()
    }

    fn try_run(&self) -> Result<RunResults, RunError> {
        let p = self.project();
        assert!(p.validate().is_empty(), "{:?}", p.validate());
        simplesim_solver::adaptive::run(&p, self.study, &GmshMesher, &RunControl::new())
    }

    /// Runs it and checks what must hold in every study: forces and moments in balance.
    fn run(&self) -> RunResults {
        let r = self.try_run().unwrap();
        let c = &r.checks;
        assert!(c.residual < ROUND_OFF, "residual {:e}", c.residual);
        assert!(c.force_balance < ROUND_OFF, "forces {:e}", c.force_balance);
        let m = c.moment_balance.unwrap().imbalance();
        assert!(m < ROUND_OFF, "moments {m:e}");
        let mut sum = [0.0; 3];
        for x in &r.reactions {
            (0..3).for_each(|k| sum[k] += x.force[k]);
        }
        // Not the soft springs and the inertia, which are in the total only.
        let scale = norm(r.applied_total);
        if scale > 1e-3 && c.free_parts.is_none() {
            same3("reactions add up", sum, r.reaction_total, scale);
        }
        r
    }

    /// The text of the refusal.
    fn refused(&self) -> String {
        self.try_run().unwrap_err().to_string()
    }
}

fn force(f: Point) -> LoadKind {
    LoadKind::Force {
        direction: ForceDirection::Vector {
            force: vec3(f),
            system: None,
        },
        distribution: ForceDistribution::Total,
    }
}

fn torque(value: f64, origin: Point, direction: Point) -> LoadKind {
    LoadKind::Torque {
        value,
        axis: Axis {
            origin: vec3(origin),
            direction: vec3(direction),
        },
    }
}

fn beam(id: u32, a: u32, b: u32, section: CrossSectionId) -> Beam {
    Beam {
        section: Some(section),
        ..Beam::new(BeamId(id), BeamPointId(a), BeamPointId(b))
    }
}

/// The same with hinges at both ends.
fn rod(id: u32, a: u32, b: u32, section: CrossSectionId) -> Beam {
    Beam {
        hinge_a: true,
        hinge_b: true,
        ..beam(id, a, b, section)
    }
}

fn points(frame: FrameId, points: &[u32]) -> Target {
    Target::BeamPoints {
        frame,
        points: points.iter().map(|p| BeamPointId(*p)).collect(),
    }
}

fn beams(frame: FrameId, beams: &[u32]) -> Target {
    Target::Beams {
        frame,
        beams: beams.iter().map(|b| BeamId(*b)).collect(),
    }
}

fn thin(r: &RunResults) -> &ThinResults {
    r.thin.as_deref().unwrap()
}

fn frame_of(r: &RunResults) -> &FrameResult {
    &thin(r).frames[0]
}

fn beam_of(r: &RunResults, id: u32) -> &BeamResult {
    frame_of(r).beam(BeamId(id)).unwrap()
}

fn shell_of(r: &RunResults) -> &ShellResult {
    &thin(r).shells[0]
}

/// The node at a point of a frame.
fn node_at(r: &RunResults, point: u32) -> usize {
    r.mesh.beams.frames[0].points[&BeamPointId(point)]
}

/// The mesh node nearest to a place.
fn nearest(r: &RunResults, x: Point) -> usize {
    let far = |n: &usize| norm(sub(r.mesh.nodes[*n], x));
    (0..r.mesh.nodes.len())
        .min_by(|a, b| far(a).total_cmp(&far(b)))
        .unwrap()
}
