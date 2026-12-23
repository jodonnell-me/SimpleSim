//! Benchmarks of studies with several parts and connectors (0.9.4, issues #340 to #345):
//! real solids, meshed by Gmsh and run the way the program runs them. Every reference value
//! is derived where it is used; docs/BENCHMARKS.md lists the cases with their results.
//!
//! "Round-off" below is a relative 1e-8: the equations are solved in double precision
//! (1e-16) and their condition number for these small models is at most about 1e7, with a
//! margin of 10.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod adaptive;
mod bolts;
mod bonded;
mod contact;
mod links;
mod pins;
mod sliding;
mod turned;

use simplesim_core::adaptive::{AssemblyToMesh, SizeField, StudyMesher};
use simplesim_core::assembly::{Connector, ConnectorKind, JointKind, RigidLink, Spring};
use simplesim_core::assembly_results::AssemblyResults;
use simplesim_core::run::{FeMesh, MeshPart, PartKeys, Point, RunControl, RunResults};
use simplesim_core::*;
use simplesim_mesh::{
    GmshMesher, Solid, apply_with_joints, build_step_bodies, is_available, new_bodies, read_bodies,
};
use simplesim_solver::RunError;

/// See the text of this file.
const ROUND_OFF: f64 = 1e-8;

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
fn add(a: Point, b: Point) -> Point {
    std::array::from_fn(|k| a[k] + b[k])
}
fn norm(a: Point) -> f64 {
    a.iter().map(|v| v * v).sum::<f64>().sqrt()
}
fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[track_caller]
fn near(got: f64, want: f64, tolerance: f64, what: &str) {
    println!(
        "{what}: {got} (reference {want}, off by {:.3e})",
        got - want
    );
    assert!(
        (got - want).abs() <= tolerance,
        "{what}: {got} instead of {want} \u{b1} {tolerance}"
    );
}

#[track_caller]
fn near3(got: Point, want: Point, tolerance: f64, what: &str) {
    println!("{what}: {got:?} (reference {want:?})");
    assert!(
        norm(sub(got, want)) <= tolerance,
        "{what}: {got:?} instead of {want:?} \u{b1} {tolerance}"
    );
}

/// A project with one 3D study of some solids.
struct Model {
    p: Project,
    study: StudyId,
}

impl Model {
    /// All parts of steel: E = 210 000 MPa, ν = 0.3. Joints are found.
    fn new(solids: &[Solid]) -> Self {
        let mut s = Session::new(Project::new("t"));
        let new = Command::NewStudy {
            name: "Static".into(),
            dimension: Dimension::Solid3d,
            part: None,
            section: None,
        };
        let study = StudyId(s.apply(new).unwrap().created[0]);
        let bytes = build_step_bodies(solids).unwrap();
        let all = read_bodies("all.step", &bytes).unwrap();
        let ticked: Vec<u32> = all.iter().map(|b| b.index).collect();
        let add = Command::AddBodies {
            step: StepFile::new("all.step", bytes.to_vec()),
            bodies: new_bodies(s.project(), "all.step", &all, &ticked),
            studies: vec![study],
        };
        apply_with_joints(&mut s, vec![add]).unwrap();
        let mut out = Self {
            p: s.project().clone(),
            study,
        };
        let steel = out.material("Steel", 210_000.0, 0.3);
        out.p.material_cells[0].material = Some(steel);
        out.mesh(4.0, ElementOrder::Quadratic);
        out
    }

    fn id(&mut self) -> u64 {
        let id = self.p.next_id;
        self.p.next_id += 1;
        id
    }

    fn material(&mut self, name: &str, e: f64, nu: f64) -> MaterialId {
        let id = MaterialId(self.id());
        self.p.materials.push(Material {
            id,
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
        });
        id
    }

    /// Its own material for part number `part`.
    fn own(&mut self, part: usize, material: MaterialId) {
        let part = self.p.parts[part].id;
        self.p.material_cells[0].own.push(PartMaterial {
            part,
            material,
            orientation: MaterialOrientation::default(),
        });
    }

    fn mesh(&mut self, size: f64, element: ElementOrder) {
        let s = &mut self.p.mesh_cells[0].settings;
        s.size = MeshSize::Value { size };
        s.element = element;
    }

    /// The faces of part `part` that `is` accepts by their centre.
    fn faces(&self, part: usize, is: impl Fn(&Face) -> bool) -> Target {
        let p = &self.p.parts[part];
        let faces: Vec<FaceId> = p.faces.iter().filter(|f| is(f)).map(|f| f.id).collect();
        assert!(!faces.is_empty(), "no such face");
        Target::Faces { part: p.id, faces }
    }

    /// The flat face(s) of a part in the plane where coordinate `axis` is `at`.
    fn plane(&self, part: usize, axis: usize, at: f64) -> Target {
        self.faces(part, |f| {
            let n = f.normal.map_or([0.0; 3], |n| n.to_array());
            f.kind == FaceKind::Plane
                && n[axis].abs() > 0.999
                && (f.centroid.to_array()[axis] - at).abs() < 1e-4
        })
    }

    fn round(&self, part: usize) -> Target {
        self.faces(part, |f| f.kind == FaceKind::Cylinder)
    }

    fn fix(&mut self, target: Target, kind: FixtureKind) {
        let id = FixtureId(self.id());
        let list = &mut self.p.fixture_cells[0].fixtures;
        list.push(Fixture {
            id,
            name: format!("Fixture {}", id.0),
            suppressed: false,
            target,
            kind,
        });
    }

    fn load(&mut self, target: Target, kind: LoadKind) {
        let id = LoadId(self.id());
        let list = &mut self.p.load_cells[0].loads;
        list.push(Load {
            id,
            name: format!("Load {}", id.0),
            suppressed: false,
            target,
            kind,
        });
    }

    fn force(&mut self, target: Target, f: Point) {
        let kind = LoadKind::Force {
            direction: ForceDirection::Vector {
                force: Vec3::new(f[0], f[1], f[2]),
                system: None,
            },
            distribution: ForceDistribution::Total,
        };
        self.load(target, kind);
    }

    fn connect(&mut self, kind: ConnectorKind) {
        let id = ConnectorId(self.id());
        self.p.studies[0].assembly.connectors.push(Connector {
            id,
            name: format!("Connector {}", id.0),
            suppressed: false,
            kind,
        });
    }

    fn joints(&mut self) -> &mut Vec<simplesim_core::assembly::Joint> {
        &mut self.p.studies[0].assembly.joints
    }

    fn all_joints(&mut self, kind: JointKind) {
        for j in self.joints() {
            j.kind = kind;
            j.edited = true;
        }
    }

    fn try_run_with(&self, mesher: &dyn StudyMesher) -> Result<RunResults, RunError> {
        assert!(self.p.validate().is_empty(), "{:?}", self.p.validate());
        simplesim_solver::adaptive::run(&self.p, self.study, mesher, &RunControl::new())
    }

    fn try_run(&self) -> Result<RunResults, RunError> {
        self.try_run_with(&GmshMesher)
    }

    /// Runs it and checks what must hold in every study: forces and moments in balance.
    fn run_with(&self, mesher: &dyn StudyMesher) -> RunResults {
        let r = self.try_run_with(mesher).unwrap();
        balanced(&r);
        r
    }

    fn run(&self) -> RunResults {
        self.run_with(&GmshMesher)
    }
}

fn assembly(r: &RunResults) -> &AssemblyResults {
    r.assembly.as_deref().unwrap()
}

/// Loads and reactions in balance, and every connector by itself, to round-off.
#[track_caller]
fn balanced(r: &RunResults) {
    let c = &r.checks;
    assert!(c.residual < ROUND_OFF, "residual {}", c.residual);
    assert!(c.force_balance < ROUND_OFF, "forces {}", c.force_balance);
    let m = c.moment_balance.unwrap().imbalance();
    assert!(m < ROUND_OFF, "moments {m}");
    for c in r.assembly.iter().flat_map(|a| &a.connectors) {
        let scale: f64 = c.ends.iter().map(|e| norm(e.force)).sum();
        let sum = c.ends.iter().fold([0.0; 3], |s, e| add(s, e.force));
        assert!(
            norm(sum) <= ROUND_OFF * scale.max(1e-3),
            "{}: {sum:?}",
            c.name
        );
        let turn = |e: &simplesim_core::assembly_results::ConnectorEnd| {
            add(e.moment, cross(sub(e.point, c.ends[0].point), e.force))
        };
        let sum = c.ends.iter().fold([0.0; 3], |s, e| add(s, turn(e)));
        let scale: f64 = (c.ends.iter())
            .map(|e| norm(e.moment) + 10.0 * norm(e.force))
            .sum();
        assert!(
            norm(sum) <= ROUND_OFF * scale.max(1e-3),
            "{}: {sum:?}",
            c.name
        );
    }
}

/// Meshes every part alone, with an element size of its own, so that no joint has one mesh:
/// all are tied by calculation.
struct Separate(Vec<f64>);

impl StudyMesher for Separate {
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
        _: &Section,
        _: &MeshSettings,
        _: Option<&SizeField>,
        _: &RunControl,
    ) -> Result<FeMesh, String> {
        Err("3D only".into())
    }

    fn mesh_assembly(
        &self,
        assembly: &AssemblyToMesh,
        settings: &MeshSettings,
        sizes: Option<&SizeField>,
        control: &RunControl,
    ) -> Result<FeMesh, String> {
        let mut out = FeMesh::default();
        let keys = PartKeys::of(assembly.parts.iter().copied());
        for ((part, keys), size) in assembly.parts.iter().zip(keys).zip(&self.0) {
            let settings = MeshSettings {
                size: MeshSize::Value { size: *size },
                ..settings.clone()
            };
            let m = GmshMesher.mesh_part(part, &settings, sizes, control)?;
            let (n, e) = (out.nodes.len(), out.tets.len());
            out.nodes.extend(m.nodes);
            out.tets.extend(m.tets.iter().map(|t| t.map(|i| i + n)));
            out.mid.extend(m.mid.iter().map(|t| t.map(|i| i + n)));
            for (id, t) in m.face_tris {
                let t = t.iter().map(|t| t.map(|i| i + n)).collect();
                out.face_tris.insert(keys.face(id), t);
            }
            for (id, t) in m.edge_lines {
                let t = t.iter().map(|t| t.map(|i| i + n)).collect();
                out.edge_lines.insert(keys.edge(id), t);
            }
            out.parts.push(MeshPart {
                keys,
                nodes: n..out.nodes.len(),
                elements: e..out.tets.len(),
            });
        }
        Ok(out)
    }
}

/// The mesh of an assembly as that of one solid: the two nodes at every place of a joint
/// become one, and the outside triangles go to the faces of the one part `solid` by where
/// they are. Also says which node of it every node became.
fn as_one_solid(m: &FeMesh, solid: &Part) -> (FeMesh, Vec<usize>) {
    let mut to: Vec<usize> = (0..m.nodes.len()).collect();
    let mut inside = std::collections::HashSet::new();
    let key = |t: [usize; 3]| {
        let mut t = t;
        t.sort_unstable();
        t
    };
    let mut mid = std::collections::HashMap::new();
    for (t, q) in m.tets.iter().zip(&m.mid) {
        for (k, [a, b]) in run::TET_EDGES.iter().enumerate() {
            let (a, b) = (t[*a], t[*b]);
            mid.insert((a.min(b), a.max(b)), q[k]);
        }
    }
    let mut link = |a: usize, b: usize| {
        let root = |to: &Vec<usize>, mut n: usize| {
            while to[n] != n {
                n = to[n];
            }
            n
        };
        let (a, b) = (root(&to, a), root(&to, b));
        to[a.max(b)] = a.min(b);
    };
    for [a, b] in m.matched.iter().flat_map(|x| &x.triangles) {
        inside.insert(key(*a));
        inside.insert(key(*b));
        for k in 0..3 {
            link(a[k], b[k]);
            let edge = |t: &[usize; 3]| {
                let (p, q) = (t[k], t[(k + 1) % 3]);
                mid.get(&(p.min(q), p.max(q))).copied()
            };
            if let (Some(p), Some(q)) = (edge(a), edge(b)) {
                link(p, q);
            }
        }
    }
    let mut number = vec![usize::MAX; m.nodes.len()];
    let mut out = FeMesh::default();
    for n in 0..m.nodes.len() {
        let mut r = n;
        while to[r] != r {
            r = to[r];
        }
        if number[r] == usize::MAX {
            number[r] = out.nodes.len();
            out.nodes.push(m.nodes[r]);
        }
        number[n] = number[r];
    }
    out.tets = m.tets.iter().map(|t| t.map(|n| number[n])).collect();
    out.mid = m.mid.iter().map(|t| t.map(|n| number[n])).collect();
    for t in m.face_tris.values().flatten() {
        if inside.contains(&key(*t)) {
            continue;
        }
        let x = t.map(|n| m.nodes[n]);
        // All corners on the face: in its plane, or as far from its axis as its radius.
        let on = |f: &&Face| {
            let c = f.centroid.to_array();
            x.iter().all(|p| match (f.kind, f.normal, f.axis) {
                (FaceKind::Plane, Some(n), _) => {
                    let n = n.to_array();
                    let d = sub(*p, c);
                    (d[0] * n[0] + d[1] * n[1] + d[2] * n[2]).abs() < 1e-6
                }
                (_, _, Some(a)) => {
                    let r = norm(cross(sub(*p, a.origin.to_array()), a.direction.to_array()));
                    (r - f.radius.unwrap()).abs() < 1e-5
                }
                _ => false,
            })
        };
        let f = solid
            .faces
            .iter()
            .find(on)
            .expect("a face for every triangle");
        let list: &mut Vec<_> = out.face_tris.entry(f.id).or_default();
        list.push(t.map(|n| number[n]));
    }
    (out, number)
}

/// Runs a one-part study on a given mesh.
fn run_on(m: &Model, mesh: FeMesh) -> RunResults {
    simplesim_solver::run_study(&m.p, m.study, |_, _, _| Ok(mesh), &RunControl::new()).unwrap()
}
