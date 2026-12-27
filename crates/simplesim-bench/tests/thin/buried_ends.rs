//! Walls of sheets with more than one edge inside a solid (issue #366), against one solid with the same shape: walls that
//! go on beyond the end of the block that they are cast into, or from one block into the next, and ribs in a corner. The tables for
//! docs/BENCHMARKS.md, section 19:
//!
//! `cargo test -p simplesim-bench --test thin -- --ignored --nocapture --test-threads=1 buried_ends`

use super::*;
use simplesim_core::assembly::{Joint, joints_current, run_problems};
use simplesim_core::design::RowState;
use simplesim_core::design_table::is_out_of_date;

/// Thickness of the wall (mm).
const T: f64 = 10.0;

/// What the wall is in. The wall lies in the plane x = 0.
#[derive(Clone, Copy, Debug, PartialEq)]
enum In {
    /// One block below the whole wall.
    One,
    /// Two blocks that touch at mid-length of the wall.
    Touching,
    /// The same with a gap of 0.01.
    Gap,
    /// Two blocks 20 apart.
    Apart,
    /// One block that ends at mid-length of the wall.
    Half,
    /// A plate that lies on a block; the wall goes through it into the block.
    Stacked,
    /// The side of a block: only an upright edge is inside.
    Sideways,
    /// A rib between a floor and a wall: two edges are inside.
    Corner,
    /// A rib between a floor, a wall and a ceiling: three edges are inside.
    Slot,
}
use In::*;

/// The load, 100 N on one edge.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Push {
    /// The upper edge, square to the wall.
    Aside,
    /// The upper edge, up.
    Up,
    /// The upright edge at the far end, square to the wall.
    End,
}
use Push::*;

impl In {
    /// The boxes of every solid: from, size.
    fn solids(self, deep: f64) -> Vec<Vec<[f64; 6]>> {
        let low = 40.0 + if deep > 2.0 { deep * T } else { 0.0 };
        let block = |from: f64, to: f64| vec![[-50.0, from, -low, 100.0, to - from, low]];
        let floor = [-50.0, -40.0, -40.0, 100.0, 140.0, 40.0];
        let back = [-50.0, -40.0, 0.0, 100.0, 40.0, 100.0];
        match self {
            One => vec![block(0.0, 100.0)],
            Touching => vec![block(0.0, 50.0), block(50.0, 100.0)],
            Gap => vec![block(0.0, 50.0), block(50.01, 100.0)],
            Apart => vec![block(0.0, 40.0), block(60.0, 100.0)],
            Half => vec![block(0.0, 50.0)],
            Stacked => vec![
                vec![[-50.0, 0.0, -45.0, 100.0, 100.0, 40.0]],
                vec![[-50.0, 0.0, -5.0, 100.0, 100.0, 5.0]],
            ],
            Sideways => vec![vec![[-50.0, -40.0, 0.0, 100.0, 40.0, 100.0]]],
            Corner => vec![vec![floor, back]],
            Slot => vec![vec![floor, back, [-50.0, -40.0, 60.0, 100.0, 140.0, 40.0]]],
        }
    }

    /// The wall: from (y, z) to (y, z).
    fn wall(self, deep: f64) -> [f64; 4] {
        let d = deep * T;
        match self {
            Sideways => [-d, 10.0, 60.0, 90.0],
            Corner => [-d, -d, 60.0, 60.0],
            Slot => [-d, -d, 60.0, 60.0 + d],
            _ => [10.0, -d, 90.0, 60.0],
        }
    }

    /// The faces that are fixed.
    fn fixed(self, deep: f64) -> impl Fn(&Face) -> bool {
        let back = matches!(self, Sideways | Corner | Slot);
        let low = self.solids(deep)[0][0][2];
        move |f: &Face| {
            if back {
                f.centroid.y < -39.99
            } else {
                f.centroid.z < low + 0.01
            }
        }
    }

    /// Whether a place is on the edge with the load.
    fn loaded(self, push: Push) -> impl Fn(Point) -> bool {
        let [_, _, y, z] = self.wall(0.0);
        // Not on the floor and the ceiling.
        let free = !matches!(self, Corner | Slot);
        move |x: Point| match push {
            Aside | Up => x[2] > z - 1e-3,
            End => {
                x[1] > y - 1e-3 && x[0].abs() < 0.51 * T && (free || (1.0..59.0).contains(&x[2]))
            }
        }
    }

    /// How far the loaded edge moves the way that it is pushed.
    fn moved(self, push: Push, r: &RunResults) -> f64 {
        let is = self.loaded(push);
        let k = if push == Up { 2 } else { 0 };
        let on: Vec<f64> = (r.mesh.nodes.iter().zip(&r.displacement))
            .filter(|(x, _)| is(**x))
            .map(|(_, u)| u[k])
            .collect();
        on.iter().sum::<f64>() / on.len() as f64
    }

    fn force(push: Push) -> Point {
        if push == Up {
            [0.0, 0.0, 100.0]
        } else {
            [100.0, 0.0, 0.0]
        }
    }

    /// All of it as one solid, with Tet10 of this size.
    fn fused(self, deep: f64, push: Push, size: f64) -> f64 {
        if self == Gap {
            return Touching.fused(deep, push, size);
        }
        let m = Model::new();
        m.mesh(|s| {
            s.element = ElementOrder::Quadratic;
            s.size = MeshSize::Value { size };
        });
        let [a, b, c, d] = self.wall(deep);
        let wall = [-0.5 * T, a, b, T, c - a, d - b];
        let boxes: Vec<[f64; 6]> = (self.solids(deep).into_iter().flatten())
            .chain([wall])
            .collect();
        let p = m.solid("All", &union(&boxes));
        m.fix(m.faces(p, self.fixed(deep)), FixtureKind::Fixed);
        let [_, _, y, z] = self.wall(0.0);
        let on = m.faces(p, |f| match push {
            Aside | Up => f.centroid.z > z - 1e-3,
            End => (f.centroid.y - y).abs() < 1e-3,
        });
        m.force(on, Self::force(push));
        self.moved(push, &m.run())
    }

    /// The wall as a sheet.
    fn sheets(self, deep: f64, push: Push, size: f64, draft: bool) -> Model {
        let m = Model::new();
        m.size(size);
        m.mesh(|s| s.draft_shells = draft);
        for (i, boxes) in self.solids(deep).iter().enumerate() {
            let p = m.solid(&format!("Block {}", i + 1), &union(boxes));
            if i == 0 || self != Stacked {
                m.fix(m.faces(p, self.fixed(deep)), FixtureKind::Fixed);
            }
        }
        let [a, b, c, d] = self.wall(deep);
        let script = format!(
            "Point(1) = {{0,{a},{b}}}; Point(2) = {{0,{c},{b}}}; Line(1) = {{1,2}};
Extrude {{0,0,{}}} {{ Curve{{1}}; }}",
            d - b
        );
        let w = m.surface("Wall", &script, T);
        let on = m.edges(w, |x| match push {
            Aside | Up => x[2] > d - 1e-3,
            End => x[1] > c - 1e-3,
        });
        m.force(on, Self::force(push));
        m
    }
}

/// Boxes made one.
fn union(boxes: &[[f64; 6]]) -> String {
    let mut out = String::new();
    for (i, b) in boxes.iter().enumerate() {
        let [x, y, z, a, b, c] = b;
        out += &format!("Box({}) = {{{x},{y},{z}, {a},{b},{c}}};\n", i + 1);
    }
    if boxes.len() > 1 {
        out += &format!(
            "BooleanUnion{{ Volume{{1}}; Delete; }}{{ Volume{{2:{}}}; Delete; }}",
            boxes.len()
        );
    }
    out
}

/// The joints of the wall: edge, length, how deep.
fn of_the_wall(joints: &[Joint]) -> Vec<String> {
    let of = |j: &Joint| {
        let f = j.facts.unwrap();
        let (long, deep) = (f.length.unwrap(), f.distance.unwrap());
        format!("{}: {long:.0} long, {deep:.0} deep", j.name)
    };
    let wall = joints.iter().filter(|j| j.name.contains("Wall"));
    wall.map(of).collect()
}

/// How far the solids move (mm / 1000), 1, 2 and 4 thicknesses deep: Tet10 of 5 mm (`table`). With 8 mm they move 1 to 4 % less.
const SOLIDS: [(In, Push, [f64; 3]); 5] = [
    (Touching, Aside, [5.7570, 5.7571, 5.7880]),
    (Apart, Aside, [6.1552, 6.0478, 6.1017]),
    (Half, Aside, [8.6516, 7.7411, 7.3474]),
    (Half, Up, [0.1268, 0.1031, 0.0929]),
    (Half, End, [6.3932, 4.7002, 3.2117]),
];

/// The sheets against [`SOLIDS`] with elements of this size. A wall that only stands on one block is 5 % too stiff here (8 % with draft elements),
/// and one whose strip in the solid can bend moves up to 18 % too far (`sunk_sheets`).
fn against_solids(size: f64) {
    if !gmsh() {
        return;
    }
    let mut wrong = Vec::new();
    for (shape, push, solids) in SOLIDS {
        for (deep, solid) in [1.0, 2.0, 4.0].into_iter().zip(solids) {
            for draft in [false, true] {
                let m = shape.sheets(deep, push, size, draft);
                let by = 100.0 * (1e3 * shape.moved(push, &m.run()) / solid - 1.0);
                println!(
                    "BURIED {shape:?} {push:?} {deep} deep, {size} mm, draft {draft}: {by:+.1} %"
                );
                let stiff = if draft { -25.0 } else { -12.0 };
                let soft = if deep < 1.5 { 20.0 } else { 0.0 };
                if !(stiff..soft).contains(&by) {
                    wrong.push((shape, push, deep, draft, by));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn against_solids_8_mm() {
    against_solids(8.0);
}

#[test]
fn against_solids_5_mm() {
    against_solids(5.0);
}

/// Two blocks that touch are one block, and a plate on a block too.
#[test]
fn blocks_that_touch_are_one_block() {
    if !gmsh() {
        return;
    }
    for draft in [false, true] {
        for deep in [1.0, 2.0] {
            let moved =
                |shape: In| shape.moved(Aside, &shape.sheets(deep, Aside, 8.0, draft).run());
            let one = moved(One);
            for (shape, percent) in [(Touching, 3.0), (Gap, 3.0), (Stacked, 5.0)] {
                near(&format!("{shape:?} {deep}"), moved(shape), one, percent);
            }
        }
    }
}

/// Projects of version 0.9.6 (`Touching` and `Half`, 1 thickness deep, 25 mm, with a finished design study), saved before the joints
/// and the calculation were corrected: the joints are found again, and the old results are out of date.
#[test]
fn old_projects_must_run_again() {
    if !gmsh() {
        return;
    }
    let old = |name: &str| {
        let data = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data");
        let path = format!("{data}/wall_in_{name}_0_9_6.ssim");
        simplesim_core::file::open(std::path::Path::new(&path)).unwrap()
    };
    for (name, before, after) in [("touching", 4, 2), ("half", 2, 2)] {
        let p = old(name);
        let study = p.studies[0].id;
        let table = |p: &Project| {
            assert_eq!(p.design_studies[0].table[0].state, RowState::Done);
            is_out_of_date(p, &p.design_studies[0])
        };
        assert_eq!(of_the_wall(&p.studies[0].assembly.joints).len(), before);
        assert!(table(&p) && !joints_current(&p, study));
        assert!(
            !run_problems(&p, study).is_empty(),
            "a run without a search is refused"
        );
        let mut s = Session::new(p);
        let (_, problems) = apply_with_joints(&mut s, vec![]).unwrap();
        assert!(problems.is_empty(), "{problems:?}");
        let p = s.project();
        assert_eq!(of_the_wall(&p.studies[0].assembly.joints).len(), after);
        assert!(table(p) && joints_current(p, study));
        assert!(run_problems(p, study).is_empty());
    }
    // A joint that the user renamed stays in the list, and the run says what to do with it. One that is switched off stays off.
    let p = old("touching");
    let study = p.studies[0].id;
    let end = |edge: &str| {
        let all = &p.studies[0].assembly.joints;
        all.iter().find(|j| j.name.contains(edge)).unwrap().id.0
    };
    let (renamed, off) = (end("edge 1 "), end("edge 3 "));
    let mut s = Session::new(p.clone());
    let name = "Upright end".to_string();
    s.apply(Command::Rename { id: renamed, name }).unwrap();
    s.apply(Command::SetSuppressed {
        id: off,
        suppressed: true,
    })
    .unwrap();
    apply_with_joints(&mut s, vec![]).unwrap();
    let kept = |s: &Session, id: u64| {
        let all = &s.project().studies[0].assembly.joints;
        all.iter().find(|j| j.id.0 == id).cloned()
    };
    let j = kept(&s, renamed).unwrap();
    assert!(j.name == "Upright end" && !j.suppressed && j.facts.is_none());
    assert!(kept(&s, off).unwrap().suppressed);
    let why = run_problems(s.project(), study);
    assert_eq!(why.len(), 1, "{why:?}");
    assert!(why[0].contains("Joint 'Upright end': its two sides do not touch"));
    assert!(why[0].contains("or switch it off"));
    s.apply(Command::SetSuppressed {
        id: renamed,
        suppressed: true,
    })
    .unwrap();
    apply_with_joints(&mut s, vec![]).unwrap();
    assert!(run_problems(s.project(), study).is_empty());
}

#[test]
#[ignore = "minutes"]
fn table() {
    if !gmsh() {
        return;
    }
    for shape in [
        One, Touching, Gap, Apart, Half, Stacked, Sideways, Corner, Slot,
    ] {
        for push in [Aside, Up, End] {
            let wanted = match shape {
                Half => true,
                Sideways | Corner | Slot => push == End,
                _ => push != End,
            };
            for deep in [0.0, 0.5, 1.0, 1.5, 2.0, 4.0] {
                let last = if matches!(shape, Corner | Slot) {
                    2.0
                } else {
                    4.0
                };
                if !wanted || deep > last {
                    continue;
                }
                let solid = [8.0, 5.0].map(|size| 1e3 * shape.fused(deep, push, size));
                print!(
                    "BURIED {shape:?} {push:?} {deep}: solid {:.4} {:.4};",
                    solid[0], solid[1]
                );
                let mut joints = Vec::new();
                for draft in [false, true] {
                    for size in [25.0, 8.0, 5.0] {
                        let m = shape.sheets(deep, push, size, draft);
                        joints = of_the_wall(&m.joints());
                        match m.try_run() {
                            Ok(r) => {
                                let moved = 1e3 * shape.moved(push, &r);
                                let by = 100.0 * (moved / solid[1] - 1.0);
                                print!(
                                    " {size}{}: {moved:.4} {by:+.0} %;",
                                    if draft { "d" } else { "" }
                                );
                            }
                            Err(e) => print!(" {size}: {e}"),
                        }
                    }
                }
                println!(" {joints:?}");
            }
        }
    }
}
