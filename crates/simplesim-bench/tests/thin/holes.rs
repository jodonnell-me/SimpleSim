//! Bolts and pins through holes in sheets against the same thing in solids (0.9.6, issue #368). The
//! solids have the connectors of 0.9.4 and high-quality elements. docs/BENCHMARKS.md, section 20, has the
//! table, from
//!
//! ```text
//! cargo test -p simplesim-bench --test thin -- --ignored --nocapture --test-threads=1 holes::table
//! ```

use super::*;
use simplesim_core::assembly::{
    Bolt, BoltEnd, BoltSize, BoltStrength, ConnectorKind, JointKind, Pin, Tightening,
};
use simplesim_core::assembly_results::ConnectorResult;

/// A flat plate, square to z.
#[derive(Clone)]
struct Plate {
    x: [f64; 2],
    y: [f64; 2],
    /// Its middle.
    z: f64,
    t: f64,
    /// Middle and radius.
    holes: Vec<[f64; 3]>,
    /// A block stays a solid.
    block: bool,
}

/// What a plate is calculated as.
#[derive(Clone, Copy, Debug)]
enum As {
    /// High-quality solids: the size of the elements, and at the holes.
    Solid(f64, f64),
    /// Sheets: the size, where the surface is, and three nodes instead of six.
    Sheet(f64, SurfacePosition, bool),
}

/// A side of a plate: the plate, the axis across it, and where it is.
type Side = (usize, usize, f64);

#[derive(Clone)]
enum Fastener {
    /// Plate under the head, plate under the nut, place, tightening.
    Bolt(usize, usize, [f64; 2], f64),
    /// Plate under the head, block with the thread, place, tightening.
    Thread(usize, usize, [f64; 2], f64),
    /// Plates it goes through, place.
    Pin(Vec<usize>, [f64; 2]),
}

#[derive(Clone)]
struct Scene {
    plates: Vec<Plate>,
    fasteners: Vec<Fastener>,
    fixed: Vec<Side>,
    /// Held in some directions only.
    guided: Vec<(Side, [bool; 3])>,
    loads: Vec<(Side, Point)>,
    joint: JointKind,
    /// The parts cannot turn round a pin.
    hold_turning: bool,
    /// Turned as a whole by this angle about [`AXIS`].
    turned: f64,
}

/// Not along any edge; of length 1 (2² + 3² + 6² = 7²).
const AXIS: Point = [2.0 / 7.0, 3.0 / 7.0, 6.0 / 7.0];

/// Turns a point about [`AXIS`] through the origin (Rodrigues' formula).
fn turn(by: f64, x: Point) -> Point {
    if by == 0.0 {
        return x;
    }
    let (sin, cos) = by.sin_cos();
    let along: f64 = (0..3).map(|k| AXIS[k] * x[k]).sum();
    let across = cross(AXIS, x);
    std::array::from_fn(|k| cos * x[k] + sin * across[k] + (1.0 - cos) * along * AXIS[k])
}

struct Seen {
    parts: Vec<PartId>,
    r: RunResults,
    turned: f64,
}

/// Steel bolt of 8 mm with a head of 14 mm.
pub(super) fn bolt(steel: MaterialId, head: Target, nut: Target, force: f64) -> ConnectorKind {
    ConnectorKind::Bolt(Bolt {
        head,
        end: BoltEnd::Nut { edge: nut },
        size: BoltSize::Custom {
            diameter: 8.0,
            head_diameter: Some(14.0),
            stress_area: None,
        },
        strength: BoltStrength::Material { material: steel },
        tightening: Tightening::Force { force },
    })
}

pub(super) fn connect(m: &Model, kind: ConnectorKind) {
    let count = m
        .project()
        .study(m.study)
        .unwrap()
        .assembly
        .connectors
        .len();
    m.ok(Command::AddConnector {
        study: m.study,
        name: format!("Connector {}", count + 1),
        kind,
    });
}

/// All joints of this kind.
pub(super) fn all_joints(m: &Model, kind: JointKind) {
    for j in m.joints() {
        m.ok(Command::UpdateJoint {
            id: j.id,
            name: j.name,
            a: j.a,
            b: j.b,
            kind,
            gap_limit: None,
        });
    }
}

/// The round edge of a part with this middle.
pub(super) fn ring(m: &Model, part: PartId, at: Point, radius: f64) -> Target {
    let p = m.project();
    let on = |e: &&PartEdge| {
        e.circle.is_some_and(|c| {
            norm(sub(c.centre.to_array(), at)) < 1e-5 && (c.radius - radius).abs() < 1e-5
        })
    };
    let all = &p.part(part).unwrap().edges;
    let edges: Vec<PartEdgeId> = all.iter().filter(on).map(|e| e.id).collect();
    assert!(!edges.is_empty(), "no edge at {at:?}: {all:#?}");
    Target::PartEdges { part, edges }
}

impl Scene {
    fn run(&self, how: As) -> Seen {
        let (m, parts) = self.build(how);
        let r = m.run();
        balanced(&r);
        Seen {
            parts,
            r,
            turned: self.turned,
        }
    }

    fn build(&self, how: As) -> (Model, Vec<PartId>) {
        let m = Model::new();
        let steel = m.project().materials[0].id;
        // How high the surface of the file is above the middle.
        let level = |p: &Plate| match how {
            As::Sheet(_, SurfacePosition::Top, _) => p.t / 2.0,
            As::Sheet(_, SurfacePosition::Bottom, _) => -p.t / 2.0,
            _ => 0.0,
        };
        let solid = |p: &Plate| p.block || matches!(how, As::Solid(..));
        let parts: Vec<PartId> = (self.plates.iter().enumerate())
            .map(|(i, p)| {
                let (w, h) = (p.x[1] - p.x[0], p.y[1] - p.y[0]);
                let name = format!("Plate {}", i + 1);
                let tools: Vec<String> = (2..2 + p.holes.len()).map(|k| k.to_string()).collect();
                let cut = |what: &str| match tools.len() {
                    0 => String::new(),
                    _ => format!(
                        "BooleanDifference{{ {what}{{1}}; Delete; }}{{ {what}{{{}}}; Delete; }}",
                        tools.join(",")
                    ),
                };
                let around = |what: &str| match self.turned {
                    0.0 => String::new(),
                    by => {
                        let [x, y, z] = AXIS;
                        format!(
                            "\nRotate {{ {{{x},{y},{z}}}, {{0,0,0}}, {by} }} {{ {what}{{:}}; }}"
                        )
                    }
                };
                if solid(p) {
                    let z = p.z - p.t / 2.0;
                    let mut s =
                        format!("Box(1) = {{{},{},{z}, {w},{h},{}}};\n", p.x[0], p.y[0], p.t);
                    for (k, [x, y, r]) in tools.iter().zip(&p.holes) {
                        s += &format!("Cylinder({k}) = {{{x},{y},{z}, 0,0,{}, {r}}};\n", p.t);
                    }
                    m.solid(&name, &(s + &cut("Volume") + &around("Volume")))
                } else {
                    let z = p.z + level(p);
                    let mut s = format!(
                        "Rectangle(1) = {{{},{},{z}, {w},{h}, 0}};\n",
                        p.x[0], p.y[0]
                    );
                    for (k, [x, y, r]) in tools.iter().zip(&p.holes) {
                        s += &format!("Disk({k}) = {{{x},{y},{z}, {r}}};\n");
                    }
                    let script = s + &cut("Surface") + &around("Surface");
                    let part = m.surface(&name, &script, p.t);
                    if let As::Sheet(_, position, _) = how
                        && position != SurfacePosition::Middle
                    {
                        m.position(part, position);
                    }
                    part
                }
            })
            .collect();
        all_joints(&m, self.joint);
        let hole = |i: usize, [x, y]: [f64; 2], up: f64| {
            let p = &self.plates[i];
            let r = p.holes.iter().find(|h| h[0] == x && h[1] == y).unwrap()[2];
            let z = p.z + if solid(p) { up * p.t / 2.0 } else { level(p) };
            ring(&m, parts[i], turn(self.turned, [x, y, z]), r)
        };
        for f in &self.fasteners {
            let kind = match f {
                Fastener::Bolt(head, nut, at, force) => {
                    let up = if self.plates[*head].z > self.plates[*nut].z {
                        1.0
                    } else {
                        -1.0
                    };
                    bolt(steel, hole(*head, *at, up), hole(*nut, *at, -up), *force)
                }
                Fastener::Thread(head, block, at, force) => {
                    let nothing = Target::PartEdges {
                        part: parts[*block],
                        edges: Vec::new(),
                    };
                    let mut kind = bolt(steel, hole(*head, *at, 1.0), nothing, *force);
                    if let ConnectorKind::Bolt(b) = &mut kind {
                        b.end = BoltEnd::Thread {
                            hole: m.faces(parts[*block], |f| f.kind == FaceKind::Cylinder),
                        };
                    }
                    kind
                }
                Fastener::Pin(through, at) => ConnectorKind::Pin(Pin {
                    holes: (through.iter())
                        .map(|i| match solid(&self.plates[*i]) {
                            true => m.faces(parts[*i], |f| {
                                let c = turn(-self.turned, f.centroid.to_array());
                                f.kind == FaceKind::Cylinder
                                    && (c[0] - at[0]).hypot(c[1] - at[1]) < 1e-3
                            }),
                            false => hole(*i, *at, 0.0),
                        })
                        .collect(),
                    diameter: None,
                    material: Some(steel),
                    stiff: false,
                    hold_turning: self.hold_turning,
                    hold_sliding: true,
                }),
            };
            connect(&m, kind);
        }
        let side = |(i, axis, at): Side| -> Target {
            let by = self.turned;
            let on = move |x: Point| (turn(-by, x)[axis] - at).abs() < 1e-4;
            match solid(&self.plates[i]) {
                true => m.faces(parts[i], |f| {
                    f.kind == FaceKind::Plane && on(f.centroid.to_array())
                }),
                false => m.edges(parts[i], on),
            }
        };
        self.fixed.iter().for_each(|s| {
            m.fix(side(*s), FixtureKind::Fixed);
        });
        self.guided.iter().for_each(|(s, held)| {
            m.hold(side(*s), *held);
        });
        self.loads.iter().for_each(|(s, f)| {
            m.force(side(*s), turn(self.turned, *f));
        });
        match how {
            As::Solid(size, fine) => {
                m.mesh(|s| {
                    s.size = MeshSize::Value { size };
                    s.element = ElementOrder::Quadratic;
                });
                for (p, plate) in parts.iter().zip(&self.plates) {
                    if plate.holes.is_empty() {
                        continue;
                    }
                    let target = m.faces(*p, |f| f.kind == FaceKind::Cylinder);
                    m.mesh(|s| {
                        s.controls.push(MeshControl {
                            region: MeshRegion::Target {
                                target: target.clone(),
                            },
                            size: fine,
                            growth: 1.2,
                        })
                    });
                }
            }
            As::Sheet(size, _, draft) => m.mesh(|s| {
                s.size = MeshSize::Value { size };
                s.element = ElementOrder::Quadratic;
                s.draft_shells = draft;
            }),
        }
        (m, parts)
    }
}

impl Seen {
    /// The mean movement of a side.
    fn moved(&self, (i, axis, at): Side, k: usize) -> f64 {
        let own = self
            .r
            .mesh
            .parts
            .iter()
            .find(|p| p.keys.part == self.parts[i]);
        let on = |n: &usize| (turn(-self.turned, self.r.mesh.nodes[*n])[axis] - at).abs() < 1e-6;
        let list: Vec<f64> = (own.unwrap().nodes.clone().filter(on))
            .map(|n| turn(-self.turned, self.r.displacement[n])[k])
            .collect();
        list.iter().sum::<f64>() / list.len() as f64
    }

    /// The mean movement of the edge or wall of a hole.
    fn hole(&self, i: usize, [x, y]: [f64; 2], radius: f64) -> Point {
        let own = self
            .r
            .mesh
            .parts
            .iter()
            .find(|p| p.keys.part == self.parts[i]);
        let on = |n: &usize| {
            let p = turn(-self.turned, self.r.mesh.nodes[*n]);
            ((p[0] - x).hypot(p[1] - y) - radius).abs() < 1e-4
        };
        let list: Vec<usize> = own.unwrap().nodes.clone().filter(on).collect();
        assert!(!list.is_empty());
        std::array::from_fn(|k| {
            list.iter()
                .map(|n| turn(-self.turned, self.r.displacement[*n])[k])
                .sum::<f64>()
                / list.len() as f64
        })
    }

    fn connector(&self, i: usize) -> &ConnectorResult {
        &self.r.assembly.as_deref().unwrap().connectors[i]
    }

    /// The number that a comparison is about.
    fn get(&self, scene: &Scene, what: What) -> f64 {
        match what {
            What::Moved(load, k) => self.moved(scene.loads[load].0, k),
            What::Slip(i, k) => {
                let (a, b, at) = match &scene.fasteners[i] {
                    Fastener::Bolt(a, b, at, _) | Fastener::Thread(a, b, at, _) => (*a, *b, *at),
                    Fastener::Pin(list, at) => (list[0], list[1], *at),
                };
                let of = |i: usize| {
                    let hole = (scene.plates[i].holes.iter()).find(|h| h[..2] == at);
                    self.hole(i, at, hole.unwrap()[2])[k]
                };
                of(a) - of(b)
            }
            What::Pull(i) => self.connector(i).pull.unwrap(),
            What::Shear(i) => self.connector(i).shear().unwrap(),
            What::Bending(i) => self.connector(i).bending().unwrap(),
        }
    }
}

/// Every connector in balance by itself, to round-off.
#[track_caller]
pub(super) fn balanced(r: &RunResults) {
    for c in &r.assembly.as_deref().unwrap().connectors {
        let mut force = [0.0; 3];
        let mut moment = [0.0; 3];
        let mut scale = 0.0;
        for e in &c.ends {
            let m = cross(sub(e.point, c.ends[0].point), e.force);
            for k in 0..3 {
                force[k] += e.force[k];
                moment[k] += e.moment[k] + m[k];
            }
            scale += norm(e.force) + norm(e.moment) / 10.0;
        }
        let off = (norm(force) + norm(moment) / 10.0) / scale.max(1e-3);
        assert!(off < ROUND_OFF, "{}: {off:e}", c.name);
    }
}

pub(super) fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Two strips of 40 mm that overlap by `over`, pulled apart.
fn lap(t: [f64; 2], bolts: &[[f64; 2]], over: f64, force: f64) -> Scene {
    let holes: Vec<[f64; 3]> = bolts.iter().map(|b| [b[0], b[1], 4.5]).collect();
    let half = over / 2.0;
    let z = (t[0] + t[1]) / 2.0;
    Scene {
        plates: vec![
            Plate {
                x: [-100.0, half],
                y: [-20.0, 20.0],
                z: 0.0,
                t: t[0],
                holes: holes.clone(),
                block: false,
            },
            Plate {
                x: [-half, 100.0],
                y: [-20.0, 20.0],
                z,
                t: t[1],
                holes,
                block: false,
            },
        ],
        fasteners: bolts
            .iter()
            .map(|b| Fastener::Bolt(1, 0, *b, force))
            .collect(),
        fixed: vec![(0, 0, -100.0)],
        guided: vec![],
        loads: vec![((1, 0, 100.0), [1000.0, 0.0, 0.0])],
        joint: JointKind::Sliding,
        hold_turning: false,
        turned: 0.0,
    }
}

fn plate(x: [f64; 2], y: [f64; 2], z: f64, t: f64, holes: &[[f64; 3]]) -> Plate {
    Plate {
        x,
        y,
        z,
        t,
        holes: holes.to_vec(),
        block: false,
    }
}

/// A plate bolted to a block 20 thick, its free end pulled up (or as `f` says).
fn on_block(t: f64, joint: JointKind, force: f64, f: Point) -> Scene {
    let hole = [[0.0, 0.0, 4.5]];
    let mut block = plate([-40.0, 40.0], [-25.0, 25.0], -10.0, 20.0, &hole);
    block.block = true;
    Scene {
        plates: vec![
            block,
            plate([-20.0, 60.0], [-20.0, 20.0], t / 2.0, t, &hole),
        ],
        fasteners: vec![Fastener::Bolt(1, 0, [0.0, 0.0], force)],
        fixed: vec![(0, 0, -40.0)],
        guided: vec![],
        loads: vec![((1, 0, 60.0), f)],
        joint,
        hold_turning: false,
        turned: 0.0,
    }
}

/// A lug between two sheets, joined by a pin, all 40 wide.
fn fork(lug: f64, ears: f64, gap: f64) -> Scene {
    let hole = [[0.0, 0.0, 5.0]];
    let z = lug / 2.0 + gap + ears / 2.0;
    let ear = |z| plate([-60.0, 20.0], [-20.0, 20.0], z, ears, &hole);
    Scene {
        plates: vec![
            ear(-z),
            plate([-20.0, 60.0], [-20.0, 20.0], 0.0, lug, &hole),
            ear(z),
        ],
        fasteners: vec![Fastener::Pin(vec![0, 1, 2], [0.0, 0.0])],
        fixed: vec![(0, 0, -60.0), (2, 0, -60.0)],
        guided: vec![((1, 0, 60.0), [false, true, true])],
        loads: vec![((1, 0, 60.0), [5000.0, 0.0, 0.0])],
        joint: JointKind::NotJoined,
        hold_turning: false,
        turned: 0.0,
    }
}

/// What is compared.
#[derive(Clone, Copy, Debug, PartialEq)]
enum What {
    /// The movement of a loaded side along an axis.
    Moved(usize, usize),
    /// The hole of the first plate of a fastener against that of the second one.
    Slip(usize, usize),
    Pull(usize),
    Shear(usize),
    Bending(usize),
}

impl What {
    fn is_force(self) -> bool {
        matches!(self, Self::Pull(_) | Self::Shear(_) | Self::Bending(_))
    }
}

struct Case {
    name: &'static str,
    scene: Scene,
    /// The numbers of the solid model, from `table_solids`: high-quality elements of 4 mm, 1 mm at the
    /// holes.
    solid: Vec<(What, f64)>,
}

/// Both ends level, so that the joint is most of what moves.
fn level(mut s: Scene) -> Scene {
    s.guided.push(((1, 0, 100.0), [false, true, true]));
    s
}

const ONE: [[f64; 2]; 1] = [[0.0, 0.0]];
const TWO: [[f64; 2]; 2] = [[-15.0, 0.0], [15.0, 0.0]];

/// Two strips across each other, the upper one pulled up at both ends, the lower one held.
fn crossed(t: f64, joint: JointKind, force: f64) -> Scene {
    let hole = [[0.0, 0.0, 4.5]];
    let up = [0.0, 0.0, 200.0];
    Scene {
        plates: vec![
            plate([-30.0, 30.0], [-15.0, 15.0], 0.0, t, &hole),
            plate([-15.0, 15.0], [-30.0, 30.0], t, t, &hole),
        ],
        fasteners: vec![Fastener::Bolt(1, 0, [0.0, 0.0], force)],
        fixed: vec![(0, 0, 30.0), (0, 0, -30.0)],
        guided: vec![],
        loads: vec![((1, 1, 30.0), up), ((1, 1, -30.0), up)],
        joint,
        hold_turning: false,
        turned: 0.0,
    }
}

/// Two strips 2 mm apart, fixed at their ends, that a tightened bolt pulls together.
fn gap(t: f64) -> Scene {
    let hole = [[0.0, 0.0, 4.5]];
    let strip = |z| plate([-50.0, 50.0], [-20.0, 20.0], z, t, &hole);
    Scene {
        plates: vec![strip(0.0), strip(t + 2.0)],
        fasteners: vec![Fastener::Bolt(1, 0, [0.0, 0.0], 500.0)],
        fixed: vec![(0, 0, 50.0), (0, 0, -50.0), (1, 0, 50.0), (1, 0, -50.0)],
        guided: vec![],
        loads: vec![],
        joint: JointKind::NotJoined,
        hold_turning: false,
        turned: 0.0,
    }
}

/// A lap joint with a pin instead of the bolt: it is loaded on one side of each sheet only.
fn single_pin() -> Scene {
    let mut s = level(lap([3.0, 3.0], &ONE, 40.0, 0.0));
    s.fasteners = vec![Fastener::Pin(vec![0, 1], ONE[0])];
    s
}

/// A sheet of 4 mm on a block with a threaded hole, pulled up and along.
fn thread() -> Scene {
    let mut s = on_block(4.0, JointKind::NotJoined, 0.0, [1000.0, 0.0, 200.0]);
    s.plates[0].holes = vec![[0.0, 0.0, 4.0]];
    s.fasteners = vec![Fastener::Thread(1, 0, [0.0, 0.0], 0.0)];
    s
}

fn cases() -> Vec<Case> {
    use JointKind::{NotJoined, Sliding};
    use What::*;
    let case = |name, scene, solid: &[(What, f64)]| Case {
        name,
        scene,
        solid: solid.to_vec(),
    };
    vec![
        case(
            "Lap joint 3 + 3, one bolt",
            level(lap([3.0, 3.0], &ONE, 40.0, 0.0)),
            &[
                (Moved(0, 0), 0.0187458),
                (Slip(0, 0), 0.0101842),
                (Shear(0), 1000.0),
                (Bending(0), 3002.89),
            ],
        ),
        case(
            "Lap joint 3 + 3, two bolts",
            level(lap([3.0, 3.0], &TWO, 70.0, 0.0)),
            &[
                (Moved(0, 0), 0.0132972),
                (Slip(0, 0), 0.00549666),
                (Slip(1, 0), 0.00542331),
                (Shear(0), 475.975),
                (Shear(1), 524.025),
                (Bending(0), 1429.93),
            ],
        ),
        case(
            "Lap joint 2 + 5, one bolt",
            level(lap([2.0, 5.0], &ONE, 40.0, 0.0)),
            &[
                (Moved(0, 0), 0.019309),
                (Slip(0, 0), 0.0103776),
                (Shear(0), 1000.0),
                (Bending(0), 3551.42),
            ],
        ),
        case(
            "Lap joint 1.5 + 1.5, one bolt",
            level(lap([1.5, 1.5], &ONE, 40.0, 0.0)),
            &[
                (Moved(0, 0), 0.032044),
                (Slip(0, 0), 0.0149012),
                (Bending(0), 1523.0),
            ],
        ),
        case(
            "Lap joint 6 + 6, one bolt",
            level(lap([6.0, 6.0], &ONE, 40.0, 0.0)),
            &[
                (Moved(0, 0), 0.0169609),
                (Slip(0, 0), 0.0126859),
                (Bending(0), 6000.17),
            ],
        ),
        case(
            "Lap joint 3 + 3, tightened, free to bend",
            lap([3.0, 3.0], &ONE, 40.0, 5000.0),
            &[
                (Moved(0, 0), 0.0559479),
                (Moved(0, 2), -2.18498),
                (Pull(0), 4950.37),
                (Bending(0), 3004.07),
            ],
        ),
        case(
            "2 on a block, the bolt alone, pulled up",
            on_block(2.0, NotJoined, 0.0, [0.0, 0.0, 200.0]),
            &[
                (Moved(0, 2), 3.08417),
                (Pull(0), 200.0),
                (Bending(0), 12000.0),
            ],
        ),
        case(
            "8 on a block, the bolt alone, pulled up",
            on_block(8.0, NotJoined, 0.0, [0.0, 0.0, 200.0]),
            &[
                (Moved(0, 2), 0.552702),
                (Pull(0), 200.0),
                (Bending(0), 12000.0),
            ],
        ),
        case(
            "4 on a block, the bolt alone, pulled along",
            on_block(4.0, NotJoined, 0.0, [2000.0, 0.0, 0.0]),
            &[
                (Moved(0, 0), 0.205165),
                (Moved(0, 2), -0.713478),
                (Shear(0), 2000.0),
                (Bending(0), 44000.0),
            ],
        ),
        case(
            "4 on a block, Sliding, tightened, pulled up",
            on_block(4.0, Sliding, 5000.0, [0.0, 0.0, 200.0]),
            &[(Moved(0, 2), 0.0278821), (Pull(0), 5000.03)],
        ),
        case(
            "4 on a block, Sliding, tightened, pulled along",
            on_block(4.0, Sliding, 5000.0, [2000.0, 0.0, 0.0]),
            &[
                (Moved(0, 0), 0.0869144),
                (Pull(0), 4976.82),
                (Shear(0), 2000.0),
                (Bending(0), 24117.2),
            ],
        ),
        case(
            "4 on a threaded block, pulled up and along",
            thread(),
            &[
                (Moved(0, 2), 0.509618),
                (Pull(0), 200.0),
                (Shear(0), 1000.0),
                (Bending(0), 14000.0),
            ],
        ),
        case(
            "Crossed strips of 2, Sliding, tightened",
            crossed(2.0, Sliding, 5000.0),
            &[(Moved(0, 2), 0.237281), (Pull(0), 5021.85)],
        ),
        case(
            "Crossed strips of 2, the bolt alone",
            crossed(2.0, NotJoined, 0.0),
            &[
                (Moved(0, 2), 0.577227),
                (Slip(0, 2), -0.0147318),
                (Pull(0), 400.0),
            ],
        ),
        case(
            "Strips of 2 with a gap, tightened",
            gap(2.0),
            &[(Slip(0, 2), -0.941209), (Pull(0), 500.0)],
        ),
        case(
            "Strips of 4 with a gap, tightened",
            gap(4.0),
            &[(Slip(0, 2), -0.119595), (Pull(0), 500.0)],
        ),
        case(
            "Lug 5 in a fork 3 + 3, pin",
            fork(5.0, 3.0, 1.0),
            &[
                (Moved(0, 0), 0.0191531),
                (Slip(0, 0), -0.00410923),
                (Shear(0), 2500.0),
                (Bending(0), 12222.5),
            ],
        ),
        case(
            "Lug 2 in a fork 2 + 2, pin",
            fork(2.0, 2.0, 0.5),
            &[
                (Moved(0, 0), 0.0339326),
                (Slip(0, 0), -0.00312441),
                (Shear(0), 2500.02),
                (Bending(0), 6228.01),
            ],
        ),
        case(
            "Lap joint 3 + 3, one pin",
            single_pin(),
            &[
                (Moved(0, 0), 0.0162572),
                (Slip(0, 0), -0.0074916),
                (Shear(0), 1000.0),
                (Bending(0), 1500.61),
            ],
        ),
    ]
}

/// How a bracket is made.
#[derive(Clone, Copy, Debug)]
enum Made {
    Solid(f64, f64),
    /// Two surfaces of a file, in the middles.
    Surface(f64),
    /// The outside faces of the solid picked.
    Picked(f64),
}

/// An angle of 40 × 40 mm, 3 mm thick and 40 wide, bolted through its foot (the hole at the origin, 20 mm
/// from the outside of the upright) to a block 20 thick, and pulled up by 500 N at its top.
fn bracket(made: Made, joint: JointKind, force: Option<f64>) -> [(&'static str, f64); 5] {
    let m = Model::new();
    let steel = m.project().materials[0].id;
    let block = m.solid(
        "Block",
        "Box(1) = {-35,-35,-20, 70,70,20};
Cylinder(2) = {0,0,-20, 0,0,20, 4.5};
BooleanDifference{ Volume{1}; Delete; }{ Volume{2}; Delete; }",
    );
    let angle = "Box(1) = {-20,-20,0, 40,40,3};
Box(3) = {-20,-20,3, 3,40,37};
BooleanUnion(4) = { Volume{1}; Delete; }{ Volume{3}; Delete; };
Cylinder(5) = {0,0,-1, 0,0,5, 4.5};
BooleanDifference{ Volume{4}; Delete; }{ Volume{5}; Delete; }";
    let (part, level) = match made {
        Made::Solid(..) => (m.solid("Angle", angle), 3.0),
        Made::Surface(_) => {
            let script =
                "Point(1) = {-18.5,-20,1.5}; Point(2) = {20,-20,1.5}; Point(3) = {-18.5,-20,40};
Line(1) = {3,1}; Line(2) = {1,2};
Extrude {0,40,0} { Curve{1}; Curve{2}; }
Disk(9) = {0,0,1.5, 4.5};
BooleanDifference{ Surface{1:2}; Delete; }{ Surface{9}; Delete; }";
            (m.surface("Angle", script, 3.0), 1.5)
        }
        Made::Picked(_) => {
            let part = m.solid("Angle", angle);
            let picked = m.face_ids(part, |f| {
                let n = f.normal.map_or([0.0; 3], |n| n.to_array());
                f.kind == FaceKind::Plane && (n[2] < -0.9 || n[0] < -0.9)
            });
            assert_eq!(picked.len(), 2);
            m.shell_of(part, &picked);
            (part, 0.0)
        }
    };
    all_joints(&m, joint);
    let head = ring(&m, part, [0.0, 0.0, level], 4.5);
    let nut = ring(&m, block, [0.0, 0.0, -20.0], 4.5);
    if let Some(force) = force {
        connect(&m, bolt(steel, head, nut, force));
    }
    m.fix(m.faces(block, |f| f.centroid.x > 34.9), FixtureKind::Fixed);
    let top = |x: Point| x[2] > 39.9;
    let load = [0.0, 0.0, 500.0];
    let (size, near_hole) = match made {
        Made::Solid(size, near_hole) => {
            m.force(m.faces(part, |f| top(f.centroid.to_array())), load);
            (size, near_hole)
        }
        // Finer in the block than the sheets need.
        Made::Surface(size) | Made::Picked(size) => {
            m.force(m.edges(part, top), load);
            (size, size)
        }
    };
    // The angle alone: the block is the same in all.
    let around = match made {
        Made::Solid(..) => vec![m.faces(part, |f| f.kind == FaceKind::Cylinder)],
        _ => Vec::new(),
    };
    m.mesh(|s| {
        s.size = MeshSize::Value { size };
        s.element = ElementOrder::Quadratic;
        for target in &around {
            s.controls.push(MeshControl {
                region: MeshRegion::Target {
                    target: target.clone(),
                },
                size: near_hole,
                growth: 1.2,
            });
        }
    });
    let r = m.run();
    balanced(&r);
    let own = r.mesh.parts.iter().find(|p| p.keys.part == part).unwrap();
    let list: Vec<usize> = own
        .nodes
        .clone()
        .filter(|n| top(r.mesh.nodes[*n]))
        .collect();
    let moved =
        |k: usize| list.iter().map(|n| r.displacement[*n][k]).sum::<f64>() / list.len() as f64;
    let c = r.assembly.as_deref().unwrap().connectors.first();
    [
        ("sideways", moved(0)),
        ("up", moved(2)),
        ("pull", c.map_or(0.0, |c| c.pull.unwrap())),
        ("shear", c.map_or(0.0, |c| c.shear().unwrap())),
        ("bending", c.map_or(0.0, |c| c.bending().unwrap())),
    ]
}

/// Movements within 4 % and the forces of bolts and pins within 1.5 % of the solids, with elements of
/// 5 mm; with 10 mm within 2 % of that.
#[test]
fn sheets_against_solids() {
    if !gmsh() {
        return;
    }
    let sheet = |size| As::Sheet(size, SurfacePosition::Middle, false);
    for c in cases() {
        let (fine, coarse) = (c.scene.run(sheet(5.0)), c.scene.run(sheet(10.0)));
        for (what, solid) in &c.solid {
            let name = format!("{}, {what:?}", c.name);
            let limit = if what.is_force() { 1.5 } else { 4.0 };
            let v = fine.get(&c.scene, *what);
            near(&name, v, *solid, limit);
            near(
                &format!("{name}, 10 mm"),
                coarse.get(&c.scene, *what),
                v,
                2.0,
            );
        }
    }
}

/// Elements with three nodes: within 8 % with 5 mm. They are stiff round a hole.
#[test]
fn draft_sheets_against_solids() {
    if !gmsh() {
        return;
    }
    for c in cases() {
        let r = c.scene.run(As::Sheet(5.0, SurfacePosition::Middle, true));
        for (what, solid) in &c.solid {
            let name = format!("{}, {what:?}", c.name);
            let limit = if what.is_force() { 1.5 } else { 8.0 };
            near(&name, r.get(&c.scene, *what), *solid, limit);
        }
    }
}

/// The same sheets given by their top or bottom surface, and everything turned in space, give the same.
#[test]
fn it_does_not_matter_how_the_sheets_are_given() {
    if !gmsh() {
        return;
    }
    for i in [2, 8, 12, 16] {
        let c = &cases()[i];
        // Held ends that are not square to an axis cannot be held in some directions only.
        let mut scene = c.scene.clone();
        scene.guided.clear();
        // Nothing else stops the lug from turning about its pin.
        scene.hold_turning = true;
        let given = |position| As::Sheet(5.0, position, false);
        let all = |scene: &Scene, how| -> Vec<f64> {
            let r = scene.run(how);
            c.solid.iter().map(|w| r.get(scene, w.0)).collect()
        };
        let middle = all(&scene, given(SurfacePosition::Middle));
        for position in [SurfacePosition::Top, SurfacePosition::Bottom] {
            for (a, b) in all(&scene, given(position)).iter().zip(&middle) {
                near(&format!("{}, {position:?}", c.name), *a, *b, 0.01);
            }
        }
        // The mesh is another one.
        scene.turned = 0.7;
        for (a, b) in all(&scene, given(SurfacePosition::Top)).iter().zip(&middle) {
            near(&format!("{}, turned", c.name), *a, *b, 0.5);
        }
    }
}

/// The foot of a bracket pulled up, with the bolt alone (it pries: the pull is 18.5 mm from the bolt),
/// from two surfaces and from picked faces.
#[test]
fn a_bracket_pulled_up() {
    if !gmsh() {
        return;
    }
    // The solid of `Made::Solid(3.5, 1.2)`; with (4, 1.8) it is 0.3 and 0.4 % less.
    let solid = [4.56721e-1, 1.69715e-1, 500.0, 0.0, 9250.0];
    for made in [Made::Surface(10.0), Made::Surface(5.0), Made::Picked(5.0)] {
        let got = bracket(made, JointKind::NotJoined, Some(0.0));
        for ((what, v), solid) in got.iter().zip(solid) {
            within(
                &format!("{made:?}, {what}"),
                *v,
                solid,
                if solid > 0.0 { solid } else { 500.0 },
                2.0,
            );
        }
    }
}

/// The solid brackets, and the foot glued to the block with and without the bolt.
#[test]
#[ignore = "the table of docs/BENCHMARKS.md, minutes"]
fn table_bracket() {
    let which = std::env::var("CASES").unwrap_or_default();
    for (name, joint, force) in [
        ("alone", JointKind::NotJoined, Some(0.0)),
        ("sliding", JointKind::Sliding, Some(5000.0)),
        ("glued", JointKind::Bonded, None),
    ] {
        if !which.is_empty() && which != name {
            continue;
        }
        for made in [
            Made::Solid(4.0, 1.8),
            Made::Solid(3.5, 1.2),
            Made::Surface(10.0),
            Made::Surface(5.0),
            Made::Surface(2.5),
            Made::Picked(5.0),
        ] {
            println!("## {name} {made:?} {:?}", bracket(made, joint, force));
        }
    }
}

/// The numbers of the solid models, on two meshes. One case at a time: `CASES=1,2`.
#[test]
#[ignore = "the solids of docs/BENCHMARKS.md, section 20, minutes"]
fn table_solids() {
    let which = std::env::var("CASES").unwrap_or_default();
    for (i, c) in cases().iter().enumerate() {
        if !which.is_empty() && !which.split(',').any(|w| w == i.to_string()) {
            continue;
        }
        let mut before = Vec::new();
        for how in [As::Solid(5.0, 1.8), As::Solid(4.0, 1.0)] {
            let s = c.scene.run(how);
            print!("## {i} {} {how:?} {} nodes:", c.name, s.r.mesh.nodes.len());
            let own: Vec<f64> = c.solid.iter().map(|w| s.get(&c.scene, w.0)).collect();
            for (k, ((what, _), v)) in c.solid.iter().zip(&own).enumerate() {
                match before.get(k) {
                    Some(b) => print!(" ({what:?}, {v:.5e}) {:+.2} %", 100.0 * (v / b - 1.0)),
                    None => print!(" ({what:?}, {v:.5e})"),
                }
            }
            println!();
            before = own;
        }
    }
}

/// The table of docs/BENCHMARKS.md, section 20.
#[test]
#[ignore = "the table of docs/BENCHMARKS.md, minutes"]
fn table_sheets() {
    let how = [
        (10.0, false),
        (5.0, false),
        (2.5, false),
        (5.0, true),
        (2.5, true),
    ];
    for c in cases() {
        let runs = how.map(|(size, draft)| {
            let how = As::Sheet(size, SurfacePosition::Middle, draft);
            c.scene.run(how)
        });
        for (what, solid) in &c.solid {
            let off = runs.iter().map(|r| {
                let v = r.get(&c.scene, *what);
                format!("{:+.1}", 100.0 * (v / solid - 1.0))
            });
            let off: Vec<String> = off.collect();
            println!(
                "## | {} | {what:?} | {solid:.4e} | {} |",
                c.name,
                off.join(" | ")
            );
        }
    }
}

/// Where a sliding joint pulls: near the solids' number and share of the area, whatever the elements are,
/// also where the elements at the border of the joint are almost beside it. It was up to 12 508 MPa.
#[test]
fn a_sliding_joint_tells_its_pull() {
    if !gmsh() {
        return;
    }
    let pull = |s: &Scene, how: As| {
        let r = s.run(how).r;
        let j = &r.assembly.as_deref().unwrap().joints[0];
        let p = j.pulls.unwrap();
        println!(
            "{how:?}: {:.2} MPa on {:.0} %",
            p.stress,
            100.0 * p.area / j.area
        );
        [p.stress, p.area / j.area]
    };
    let middle = |size: f64| As::Sheet(size, SurfacePosition::Middle, false);
    // M16 in sheets of 4 mm, and the lap joint of the table above.
    let mut large = lap([4.0, 4.0], &[], 60.0, 0.0);
    large.loads[0].1 = [5000.0, 0.0, 0.0];
    for p in &mut large.plates {
        p.y = [-30.0, 30.0];
        p.holes = vec![[0.0, 0.0, 4.5]];
    }
    large.fasteners = vec![Fastener::Bolt(1, 0, [0.0, 0.0], 0.0)];
    for s in [level(large), level(lap([3.0, 3.0], &ONE, 40.0, 0.0))] {
        let solid = pull(&s, As::Solid(4.0, 1.2));
        for size in [8.0, 6.0, 5.0, 4.0, 3.0] {
            let got = pull(&s, middle(size));
            // The solid tells the peak at the border, the sheet the mean over half a thickness.
            assert!(
                got[0] > 0.2 * solid[0] && got[0] < 1.5 * solid[0],
                "{got:?} {solid:?}"
            );
            assert!((got[1] - solid[1]).abs() < 0.25, "{got:?} {solid:?}");
        }
    }
    // A sheet that is pulled off its block evenly, too thin to pass the load on to its border: the pull is
    // the load, on all of the area.
    for size in [5.0, 2.5] {
        let m = Model::new();
        let block = m.solid("Block", "Box(1) = {-5,-5,-20, 50,40,20};");
        let sheet = m.surface("Sheet", "Rectangle(1) = {0,0,0.05, 40,30, 0};", 0.1);
        all_joints(&m, JointKind::Sliding);
        m.fix(m.faces(block, |f| f.centroid.z < -19.9), FixtureKind::Fixed);
        m.hold(m.edges(sheet, |x| x[0] < 0.1), [true, true, false]);
        m.force(m.faces(sheet, |_| true), [0.0, 0.0, 6000.0]);
        m.size(size);
        let r = m.run();
        let p = r.assembly.as_deref().unwrap().joints[0].pulls.unwrap();
        println!("5 MPa: {:.3} on {:.1} mm²", p.stress, p.area);
        near("pull", p.stress, 5.0, 10.0);
        near("its area", p.area, 1200.0, 1.0);
    }
}
