//! Walls of sheets that leave a solid beside their buried edge (issue #366), against one solid with the same shape: through a face on
//! which the sheet has no edge, or with only a part of their thickness on the solid. The table for docs/BENCHMARKS.md, section 19:
//!
//! `cargo test -p simplesim-bench --test thin -- --ignored --nocapture --test-threads=1 leaving_walls`

use super::*;

/// The wall, 60 high above the block, and what it is in: 40 deep, fixed below. 100 N on the upper edge.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Wall {
    /// Flat, 10 thick and 80 long, its middle so far outside the side of the block.
    Overhang(f64),
    /// A tube of the middle radius 30, 8 thick, on a round boss of this radius, pushed sideways.
    Boss(f64),
    /// A quarter circle of radius 60, 8 thick, that leaves the end of its block.
    Quarter,
    /// Flat, 10 thick and 80 long, turned by this angle from the side of the block through which it leaves.
    Slant(f64),
    /// Flat, 10 thick and 80 long, over a block of 40 in its middle: both upright ends are outside.
    Middle,
    /// Flat, over a pocket of 40 × 20, 30 deep.
    Pocket,
    /// Flat, over a hole of 20.
    Hole,
    /// Flat, over a step of 10 in the block.
    Stepped,
    /// Flat, 10 thick and 80 long, the block ends at mid-length: pushed along itself.
    Along,
}
use Wall::*;

/// Every wall with its depths (mm) and how far it moves as a solid (mm / 1000, Tet10 of 5 mm, `table`), and between which limits (%) the sheets
/// of 8 and 5 mm are. These are what they are today, with 3 % room, and not how good they should be: docs/BENCHMARKS.md tells the known limits.
type Known = (Wall, &'static [(f64, f64)], [f64; 2]);
const WALLS: [Known; 12] = [
    (
        Overhang(0.5),
        &[
            (0.0, 14.4364),
            (5.0, 8.6028),
            (10.0, 7.0670),
            (20.0, 6.5691),
        ],
        [-28.0, 13.0],
    ),
    (
        Overhang(2.0),
        &[
            (0.0, 26.4251),
            (5.0, 10.0711),
            (10.0, 7.4076),
            (20.0, 6.6240),
        ],
        [-41.0, 8.0],
    ),
    (
        Boss(29.0),
        &[(0.0, 0.5139), (4.0, 0.4806), (8.0, 0.4496), (16.0, 0.4105)],
        [-24.0, 0.0],
    ),
    (
        Boss(27.0),
        &[(0.0, 0.7203), (4.0, 0.6250), (8.0, 0.5591), (16.0, 0.4866)],
        [-28.0, 0.0],
    ),
    (
        Quarter,
        &[
            (0.0, 18.6358),
            (5.0, 15.3406),
            (10.0, 12.4753),
            (20.0, 8.7805),
        ],
        [-22.0, 8.0],
    ),
    (
        Slant(25.0),
        &[(0.0, 9.4486), (5.0, 8.2228), (10.0, 7.3927), (20.0, 6.7717)],
        [-23.0, 5.0],
    ),
    (
        Slant(45.0),
        &[
            (0.0, 15.5553),
            (5.0, 13.3383),
            (10.0, 11.5351),
            (20.0, 9.6072),
        ],
        [-20.0, 20.0],
    ),
    (
        Middle,
        &[(0.0, 8.5569), (5.0, 7.6735), (10.0, 7.0746), (20.0, 6.6086)],
        [-14.0, 25.0],
    ),
    (
        Pocket,
        &[(0.0, 6.6724), (5.0, 6.3535), (10.0, 6.1603), (20.0, 6.0495)],
        [-18.0, 19.0],
    ),
    (
        Hole,
        &[(0.0, 6.5345), (5.0, 6.2109), (10.0, 6.0384), (20.0, 5.9575)],
        [-16.0, 15.0],
    ),
    (
        Stepped,
        &[
            (10.0, 6.7044),
            (15.0, 6.6960),
            (20.0, 6.7074),
            (30.0, 6.7013),
        ],
        [-20.0, 5.0],
    ),
    (
        Along,
        &[(0.0, 1.0682), (5.0, 0.9967), (10.0, 0.9198), (20.0, 0.7772)],
        [-22.0, 18.0],
    ),
];

impl Wall {
    fn thick(self) -> f64 {
        if matches!(self, Boss(_) | Quarter) {
            8.0
        } else {
            10.0
        }
    }

    /// The solid that it is in, as volume 1.
    fn block(self) -> String {
        let boxes = |list: &[[f64; 6]]| {
            let mut out = String::new();
            for (i, [x, y, z, a, b, c]) in list.iter().enumerate() {
                out += &format!("Box({}) = {{{x},{y},{z}, {a},{b},{c}}};\n", i + 11);
            }
            match list.len() {
                1 => out.replace("Box(11)", "Box(1)"),
                n => {
                    out + &format!(
                        "BooleanUnion(1) = {{ Volume{{11}}; Delete; }}{{ Volume{{12:{}}}; Delete; }};\n",
                        n + 10
                    )
                }
            }
        };
        match self {
            Overhang(by) => boxes(&[[by, 0.0, -40.0, 100.0, 100.0, 40.0]]),
            Boss(r) => format!("Cylinder(1) = {{0,0,-40, 0,0,40, {r}}};\n"),
            Quarter => boxes(&[[0.0, -30.0, -40.0, 110.0, 60.0, 40.0]]),
            Slant(_) => boxes(&[[-60.0, 0.0, -40.0, 80.0, 110.0, 40.0]]),
            Middle => boxes(&[[-50.0, 30.0, -40.0, 100.0, 40.0, 40.0]]),
            Pocket => boxes(&[
                [-50.0, 0.0, -40.0, 100.0, 40.0, 40.0],
                [-50.0, 60.0, -40.0, 100.0, 40.0, 40.0],
                [-50.0, 40.0, -40.0, 30.0, 20.0, 40.0],
                [20.0, 40.0, -40.0, 30.0, 20.0, 40.0],
                [-20.0, 40.0, -40.0, 40.0, 20.0, 10.0],
            ]),
            Hole => "Box(11) = {-50,0,-40, 100,100,40};\nCylinder(12) = {0,50,-40, 0,0,40, 10};
BooleanDifference(1) = { Volume{11}; Delete; }{ Volume{12}; Delete; };\n"
                .into(),
            Stepped => boxes(&[
                [-50.0, 0.0, -40.0, 100.0, 50.0, 40.0],
                [-50.0, 50.0, -40.0, 100.0, 50.0, 30.0],
            ]),
            Along => boxes(&[[-50.0, 0.0, -40.0, 100.0, 50.0, 40.0]]),
        }
    }

    /// The turn of a flat wall and the way that the load pushes.
    fn turned(self) -> (f64, Point) {
        match self {
            Slant(degrees) => {
                let a: f64 = degrees.to_radians();
                (-a, [a.cos(), -a.sin(), 0.0])
            }
            Along => (0.0, [0.0, 1.0, 0.0]),
            _ => (0.0, [1.0, 0.0, 0.0]),
        }
    }

    /// The wall as volume 100.
    fn solid(self, deep: f64) -> String {
        let (t, high) = (self.thick(), 60.0 + deep);
        match self {
            Boss(_) | Quarter => {
                let turn = if self == Quarter { "Pi/2" } else { "2*Pi" };
                let r = if self == Quarter { 60.0 } else { 30.0 };
                let (a, b) = (r + 0.5 * t, r - 0.5 * t);
                format!(
                    "Cylinder(101) = {{0,0,-{deep}, 0,0,{high}, {a}, {turn}}};
Cylinder(102) = {{0,0,-{deep}, 0,0,{high}, {b}, {turn}}};
BooleanDifference(100) = {{ Volume{{101}}; Delete; }}{{ Volume{{102}}; Delete; }};\n"
                )
            }
            _ => format!(
                "Box(100) = {{-{},10,-{deep}, {t},80,{high}}};\nRotate {{{{0,0,1}},{{0,10,0}},{}}} {{ Volume{{100}}; }}\n",
                0.5 * t,
                self.turned().0
            ),
        }
    }

    /// Its middle as a sheet.
    fn sheet(self, deep: f64) -> String {
        let high = 60.0 + deep;
        let line = match self {
            Boss(_) => format!("Circle(1) = {{0,0,-{deep}, 30, 0, 2*Pi}};\n"),
            Quarter => format!("Circle(1) = {{0,0,-{deep}, 60, 0, Pi/2}};\n"),
            _ => format!(
                "Point(1) = {{0,10,-{deep}}}; Point(2) = {{0,90,-{deep}}}; Line(1) = {{1,2}};
Rotate {{{{0,0,1}},{{0,10,0}},{}}} {{ Curve{{1}}; }}\n",
                self.turned().0
            ),
        };
        format!("{line}Extrude {{0,0,{high}}} {{ Curve{{1}}; }}")
    }

    fn run(self, m: &Model, block: PartId, on: Target) -> Result<f64, RunError> {
        m.fix(
            m.faces(block, |f| f.centroid.z < -39.99),
            FixtureKind::Fixed,
        );
        let way = self.turned().1;
        m.force(on, way.map(|c| 100.0 * c));
        let r = m.try_run()?;
        let moved: Vec<f64> = (r.mesh.nodes.iter().zip(&r.displacement))
            .filter(|(x, _)| x[2] > 59.999)
            .map(|(_, u)| (0..3).map(|k| u[k] * way[k]).sum::<f64>())
            .collect();
        Ok(1e3 * moved.iter().sum::<f64>() / moved.len() as f64)
    }

    /// All of it as one solid, with Tet10 of this size.
    fn fused(self, deep: f64, size: f64) -> f64 {
        let m = Model::new();
        m.mesh(|s| {
            s.element = ElementOrder::Quadratic;
            s.size = MeshSize::Value { size };
        });
        let both = format!(
            "{}{}BooleanUnion{{ Volume{{1}}; Delete; }}{{ Volume{{100}}; Delete; }}",
            self.block(),
            self.solid(deep)
        );
        let p = m.solid("All", &both);
        self.run(&m, p, m.faces(p, |f| f.centroid.z > 59.999))
            .unwrap()
    }

    /// The wall as a sheet.
    fn sheets(self, deep: f64, size: f64, draft: bool) -> Result<f64, RunError> {
        let m = Model::new();
        m.size(size);
        m.mesh(|s| s.draft_shells = draft);
        let block = m.solid("Block", &self.block());
        let w = m.surface("Wall", &self.sheet(deep), self.thick());
        self.run(&m, block, m.edges(w, |x| x[2] > 59.999))
    }
}

/// The walls `list` against their solids. At 0 deep the edge is not inside, and the error is that of the strip on the face (`table`).
fn against_solids(list: &[Known]) {
    if !gmsh() {
        return;
    }
    let mut wrong = Vec::new();
    for (wall, depths, [least, most]) in list {
        for (deep, solid) in depths.iter().filter(|x| x.0 > 0.0) {
            for (size, draft) in [(8.0, false), (5.0, false), (8.0, true)] {
                let by = 100.0 * (wall.sheets(*deep, size, draft).unwrap() / solid - 1.0);
                println!("LEAVES {wall:?} {deep} deep, {size} mm, draft {draft}: {by:+.1} %");
                if !(*least..*most).contains(&by) {
                    wrong.push((*wall, *deep, size, draft, by));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Only a part of the thickness is on the solid: the joint that the search finds must hold.
#[test]
fn partly_on_the_solid() {
    against_solids(&WALLS[..4]);
}

/// The sheet leaves the solid through a face on which it has no edge.
#[test]
fn through_the_side_of_the_solid() {
    against_solids(&WALLS[4..8]);
}

#[test]
fn over_a_pocket_a_hole_or_a_step() {
    against_solids(&WALLS[8..]);
}

#[test]
#[ignore = "minutes"]
fn table() {
    if !gmsh() {
        return;
    }
    for (wall, depths, _) in WALLS {
        for (deep, _) in depths {
            let solid = wall.fused(*deep, 5.0);
            print!("LEAVES {wall:?} {deep}: solid {solid:.4};");
            for draft in [false, true] {
                for size in [25.0, 8.0, 5.0] {
                    match wall.sheets(*deep, size, draft) {
                        Ok(moved) => {
                            let by = 100.0 * (moved / solid - 1.0);
                            print!(" {size}{}: {by:+.0};", if draft { "d" } else { "" });
                        }
                        Err(e) => print!(" {size}: {e};"),
                    }
                }
            }
            println!();
        }
    }
}
