//! Bars along sheets, drawn in other ways (issue #366): as one beam or several, from either end, and in any
//! order. What the joint does may depend on none of them (`simplesim-solver/src/thin/hats.rs`). The same model
//! is the reference, so there is no theory in here.

use super::*;

/// A sheet with bars on it. The first bar's first point is fixed, and the edge of the sheet that `fixed`
/// accepts.
struct Bars {
    script: &'static str,
    /// Their points, and the two of each beam, in order along every bar.
    points: Vec<Point>,
    ends: Vec<[u32; 2]>,
    fixed: fn(Point) -> bool,
    pulled: fn(Point) -> bool,
    force: Point,
}

/// How the same bars are drawn: which beams from their other end, and the number of each.
struct Drawn {
    name: &'static str,
    from_the_other_end: fn(usize) -> bool,
    number: fn(usize, usize) -> usize,
}

const AS_THEY_ARE: Drawn = Drawn {
    name: "as they are",
    from_the_other_end: |_| false,
    number: |i, _| i,
};
const OTHERWISE: [Drawn; 3] = [
    Drawn {
        name: "all from the other end, the last first",
        from_the_other_end: |_| true,
        number: |i, n| n - 1 - i,
    },
    Drawn {
        name: "all but the first from the other end",
        from_the_other_end: |i| i > 0,
        number: |i, _| i,
    },
    Drawn {
        name: "every second from the other end, the middle first",
        from_the_other_end: |i| i % 2 == 1,
        // Every beam goes on from one before it in the list, so that the search finds one joint.
        number: |i, n| {
            if i >= n / 2 {
                2 * (i - n / 2)
            } else {
                2 * (n / 2 - i) - 1
            }
        },
    },
];

/// What is compared: the movement of every point, and along the bars the pull, shear, torque and bending
/// moment, with both sides of every step.
struct Read {
    moves: Vec<Point>,
    along: Vec<[f64; 4]>,
}

impl Read {
    /// The largest movement, force and moment.
    fn largest(&self) -> [f64; 3] {
        let most = |of: &dyn Fn(&[f64; 4]) -> f64| self.along.iter().map(of).fold(0.0, f64::max);
        [
            self.moves.iter().map(|u| norm(*u)).fold(0.0, f64::max),
            most(&|f| f[0].abs().max(f[1])),
            most(&|f| f[2].abs().max(f[3])),
        ]
    }

    /// The largest differences, as shares of those.
    fn off(&self, other: &Read) -> [f64; 3] {
        assert_eq!(self.along.len(), other.along.len());
        let [moves, force, moment] = self.largest();
        let mut out = [0.0_f64; 3];
        for (a, b) in self.moves.iter().zip(&other.moves) {
            out[0] = out[0].max(norm(sub(*a, *b)) / moves);
        }
        for (a, b) in self.along.iter().zip(&other.along) {
            for k in 0..4 {
                let size = [force, moment][k / 2];
                out[1 + k / 2] = out[1 + k / 2].max((a[k] - b[k]).abs() / size);
            }
        }
        out
    }
}

impl Bars {
    fn run(&self, drawn: &Drawn, draft: bool, size: f64) -> Read {
        let m = Model::new();
        let p = m.surface("Sheet", self.script, 5.0);
        m.fix(m.edges(p, self.fixed), FixtureKind::Fixed);
        m.force(m.edges(p, self.pulled), self.force);
        let shape = SectionShape::Rectangle {
            height: 30.0,
            width: 6.0,
        };
        let bar = m.section("Bar", shape);
        let count = self.ends.len();
        let number = |i: usize| (drawn.number)(i, count);
        let mut row: Vec<Beam> = (self.ends.iter().enumerate())
            .map(|(i, &[a, b])| {
                let flip = (drawn.from_the_other_end)(i);
                let (a, b) = if flip { (b, a) } else { (a, b) };
                beam(number(i) as u32 + 1, a, b, bar)
            })
            .collect();
        row.sort_by_key(|b| b.id);
        assert!(row.iter().zip(1..).all(|(b, i)| b.id == BeamId(i)));
        let frame = m.frame("Bars", &self.points, row);
        m.fix(points(frame, &[1]), FixtureKind::Fixed);
        m.size(size);
        m.mesh(|s| s.draft_shells = draft);
        let r = m.run();
        assert_eq!(m.joints().len(), 1);
        let moves = (1..=self.points.len())
            .map(|i| r.displacement[node_at(&r, i as u32)])
            .collect();
        let along = (0..count)
            .flat_map(|i| {
                let mut list = beam_of(&r, number(i) as u32 + 1).stations.clone();
                if (drawn.from_the_other_end)(i) {
                    list.reverse();
                }
                list.into_iter().map(|s| {
                    let f = s.forces;
                    let shear = f.shear_y.hypot(f.shear_z);
                    [f.pull, shear, f.torque, f.moment_y.hypot(f.moment_z)]
                })
            })
            .collect();
        Read { moves, along }
    }

    /// Runs it in all ways; returns how it is as drawn.
    fn the_same(&self, name: &str, draft: bool, size: f64) -> [f64; 3] {
        let want = self.run(&AS_THEY_ARE, draft, size);
        let most = want.largest();
        println!("| {name} | draft {draft}, {size} mm | {most:.5?} |");
        // One beam alone has no order.
        let ways = if self.ends.len() == 1 { 1 } else { 3 };
        for drawn in OTHERWISE.iter().take(ways) {
            let off = want.off(&self.run(drawn, draft, size));
            println!(
                "|   {} | {:.1e} {:.1e} {:.1e} |",
                drawn.name, off[0], off[1], off[2]
            );
            // As the program's own test of a bar has it (1e-6 of the largest).
            assert!(
                off.iter().all(|v| *v < 1e-6),
                "{name}, {}: {off:?}",
                drawn.name
            );
        }
        most
    }
}

/// A flat sheet 600 × 40 with a bar beside its middle, so that it is twisted too.
fn flat(from: f64, to: f64, count: u32) -> Bars {
    let at = |i: u32| from + (to - from) * f64::from(i) / f64::from(count);
    Bars {
        script: "Rectangle(1) = {0,-20,0, 600,40, 0};",
        points: (0..=count).map(|i| [at(i), 4.0, 17.5]).collect(),
        ends: (1..=count).map(|i| [i, i + 1]).collect(),
        fixed: |x| x[0] < 0.1,
        pulled: |x| x[0] > 599.9,
        force: [0.0, 30.0, -100.0],
    }
}

const MESHES: [(bool, f64); 4] = [(false, 40.0), (false, 13.0), (true, 40.0), (true, 13.0)];

/// Drawn as one, two and four beams it is one bar. The highest pull and moment are read at a node, where they
/// are off by half a step, so they change with the length of the elements (docs/BENCHMARKS.md, section 17).
/// `bent`: the limit for the moment, in %.
fn one_bar(name: &str, from: f64, to: f64, bent: f64, meshes: &[(bool, f64)]) {
    for &(draft, size) in meshes {
        let [one, two, four] =
            [1, 2, 4].map(|n| flat(from, to, n).the_same(&format!("{name}, {n}"), draft, size));
        for few in [one, two] {
            near("moves", few[0], four[0], 0.02);
            near("force", few[1], four[1], 1.5);
            near("moment", few[2], four[2], bent);
        }
    }
}

#[test]
fn a_bar_is_the_same_however_it_is_drawn() {
    if gmsh() {
        one_bar("on the sheet", 0.0, 600.0, 1.5, &MESHES);
    }
}

/// The sheet ends below the bar, inside an element.
#[test]
fn a_bar_partly_on_the_sheet() {
    if gmsh() {
        one_bar("beyond the sheet", 0.0, 733.0, 1.5, &MESHES[1..3]);
        // Its highest moment is where the sheet begins, a peak between two nodes.
        one_bar("beyond both ends", -57.0, 671.0, 5.0, &MESHES[1..3]);
    }
}

/// On a curve every beam has its own direction.
#[test]
fn a_curved_bar_is_the_same_however_it_is_drawn() {
    if !gmsh() {
        return;
    }
    // The bar lies flat: its height is along Z.
    let on = |a: f64| [105.5 * a.cos(), 105.5 * a.sin(), 32.0];
    let arc = Bars {
        script: "Circle(1) = {0,0,0, 100, 0, 2}; Extrude {0,0,60} { Curve{1}; }",
        points: (0..=16).map(|i| on(f64::from(i) * 0.125)).collect(),
        ends: (1..=16).map(|i| [i, i + 1]).collect(),
        fixed: |x| x[1].abs() < 0.1,
        pulled: |x| x[0] < -41.5,
        force: [50.0, 0.0, 40.0],
    };
    // All round a tube.
    let turn = std::f64::consts::TAU / 48.0;
    let ring = Bars {
        script: "Circle(1) = {0,0,0, 100}; Extrude {0,0,60} { Curve{1}; }",
        points: (0..48).map(|i| on(f64::from(i) * turn)).collect(),
        ends: (0..48).map(|i| [i + 1, (i + 1) % 48 + 1]).collect(),
        fixed: |x| x[2] < 0.1,
        pulled: |x| x[2] > 59.9,
        force: [50.0, 20.0, 0.0],
    };
    for (draft, size) in [(false, 15.0), (true, 15.0)] {
        arc.the_same("arc", draft, size);
        ring.the_same("ring", draft, size);
    }
}

/// At a corner, and where bars cross, one hat lies on beams of several directions. The turn about each is
/// held, whichever way they point.
#[test]
fn bars_that_meet_are_the_same_however_they_are_drawn() {
    if !gmsh() {
        return;
    }
    let bars = Bars {
        script: "Rectangle(1) = {0,-100,0, 400,200, 0};",
        points: vec![
            [0.0, 11.0, 17.5],
            [180.0, 11.0, 17.5],
            [400.0, 11.0, 17.5],
            [180.0, 90.0, 17.5],
            [180.0, -80.0, 17.5],
            [330.0, -80.0, 17.5],
        ],
        ends: vec![[1, 2], [2, 3], [4, 2], [2, 5], [5, 6]],
        fixed: |x| x[0] < 0.1,
        pulled: |x| x[0] > 399.9,
        force: [0.0, 30.0, -100.0],
    };
    for (draft, size) in [MESHES[1], MESHES[2]] {
        bars.the_same("meeting", draft, size);
    }
}
