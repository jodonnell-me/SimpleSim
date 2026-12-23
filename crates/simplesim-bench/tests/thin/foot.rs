//! The end of a beam on a sheet against a solid of the same thing (0.9.6, issue #366): how far the
//! top of a post moves. The table in docs/BENCHMARKS.md, section 17, comes from
//!
//! ```text
//! cargo test -p simplesim-bench --test thin -- --ignored --nocapture --test-threads=1 foot::table
//! ```

use super::*;

/// A post on a plate.
struct Post {
    name: &'static str,
    shape: SectionShape,
    /// The same as Gmsh statements in the plane z = 0, about the centre of its area; x is the
    /// direction of its height.
    area: String,
    /// Thickness of the plate, 120 × 120 mm, fixed all round.
    plate: f64,
    /// Where it stands, from the middle (mm). With one, the side x = 60 is free.
    at: f64,
    /// How far it leans towards x (degrees).
    leans: f64,
    /// Its length (mm).
    high: f64,
}

fn rectangles(list: &[[f64; 4]]) -> String {
    let mut out = String::new();
    for (i, [x, y, w, h]) in list.iter().enumerate() {
        out += &format!("Rectangle({}) = {{{x},{y},0, {w},{h}, 0}};\n", 10 + i);
    }
    let last = 9 + list.len();
    out + &format!("BooleanUnion{{ Surface{{10}}; Delete; }}{{ Surface{{11:{last}}}; Delete; }}\n")
}

fn round(name: &'static str, d: f64, wall: f64, plate: f64) -> Post {
    let mut area = format!("Disk(10) = {{0,0,0, {}}};\n", d / 2.0);
    if wall > 0.0 {
        area += &format!(
            "Disk(11) = {{0,0,0, {}}};\nBooleanDifference{{ Surface{{10}}; Delete; }}{{ Surface{{11}}; Delete; }}\n",
            d / 2.0 - wall
        );
    }
    let shape = match wall > 0.0 {
        true => SectionShape::RoundTube { diameter: d, wall },
        false => SectionShape::RoundBar { diameter: d },
    };
    Post {
        name,
        shape,
        area,
        plate,
        at: 0.0,
        leans: 0.0,
        high: 100.0,
    }
}

fn posts() -> Vec<Post> {
    // The centre of the area of the channel 30 × 20 × 3 from the back of its web.
    let (a, b) = (24.0 * 3.0, 2.0 * 20.0 * 3.0);
    let c = (a * 1.5 + b * 10.0) / (a + b);
    vec![
        round("Tube 20 x 1.5, plate 2", 20.0, 1.5, 2.0),
        round("Bar 10, plate 2", 10.0, 0.0, 2.0),
        round("Bar 20, plate 2", 20.0, 0.0, 2.0),
        // At least 3 times as high as wide, or the run stops.
        Post {
            high: 130.0,
            ..round("Tube 40 x 2, plate 2", 40.0, 2.0, 2.0)
        },
        round("Tube 20 x 1.5, plate 4", 20.0, 1.5, 4.0),
        Post {
            name: "I 30 x 20 x 3, plate 3",
            shape: SectionShape::ISection {
                height: 30.0,
                width: 20.0,
                web: 3.0,
                flange: 3.0,
            },
            area: rectangles(&[
                [-15.0, -10.0, 3.0, 20.0],
                [-12.0, -1.5, 24.0, 3.0],
                [12.0, -10.0, 3.0, 20.0],
            ]),
            plate: 3.0,
            at: 0.0,
            leans: 0.0,
            high: 100.0,
        },
        Post {
            name: "Channel 30 x 20 x 3, plate 3",
            shape: SectionShape::Channel {
                height: 30.0,
                width: 20.0,
                web: 3.0,
                flange: 3.0,
            },
            // Height along x; the web at y = -c (a beam upwards has z = z × x = y).
            area: rectangles(&[
                [-15.0, -c, 3.0, 20.0],
                [-15.0, -c, 30.0, 3.0],
                [12.0, -c, 3.0, 20.0],
            ]),
            plate: 3.0,
            at: 0.0,
            leans: 0.0,
            high: 100.0,
        },
        Post {
            at: 45.0,
            ..round("Tube 20 x 1.5 near a free edge, plate 3", 20.0, 1.5, 3.0)
        },
        Post {
            leans: 30.0,
            ..round("Tube 20 x 1.5 leaning 30 degrees, plate 3", 20.0, 1.5, 3.0)
        },
    ]
}

const LOADS: [(&str, Point); 3] = [
    ("x", [100.0, 0.0, 0.0]),
    ("y", [0.0, 100.0, 0.0]),
    ("down", [0.0, 0.0, -1000.0]),
];

impl Post {
    /// The top of its axis.
    fn top(&self) -> Point {
        let (s, c) = self.leans.to_radians().sin_cos();
        [
            self.at + self.high * s,
            0.0,
            self.plate / 2.0 + self.high * c,
        ]
    }

    fn held(&self) -> impl Fn(Point) -> bool {
        let free = self.at != 0.0;
        move |x: Point| x[0] < -59.9 || x[1].abs() > 59.9 || (x[0] > 59.9 && !free)
    }

    /// Movements of the top for the three loads, along each.
    fn solid(&self, size: f64) -> [f64; 3] {
        let t = self.plate;
        // Starts inside the plate, so that a leaning one meets all of it.
        let script = format!(
            "{}s() = Surface{{:}};
Translate {{0,0,{}}} {{ Surface{{s()}}; }}
Extrude {{0,0,{}}} {{ Surface{{s()}}; }}
Recursive Delete {{ Surface{{s()}}; }}
Rotate {{ {{0,1,0}}, {{0,0,0}}, {} }} {{ Volume{{1}}; }}
Translate {{ {},0,{} }} {{ Volume{{1}}; }}
Box(50) = {{-200,-200,{}, 400,400,200}};
BooleanDifference{{ Volume{{1}}; Delete; }}{{ Volume{{50}}; Delete; }}
Box(51) = {{-60,-60,{}, 120,120,{t}}};
BooleanUnion{{ Volume{{1}}; Delete; }}{{ Volume{{51}}; Delete; }}",
            self.area,
            -20.0,
            self.high + 20.0,
            self.leans.to_radians(),
            self.at,
            t / 2.0,
            -200.0,
            -t / 2.0,
        );
        let top = self.top();
        LOADS.map(|(_, f)| {
            let m = Model::new();
            let p = m.solid("Solid", &script);
            let held = self.held();
            m.fix(
                m.faces(p, |f| {
                    f.centroid.z.abs() < 0.1 && held(f.centroid.to_array())
                }),
                FixtureKind::Fixed,
            );
            let is_top = |f: &Face| norm(sub(f.centroid.to_array(), top)) < 0.5;
            m.force(m.faces(p, is_top), f);
            m.mesh(|s| {
                s.size = MeshSize::Value { size };
                s.element = ElementOrder::Quadratic;
            });
            let r = m.try_run().unwrap();
            let (s, c) = self.leans.to_radians().sin_cos();
            // The movement of the area in the mean.
            let at_top: Vec<usize> = (0..r.mesh.nodes.len())
                .filter(|n| {
                    let d = sub(r.mesh.nodes[*n], top);
                    (d[0] * s + d[2] * c).abs() < 1e-6
                })
                .collect();
            let sum: f64 = at_top
                .iter()
                .map(|n| (0..3).map(|k| r.displacement[*n][k] * f[k]).sum::<f64>())
                .sum();
            sum / at_top.len() as f64 / norm(f)
        })
    }

    fn shell(&self, size: Option<f64>) -> ([f64; 3], usize) {
        let mut nodes = 0;
        let moved = LOADS.map(|(_, f)| {
            let m = Model::new();
            let plate = m.surface(
                "Plate",
                "Rectangle(1) = {-60,-60,0, 120,120, 0};",
                self.plate,
            );
            let s = m.section("Post", self.shape);
            let top = self.top();
            let low = [self.at, 0.0, self.plate / 2.0];
            let mut b = beam(1, 1, 2, s);
            b.direction = Some(vec3([1.0, 0.0, 0.0]));
            let frame = m.frame("Post", &[low, top], vec![b]);
            m.fix(m.edges(plate, self.held()), FixtureKind::Fixed);
            m.force(points(frame, &[2]), f);
            if let Some(size) = size {
                m.size(size);
            }
            let r = m.run();
            nodes = r.mesh.nodes.len();
            // The joint holds all of the foot, also where the post leans over the plate.
            assert!(
                !r.mesh.notes.iter().any(|n| n.contains("not joined")),
                "{:?}",
                r.mesh.notes
            );
            let all = 0..r.mesh.nodes.len();
            let far = |n: &usize| norm(sub(r.mesh.nodes[*n], top));
            let n = all.min_by(|a, b| far(a).total_cmp(&far(b))).unwrap();
            (0..3).map(|k| r.displacement[n][k] * f[k]).sum::<f64>() / norm(f)
        });
        (moved, nodes)
    }
}

/// Movement of the top per solid (mm), from `table_solids`: x, y, down.
const SOLIDS: [[f64; 3]; 9] = [
    [0.60614, 0.60623, 0.37786],
    [1.26041, 1.25971, 0.46462],
    [0.54911, 0.54922, 0.35299],
    [0.37657, 0.37660, 0.19817],
    [0.12502, 0.12501, 0.05713],
    [0.10548, 0.16837, 0.08699],
    [0.12669, 0.14945, 0.08900],
    [0.50956, 0.28441, 0.29779],
    [0.15517, 0.17683, 0.62329],
];

#[test]
#[ignore = "the table of docs/BENCHMARKS.md, minutes"]
fn table_solids() {
    for p in posts() {
        let sizes = [3.0, 2.0];
        let [a, b] = sizes.map(|s| p.solid(s));
        println!(
            "| {} | {b:.5?} | coarser {:.2?} % |",
            p.name,
            [0, 1, 2].map(|k| 100.0 * (a[k] / b[k] - 1.0))
        );
    }
    for ((base, web), _) in WEBS {
        let size = base.min(web).min(3.0);
        let [a, b] = [size, 0.75 * size].map(|s| solid_web(base, web, s));
        println!(
            "| Web {web} on {base} | {b:.6?} | coarser {:.2?} % |",
            [0, 1, 2].map(|k| 100.0 * (a[k] / b[k] - 1.0))
        );
    }
}

#[test]
#[ignore = "the table of docs/BENCHMARKS.md, minutes"]
fn table_posts() {
    for (p, solid) in posts().iter().zip(SOLIDS) {
        for size in [Some(20.0), None, Some(3.0)] {
            let (u, nodes) = p.shell(size);
            let off = [0, 1, 2].map(|k| 100.0 * (u[k] / solid[k] - 1.0));
            println!(
                "| {} | {size:?} | {:+.1} | {:+.1} | {:+.1} | {nodes} |",
                p.name, off[0], off[1], off[2]
            );
        }
    }
}

/// Thick bars on thin plates, where the plate is held close to the bar: (diameter, plate, height).
const THICK_BARS: [(f64, f64, f64); 1] = [(60.0, 3.0, 200.0)];

/// The half y > 0 of a bar on a plate as a solid, with elements of `share` of the plate's thickness in the
/// plate: the movement of the top for a load along x and down.
fn half_solid((d, plate, high): (f64, f64, f64), share: f64) -> [f64; 2] {
    let script = format!(
        "Cylinder(1) = {{0,0,{0}, 0,0,{high}, {1}}};
Box(2) = {{-60,-60,{2}, 120,120,{plate}}};
BooleanUnion{{ Volume{{1}}; Delete; }}{{ Volume{{2}}; Delete; }}
Box(3) = {{-100,-200,-100, 200,200,{3}}};
BooleanDifference{{ Volume{{1}}; Delete; }}{{ Volume{{3}}; Delete; }}",
        plate / 2.0,
        d / 2.0,
        -plate / 2.0,
        high + 200.0
    );
    let top = high + plate / 2.0;
    [[50.0, 0.0, 0.0], [0.0, 0.0, -500.0]].map(|f| {
        let m = Model::new();
        let p = m.solid("Solid", &script);
        let edge = |f: &Face| {
            f.centroid.z.abs() < 0.1 && (f.centroid.x.abs() > 59.9 || f.centroid.y > 59.9)
        };
        m.fix(m.faces(p, edge), FixtureKind::Fixed);
        m.hold(
            m.faces(p, |f| f.centroid.y.abs() < 1e-6),
            [false, true, false],
        );
        m.force(m.faces(p, |f| (f.centroid.z - top).abs() < 1e-6), f);
        let sheet = m.faces(p, |f| f.centroid.z.abs() < plate && f.centroid.y > 1.0);
        m.mesh(|s| {
            s.size = MeshSize::Value { size: d / 6.0 };
            s.element = ElementOrder::Quadratic;
            s.controls = vec![MeshControl {
                region: MeshRegion::Target {
                    target: sheet.clone(),
                },
                size: share * plate,
                growth: 1.4,
            }];
        });
        let r = m.try_run().unwrap();
        println!("  {} nodes", r.mesh.nodes.len());
        // Half the plate under half the force moves as the whole.
        mean_along(&r, 0..r.mesh.nodes.len(), |x| (x[2] - top).abs() < 1e-6, f)
    })
}

#[test]
#[ignore = "the table of docs/BENCHMARKS.md, minutes"]
fn table_thick_bars() {
    for case in THICK_BARS {
        let [a, b] = [0.75, 0.5].map(|share| half_solid(case, share));
        let mut p = round("Bar", case.0, 0.0, case.1);
        p.high = case.2;
        for size in [None, Some(4.0), Some(2.0)] {
            let (u, _) = p.shell(size);
            println!(
                "| Bar {} on {} | {size:?} | {:+.1} | {:+.1} | solid coarser {:+.2} {:+.2} % |",
                case.0,
                case.1,
                100.0 * (u[0] / b[0] - 1.0),
                100.0 * (u[2] / b[1] - 1.0),
                100.0 * (a[0] / b[0] - 1.0),
                100.0 * (a[1] / b[1] - 1.0),
            );
        }
    }
}

/// ((base, web), movement of the top per solid (mm): x, y, down), from `table_solids`.
const WEBS: [((f64, f64), [f64; 3]); 6] = [
    ((4.0, 3.0), [0.086585, 0.011817, 0.054220]),
    ((3.0, 3.0), [0.101121, 0.025956, 0.124996]),
    ((3.0, 6.0), [0.033707, 0.024807, 0.117423]),
    ((2.0, 6.0), [0.085736, 0.079086, 0.385886]),
    ((2.0, 4.0), [0.115177, 0.081552, 0.405735]),
    ((8.0, 2.0), [0.248917, 0.002562, 0.008754]),
];

/// A web (60 mm long, 40 mm high) in the middle of a base (100 × 80 mm, held at both short sides).
fn solid_web(base: f64, web: f64, size: f64) -> [f64; 3] {
    let top = |x: Point| x[2] > base / 2.0 + 39.99;
    LOADS.map(|(_, f)| {
        let m = Model::new();
        let script = format!(
            "Box(1) = {{-50,-40,{}, 100,80,{base}}};
Box(2) = {{{},-30,{}, {web},60,40}};
BooleanUnion{{ Volume{{1}}; Delete; }}{{ Volume{{2}}; Delete; }}",
            -base / 2.0,
            -web / 2.0,
            base / 2.0
        );
        let p = m.solid("Solid", &script);
        m.fix(
            m.faces(p, |f| f.centroid.x.abs() > 49.9),
            FixtureKind::Fixed,
        );
        m.force(m.faces(p, |f| top(f.centroid.to_array())), f);
        m.mesh(|s| {
            s.size = MeshSize::Value { size };
            s.element = ElementOrder::Quadratic;
        });
        let r = m.try_run().unwrap();
        mean_along(&r, 0..r.mesh.nodes.len(), top, f)
    })
}

/// How far the same of sheets is off (%), and the notes.
fn sheet_web((base, web): (f64, f64), solid: [f64; 3], size: f64) -> ([f64; 3], Vec<String>) {
    let top = |x: Point| x[2] > base / 2.0 + 39.99;
    let mut notes = Vec::new();
    let off = [0, 1, 2].map(|k| {
        let f = LOADS[k].1;
        let m = Model::new();
        let a = m.surface("Base", "Rectangle(1) = {-50,-40,0, 100,80, 0};", base);
        let script = format!(
            "Rectangle(1) = {{0,-30,{0}, 40,60, 0}};
Rotate {{ {{0,1,0}}, {{0,0,{0}}}, -Pi/2 }} {{ Surface{{1}}; }}",
            base / 2.0
        );
        let b = m.surface("Web", &script, web);
        m.fix(m.edges(a, |x| x[0].abs() > 49.9), FixtureKind::Fixed);
        m.force(m.edges(b, top), f);
        m.size(size);
        let r = m.run();
        notes.clone_from(&r.mesh.notes);
        let own = r
            .mesh
            .parts
            .iter()
            .find(|p| p.keys.part == b)
            .unwrap()
            .nodes
            .clone();
        100.0 * (mean_along(&r, own, top, f) / solid[k] - 1.0)
    });
    (off, notes)
}

#[test]
#[ignore = "the table of docs/BENCHMARKS.md, minutes"]
fn table_webs() {
    for (web, solid) in WEBS {
        for size in [20.0, 8.0, 3.0] {
            let (off, _) = sheet_web(web, solid, size);
            println!(
                "| Web {} on {} | {size} | {:+.1} | {:+.1} | {:+.1} |",
                web.1, web.0, off[0], off[1], off[2]
            );
        }
    }
}

/// A web three times as thick as its base holds it over its own width; where the elements are too large
/// for that, a note says so.
#[test]
fn a_thick_web_on_a_thin_base() {
    if !gmsh() {
        return;
    }
    let (web, solid) = WEBS[3];
    for size in [8.0, 3.0] {
        let (off, notes) = sheet_web(web, solid, size);
        println!("{off:.1?}");
        assert!(off.iter().all(|v| v.abs() < 5.0), "{off:?}");
        assert!(!notes.iter().any(|n| n.contains("thicker one")));
    }
    let (_, notes) = sheet_web(web, solid, 20.0);
    assert!(notes.iter().any(|n| n.contains("thicker one")), "{notes:?}");
}

/// The top of every post moves as that of the solid, and nearly the same with any mesh.
#[test]
fn posts_on_plates() {
    if !gmsh() {
        return;
    }
    for (p, solid) in posts().iter().zip(SOLIDS) {
        let [a, b] = [Some(20.0), None].map(|size| p.shell(size).0);
        for k in 0..3 {
            let what = format!("{}, {}", p.name, LOADS[k].0);
            // The channel is twisted by the load across it, and a beam does not know that its end
            // cannot warp (the held-warping note).
            let limit = if p.name.starts_with("Channel") && k == 0 {
                9.0
            } else {
                6.5
            };
            near(&what, a[k], solid[k], limit);
            near(&format!("{what}, two meshes"), a[k], b[k], 1.5);
        }
    }
}

/// Elements far smaller than the section, as a user can set them: no condition of the joint joins all nodes
/// below the section, which took 13 GB. A joint with a condition of more than 1000 nodes is refused, so
/// that this runs is the proof. The movement goes on smoothly from the coarser meshes, over the change
/// from means to hats alone.
#[test]
fn a_foot_on_a_very_fine_mesh() {
    if !gmsh() {
        return;
    }
    let mut last: Option<[f64; 3]> = None;
    let draft = |draft: bool| {
        let m = Model::new();
        let plate = m.surface("Plate", "Rectangle(1) = {-60,-60,0, 120,120, 0};", 2.0);
        let s = m.section("Post", SectionShape::RoundBar { diameter: 20.0 });
        let at = [[0.0, 0.0, 1.0], [0.0, 0.0, 101.0]];
        let f = m.frame("Post", &at, vec![beam(1, 1, 2, s)]);
        m.fix(m.edges(plate, |x| x[0].abs() > 59.9), FixtureKind::Fixed);
        m.force(points(f, &[2]), [100.0, 0.0, 0.0]);
        m.mesh(|x| x.draft_shells = draft);
        let notes = m.run().mesh.notes.clone();
        notes.iter().any(|n| n.contains("more than 10 % off"))
    };
    assert!(draft(true) && !draft(false));
    let mut p = round("Bar 80 on 2", 80.0, 0.0, 2.0);
    p.high = 300.0;
    for size in [20.0, 13.0, 9.0, 5.0, 2.5] {
        let (u, nodes) = p.shell(Some(size));
        println!("{size}: {u:.6?} {nodes} nodes");
        if let Some(last) = last {
            for k in 0..3 {
                near("next mesh", u[k], last[k], 4.0);
            }
        }
        last = Some(u);
    }
}

/// Everything within the outline of the section and one size of it round that counts as not right.
#[test]
fn the_area_round_a_foot() {
    if !gmsh() {
        return;
    }
    let m = Model::new();
    let plate = m.surface("Plate", "Rectangle(1) = {-60,-60,0, 120,120, 0};", 2.0);
    let shape = SectionShape::RoundTube {
        diameter: 20.0,
        wall: 1.5,
    };
    let s = m.section("Post", shape);
    let f = m.frame(
        "Post",
        &[[0.0, 0.0, 1.0], [0.0, 0.0, 101.0]],
        vec![beam(1, 1, 2, s)],
    );
    m.fix(m.edges(plate, |x| x[0].abs() > 59.9), FixtureKind::Fixed);
    m.force(points(f, &[2]), [100.0, 0.0, 0.0]);
    for size in [20.0, 5.0] {
        m.size(size);
        let r = m.run();
        let a = r.assembly.as_deref().unwrap();
        for (n, x) in r.mesh.nodes.iter().enumerate() {
            if x[2] == 0.0 && x[0].hypot(x[1]) < 30.0 {
                assert!(a.unreliable_nodes[n], "{x:?}");
            }
        }
        let place = a.highest_stress_elsewhere.unwrap().position;
        assert!(place[0].hypot(place[1]) > 29.0, "{place:?}");
    }
}

/// The mean movement along `f` of the nodes that `is` accepts.
fn mean_along(
    r: &RunResults,
    nodes: std::ops::Range<usize>,
    is: impl Fn(Point) -> bool,
    f: Point,
) -> f64 {
    let list: Vec<usize> = nodes.filter(|n| is(r.mesh.nodes[*n])).collect();
    assert!(!list.is_empty());
    let sum: f64 = list
        .iter()
        .map(|n| (0..3).map(|k| r.displacement[*n][k] * f[k]).sum::<f64>())
        .sum();
    sum / list.len() as f64 / norm(f)
}
