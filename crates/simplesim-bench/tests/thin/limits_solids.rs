//! The solids behind the rules of `limits` that go beyond single sheets and beams (issue #367): corners of
//! frames at other angles and other joints, rows of beams, long profiles with short sides, and twisted
//! bars. Only tables, for docs/BENCHMARKS.md, section 19; the tests of the rules are in `limits`.
//!
//! `cargo test -p simplesim-bench --test thin -- --ignored --nocapture --test-threads=1 limits_solids`

use super::*;
use std::f64::consts::PI;
use std::fmt::Write;

/// A member from the corner outwards.
#[derive(Clone, Copy)]
struct Tube {
    /// Its direction in the plane (degrees).
    way: f64,
    long: f64,
    side: f64,
    /// 0 for a solid bar.
    wall: f64,
    square: bool,
}

impl Tube {
    fn shape(&self) -> SectionShape {
        let (side, wall) = (self.side, self.wall);
        match (self.square, wall > 0.0) {
            (true, _) => SectionShape::RectangularTube {
                height: side,
                width: side,
                wall,
            },
            (_, true) => SectionShape::RoundTube {
                diameter: side,
                wall,
            },
            _ => SectionShape::RoundBar { diameter: side },
        }
    }

    fn direction(&self) -> Point {
        let (s, c) = self.way.to_radians().sin_cos();
        [c, s, 0.0]
    }

    fn end(&self) -> Point {
        self.direction().map(|v| v * self.long)
    }
}

/// The solid of some members: all outsides together less all insides. `cut`: two members, each cut off in the
/// plane that halves the angle; otherwise all start at the corner.
fn script(members: &[Tube], cut: bool) -> String {
    let mut out = String::new();
    let mut id = 0;
    let mut lists = [Vec::new(), Vec::new()];
    for (i, m) in members.iter().enumerate() {
        for (inside, half) in [(0, m.side / 2.0), (1, m.side / 2.0 - m.wall)] {
            if inside == 1 && m.wall == 0.0 {
                continue;
            }
            let back = if cut { 80.0 } else { 0.0 };
            id += 1;
            let whole = m.long + back;
            let _ = if m.square {
                let w = 2.0 * half;
                writeln!(
                    out,
                    "Box({id}) = {{{},{},{}, {whole},{w},{w}}};",
                    -back, -half, -half
                )
            } else {
                writeln!(
                    out,
                    "Cylinder({id}) = {{{},0,0, {whole},0,0, {half}}};",
                    -back
                )
            };
            let angle = m.way.to_radians();
            let _ = writeln!(
                out,
                "Rotate {{ {{0,0,1}}, {{0,0,0}}, {angle} }} {{ Volume{{{id}}}; }}"
            );
            if cut {
                let d = sub(m.direction(), members[1 - i].direction());
                let (own, tool) = (id, id + 1);
                id += 2;
                let _ = writeln!(
                    out,
                    "Box({tool}) = {{-600,-600,-100, 600,1200,200}};
Rotate {{ {{0,0,1}}, {{0,0,0}}, {} }} {{ Volume{{{tool}}}; }}
BooleanDifference({id}) = {{ Volume{{{own}}}; Delete; }}{{ Volume{{{tool}}}; Delete; }};",
                    d[1].atan2(d[0])
                );
            }
            lists[inside].push(id.to_string());
        }
    }
    let mut united = |list: &[String], to: usize| {
        if let [first, rest @ ..] = list {
            let _ = if rest.is_empty() {
                writeln!(out, "BooleanFragments{{ Volume{{{first}}}; Delete; }}{{}}")
            } else {
                writeln!(
                    out,
                    "BooleanUnion({to}) = {{ Volume{{{first}}}; Delete; }}{{ Volume{{{}}}; Delete; }};",
                    rest.join(",")
                )
            };
        }
        if list.len() == 1 {
            list[0].clone()
        } else {
            to.to_string()
        }
    };
    let outside = united(&lists[0], 900);
    let inside = united(&lists[1], 901);
    if !lists[1].is_empty() {
        let _ = writeln!(
            out,
            "BooleanDifference{{ Volume{{{outside}}}; Delete; }}{{ Volume{{{inside}}}; Delete; }}"
        );
    }
    out
}

/// Mean movement of the nodes that `is` takes.
fn mean(r: &RunResults, is: impl Fn(Point) -> bool) -> Point {
    let on: Vec<usize> = (0..r.mesh.nodes.len())
        .filter(|n| is(r.mesh.nodes[*n]))
        .collect();
    let sum = |k: usize| on.iter().map(|n| r.displacement[*n][k]).sum::<f64>();
    [0, 1, 2].map(|k| sum(k) / on.len() as f64)
}

fn tet10(m: &Model, size: f64) {
    m.mesh(|s| {
        s.size = MeshSize::Value { size };
        s.element = ElementOrder::Quadratic;
    });
}

/// Members that meet in a corner; the first ones are held at their ends, the last one is pushed at its end with
/// 100 N in the plane and 100 N out of it, both square to it.
fn joint(what: &str, members: &[Tube], cut: bool, size: f64) {
    let last = members[members.len() - 1];
    let d = last.direction();
    let ways = [[-d[1], d[0], 0.0], [0.0, 0.0, 1.0]];
    let load: Point = [0, 1, 2].map(|k| 100.0 * (ways[0][k] + ways[1][k]));
    let count = members.len() as u32;
    let m = Model::new();
    let mut at = vec![[0.0; 3]];
    at.extend(members.iter().map(Tube::end));
    let beams = (members.iter().zip(1..))
        .map(|(t, i)| beam(i, 1, i + 1, m.section(&format!("S{i}"), t.shape())))
        .collect();
    let f = m.frame("Frame", &at, beams);
    m.fix(
        points(f, &(2..=count).collect::<Vec<_>>()),
        FixtureKind::Fixed,
    );
    m.force(points(f, &[count + 1]), load);
    let r = m.run();
    let beams = r.displacement[node_at(&r, count + 1)];

    let m = Model::new();
    let p = m.solid("Solid", &script(members, cut));
    let at_end = |t: &Tube, x: Point| {
        let far = sub(x, t.end());
        far.iter()
            .zip(t.direction())
            .map(|(a, b)| a * b)
            .sum::<f64>()
            .abs()
            < 1e-3
            && norm(far) < t.side
    };
    for t in &members[..members.len() - 1] {
        m.fix(
            m.faces(p, |f| at_end(t, f.centroid.to_array())),
            FixtureKind::Fixed,
        );
    }
    m.force(m.faces(p, |f| at_end(&last, f.centroid.to_array())), load);
    tet10(&m, size);
    let r = m.try_run().unwrap();
    let solid = mean(&r, |x| at_end(&last, x));
    let along = |u: Point, w: Point| u.iter().zip(w).map(|(a, b)| a * b).sum::<f64>();
    let more = ways.map(|w| 100.0 * (along(solid, w) / along(beams, w) - 1.0));
    println!(
        "| {what} | {size} mm, {} nodes | {:+.1} | {:+.1} |",
        r.mesh.nodes.len(),
        more[0],
        more[1]
    );
}

#[test]
#[ignore = "the table of docs/BENCHMARKS.md, minutes"]
fn table_angles() {
    for square in [false, true] {
        for wall in [2.0, 1.0] {
            for turn in [0.0, 20.0, 45.0, 70.0, 90.0, 110.0, 135.0] {
                let tube = |way| Tube {
                    way,
                    long: 200.0,
                    side: 20.0,
                    wall,
                    square,
                };
                let what = format!(
                    "{} tube 20 x {wall}, {turn}°",
                    if square { "square" } else { "round" }
                );
                joint(&what, &[tube(180.0), tube(turn)], true, 3.5);
            }
        }
    }
    for turn in [45.0, 90.0, 135.0] {
        for (wall, size) in [(2.0, 2.4), (1.0, 2.2)] {
            let tube = |way| Tube {
                way,
                long: 200.0,
                side: 20.0,
                wall,
                square: false,
            };
            let what = format!("round tube 20 x {wall}, {turn}°, finer");
            joint(&what, &[tube(180.0), tube(turn)], true, size);
        }
    }
}

#[test]
#[ignore = "the table of docs/BENCHMARKS.md, minutes"]
fn table_joints() {
    for (square, below, on, sizes) in [
        (false, [20.0, 2.0], [20.0, 2.0], &[3.5, 2.4][..]),
        (false, [20.0, 1.0], [20.0, 1.0], &[3.5, 2.5]),
        (false, [40.0, 2.0], [20.0, 2.0], &[5.0, 3.5]),
        (false, [40.0, 2.0], [12.0, 0.0], &[5.0, 3.5]),
        (false, [60.0, 2.0], [20.0, 2.0], &[5.0]),
        (false, [40.0, 2.0], [40.0, 2.0], &[5.0]),
        (false, [40.0, 4.0], [20.0, 2.0], &[5.0]),
        (false, [40.0, 8.0], [20.0, 2.0], &[5.0]),
        (false, [20.0, 4.0], [20.0, 4.0], &[4.0]),
        (false, [40.0, 0.0], [20.0, 2.0], &[5.0]),
        (true, [20.0, 2.0], [20.0, 2.0], &[3.5]),
        (true, [40.0, 2.0], [20.0, 2.0], &[5.0]),
        (true, [40.0, 4.0], [20.0, 2.0], &[5.0]),
    ] {
        let tube = |way, long, [side, wall]: [f64; 2]| Tube {
            way,
            long,
            side,
            wall,
            square,
        };
        let members = [
            tube(180.0, 200.0, below),
            tube(0.0, 200.0, below),
            tube(90.0, 150.0, on),
        ];
        for size in sizes {
            joint(
                &format!("{on:?} on {below:?}, square: {square}"),
                &members,
                false,
                *size,
            );
        }
    }
}

/// Bars with steps, held at one end and pushed at the other: Timoshenko's beam, as the program calculates it,
/// also where the program refuses the row.
#[test]
#[ignore = "the table of docs/BENCHMARKS.md, minutes"]
fn table_shafts() {
    for (pieces, size) in [
        (vec![[20.0, 200.0]], 5.0),
        (vec![[20.0, 40.0], [30.0, 300.0], [20.0, 40.0]], 7.0),
        (vec![[20.0, 40.0], [30.0, 300.0], [20.0, 40.0]], 5.0),
        ([[20.0, 50.0], [25.0, 50.0]].repeat(3), 5.0),
        (vec![[20.0, 40.0], [30.0, 100.0], [20.0, 40.0]], 5.0),
        (vec![[20.0, 200.0], [100.0, 20.0], [20.0, 200.0]], 6.0),
        (vec![[60.0, 100.0], [20.0, 200.0]], 6.0),
        ([[20.0, 20.0], [40.0, 20.0]].repeat(5), 6.0),
    ] {
        let whole: f64 = pieces.iter().map(|p| p[1]).sum();
        let (mut x, mut beams, mut text) = (0.0, 0.0, String::new());
        for (i, [d, l]) in pieces.iter().enumerate() {
            let _ = writeln!(
                text,
                "Cylinder({}) = {{{x},0,0, {l},0,0, {}}};",
                i + 1,
                d / 2.0
            );
            let (inertia, area) = (PI / 64.0 * d.powi(4), PI / 4.0 * d * d);
            let shear = 6.0 * (1.0 + NU) / (7.0 + 6.0 * NU) * E / (2.0 * (1.0 + NU)) * area;
            let from = whole - x;
            beams += 100.0 * (from.powi(3) - (from - l).powi(3)) / (3.0 * E * inertia)
                + 100.0 * l / shear;
            x += l;
        }
        if pieces.len() > 1 {
            let _ = writeln!(
                text,
                "BooleanUnion{{ Volume{{1}}; Delete; }}{{ Volume{{2:{}}}; Delete; }}",
                pieces.len()
            );
        }
        let m = Model::new();
        let p = m.solid("Shaft", &text);
        m.fix(m.faces(p, |f| f.centroid.x < 1e-6), FixtureKind::Fixed);
        m.force(
            m.faces(p, |f| f.centroid.x > whole - 1e-6),
            [0.0, 0.0, 100.0],
        );
        tet10(&m, size);
        let solid = mean(&m.try_run().unwrap(), |q| q[0] > whole - 1e-6)[2];
        println!(
            "{pieces:?}: solid {solid:.5e} ({size} mm), beams {:+.1} %",
            100.0 * (beams / solid - 1.0)
        );
    }
}

/// Part of a circle of a round bar of 10 mm as a row of straight beams against a solid ring.
#[test]
#[ignore = "the table of docs/BENCHMARKS.md, minutes"]
fn table_curves() {
    for (radius, count, degrees) in [
        (100.0, 16, 270.0),
        (100.0, 24, 180.0),
        (60.0, 8, 180.0),
        (60.0, 4, 90.0),
    ] {
        let (s, c) = f64::to_radians(degrees).sin_cos();
        let end = [radius * c, radius * s, 0.0];
        let load = [0.0, 10.0, 10.0];
        let m = Model::new();
        let p = m.solid(
            "Ring",
            &format!(
                "Disk(1) = {{{radius},0,0, 5}}; Rotate {{ {{1,0,0}}, {{{radius},0,0}}, Pi/2 }} {{ Surface{{1}}; }}
Extrude {{ {{0,0,1}}, {{0,0,0}}, {} }} {{ Surface{{1}}; }}\nDelete {{ Surface{{1}}; }}",
                degrees.to_radians()
            ),
        );
        let at = |f: &Face, x: Point| norm(sub(f.centroid.to_array(), x)) < 0.1;
        m.fix(
            m.faces(p, |f| at(f, [radius, 0.0, 0.0])),
            FixtureKind::Fixed,
        );
        m.force(m.faces(p, |f| at(f, end)), load);
        tet10(&m, 4.0);
        let solid = mean(&m.try_run().unwrap(), |x| {
            norm(sub(x, end)) < 5.01 && (x[0] * s - x[1] * c).abs() < 1e-3
        });
        for count in [count, 4 * count] {
            let m = Model::new();
            let section = m.section("Bar", SectionShape::RoundBar { diameter: 10.0 });
            let at: Vec<Point> = (0..=count)
                .map(|i| {
                    let a = f64::to_radians(degrees * f64::from(i) / f64::from(count));
                    [radius * a.cos(), radius * a.sin(), 0.0]
                })
                .collect();
            let beams = (1..=count).map(|i| beam(i, i, i + 1, section)).collect();
            let f = m.frame("Row", &at, beams);
            m.fix(points(f, &[1]), FixtureKind::Fixed);
            m.force(points(f, &[count + 1]), load);
            let r = m.run();
            let u = r.displacement[node_at(&r, count + 1)];
            println!(
                "R {radius}, {degrees}°, {count} beams: {:+.1} % in the plane, {:+.1} % out of it",
                100.0 * (u[1] / solid[1] - 1.0),
                100.0 * (u[2] / solid[2] - 1.0)
            );
        }
    }
}

/// Sheets along x, as lines (y, z) to (y, z), upwards or to the right, against the solid that they are the
/// middles of.
fn profile(what: &str, lines: &[[f64; 4]], t: f64, l: f64, side: Option<f64>) {
    let (mut solid, mut sheets) = (String::new(), String::new());
    let mut id = 0;
    let mut add = |a: [f64; 2], b: [f64; 2]| {
        id += 1;
        let _ = writeln!(
            solid,
            "Box({id}) = {{0,{},{}, {l},{},{}}};",
            a[0], a[1], b[0], b[1]
        );
    };
    for (i, &[y0, z0, y1, z1]) in lines.iter().enumerate() {
        let h = t / 2.0;
        if y0 == y1 {
            add([y0 - h, z0], [t, z1 - z0]);
        } else {
            add([y0, z0 - h], [y1 - y0, t]);
        }
        let k = 10 * (i + 1);
        let _ = writeln!(
            sheets,
            "Point({k}) = {{0,{y0},{z0}}}; Point({}) = {{0,{y1},{z1}}}; Line({k}) = {{{k},{}}};
Extrude {{{l},0,0}} {{ Curve{{{k}}}; }}",
            k + 1,
            k + 1
        );
        // The corner is full where another sheet comes to this end.
        for (y, z) in [(y0, z0), (y1, z1)] {
            let touches =
                |[p, q, r, s]: &[f64; 4]| (*p..=*r).contains(&y) && (*q..=*s).contains(&z);
            if lines.iter().filter(|x| touches(x)).count() > 1 {
                add([y - h, z - h], [t, t]);
            }
        }
    }
    let _ = writeln!(
        solid,
        "BooleanUnion{{ Volume{{1}}; Delete; }}{{ Volume{{2:{id}}}; Delete; }}"
    );
    sheets += "BooleanFragments{ Surface{:}; Delete; }{}";
    // `side`: the ends of the flat sheets at this y are held and the top edge is pushed along y; else the end
    // x = 0 is held and the other end pushed.
    let top = lines.iter().map(|x| x[3]).fold(0.0, f64::max);
    let held = |x: Point| side.map_or(x[0] < 1e-6, |s| (x[1].abs() - s).abs() < 1e-6 && x[2] <= t);
    let pushed = |x: Point| side.map_or(x[0] > l - 1e-6, |_| x[2] > top - 1e-6);
    for load in [[0.0, 0.0, 100.0], [0.0, 100.0, 0.0]] {
        if side.is_some() && load[2] > 0.0 {
            continue;
        }
        let k = usize::from(load[2] > 0.0) + 1;
        let run = |shell: bool| {
            let m = Model::new();
            if shell {
                let p = m.surface("Profile", &sheets, t);
                m.fix(m.edges(p, held), FixtureKind::Fixed);
                m.force(m.edges(p, pushed), load);
                m.size(5.0);
            } else {
                let p = m.solid("Profile", &solid);
                m.fix(
                    m.faces(p, |f| held(f.centroid.to_array())),
                    FixtureKind::Fixed,
                );
                m.force(m.faces(p, |f| pushed(f.centroid.to_array())), load);
                tet10(&m, t.min(if side.is_some() { 3.0 } else { 5.0 }));
            }
            mean(&m.try_run().unwrap(), pushed)[k]
        };
        let (sheet, real) = (run(true), run(false));
        println!(
            "| {what}, t = {t} | {load:?} | {:+.1} |",
            100.0 * (sheet / real - 1.0)
        );
    }
}

#[test]
#[ignore = "the table of docs/BENCHMARKS.md, minutes"]
fn table_profiles() {
    let angle = [[0.0, 0.0, 30.0, 0.0], [0.0, 0.0, 0.0, 30.0]];
    let tee = [[-30.0, 0.0, 0.0, 0.0], angle[0], angle[1]];
    // Pushed sideways at the top of the standing side, 120 mm long.
    for t in [10.0, 7.5, 6.0, 4.3, 3.0] {
        profile("angle 30, pushed sideways", &angle, t, 120.0, Some(30.0));
        profile("T 60 x 30, pushed sideways", &tee, t, 120.0, Some(30.0));
    }
    // Held at one end, 300 mm long.
    let channel = |h: f64| {
        [
            [-50.0, 0.0, 50.0, 0.0],
            [-50.0, 0.0, -50.0, h],
            [50.0, 0.0, 50.0, h],
        ]
    };
    let rib = |h: f64| {
        [
            [-50.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 50.0, 0.0],
            [0.0, 0.0, 0.0, h],
        ]
    };
    for h in [12.0, 20.0, 30.0] {
        profile(&format!("channel 100 x {h}"), &channel(h), 4.0, 300.0, None);
    }
    for h in [20.0, 40.0] {
        profile(
            &format!("plate 100 with a rib of {h}"),
            &rib(h),
            4.0,
            300.0,
            None,
        );
    }
    for t in [4.0, 6.0, 10.0] {
        profile("angle 30", &angle, t, 300.0, None);
        profile("T 60 x 30", &tee, t, 300.0, None);
    }
}

/// Solid rectangles that are only twisted, 120 mm long and held at one end: the highest von Mises stress at some
/// distances from that end against that in the middle.
#[test]
#[ignore = "the table of docs/BENCHMARKS.md, minutes"]
fn table_twisted_bars() {
    for (h, w) in [
        (12.0, 10.0),
        (20.0, 10.0),
        (25.0, 10.0),
        (30.0, 10.0),
        (40.0, 10.0),
        (40.0, 5.0),
    ] {
        let twist = torque(5000.0, [0.0; 3], [1.0, 0.0, 0.0]);
        for fine in [2.0, 1.0] {
            let m = Model::new();
            let p = m.solid(
                "Bar",
                &format!("Box(1) = {{0,{},{}, 120,{h},{w}}};", -h / 2.0, -w / 2.0),
            );
            m.fix(m.faces(p, |f| f.centroid.x < 1e-6), FixtureKind::Fixed);
            m.load(m.faces(p, |f| f.centroid.x > 119.9), twist.clone());
            tet10(&m, 3.0);
            m.mesh(|s| {
                s.controls = vec![MeshControl {
                    region: MeshRegion::Box {
                        min: Vec3::new(-1.0, -h, -w),
                        max: Vec3::new(0.5 * w, h, w),
                    },
                    size: fine,
                    growth: 1.3,
                }];
            });
            let r = m.try_run().unwrap();
            let most = |from: f64, to: f64| {
                let near = |n: &usize| (from..to).contains(&r.mesh.nodes[*n][0]);
                let there = (0..r.mesh.nodes.len()).filter(near);
                there.map(|n| r.von_mises[n]).fold(0.0, f64::max)
            };
            println!(
                "| {h} x {w} | {fine} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} |",
                most(50.0, 70.0),
                most(0.0, 1e-6),
                most(0.3, 0.7),
                most(0.8, 1.2),
                most(1.8, 2.2)
            );
        }
    }
}

/// The table that the pictures of the program show: square tube 40 × 3, legs of 400 mm fixed at their feet, two
/// rails of 600 mm that carry 800 N together, and two of 350 mm without a load.
pub(super) fn table_frame() -> (Model, FrameId) {
    let m = Model::new();
    let tube = m.section(
        "Square tube 40 × 3",
        SectionShape::RectangularTube {
            height: 40.0,
            width: 40.0,
            wall: 3.0,
        },
    );
    let foot = |x: f64, y: f64| [[x, y, 0.0], [x, y, 400.0]];
    let at = [
        foot(0.0, 0.0),
        foot(600.0, 0.0),
        foot(600.0, 350.0),
        foot(0.0, 350.0),
    ]
    .concat();
    let lines = [
        (1, 2),
        (3, 4),
        (5, 6),
        (7, 8),
        (2, 4),
        (4, 6),
        (6, 8),
        (8, 2),
    ];
    let all = lines.iter().zip(1..);
    let all = all.map(|((a, b), i)| beam(i, *a, *b, tube)).collect();
    let f = m.frame("Beams 1", &at, all);
    m.fix(points(f, &[1, 3, 5, 7]), FixtureKind::Fixed);
    m.force(beams(f, &[5, 7]), [0.0, 0.0, -800.0]);
    (m, f)
}

/// How much more a loaded rail of that table moves in its middle than the beams say: a quarter of it as a
/// solid. The rails stand on the walls of the legs, or all hollows are open to each other; with and without
/// the rails that carry nothing.
#[test]
#[ignore = "the table of docs/BENCHMARKS.md, minutes"]
fn table_a_table() {
    let (m, _) = table_frame();
    let r = m.run();
    let beams = r.displacement[nearest(&r, [300.0, 0.0, 400.0])][2];
    println!("beams: {beams:.5}, {:?}", thin(&r).simple_mode_warnings());
    for open in [false, true] {
        for short in [true, false] {
            for size in [6.0, 4.0] {
                // The sides of the rail stay apart from those of the leg, to take the load.
                let mut text =
                    String::from("Geometry.OCCUnionUnify = 0;\nBox(1) = {-20,-20,0, 40,40,420};\n");
                let mut outside = String::from("1,2");
                let from = if open { 0.0 } else { 20.0 };
                let _ = writeln!(text, "Box(2) = {{{from},-20,380, {},40,40}};", 300.0 - from);
                let _ = writeln!(
                    text,
                    "Box(11) = {{-17,-17,-1, 34,34,422}};\nBox(12) = {{{from},-17,383, {},34,34}};",
                    301.0 - from
                );
                let mut inside = String::from("11,12");
                if short {
                    let _ = writeln!(
                        text,
                        "Box(3) = {{-20,{from},380, 40,{},40}};\nBox(13) = {{-17,{from},383, 34,{},34}};",
                        175.0 - from,
                        176.0 - from
                    );
                    outside += ",3";
                    inside += ",13";
                }
                let _ = writeln!(
                    text,
                    "BooleanUnion(50) = {{ Volume{{1}}; Delete; }}{{ Volume{{{}}}; Delete; }};
BooleanDifference{{ Volume{{50}}; Delete; }}{{ Volume{{{inside}}}; Delete; }}",
                    &outside[2..]
                );
                let m = Model::new();
                let p = m.solid("Table", &text);
                m.fix(m.faces(p, |f| f.centroid.z < 1e-6), FixtureKind::Fixed);
                m.hold(m.faces(p, |f| f.centroid.x > 299.9), [true, false, false]);
                if short {
                    m.hold(m.faces(p, |f| f.centroid.y > 174.9), [false, true, false]);
                }
                // On the sides of the rail, for its length beside the leg.
                let side = |f: &Face| {
                    f.centroid.x > 100.0
                        && f.centroid.x < 299.0
                        && (f.centroid.y.abs() - 20.0).abs() < 1e-3
                };
                m.force(m.faces(p, side), [0.0, 0.0, -200.0 * 280.0 / 300.0]);
                tet10(&m, size);
                let r = m.try_run().unwrap();
                let solid = mean(&r, |x| x[0] > 299.9)[2];
                println!(
                    "| open {open}, short rails {short} | {size} mm, {} nodes | {:+.1} |",
                    r.mesh.nodes.len(),
                    100.0 * (solid / beams - 1.0)
                );
            }
        }
    }
}
