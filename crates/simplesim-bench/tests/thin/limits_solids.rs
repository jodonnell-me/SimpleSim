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

/// A piece of a straight bar along x.
#[derive(Clone, Copy)]
struct Piece {
    long: f64,
    shape: SectionShape,
}

fn bar(long: f64, diameter: f64) -> Piece {
    let shape = SectionShape::RoundBar { diameter };
    Piece { long, shape }
}

fn hollow(long: f64, diameter: f64, wall: f64) -> Piece {
    let shape = SectionShape::RoundTube { diameter, wall };
    Piece { long, shape }
}

fn flat(long: f64, height: f64, width: f64) -> Piece {
    let shape = SectionShape::Rectangle { height, width };
    Piece { long, shape }
}

impl Piece {
    fn side(&self) -> f64 {
        match self.shape {
            SectionShape::RoundBar { diameter } | SectionShape::RoundTube { diameter, .. } => {
                diameter
            }
            SectionShape::Rectangle { height, .. } => height,
            _ => f64::NAN,
        }
    }

    fn script(&self, x: f64, id: usize) -> String {
        let l = self.long;
        match self.shape {
            SectionShape::RoundTube { diameter, wall } => {
                let (a, b, r) = (100 + id, 200 + id, diameter / 2.0);
                format!(
                    "Cylinder({a}) = {{{x},0,0, {l},0,0, {r}}};
Cylinder({b}) = {{{x},0,0, {l},0,0, {}}};
BooleanDifference({id}) = {{ Volume{{{a}}}; Delete; }}{{ Volume{{{b}}}; Delete; }};\n",
                    r - wall
                )
            }
            SectionShape::Rectangle { height, width } => format!(
                "Box({id}) = {{{x},{},{}, {l},{width},{height}}};\n",
                -width / 2.0,
                -height / 2.0
            ),
            _ => format!(
                "Cylinder({id}) = {{{x},0,0, {l},0,0, {}}};\n",
                self.side() / 2.0
            ),
        }
    }
}

/// What acts on the free end.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Push {
    /// Along the height, along the width, and along the bar: 100 N.
    Down,
    Side,
    Pull,
    /// 1000 N·mm.
    Twist,
}

/// Pieces of a straight bar held at one end: how much more the solid moves than the beams, and how much the
/// note says (%). Elements of `fine` at the thinnest pieces.
fn stepped(what: &str, pieces: &[Piece], push: Push, fine: f64) -> [f64; 2] {
    let long: f64 = pieces.iter().map(|p| p.long).sum();
    let put = |m: &Model, target: Target| match push {
        Push::Twist => m.load(target, torque(1000.0, [0.0; 3], [1.0, 0.0, 0.0])),
        Push::Down => m.force(target, [0.0, 0.0, -100.0]),
        Push::Side => m.force(target, [0.0, 100.0, 0.0]),
        Push::Pull => m.force(target, [100.0, 0.0, 0.0]),
    };
    let way = match push {
        Push::Down => 2,
        Push::Side => 1,
        _ => 0,
    };

    let m = Model::new();
    let mut at = vec![[0.0; 3]];
    let mut beams = Vec::new();
    for (p, i) in pieces.iter().zip(1..) {
        at.push([at[at.len() - 1][0] + p.long, 0.0, 0.0]);
        beams.push(beam(i, i, i + 1, m.section(&format!("S{i}"), p.shape)));
    }
    let end = at.len() as u32;
    let f = m.frame("Shaft", &at, beams);
    m.fix(points(f, &[1]), FixtureKind::Fixed);
    put(&m, points(f, &[end]));
    let r = m.run();
    let node = node_at(&r, end);
    let beams = match push {
        Push::Twist => thin(&r).rotation[node][0],
        _ => r.displacement[node][way],
    };
    let said = thin(&r).soft_corners.first().map_or(0.0, |s| s.steps);

    let m = Model::new();
    let mut script = String::new();
    for (i, (p, x)) in pieces.iter().zip(&at).enumerate() {
        script += &p.script(x[0], i + 1);
    }
    script += &format!(
        "BooleanUnion{{ Volume{{1}}; Delete; }}{{ Volume{{2:{}}}; Delete; }}",
        pieces.len()
    );
    let p = m.solid("Solid", &script);
    let on = |x: f64| m.faces(p, move |f| (f.centroid.x - x).abs() < 1e-6);
    m.fix(on(0.0), FixtureKind::Fixed);
    put(&m, on(long));
    let least = pieces.iter().map(Piece::side).fold(f64::INFINITY, f64::min);
    let most = pieces.iter().map(Piece::side).fold(0.0, f64::max);
    tet10(&m, most / 4.0);
    m.mesh(|s| {
        for (p, x) in pieces.iter().zip(&at) {
            if p.side() < least + 1e-9 {
                let d = p.side();
                s.controls.push(MeshControl {
                    region: MeshRegion::Box {
                        min: Vec3::new(x[0] - d, -d, -d),
                        max: Vec3::new(x[0] + p.long + d, d, d),
                    },
                    size: fine,
                    growth: 1.3,
                });
            }
        }
    });
    let r = m.try_run().unwrap();
    let list: Vec<usize> = (0..r.mesh.nodes.len())
        .filter(|n| (r.mesh.nodes[*n][0] - long).abs() < 1e-6)
        .collect();
    let solid = match push {
        Push::Twist => {
            // The turn that fits the movements of the end best.
            let (mut up, mut down) = (0.0, 0.0);
            for n in &list {
                let (x, u) = (r.mesh.nodes[*n], r.displacement[*n]);
                up += x[1] * u[2] - x[2] * u[1];
                down += x[1] * x[1] + x[2] * x[2];
            }
            up / down
        }
        _ => list.iter().map(|n| r.displacement[*n][way]).sum::<f64>() / list.len() as f64,
    };
    let more = 100.0 * (solid / beams - 1.0);
    println!(
        "| {what} | {more:+.1} | {} | ({} nodes, {solid:.6e})",
        if said > 0.0 {
            format!("{:.0} %", 100.0 * said)
        } else {
            "nothing".into()
        },
        r.mesh.nodes.len()
    );
    [more, 100.0 * said]
}

/// Steps from thin to thick beams. The note is within a quarter of what the solid says (and 2 %); what is more than
/// 12 % off has one.
#[test]
#[ignore = "the table of docs/BENCHMARKS.md, minutes; nightly"]
fn table_steps() {
    if !gmsh() {
        return;
    }
    let mut all: Vec<(String, [f64; 2])> = Vec::new();
    let mut go = |what: &str, pieces: &[Piece], push: Push, fine: f64| {
        let what = format!("{what}, {push:?}");
        let got = stepped(&what, pieces, push, fine);
        all.push((what, got));
    };
    for (big, long) in [(60.0, 300.0), (30.0, 200.0), (20.0, 100.0), (15.0, 100.0)] {
        for l in [10.0, 20.0, 30.0] {
            let pieces = [bar(long, big), bar(l, 10.0), bar(long, big)];
            go(
                &format!("Ø{big}×{long}, Ø10×{l}, Ø{big}×{long}"),
                &pieces,
                Push::Down,
                2.0,
            );
        }
    }
    for (big, long) in [(60.0, 600.0), (30.0, 300.0), (20.0, 200.0)] {
        let pieces = [bar(10.0, 10.0), bar(long, big)];
        go(&format!("Ø10×10, Ø{big}×{long}"), &pieces, Push::Down, 2.0);
    }
    for l in [30.0, 60.0, 100.0] {
        let pieces = [bar(200.0, 40.0), bar(l, 10.0)];
        go(&format!("Ø40×200, Ø10×{l}"), &pieces, Push::Down, 2.0);
    }
    for push in [Push::Pull, Push::Twist] {
        for (big, l) in [(40.0, 10.0), (40.0, 30.0), (20.0, 10.0), (20.0, 30.0)] {
            let pieces = [bar(100.0, big), bar(l, 10.0), bar(100.0, big)];
            go(
                &format!("Ø{big}×100, Ø10×{l}, Ø{big}×100"),
                &pieces,
                push,
                1.5,
            );
        }
    }
    for push in [Push::Down, Push::Side] {
        let pieces = [
            flat(150.0, 40.0, 40.0),
            flat(15.0, 20.0, 10.0),
            flat(150.0, 40.0, 40.0),
        ];
        go("40 high × 40, 15 of 20 × 10, 40 × 40", &pieces, push, 2.0);
        let pieces = [
            flat(150.0, 40.0, 10.0),
            flat(15.0, 10.0, 10.0),
            flat(150.0, 40.0, 10.0),
        ];
        go("40 high × 10, 15 of 10 × 10, 40 × 10", &pieces, push, 2.0);
    }
    for [big, other] in [[[30.0, 10.0], [20.0, 10.0]], [[40.0, 15.0], [10.0, 10.0]]] {
        let thick = flat(150.0, big[0], big[1]);
        let pieces = [thick, flat(15.0, other[0], other[1]), thick];
        let what = format!("{big:?} high and wide, 15 of {other:?}, {big:?}");
        go(&what, &pieces, Push::Down, 2.0);
    }
    for wall in [2.0, 5.0] {
        let pieces = [bar(150.0, 40.0), hollow(20.0, 20.0, wall), bar(150.0, 40.0)];
        go(
            &format!("Ø40×150, tube Ø20×{wall}, 20 long, Ø40×150"),
            &pieces,
            Push::Down,
            1.5,
        );
    }
    let mut wrong = Vec::new();
    for (what, [solid, said]) in &all {
        let near = (said - solid).abs() < 0.25 * solid.abs() + 2.0;
        let quiet = *solid < 12.0 && *said == 0.0;
        if !(near && *solid > 0.0 || quiet) {
            wrong.push(format!("{what}: {solid:.1} and {said:.1}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A span between two fixed points, a rectangle 20 mm high and 10 wide, pushed in its middle: how much more the
/// beams move than a solid of the span alone (%), pushed on a strip of 5 mm on its top and measured on its axis.
#[test]
#[ignore = "the table of docs/BENCHMARKS.md, minutes; nightly"]
fn table_spans() {
    if !gmsh() {
        return;
    }
    let (h, w, load) = (20.0_f64, 10.0_f64, [0.0, 0.0, -100.0]);
    let mut last = f64::INFINITY;
    for span in [30.0_f64, 40.0, 50.0, 100.0, 200.0] {
        // The beams of a span with a free end behind it. Below 3 the program refuses, so by hand: with both ends
        // fixed F L³/(192 E I) + F L/(4 κ G A), κ = 5/6 for a rectangle (from the energy of the parabola of
        // shear stress), which the program gives for the longer ones.
        let kappa = 5.0 / 6.0;
        let (area, i) = (w * h, w * h.powi(3) / 12.0);
        let g = E / (2.0 * (1.0 + NU));
        let beams = 100.0 * (span.powi(3) / (192.0 * E * i) + span / (4.0 * kappa * g * area));
        if span > 60.0 {
            let m = Model::new();
            let shape = SectionShape::Rectangle {
                height: h,
                width: w,
            };
            let s = m.section("Bar", shape);
            let at = [0.0, span / 2.0, span, span + 400.0].map(|x| [x, 0.0, 0.0]);
            let f = m.frame("Bar", &at, (1..4).map(|i| beam(i, i, i + 1, s)).collect());
            m.fix(points(f, &[1, 3]), FixtureKind::Fixed);
            m.force(points(f, &[2]), load);
            let r = m.run();
            near(
                "the formula",
                -r.displacement[node_at(&r, 2)][2],
                beams,
                0.1,
            );
        }
        let m = Model::new();
        let strip = h / 4.0;
        let p = m.solid(
            "Solid",
            &format!(
                "Box(1) = {{0,{},{}, {span},{w},{h}}};
Rectangle(100) = {{{},{},{}, {strip},{w}}};
BooleanFragments{{ Volume{{1}}; Delete; }}{{ Surface{{100}}; Delete; }}",
                -w / 2.0,
                -h / 2.0,
                (span - strip) / 2.0,
                -w / 2.0,
                h / 2.0
            ),
        );
        let is = |f: &Face, x: f64| (f.centroid.x - x).abs() < 1e-6;
        m.fix(
            m.faces(p, |f| is(f, 0.0) || is(f, span)),
            FixtureKind::Fixed,
        );
        let top = |f: &Face| (f.centroid.z - h / 2.0).abs() < 1e-6 && is(f, span / 2.0);
        m.force(m.faces(p, top), load);
        tet10(&m, h / 8.0);
        let r = m.try_run().unwrap();
        let solid = -mean(&r, |x| (x[0] - span / 2.0).abs() < 2.0 && x[2].abs() < 1.5)[2];
        let more = 100.0 * (beams / solid - 1.0);
        println!("| {span} | {} | {more:+.1} |", span / h);
        assert!(more < last && more > -1.0);
        last = more;
    }
    assert!(last < 3.0);
}

/// A frame of beams and the solid of the same beams, all drawn to the points where they meet.
struct Built {
    at: Vec<Point>,
    /// Two points (from 1) and the cross-section.
    beams: Vec<(u32, u32, SectionShape)>,
    held: Vec<u32>,
    pushed: Vec<u32>,
    load: Point,
}

impl Built {
    /// How much more the solid moves than the beams (%), and the results of the beams.
    fn run(&self, what: &str, size: f64) -> (f64, RunResults) {
        let m = Model::new();
        let mut known: Vec<(SectionShape, CrossSectionId)> = Vec::new();
        let mut beams = Vec::new();
        for ((a, b, shape), i) in self.beams.iter().zip(1..) {
            let id = match known.iter().find(|k| k.0 == *shape) {
                Some(k) => k.1,
                None => {
                    let id = m.section(&format!("S{i}"), *shape);
                    known.push((*shape, id));
                    id
                }
            };
            beams.push(beam(i, *a, *b, id));
        }
        let f = m.frame("Frame", &self.at, beams);
        m.fix(points(f, &self.held), FixtureKind::Fixed);
        m.force(points(f, &self.pushed), self.load);
        let r = m.run();
        let along = |u: Point| (0..3).map(|k| u[k] * self.load[k]).sum::<f64>() / norm(self.load);
        let ends = self.pushed.iter();
        let of_beams = ends
            .map(|p| along(r.displacement[node_at(&r, *p)]))
            .sum::<f64>()
            / self.pushed.len() as f64;

        let frame = m.project().frame(f).unwrap().clone();
        // All outsides together less all insides, so hollows are open to each other.
        let mut script = String::new();
        let mut volumes = [Vec::new(), Vec::new()];
        for (b, i) in frame.beams.iter().zip(1..) {
            let shape = self.beams[i - 1].2;
            let (a, c) = frame.ends(b).unwrap();
            let (a, x) = (a.to_array(), sub(c.to_array(), a.to_array()));
            let [_, y, z] = frame.axes(b).unwrap().map(|v| v.to_array());
            let outline = shape.outline(24);
            for (l, points) in std::iter::once(&outline.outer)
                .chain(outline.inner.iter())
                .enumerate()
            {
                let start = 1000 * (2 * i + l);
                let n = points.len();
                for (k, p) in points.iter().enumerate() {
                    let at: Point = [0, 1, 2].map(|c| a[c] + p[0] * y[c] + p[1] * z[c]);
                    let (name, [u, v, w]) = (start + k, at);
                    let _ = writeln!(script, "Point({name}) = {{{u},{v},{w}}};");
                }
                for k in 0..n {
                    let (p, q) = (start + k, start + (k + 1) % n);
                    let _ = writeln!(script, "Line({p}) = {{{p},{q}}};");
                }
                let _ = writeln!(
                    script,
                    "Curve Loop({start}) = {{{start}:{}}};
Plane Surface({start}) = {{{start}}};
out{start}[] = Extrude {{{},{},{}}} {{ Surface{{{start}}}; }};",
                    start + n - 1,
                    x[0],
                    x[1],
                    x[2]
                );
                volumes[l].push(format!("out{start}[1]"));
            }
        }
        for (list, to) in volumes.iter().zip(["all", "less"]) {
            let _ = match list.as_slice() {
                [first, rest @ ..] if !rest.is_empty() => writeln!(
                    script,
                    "{to}[] = BooleanUnion{{ Volume{{{first}}}; Delete; }}{{ Volume{{{}}}; Delete; }};",
                    rest.join(",")
                ),
                _ => writeln!(script, "{to}[] = {{{}}};", list.join(",")),
            };
        }
        if !volumes[1].is_empty() {
            let _ = writeln!(
                script,
                "BooleanDifference{{ Volume{{all[]}}; Delete; }}{{ Volume{{less[]}}; Delete; }}"
            );
        }
        let m = Model::new();
        let p = m.solid("Solid", &script);
        // The end face of the beam at a point: square to the beam, through the point.
        let end = |point: u32, x: Point| {
            let (a, b, _) = self
                .beams
                .iter()
                .find(|b| b.0 == point || b.1 == point)
                .unwrap();
            let way = sub(self.at[*b as usize - 1], self.at[*a as usize - 1]);
            let far = sub(x, self.at[point as usize - 1]);
            let off = (0..3).map(|k| far[k] * way[k]).sum::<f64>() / norm(way);
            off.abs() < 1e-4 && norm(far) < 45.0
        };
        let on = |list: &[u32], x: Point| list.iter().any(|q| end(*q, x));
        let square = |f: &Face, list: &[u32]| {
            let flat = f.normal.is_some_and(|n| {
                list.iter().any(|q| {
                    let (a, b, _) = self.beams.iter().find(|b| b.0 == *q || b.1 == *q).unwrap();
                    let way = sub(self.at[*b as usize - 1], self.at[*a as usize - 1]);
                    let n = n.to_array();
                    (0..3).map(|k| n[k] * way[k]).sum::<f64>().abs() > 0.99 * norm(way)
                })
            });
            flat && on(list, f.centroid.to_array())
        };
        m.fix(m.faces(p, |f| square(f, &self.held)), FixtureKind::Fixed);
        m.force(m.faces(p, |f| square(f, &self.pushed)), self.load);
        tet10(&m, size);
        let s = m.try_run().unwrap();
        let of_solid = along(mean(&s, |x| on(&self.pushed, x)));
        let more = 100.0 * (of_solid / of_beams - 1.0);
        println!(
            "| {what} | {more:+.1} | {:?} | ({} nodes)",
            thin(&r)
                .soft_corners
                .iter()
                .map(|s| (s.share, s.steps, s.blocks, s.without_number.len()))
                .collect::<Vec<_>>(),
            s.mesh.nodes.len()
        );
        (more, r)
    }
}

/// Two rails along x, 100 mm above each other and held at one end, with `count` rungs `pitch` apart; pushed down at
/// the other end, 20 mm behind the last rung.
fn ladder(rail: SectionShape, rung: SectionShape, pitch: f64, count: u32) -> Built {
    let mut at = Vec::new();
    let mut beams = Vec::new();
    for z in [0.0, 100.0] {
        let first = at.len() as u32 + 1;
        for i in 0..=count {
            at.push([pitch * f64::from(i), 0.0, z]);
        }
        at.push([pitch * f64::from(count) + 20.0, 0.0, z]);
        beams.extend((0..=count).map(|i| (first + i, first + i + 1, rail)));
    }
    let row = count + 2;
    beams.extend((1..=count).map(|i| (1 + i, 1 + i + row, rung)));
    Built {
        at,
        beams,
        held: vec![1, 1 + row],
        pushed: vec![row, 2 * row],
        load: [0.0, 0.0, -100.0],
    }
}

/// A rail along x on two posts `apart`, 100 mm high and held at the bottom. Pushed down at the end of the rail, 100 mm
/// beside the first post, or by a short stub in the middle between the posts.
fn on_posts(rail: SectionShape, post: SectionShape, apart: f64, middle: bool) -> Built {
    let mut out = Built {
        at: vec![
            [0.0; 3],
            [0.0, 0.0, 100.0],
            [apart, 0.0, 0.0],
            [apart, 0.0, 100.0],
            [-100.0, 0.0, 100.0],
            [apart + 100.0, 0.0, 100.0],
        ],
        beams: vec![(1, 2, post), (3, 4, post), (5, 2, rail), (4, 6, rail)],
        held: vec![1, 3],
        pushed: vec![5],
        load: [0.0, 0.0, -100.0],
    };
    if middle {
        out.at.push([apart / 2.0, 0.0, 100.0]);
        out.at.push([apart / 2.0, 0.0, 130.0]);
        let stub = SectionShape::Rectangle {
            height: 10.0,
            width: 10.0,
        };
        out.beams.extend([(2, 7, rail), (7, 4, rail), (7, 8, stub)]);
        out.pushed = vec![8];
    } else {
        out.beams.push((2, 4, rail));
    }
    out
}

/// Short lengths between other beams: the joint of solid bars is a block that hardly bends. One small case against its solid,
/// and what has no note: a stand of thin tubes of usual proportions (the example "Small tube frame"), and long
/// solid bars.
#[test]
fn the_note_on_joints_of_solid_bars() {
    if !gmsh() {
        return;
    }
    let bar = |side| SectionShape::Rectangle {
        height: side,
        width: side,
    };
    let (more, r) = ladder(bar(10.0), bar(10.0), 40.0, 2).run("small ladder", 4.0);
    let off = 100.0 * (1.0 / (1.0 + more / 100.0) - 1.0);
    let soft = &thin(&r).soft_corners[0];
    println!("{off:.1} {soft:?}");
    assert!(off > 10.0 && (100.0 * soft.blocks - off).abs() < 0.25 * off + 2.0);
    assert!(soft.text.contains("% too large") && soft.in_simple_mode());

    let stand = |shape: SectionShape| {
        let m = Model::new();
        let s = m.section("Bar", shape);
        let mut at = Vec::new();
        for y in [0.0, 400.0] {
            for (x, z) in [
                (0.0, 0.0),
                (0.0, 150.0),
                (0.0, 500.0),
                (1000.0, 500.0),
                (1000.0, 150.0),
                (1000.0, 0.0),
            ] {
                at.push([x, y, z]);
            }
        }
        let pairs = [
            (1, 2),
            (2, 3),
            (3, 4),
            (4, 5),
            (5, 6),
            (7, 8),
            (8, 9),
            (9, 10),
            (10, 11),
            (11, 12),
            (2, 8),
            (5, 11),
        ];
        let beams = pairs
            .iter()
            .zip(1..)
            .map(|((a, b), i)| beam(i, *a, *b, s))
            .collect();
        let f = m.frame("Stand", &at, beams);
        m.fix(points(f, &[1, 6, 7, 12]), FixtureKind::Fixed);
        m.force(super::beams(f, &[3, 8]), [0.0, 0.0, -4000.0]);
        m.run()
    };
    let tube = SectionShape::RectangularTube {
        height: 30.0,
        width: 30.0,
        wall: 3.0,
    };
    for shape in [tube, SectionShape::RoundBar { diameter: 16.0 }] {
        let r = stand(shape);
        println!("{:?}", r.mesh.notes);
        let soft = thin(&r).soft_corners.first();
        assert!(
            soft.is_none_or(|s| s.blocks == 0.0 && s.steps == 0.0 && s.pressed.is_empty()),
            "{soft:?}"
        );
        assert!(thin(&r).slenderness.iter().all(|s| s.warning.is_none()));
    }
}

/// Steps between open sections: a note without a number, and none for a small step.
#[test]
fn a_step_between_open_sections() {
    if !gmsh() {
        return;
    }
    let i = |side: f64| SectionShape::ISection {
        height: side,
        width: side,
        web: 4.0,
        flange: 4.0,
    };
    for (thin_one, note) in [(i(20.0), true), (i(38.0), false)] {
        let m = Model::new();
        let [a, b] = [("Large", i(40.0)), ("Small", thin_one)].map(|(n, s)| m.section(n, s));
        let at = [0.0, 200.0, 240.0, 440.0].map(|x| [x, 0.0, 0.0]);
        let f = m.frame(
            "Shaft",
            &at,
            vec![beam(1, 1, 2, a), beam(2, 2, 3, b), beam(3, 3, 4, a)],
        );
        m.fix(points(f, &[1]), FixtureKind::Fixed);
        m.force(points(f, &[4]), [0.0, 0.0, -100.0]);
        let r = m.run();
        let soft = thin(&r).soft_corners.first();
        assert_eq!(soft.is_some(), note, "{soft:?}");
        if let Some(s) = soft {
            assert_eq!(s.without_number, [BeamPointId(2), BeamPointId(3)]);
            assert_eq!(s.steps, 0.0);
        }
    }
}

#[test]
#[ignore = "the table of docs/BENCHMARKS.md, minutes; nightly"]
fn table_between_beams() {
    if !gmsh() {
        return;
    }
    let flat = |height, width| SectionShape::Rectangle { height, width };
    let round = |diameter| SectionShape::RoundBar { diameter };
    let tube = |height, wall| SectionShape::RectangularTube {
        height,
        width: height,
        wall,
    };
    let mut wrong = Vec::new();
    let mut judge = |what: String, (more, r): (f64, RunResults)| {
        // How much too large the movement of the beams is.
        let off = 100.0 * (1.0 / (1.0 + more / 100.0) - 1.0);
        let soft = thin(&r).soft_corners.first();
        let said = soft.map_or(0.0, |s| 100.0 * s.blocks);
        let right = if said > 0.0 {
            (said - off).abs() < 0.5 * off + 6.0
        } else {
            // Thin walls have the note without a number.
            off < 12.0 || soft.is_some_and(|s| !s.without_number.is_empty())
        };
        if !right {
            wrong.push(format!("{what}: {off:.1} and {said:.1}"));
        }
    };
    for (rail, rung, size) in [
        (flat(20.0, 10.0), flat(20.0, 10.0), 4.0),
        (flat(20.0, 10.0), flat(10.0, 10.0), 4.0),
        (round(20.0), round(20.0), 4.0),
        (round(20.0), round(10.0), 4.0),
        (flat(10.0, 20.0), flat(10.0, 20.0), 4.0),
        (tube(20.0, 2.0), tube(20.0, 2.0), 3.0),
        (tube(20.0, 4.0), tube(20.0, 4.0), 3.0),
    ] {
        for (pitch, count) in [(40.0, 5), (100.0, 2), (200.0, 1)] {
            let what = format!("ladder {rail:?} rungs {rung:?} every {pitch}");
            let got = ladder(rail, rung, pitch, count).run(&what, size);
            judge(what, got);
        }
    }
    for (rail, post, size) in [
        (flat(20.0, 10.0), flat(10.0, 10.0), 3.0),
        (flat(20.0, 10.0), flat(20.0, 10.0), 3.0),
        (tube(20.0, 2.0), tube(20.0, 2.0), 3.0),
    ] {
        for apart in [40.0, 100.0] {
            for middle in [false, true] {
                let what = format!("rail {rail:?} posts {post:?} {apart} apart, middle {middle}");
                let got = on_posts(rail, post, apart, middle).run(&what, size);
                judge(what, got);
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Three pieces in a line, held at one end, pushed down and sideways at the other: open sections.
#[test]
#[ignore = "the table of docs/BENCHMARKS.md, minutes; nightly"]
fn table_open_steps() {
    use SectionShape::*;
    if !gmsh() {
        return;
    }
    let i = |h: f64, t: f64| ISection {
        height: h,
        width: h,
        web: t,
        flange: t,
    };
    let t = |h: f64, t: f64| TSection {
        height: h,
        width: h,
        web: t,
        flange: t,
    };
    let u = |h: f64, t: f64| Channel {
        height: h,
        width: h,
        web: t,
        flange: t,
    };
    let l = |h: f64, t: f64| Angle {
        height: h,
        width: h,
        thickness: t,
    };
    let block = |h: f64| Rectangle {
        height: h,
        width: h,
    };
    for (what, thick, thin_one, long, size) in [
        ("block 60, I 20x2", block(60.0), i(20.0, 2.0), 20.0, 4.0),
        ("block 60, T 20x3", block(60.0), t(20.0, 3.0), 20.0, 4.0),
        ("block 60, U 20x3", block(60.0), u(20.0, 3.0), 20.0, 4.0),
        ("block 60, L 20x3", block(60.0), l(20.0, 3.0), 20.0, 4.0),
        ("I 40x4, bar 10", i(40.0, 4.0), block(10.0), 20.0, 3.0),
        ("T 40x4, bar 10", t(40.0, 4.0), block(10.0), 20.0, 3.0),
        ("I 60x4, I 20x2", i(60.0, 4.0), i(20.0, 2.0), 20.0, 3.0),
        ("I 40x4, I 30x4", i(40.0, 4.0), i(30.0, 4.0), 30.0, 3.0),
        ("T 40x4, T 30x4", t(40.0, 4.0), t(30.0, 4.0), 30.0, 3.0),
    ] {
        for load in [[0.0, 0.0, -100.0], [0.0, 100.0, 0.0]] {
            let b = Built {
                at: vec![
                    [0.0; 3],
                    [120.0, 0.0, 0.0],
                    [120.0 + long, 0.0, 0.0],
                    [240.0 + long, 0.0, 0.0],
                ],
                beams: vec![(1, 2, thick), (2, 3, thin_one), (3, 4, thick)],
                held: vec![1],
                pushed: vec![4],
                load,
            };
            let (more, r) = b.run(&format!("{what}, load {load:?}"), size);
            // No sound estimate: the note has the points and no number.
            let soft = thin(&r).soft_corners.first().expect(what);
            assert!(more.abs() > 5.0 && soft.steps == 0.0);
            assert_eq!(soft.without_number, [BeamPointId(2), BeamPointId(3)]);
        }
    }
}

/// A stub that presses on the middle of a beam, `long` between its fixed ends; it ends `side` above the middle of
/// that.
fn pressed(rail: SectionShape, side: f64, stub: SectionShape, long: f64, sideways: bool) -> Built {
    let way = if sideways {
        [0.0, 1.0, 0.0]
    } else {
        [0.0, 0.0, 1.0]
    };
    Built {
        at: vec![
            [0.0; 3],
            [long / 2.0, 0.0, 0.0],
            [long, 0.0, 0.0],
            [long / 2.0, way[1] * side, way[2] * side],
        ],
        beams: vec![(1, 2, rail), (2, 3, rail), (2, 4, stub)],
        held: vec![1, 3],
        pushed: vec![4],
        load: way.map(|v| -100.0 * v),
    }
}

#[test]
#[ignore = "the table of docs/BENCHMARKS.md, minutes; nightly"]
fn table_pressed_walls() {
    use SectionShape::*;
    if !gmsh() {
        return;
    }
    let tube = |s: f64, wall: f64| RectangularTube {
        height: s,
        width: s,
        wall,
    };
    let round = |diameter: f64, wall: f64| RoundTube { diameter, wall };
    let bar = |s: f64| Rectangle {
        height: s,
        width: s,
    };
    let i = |s: f64, t: f64| ISection {
        height: s,
        width: s,
        web: t,
        flange: t,
    };
    let u = |s: f64, t: f64| Channel {
        height: s,
        width: s,
        web: t,
        flange: t,
    };
    let mut wrong = Vec::new();
    for (rail, side, stub, long, size) in [
        (tube(20.0, 2.0), 32.0, bar(10.0), 100.0, 2.0),
        (tube(20.0, 2.0), 32.0, bar(10.0), 240.0, 2.5),
        (tube(20.0, 2.0), 20.0, bar(5.0), 100.0, 2.0),
        (tube(20.0, 2.0), 48.0, bar(15.0), 100.0, 2.0),
        (tube(20.0, 2.0), 64.0, tube(20.0, 2.0), 100.0, 2.0),
        (tube(20.0, 1.0), 32.0, bar(10.0), 100.0, 1.6),
        (tube(20.0, 4.0), 32.0, bar(10.0), 100.0, 2.5),
        (tube(40.0, 2.0), 40.0, bar(10.0), 160.0, 2.8),
        (tube(40.0, 2.0), 64.0, tube(20.0, 2.0), 160.0, 2.8),
        (
            round(20.0, 2.0),
            32.0,
            RoundBar { diameter: 10.0 },
            100.0,
            2.0,
        ),
        (
            round(20.0, 1.0),
            32.0,
            RoundBar { diameter: 10.0 },
            100.0,
            1.6,
        ),
        (i(40.0, 4.0), 40.0, bar(10.0), 160.0, 3.0),
        (i(40.0, 2.0), 40.0, bar(10.0), 160.0, 2.4),
        (u(40.0, 2.0), 40.0, bar(10.0), 160.0, 2.4),
    ] {
        for sideways in [false, true] {
            // Sideways only what is another case: the webs.
            if sideways && matches!(rail, RectangularTube { .. } | RoundTube { .. }) {
                continue;
            }
            let way = if sideways { ", on the web" } else { "" };
            let what = format!("{rail:?} pressed by {stub:?}{way}, {long} long");
            let (more, r) = pressed(rail, side, stub, long, sideways).run(&what, size);
            let soft = thin(&r).soft_corners.first();
            let said = soft.is_some_and(|s| !s.pressed.is_empty());
            println!("DENT {what}: {more:+.1} %, {said}");
            if more > 12.0 && !said || more < 8.0 && said {
                wrong.push(format!("{what}: {more:+.1} %, {said}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A narrow beam on the thin wall of a tube: the wall bends in, which the beams do not know. The shares are from
/// `table_pressed_walls`: how much more the solid moves.
#[test]
fn a_narrow_beam_on_a_thin_wall() {
    if !gmsh() {
        return;
    }
    let tube = |s: f64, wall: f64| SectionShape::RectangularTube {
        height: s,
        width: s,
        wall,
    };
    let run = |rail: SectionShape, side: f64, long: f64, hinge: bool| {
        let bar = SectionShape::Rectangle {
            height: side,
            width: side,
        };
        let b = pressed(rail, 64.0, bar, long, false);
        let m = Model::new();
        let [rail, bar] = [("Rail", b.beams[0].2), ("Bar", bar)].map(|(n, s)| m.section(n, s));
        let beams = vec![
            beam(1, 1, 2, rail),
            beam(2, 2, 3, rail),
            Beam {
                hinge_a: hinge,
                ..beam(3, 2, 4, bar)
            },
        ];
        let f = m.frame("Frame", &b.at, beams);
        m.fix(points(f, &[1, 3]), FixtureKind::Fixed);
        if hinge {
            // It stays upright.
            m.hold(points(f, &[4]), [true, true, false]);
        }
        m.force(points(f, &[4]), b.load);
        let r = m.run();
        let soft = thin(&r).soft_corners.first().cloned();
        if let Some(s) = &soft {
            println!("{}", s.text);
            assert!(r.mesh.notes.contains(&s.text));
        }
        soft
    };
    // 38 and 214 % more.
    for (wall, hinge) in [(2.0, false), (1.0, false), (2.0, true)] {
        let soft = run(tube(20.0, wall), 10.0, 100.0, hinge).expect("a note");
        assert_eq!(soft.pressed, [BeamPointId(2)]);
        assert!(soft.without_number.is_empty() && soft.in_simple_mode());
        assert!(soft.text.contains("are higher than shown") && soft.text.contains("no number"));
    }
    // 3 % on a longer rail, and nothing below a beam as wide as the tube or on a thick wall.
    for (rail, side, long) in [
        (tube(20.0, 2.0), 10.0, 240.0),
        (tube(20.0, 2.0), 20.0, 100.0),
        (tube(20.0, 4.0), 10.0, 100.0),
    ] {
        assert!(run(rail, side, long, false).is_none_or(|s| s.pressed.is_empty()));
    }
}
