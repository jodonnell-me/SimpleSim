//! How thin a sheet and how long a beam must be: shells and beams against solids (0.9.6, issue #367).
//! The table in docs/BENCHMARKS.md, section 19, comes from
//!
//! ```text
//! cargo test -p simplesim-bench --test thin -- --ignored --nocapture --test-threads=1 limits::table
//! ```

use super::*;

/// Movement of the loaded end (mm) and highest stress in the middle (MPa).
pub(super) type Pair = [f64; 2];

/// Runs with the limits of the program's own checks; the tightest ones here are only just above the 1e-8
/// of [`Model::run`].
fn go(m: &Model) -> RunResults {
    let r = m.try_run().unwrap();
    assert!(r.checks.residual <= 1e-6 && r.checks.force_balance <= 1e-6);
    r
}

/// What a case measures, for any kind of model.
struct Look<'l> {
    /// The end whose mean movement counts, and the direction.
    end: &'l dyn Fn(Point) -> bool,
    way: Point,
    /// Where the stress is read; the factor takes it to one common place.
    middle: &'l dyn Fn(Point) -> Option<f64>,
}

fn read(r: &RunResults, look: &Look) -> Pair {
    let (mut sum, mut count, mut stress) = (0.0, 0.0, 0.0_f64);
    for (n, x) in r.mesh.nodes.iter().enumerate() {
        if (look.end)(*x) {
            let u = r.displacement[n];
            sum += (0..3).map(|k| u[k] * look.way[k]).sum::<f64>();
            count += 1.0;
        }
        if let Some(factor) = (look.middle)(*x) {
            stress = stress.max(factor * r.von_mises[n]);
        }
    }
    assert!(count > 0.0);
    [sum / count, stress]
}

type FaceIs<'l> = &'l dyn Fn(&Face) -> bool;

/// A solid with meshes of two sizes: the finer result, and how far the coarser one is off (%).
fn solid(
    script: &str,
    held: FaceIs,
    loaded: FaceIs,
    load: &LoadKind,
    sizes: [f64; 2],
    look: &Look,
) -> (Pair, Pair) {
    let [coarse, finer] = sizes.map(|size| {
        let m = Model::new();
        let p = m.solid("Solid", script);
        m.fix(m.faces(p, held), FixtureKind::Fixed);
        m.load(m.faces(p, loaded), load.clone());
        m.mesh(|s| {
            s.size = MeshSize::Value { size };
            s.element = ElementOrder::Quadratic;
        });
        // Two meshes judge it; the check of the solution can be above its limit for the thinnest.
        read(&m.try_run().unwrap(), look)
    });
    (
        finer,
        std::array::from_fn(|k| 100.0 * (coarse[k] / finer[k] - 1.0)),
    )
}

/// Prints a line of the table and gives the differences (%).
fn row(what: &str, ratio: f64, got: Pair, (want, settled): (Pair, Pair)) -> Pair {
    let off: Pair = std::array::from_fn(|k| 100.0 * (got[k] / want[k] - 1.0));
    println!(
        "| {what} | {ratio} | {:+.1} | {:+.1} | {:.2}; {:.2} |",
        off[0], off[1], settled[0], settled[1]
    );
    off
}

const T: f64 = 10.0;
/// Those at 2 were measured before the run stopped below 3.
const RATIOS: [f64; 7] = [3.0, 5.0, 7.0, 10.0, 15.0, 20.0, 30.0];

fn sizes(ratio: f64) -> [f64; 2] {
    match ratio {
        r if r <= 5.0 => [3.4, 2.4],
        r if r <= 10.0 => [5.0, 3.4],
        _ => [7.0, 5.0],
    }
}

/// A flat plate as a cantilever, `length` × `width`.
fn cantilever(what: &str, ratio: f64, length: f64, width: f64, load: Point) -> Pair {
    let x0 = length / 2.0;
    let band = if length > 100.0 { 6.0 } else { 3.6 };
    let look = Look {
        end: &|x| x[0] > length - 1e-6,
        way: load
            .map(f64::signum)
            .map(|v| if v == 0.0 { 0.0 } else { v }),
        middle: &|x| ((x[0] - x0).abs() < band).then_some((length - x0) / (length - x[0])),
    };
    let way = Look {
        way: load.map(|v| v / norm(load)),
        ..look
    };
    let s = solid(
        &format!("Box(1) = {{0,0,{}, {length},{width},{T}}};", -T / 2.0),
        &|f| f.centroid.x < 1e-6,
        &|f| f.centroid.x > length - 1e-6,
        &force(load),
        sizes(ratio),
        &way,
    );
    let m = Model::new();
    let p = m.surface(
        "Sheet",
        &format!("Rectangle(1) = {{0,0,0, {length},{width}, 0}};"),
        T,
    );
    m.fix(m.edges(p, |x| x[0] < 1e-6), FixtureKind::Fixed);
    m.force(m.edges(p, |x| x[0] > length - 1e-6), load);
    m.size((length.min(width) / 6.0).min(8.0));
    row(what, ratio, read(&go(&m), &way), s)
}

#[test]
#[ignore = "the table of docs/BENCHMARKS.md, minutes"]
fn table_strips() {
    for r in RATIOS {
        cantilever(
            "Square plate as a cantilever, bent",
            r,
            r * T,
            r * T,
            [0.0, 0.0, 100.0],
        );
    }
    for r in [1.0, 2.0, 3.0, 5.0, 10.0] {
        cantilever(
            "Strip 300 mm long, width/thickness, bent",
            r,
            300.0,
            r * T,
            [0.0, 0.0, 100.0],
        );
    }
    for r in RATIOS {
        cantilever(
            "Square plate as a cantilever, pushed in its plane",
            r,
            r * T,
            r * T,
            [0.0, 100.0, 0.0],
        );
    }
}

/// A square plate held all round, under pressure; the solid is a quarter of it.
#[test]
#[ignore = "the table of docs/BENCHMARKS.md, minutes"]
fn table_plate() {
    for r in RATIOS {
        let a = r * T;
        let near_middle = |x: Point| x[0].hypot(x[1]) < 0.02 * a;
        let look = Look {
            end: &|x| near_middle(x) && x[2].abs() < 0.3 * T,
            way: [0.0, 0.0, -1.0],
            middle: &|x| near_middle(x).then_some(1.0),
        };
        let made = sizes(r).map(|size| {
            let m = Model::new();
            let p = m.solid(
                "Solid",
                &format!(
                    "Box(1) = {{0,0,{}, {},{},{T}}};",
                    -T / 2.0,
                    a / 2.0,
                    a / 2.0
                ),
            );
            m.fix(
                m.faces(p, |f| {
                    f.centroid.x > a / 2.0 - 1e-6 || f.centroid.y > a / 2.0 - 1e-6
                }),
                FixtureKind::Fixed,
            );
            m.hold(m.faces(p, |f| f.centroid.x < 1e-6), [true, false, false]);
            m.hold(m.faces(p, |f| f.centroid.y < 1e-6), [false, true, false]);
            m.pressure(m.faces(p, |f| f.centroid.z > T / 2.0 - 1e-6), 1.0);
            m.mesh(|s| {
                s.size = MeshSize::Value { size };
                s.element = ElementOrder::Quadratic;
            });
            read(&go(&m), &look)
        });
        let settled = std::array::from_fn(|k| 100.0 * (made[0][k] / made[1][k] - 1.0));
        let m = Model::new();
        // Divided, so that a node is in the middle.
        let p = m.surface(
            "Sheet",
            &format!(
                "Rectangle(1) = {{0,0,0, {0},{0}, 0}};
Rectangle(2) = {{-{0},0,0, {0},{0}, 0}};
Rectangle(3) = {{0,-{0},0, {0},{0}, 0}};
Rectangle(4) = {{-{0},-{0},0, {0},{0}, 0}};
BooleanFragments{{ Surface{{1:4}}; Delete; }}{{}}",
                a / 2.0
            ),
            T,
        );
        m.fix(
            m.edges(p, |x| {
                x[0].abs() > a / 2.0 - 1e-6 || x[1].abs() > a / 2.0 - 1e-6
            }),
            FixtureKind::Fixed,
        );
        m.pressure(m.faces(p, |_| true), 1.0);
        m.size((a / 12.0).min(8.0));
        let got = read(&go(&m), &look).map(f64::abs);
        row(
            "Square plate held all round, under pressure",
            r,
            got,
            (made[1].map(f64::abs), settled),
        );
    }
}

/// Mean of what `value` gives for the nodes of `is`.
fn mean(r: &RunResults, is: impl Fn(Point) -> bool, value: impl Fn(usize) -> f64) -> f64 {
    let list: Vec<f64> = (0..r.mesh.nodes.len())
        .filter(|n| is(r.mesh.nodes[*n]))
        .map(value)
        .collect();
    assert!(!list.is_empty());
    list.iter().sum::<f64>() / list.len() as f64
}

/// A strip that is twisted: its turn between a quarter and three quarters of the length.
#[test]
#[ignore = "the table of docs/BENCHMARKS.md, minutes"]
fn table_twisted_strips() {
    let l = 200.0;
    for r in [1.0, 2.0, 3.0, 5.0, 10.0] {
        let b = r * T;
        let load = torque(1e4, [0.0; 3], [1.0, 0.0, 0.0]);
        let twist = |res: &RunResults, band: f64| {
            // From the movement of the middle plane at both sides.
            let at = |x0: f64| {
                let side = |s: f64| {
                    let on = move |x: Point| {
                        (x[0] - x0).abs() < band
                            && (x[1] - s * b / 2.0).abs() < 1e-6
                            && x[2].abs() < 4.0
                    };
                    mean(res, on, |n| res.displacement[n][2])
                };
                (side(1.0) - side(-1.0)) / b
            };
            at(150.0) - at(50.0)
        };
        let solids = [3.4, 2.4].map(|size| {
            let m = Model::new();
            let script = format!("Box(1) = {{0,{},{}, {l},{b},{T}}};", -b / 2.0, -T / 2.0);
            let p = m.solid("Solid", &script);
            m.fix(m.faces(p, |f| f.centroid.x < 1e-6), FixtureKind::Fixed);
            m.load(m.faces(p, |f| f.centroid.x > l - 1e-6), load.clone());
            m.mesh(|s| {
                s.size = MeshSize::Value { size };
                s.element = ElementOrder::Quadratic;
            });
            twist(&go(&m), 5.0)
        });
        let m = Model::new();
        let script = format!("Rectangle(1) = {{0,{},0, {l},{b}, 0}};", -b / 2.0);
        let p = m.surface("Sheet", &script, T);
        m.fix(m.edges(p, |x| x[0] < 1e-6), FixtureKind::Fixed);
        // As the solid takes it: a moment along the edge.
        m.load(m.edges(p, |x| x[0] > l - 1e-6), load);
        m.size(b / 6.0);
        let got = twist(&go(&m), 5.0);
        println!(
            "| Strip 200 mm long, width/thickness, twisted | {r} | {:+.1} | | {:.2} |",
            100.0 * (got / solids[1] - 1.0),
            100.0 * (solids[0] / solids[1] - 1.0)
        );
    }
}

/// How the tube of [`pressed_tube`] is drawn and pushed.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Pressed {
    /// From inside; the sheet is made from the inner face, as a user picks it.
    Inside,
    /// From inside, on a surface in the middle of the wall. That is larger than the inner face, so the
    /// force is larger too.
    InsideOnMiddle,
    /// From outside; the sheet is made from the outer face.
    Outside,
}

/// An open tube under pressure, 10 mm thick with a middle diameter of `ratio` times that, away from its
/// ends: how much more its wall moves and how much higher its highest stress is than in Lamé's thick
/// tube (%). With inner and outer radius a and b:
///
/// ```text
///   inside:   c = p a²/(b² − a²),   σθ = c (1 + b²/r²),   σr = c (1 − b²/r²)
///   outside:  c = −p b²/(b² − a²),  σθ = c (1 + a²/r²),   σr = c (1 − a²/r²)
///   σz = 0,   u = r (σθ − ν σr)/E
/// ```
///
/// (S. P. Timoshenko, J. N. Goodier, *Theory of Elasticity*, 3rd ed., §28 — section to be checked; at
/// the pressed side σr = −p, at the other 0.) Both have the highest stress at r = a.
pub(super) fn pressed_tube(ratio: f64, how: Pressed) -> Pair {
    // Just above, as the run stops below 3.
    let (d, p) = (1.0001 * ratio * T, 10.0);
    let (a, b) = ((d - T) / 2.0, (d + T) / 2.0);
    let (c, other) = match how {
        Pressed::Outside => (-p * b * b / (b * b - a * a), a),
        _ => (p * a * a / (b * b - a * a), b),
    };
    let lame = |r: f64| {
        let q = other * other / (r * r);
        (c * (1.0 + q), c * (1.0 - q))
    };
    let (hoop, radial) = lame(a);
    let stress = (hoop * hoop + radial * radial - hoop * radial).sqrt();
    let (h, s) = lame(d / 2.0);
    let moved = d / 2.0 * (h - NU * s) / E;
    let m = Model::new();
    let l = 4.0 * d + 4.0 * T;
    let drawn = match how {
        Pressed::Inside => a,
        Pressed::InsideOnMiddle => d / 2.0,
        Pressed::Outside => b,
    };
    let script = format!("Circle(1) = {{0,0,0, {drawn}}};\nExtrude {{0,0,{l}}} {{ Curve{{1}}; }}");
    let part = m.surface("Tube", &script, T);
    m.fix(m.edges(part, |x| x[2] < 1e-6), FixtureKind::Fixed);
    let load = m.pressure(m.faces(part, |_| true), p);
    m.size((d / 4.0).min(20.0));
    m.mesh(|s| s.curvature = Some(32));
    // Which way the normal points is found from a run, as a thin sheet whatever the ratio.
    m.sheet(part, |f| f.typed = Some(1.0));
    let outwards = {
        let r = go(&m);
        let t = thin(&r).shells[0].values[0];
        let x = r.mesh.nodes[t.node];
        x[0] * t.normal[0] + x[1] * t.normal[1] > 0.0
    };
    m.sheet(part, |f| f.typed = Some(T));
    m.position(
        part,
        match (how, outwards) {
            (Pressed::InsideOnMiddle, _) => SurfacePosition::Middle,
            (Pressed::Inside, true) | (Pressed::Outside, false) => SurfacePosition::Bottom,
            _ => SurfacePosition::Top,
        },
    );
    // A pressure above zero pushes against the normal.
    if outwards != (how == Pressed::Outside) {
        m.set_pressure(load, -p);
    }
    let r = go(&m);
    let on = |x: Point| (x[2] - l / 2.0).abs() < 0.1 * l;
    let u = mean(&r, on, |n| {
        let (x, u) = (r.mesh.nodes[n], r.displacement[n]);
        (x[0] * u[0] + x[1] * u[1]) / x[0].hypot(x[1])
    });
    let s = mean(&r, on, |n| r.von_mises[n]);
    [u / moved, s / stress].map(|x| 100.0 * (x - 1.0))
}

#[test]
#[ignore = "the table of docs/BENCHMARKS.md, minutes"]
fn table_pressure() {
    for r in RATIOS {
        for (how, what) in [
            (Pressed::Inside, "from inside"),
            (Pressed::InsideOnMiddle, "from inside, drawn as the middle"),
            (Pressed::Outside, "from outside"),
        ] {
            let [u, s] = pressed_tube(r, how);
            println!(
                "| Tube under pressure, diameter/thickness, {what} | {r} | {u:+.2} | {s:+.2} | formula |"
            );
        }
    }
}

/// A short tube (middle diameter 200 mm, 10 mm thick), held at one end and pushed sideways at the other.
#[test]
#[ignore = "the table of docs/BENCHMARKS.md, minutes"]
fn table_short_tube() {
    let d = 200.0;
    for r in [3.0, 5.0, 10.0, 20.0] {
        let l = r * T;
        let load = [0.0, 1000.0, 0.0];
        let look = Look {
            end: &|x| x[2] > l - 1e-6,
            way: [0.0, 1.0, 0.0],
            middle: &|x| ((x[2] - l / 2.0).abs() < 3.0).then_some(1.0),
        };
        let s = solid(
            &format!(
                "Cylinder(1) = {{0,0,0, 0,0,{l}, {}}};
Cylinder(2) = {{0,0,0, 0,0,{l}, {}}};
BooleanDifference{{ Volume{{1}}; Delete; }}{{ Volume{{2}}; Delete; }}",
                (d + T) / 2.0,
                (d - T) / 2.0
            ),
            &|f| f.centroid.z < 1e-6,
            &|f| f.centroid.z > l - 1e-6,
            &force(load),
            if r > 5.0 { [9.0, 7.0] } else { [6.0, 5.0] },
            &look,
        );
        let m = Model::new();
        let script = format!(
            "Circle(1) = {{0,0,0, {}}};\nExtrude {{0,0,{l}}} {{ Curve{{1}}; }}",
            d / 2.0
        );
        let p = m.surface("Tube", &script, T);
        m.fix(m.edges(p, |x| x[2] < 1e-6), FixtureKind::Fixed);
        m.force(m.edges(p, |x| x[2] > l - 1e-6), load);
        m.size((l / 6.0).min(8.0));
        row(
            "Short tube, length/thickness, pushed sideways",
            r,
            read(&go(&m), &look),
            s,
        );
    }
}

/// A quarter of a ring, held at one end and pushed outwards at the other: radius against thickness.
#[test]
#[ignore = "the table of docs/BENCHMARKS.md, minutes"]
fn table_bend() {
    let w = 20.0;
    for r in [1.0, 1.5, 2.0, 3.0, 5.0, 10.0, 20.0] {
        let rad = r * T;
        let load = [0.0, 100.0, 0.0];
        // From (R, 0) to (0, R): held at y = 0, loaded at x = 0; read half-way.
        let half =
            |x: Point| (x[1].atan2(x[0]).to_degrees() - 45.0).abs() < (150.0 / rad).clamp(3.0, 8.0);
        let look = Look {
            end: &|x| x[0].abs() < 1e-6,
            way: [0.0, 1.0, 0.0],
            // The moment goes with the distance x from the load.
            middle: &|x| half(x).then(|| rad * 0.5_f64.sqrt() / (rad * x[1].atan2(x[0]).cos())),
        };
        let s = solid(
            &format!(
                "Rectangle(1) = {{{},0,0, {T},{w}, 0}};
Rotate {{ {{1,0,0}}, {{0,0,0}}, Pi/2 }} {{ Surface{{1}}; }}
Extrude {{ {{0,0,1}}, {{0,0,0}}, Pi/2 }} {{ Surface{{1}}; }}",
                rad - T / 2.0
            ),
            &|f| f.centroid.y.abs() < 1e-6,
            &|f| f.centroid.x.abs() < 1e-6,
            &force(load),
            sizes(r),
            &look,
        );
        let m = Model::new();
        // The program refuses a part that is as short as the first rows, but not a small piece of one that is long
        // enough otherwise. So the part has a plate too, far away, held all round, without a load. It is
        // not connected to the ring, and does not change it.
        let script = format!(
            "Point(1) = {{{rad},0,0}};
Point(2) = {{{rad},0,{w}}};
Line(1) = {{1,2}};
Extrude {{ {{0,0,1}}, {{0,0,0}}, Pi/2 }} {{ Curve{{1}}; }}
Rectangle(100) = {{1000,-300,0, 100,100}};"
        );
        let p = m.surface("Bend", &script, T);
        m.fix(m.edges(p, |x| x[0] > 999.0), FixtureKind::Fixed);
        m.fix(
            m.edges(p, |x| x[0] < 999.0 && x[1].abs() < 1e-6),
            FixtureKind::Fixed,
        );
        m.force(m.edges(p, |x| x[0].abs() < 1e-6), load);
        m.size((rad / 5.0).min(5.0));
        m.mesh(|s| s.curvature = Some(48));
        row(
            "Quarter ring, middle radius/thickness, bent",
            r,
            read(&go(&m), &look),
            s,
        );
    }
}

/// An L and a T of two sheets, 20 mm wide; all sheets are `r` times as long as thick.
#[test]
#[ignore = "the table of docs/BENCHMARKS.md, minutes"]
fn table_corners() {
    let w = 20.0;
    for tee in [false, true] {
        for r in RATIOS {
            let l = r * T;
            let load = [100.0, 0.0, 0.0];
            let band = if r > 10.0 { 6.0 } else { 3.0 };
            let look = Look {
                end: &|x| x[2] > l - 1e-6,
                way: [1.0, 0.0, 0.0],
                middle: &|x| ((x[2] - l / 2.0).abs() < band).then(|| 0.5 * l / (l - x[2])),
            };
            let start = if tee { -l } else { 0.0 };
            // The foot lies on x, its middle at z = 0; the web stands at its end or in its middle.
            let (from, to) = if tee { (-l, l) } else { (-l, T / 2.0) };
            let s = solid(
                &format!(
                    "Box(1) = {{{from},0,{}, {},{w},{T}}};
Box(2) = {{{},0,0, {T},{w},{l}}};
BooleanUnion{{ Volume{{1}}; Delete; }}{{ Volume{{2}}; Delete; }}",
                    -T / 2.0,
                    to - from,
                    -T / 2.0
                ),
                &|f| f.centroid.x < -l + 1e-6 || (tee && f.centroid.x > l - 1e-6),
                &|f| f.centroid.z > l - 1e-6,
                &force(load),
                sizes(r),
                &look,
            );
            let m = Model::new();
            let flat = if tee {
                format!(
                    "Rectangle(1) = {{{start},0,0, {l},{w}, 0}};\nRectangle(3) = {{0,0,0, {l},{w}, 0}};"
                )
            } else {
                format!("Rectangle(1) = {{{},0,0, {l},{w}, 0}};", -l)
            };
            let script = format!(
                "Rectangle(2) = {{0,0,0, {l},{w}, 0}};
Rotate {{ {{0,1,0}}, {{0,0,0}}, -Pi/2 }} {{ Surface{{2}}; }}
{flat}
BooleanFragments{{ Surface{{1:{}}}; Delete; }}{{}}",
                if tee { 3 } else { 2 }
            );
            let p = m.surface("Sheets", &script, T);
            m.fix(
                m.edges(p, |x| x[0].abs() > l - 1e-6 && x[2].abs() < 1e-6),
                FixtureKind::Fixed,
            );
            m.force(m.edges(p, |x| x[2] > l - 1e-6), load);
            m.size((l / 6.0).min(6.0));
            let name = if tee {
                "T of sheets, each length/thickness"
            } else {
                "L of sheets, each length/thickness"
            };
            row(name, r, read(&go(&m), &look), s);
        }
    }
}

/// A cross-section 20 mm high as a beam and as a solid, 20 mm = [`HIGH`].
struct Profile {
    name: &'static str,
    shape: SectionShape,
    /// Gmsh statements for its area in the plane x = 0, about its centre: height along z.
    area: String,
    /// The part of the end whose movement counts, and its place (y, z) against the centre.
    at: (fn(Point) -> bool, [f64; 2]),
    /// Smallest wall (mm).
    wall: f64,
}

const HIGH: f64 = 20.0;

/// Rectangles (y, z, width, height), the second list cut out of the first, turned into the plane x = 0.
fn area(add: &[[f64; 4]], cut: &[[f64; 4]]) -> String {
    let mut out = String::new();
    for (i, [y, z, w, h]) in add.iter().chain(cut).enumerate() {
        out += &format!("Rectangle({}) = {{{y},{z},0, {w},{h}, 0}};\n", i + 1);
    }
    let n = add.len();
    if n > 1 {
        out += &format!("BooleanUnion{{ Surface{{1}}; Delete; }}{{ Surface{{2:{n}}}; Delete; }}\n");
    }
    if !cut.is_empty() {
        out += &format!(
            "BooleanDifference{{ Surface{{1}}; Delete; }}{{ Surface{{{}}}; Delete; }}\n",
            n + 1
        );
    }
    // (y, z) of the drawing to (y, z) in space.
    out + "s() = Surface{:};
Rotate { {1,0,0}, {0,0,0}, Pi/2 } { Surface{s()}; }
Rotate { {0,0,1}, {0,0,0}, Pi/2 } { Surface{s()}; }\n"
}

fn round(diameters: [f64; 2]) -> String {
    let [d, inner] = diameters;
    let mut out = format!("Disk(1) = {{0,0,0, {}}};\n", d / 2.0);
    if inner > 0.0 {
        out += &format!(
            "Disk(2) = {{0,0,0, {}}};
BooleanDifference{{ Surface{{1}}; Delete; }}{{ Surface{{2}}; Delete; }}\n",
            inner / 2.0
        );
    }
    out + "s() = Surface{:};\nRotate { {0,1,0}, {0,0,0}, Pi/2 } { Surface{s()}; }\n"
}

fn square_tube(t: f64) -> Profile {
    let h = HIGH;
    Profile {
        name: "Square tube",
        shape: SectionShape::RectangularTube {
            height: h,
            width: h,
            wall: t,
        },
        area: area(
            &[[-h / 2.0, -h / 2.0, h, h]],
            &[[t - h / 2.0, t - h / 2.0, h - 2.0 * t, h - 2.0 * t]],
        ),
        at: (|_| true, [0.0; 2]),
        wall: t,
    }
}

fn round_tube(t: f64) -> Profile {
    Profile {
        name: "Round tube",
        shape: SectionShape::RoundTube {
            diameter: HIGH,
            wall: t,
        },
        area: round([HIGH, HIGH - 2.0 * t]),
        at: (|_| true, [0.0; 2]),
        wall: t,
    }
}

fn profiles() -> Vec<Profile> {
    let h = HIGH;
    // Channel 20 × 12 × 2: the centre is at 48/80... worked out below from its parts.
    let (cw, ct) = (12.0, 2.0);
    let web = (h - 2.0 * ct) * ct;
    let centre = (web * ct / 2.0 + 2.0 * cw * ct * cw / 2.0) / (web + 2.0 * cw * ct);
    assert!((centre - 4.0).abs() < 1.0);
    vec![
        Profile {
            name: "Round bar",
            shape: SectionShape::RoundBar { diameter: h },
            area: round([h, 0.0]),
            at: (|_| true, [0.0; 2]),
            wall: h / 2.0,
        },
        Profile {
            name: "Square bar",
            shape: SectionShape::Rectangle {
                height: h,
                width: h,
            },
            area: area(&[[-h / 2.0, -h / 2.0, h, h]], &[]),
            at: (|_| true, [0.0; 2]),
            wall: h / 2.0,
        },
        round_tube(2.0),
        square_tube(2.0),
        Profile {
            name: "I section",
            shape: SectionShape::ISection {
                height: h,
                width: 16.0,
                web: 2.0,
                flange: 2.0,
            },
            area: area(
                &[
                    [-1.0, -h / 2.0, 2.0, h],
                    [-8.0, -h / 2.0, 16.0, 2.0],
                    [-8.0, h / 2.0 - 2.0, 16.0, 2.0],
                ],
                &[],
            ),
            at: (|x| x[2].abs() < 5.0, [0.0; 2]),
            wall: 2.0,
        },
        Profile {
            name: "Channel",
            shape: SectionShape::Channel {
                height: h,
                width: cw,
                web: ct,
                flange: ct,
            },
            // The web is on the side y > 0 of a beam along x with its height upwards.
            area: area(
                &[
                    [centre - ct, -h / 2.0, ct, h],
                    [centre - cw, -h / 2.0, cw, ct],
                    [centre - cw, h / 2.0 - ct, cw, ct],
                ],
                &[],
            ),
            at: (|x| x[2].abs() < 5.0, [centre - ct / 2.0, 0.0]),
            wall: 2.0,
        },
    ]
}

/// A beam along x with one end held and a force at the other: how a beam and a solid of it move, and
/// the stress half-way.
fn beam_against_solid(p: &Profile, ratio: f64, load: Point) -> Pair {
    let l = ratio * HIGH;
    let way = load.map(|v| v / norm(load));
    let band = p.wall.clamp(1.5, 4.0);
    let look = Look {
        end: &|x| x[0] > l - 1e-6 && (p.at.0)(x),
        way,
        middle: &|x| ((x[0] - l / 2.0).abs() < band).then(|| 0.5 * l / (l - x[0])),
    };
    let size = if p.wall < 5.0 {
        [1.8 * p.wall, 1.3 * p.wall]
    } else {
        [5.0, 3.5]
    };
    let s = solid(
        &format!("{}Extrude {{{l},0,0}} {{ Surface{{:}}; }}", p.area),
        &|f| f.centroid.x < 1e-6,
        &|f| f.centroid.x > l - 1e-6,
        &force(load),
        size,
        &look,
    );
    let m = Model::new();
    let c = m.section(p.name, p.shape);
    let f = m.frame("Beam", &[[0.0; 3], [l, 0.0, 0.0]], vec![beam(1, 1, 2, c)]);
    m.fix(points(f, &[1]), FixtureKind::Fixed);
    m.force(points(f, &[2]), load);
    let r = go(&m);
    let end = nearest(&r, [l, 0.0, 0.0]);
    let (u, t) = (r.displacement[end], thin(&r).rotation[end]);
    // u + θ × (0, y, z)
    let [y, z] = p.at.1;
    let at = [u[0] + t[1] * z - t[2] * y, u[1] - t[0] * z, u[2] + t[0] * y];
    let moved = (0..3).map(|k| at[k] * way[k]).sum::<f64>();
    let b = &thin(&r).frames[0].beams[0];
    let near_middle = b
        .stations
        .iter()
        .min_by(|p, q| (p.at - l / 2.0).abs().total_cmp(&(q.at - l / 2.0).abs()));
    let s0 = near_middle.unwrap();
    let stress = s0.von_mises * 0.5 * l / (l - s0.at);
    row(
        &format!("{}, length/height, bent", p.name),
        ratio,
        [moved, stress],
        s,
    )
}

fn nearest(r: &RunResults, x: Point) -> usize {
    let far = |n: &usize| norm(sub(r.mesh.nodes[*n], x));
    (0..r.mesh.nodes.len())
        .min_by(|a, b| far(a).total_cmp(&far(b)))
        .unwrap()
}

#[test]
#[ignore = "the table of docs/BENCHMARKS.md, minutes"]
fn table_beams() {
    for p in profiles() {
        for r in [3.0, 5.0, 7.0, 10.0, 15.0, 20.0] {
            beam_against_solid(&p, r, [0.0, 0.0, 100.0]);
        }
    }
}

/// How the two members of a corner are made one.
#[derive(Clone, Copy, PartialEq)]
enum Corner {
    /// Both cut at 45°: the hollow goes round the corner.
    Mitre,
    /// The second stands on the first, whose wall goes on below it.
    Butt,
}

/// Two members of the length `ratio` × height at a right angle, one end held, the other loaded in the
/// plane of the frame or out of it: beam and solid. `extra`: the corner gives way like this length
/// of the member, in heights.
fn corner(p: &Profile, ratio: f64, kind: Corner, load: Point, size: [f64; 2]) {
    let l = ratio * HIGH;
    let h = HIGH / 2.0;
    let first = |to: f64| {
        format!(
            "{}a() = Extrude {{{to},0,0}} {{ Surface{{:}}; }};\n",
            p.area
        )
    };
    let script = match kind {
        Corner::Mitre => format!(
            "SetFactory(\"OpenCASCADE\");\n{}Recursive Delete {{ Surface{{s()}}; }}
b() = Rotate {{ {{0,1,0}}, {{{l},0,0}}, Pi/2 }} {{ Duplicata {{ Volume{{1}}; }} }};
Box(11) = {{{},-500,-1000, 3000,1000,2000}};
Rotate {{ {{0,1,0}}, {{{l},0,0}}, -Pi/4 }} {{ Volume{{11}}; }}
Box(12) = {{{},-500,-1000, 3000,1000,2000}};
Rotate {{ {{0,1,0}}, {{{l},0,0}}, -Pi/4 }} {{ Volume{{12}}; }}
BooleanDifference(21) = {{ Volume{{1}}; Delete; }}{{ Volume{{11}}; Delete; }};
BooleanDifference(22) = {{ Volume{{b(0)}}; Delete; }}{{ Volume{{12}}; Delete; }};
BooleanUnion{{ Volume{{21}}; Delete; }}{{ Volume{{22}}; Delete; }}",
            first(l + 2.0 * HIGH),
            l,
            l - 3000.0,
        ),
        Corner::Butt => {
            // The first member without its hollow is cut out of the second.
            let filled = match p.shape {
                SectionShape::RoundTube { .. } => {
                    format!("Cylinder(11) = {{-10,0,0, {},0,0, {h}}};", l + 100.0)
                }
                _ => format!(
                    "Box(11) = {{-10,{0},{0}, {1},{2},{2}}};",
                    -h,
                    l + 100.0,
                    HIGH
                ),
            };
            format!(
                "{}Recursive Delete {{ Surface{{s()}}; }}
b() = Rotate {{ {{0,1,0}}, {{{l},0,0}}, Pi/2 }} {{ Duplicata {{ Volume{{1}}; }} }};
{filled}
Box(12) = {{{},-500,-1000, 1000,1000,1000}};
BooleanDifference(22) = {{ Volume{{b(0)}}; Delete; }}{{ Volume{{11,12}}; Delete; }};
BooleanUnion{{ Volume{{1}}; Delete; }}{{ Volume{{22}}; Delete; }}",
                first(l + h),
                l - 500.0,
            )
        }
    };
    let way = load.map(|v| v / norm(load));
    let look = Look {
        end: &|x| x[2] > l - 1e-6,
        way,
        middle: &|_| Some(0.0),
    };
    let (want, settled) = solid(
        &script,
        &|f| f.centroid.x < 1e-6,
        &|f| f.centroid.z > l - 1e-6,
        &force(load),
        size,
        &look,
    );
    let m = Model::new();
    let c = m.section(p.name, p.shape);
    let at = [[0.0; 3], [l, 0.0, 0.0], [l, 0.0, l]];
    let mut second = beam(2, 2, 3, c);
    second.direction = Some(vec3([-1.0, 0.0, 0.0]));
    let f = m.frame("Frame", &at, vec![beam(1, 1, 2, c), second]);
    m.fix(points(f, &[1]), FixtureKind::Fixed);
    m.force(points(f, &[3]), load);
    let r = go(&m);
    let u = r.displacement[nearest(&r, at[2])];
    let got = (0..3).map(|k| u[k] * way[k]).sum::<f64>();
    // E I from the straight cantilever: PL³/3EI of slender beams, here by the section's own area.
    println!(
        "| {}, {}, {} | {:.0} | {ratio} | {:+.1} | {:.4e} {:.4e} | {:.2} |",
        p.name,
        if kind == Corner::Mitre {
            "mitred"
        } else {
            "on top"
        },
        if load[1] == 0.0 {
            "in the plane"
        } else {
            "out of the plane"
        },
        HIGH / p.wall,
        100.0 * (got / want[0] - 1.0),
        got,
        want[0],
        settled[0]
    );
}

#[test]
#[ignore = "the table of docs/BENCHMARKS.md, minutes"]
fn table_frame_corners() {
    let loads = [[100.0, 0.0, 0.0], [0.0, 100.0, 0.0]];
    for kind in [Corner::Butt, Corner::Mitre] {
        for load in loads {
            for t in [4.0_f64, 2.0, 1.0] {
                let size = [(1.8 * t).max(4.0), (1.3 * t).max(3.0)];
                for r in [3.0, 10.0, 20.0] {
                    for p in [square_tube(t), round_tube(t)] {
                        corner(&p, r, kind, load, size);
                    }
                }
            }
        }
    }
}

#[test]
#[ignore = "the table of docs/BENCHMARKS.md, minutes"]
fn table_open_corners() {
    let i = |t: f64| Profile {
        name: "I section",
        shape: SectionShape::ISection {
            height: HIGH,
            width: 16.0,
            web: t,
            flange: t,
        },
        area: area(
            &[
                [-t / 2.0, -HIGH / 2.0, t, HIGH],
                [-8.0, -HIGH / 2.0, 16.0, t],
                [-8.0, HIGH / 2.0 - t, 16.0, t],
            ],
            &[],
        ),
        at: (|x| x[2].abs() < 1e9, [0.0; 2]),
        wall: t,
    };
    let bar = Profile {
        name: "Square bar",
        shape: SectionShape::Rectangle {
            height: HIGH,
            width: HIGH,
        },
        area: area(&[[-HIGH / 2.0, -HIGH / 2.0, HIGH, HIGH]], &[]),
        at: (|_| true, [0.0; 2]),
        wall: HIGH,
    };
    for load in [[100.0, 0.0, 0.0], [0.0, 100.0, 0.0]] {
        for r in [3.0, 10.0] {
            corner(&bar, r, Corner::Butt, load, [6.0, 4.0]);
            for kind in [Corner::Butt, Corner::Mitre] {
                for t in [2.0, 1.0] {
                    corner(&i(t), r, kind, load, [4.0, 3.0]);
                }
            }
        }
    }
}

/// A tube of radius 100 mm under pressure with a fixed edge: how much of the moment at the edge a mesh
/// shows. M₀ = p/(2β²) (`sheets::a_tube_with_a_fixed_edge`).
#[test]
#[ignore = "the table of docs/BENCHMARKS.md, minutes"]
fn table_held_edges() {
    let (r, p) = (100.0, 0.5);
    for l in [200.0, 1000.0] {
        for t in [0.5, 1.0, 2.0, 5.0, 10.0] {
            let reach = f64::sqrt(r * t);
            let mut line = String::new();
            for share in [None, Some(1.0), Some(0.5), Some(0.3), Some(0.2)] {
                if share.is_some() && l > 200.0 || share.is_some_and(|s| s * reach < 2.0) {
                    continue;
                }
                let m = Model::new();
                let script = format!(
                    "Circle(1) = {{0,0,0, {r}, 0, 2*Pi}};\nExtrude {{0,0,{l}}} {{ Curve{{1}}; }}"
                );
                let part = m.surface("Tube", &script, t);
                m.fix(m.edges(part, |x| x[2].abs() < 1e-6), FixtureKind::Fixed);
                m.pressure(m.faces(part, |_| true), p);
                if let Some(s) = share {
                    m.mesh(|x| {
                        x.controls = vec![MeshControl {
                            region: MeshRegion::Box {
                                min: Vec3::new(-r - 5.0, -r - 5.0, -1.0),
                                max: Vec3::new(r + 5.0, r + 5.0, reach),
                            },
                            size: s * reach,
                            growth: 1.3,
                        }];
                    });
                }
                let res = m.try_run().unwrap();
                let b = (3.0 * (1.0 - NU * NU) / (r * t).powi(2)).powf(0.25);
                let m0 = p / (2.0 * b * b);
                let sheet = &thin(&res).shells[0];
                let at_edge = (sheet.values.iter())
                    .filter(|v| res.mesh.nodes[v.node][2].abs() < 1e-6)
                    .map(|v| v.moment[2].abs())
                    .fold(0.0, f64::max);
                // The side of the elements at the edge.
                let side: Vec<f64> = (res.mesh.shells.tris.iter())
                    .filter(|t| t.iter().any(|n| res.mesh.nodes[*n][2].abs() < 1e-6))
                    .flat_map(|t| [[t[0], t[1]], [t[1], t[2]], [t[2], t[0]]])
                    .map(|[a, b]| norm(sub(res.mesh.nodes[a], res.mesh.nodes[b])))
                    .collect();
                let mean = side.iter().sum::<f64>() / side.len() as f64;
                line += &format!(
                    " {:.2}: {:+.0} % ({:.0} mm, {} nodes) |",
                    mean / reach,
                    100.0 * (at_edge / m0 - 1.0),
                    mean,
                    res.mesh.nodes.len()
                );
            }
            println!("| {l} | {t} |{line}");
        }
    }
}

fn limits_of(r: &RunResults) -> (Vec<String>, Vec<String>) {
    let t = thin(r);
    let warned = t
        .slenderness
        .iter()
        .filter_map(|s| s.warning.clone())
        .collect();
    for w in &warned {
        assert!(
            r.mesh.notes.contains(w),
            "in the notes, which run, CLI and MCP print"
        );
        assert!(t.simple_mode_warnings().contains(&w.as_str()));
    }
    let small = r
        .mesh
        .notes
        .iter()
        .filter(|n| n.contains("less exact") && n.contains(" small ") || n.contains(" short "));
    (warned, small.cloned().collect())
}

/// The two limits, on sheets and beams, and what must not have a warning.
#[test]
fn the_limits() {
    if !gmsh() {
        return;
    }
    let plate = |l: f64, w: f64, t: f64| {
        let m = Model::new();
        let p = m.surface("Lug", &format!("Rectangle(1) = {{0,0,0, {l},{w}, 0}};"), t);
        m.fix(m.edges(p, |x| x[0] < 1e-6), FixtureKind::Fixed);
        m.force(m.edges(p, |x| x[0] > l - 1e-6), [0.0, 0.0, 10.0]);
        m
    };
    assert_eq!(limits_of(&plate(100.0, 40.0, 10.0).run()), (vec![], vec![]));
    // A narrow strip bends as the solid does.
    assert_eq!(limits_of(&plate(300.0, 10.0, 10.0).run()), (vec![], vec![]));
    let (warned, _) = limits_of(&plate(40.0, 78.0, 10.0).run());
    println!("{warned:?}");
    assert_eq!(warned.len(), 1);
    assert!(warned[0].starts_with(
        "Part 'Lug' (face 1): the sheet is only 7.8 times as long as it is thick (78 mm against 10 mm). Below 10 times"
    ));
    let why = plate(29.9, 20.0, 10.0).refused();
    println!("{why}");
    assert!(why.contains("only 2.9 times as long as it is thick") && why.contains("as a solid"));
    plate(30.1, 20.0, 10.0).run();

    // A tube by its diameter: 60 mm in the middle of the wall.
    let tube = |wall: f64, position: SurfacePosition| {
        let m = Model::new();
        let p = m.surface(
            "Tube",
            "Circle(1) = {0,0,0, 30};\nExtrude {0,0,300} { Curve{1}; }",
            wall,
        );
        m.position(p, position);
        m.fix(m.edges(p, |x| x[2] < 1e-6), FixtureKind::Fixed);
        m.force(m.edges(p, |x| x[2] > 299.9), [10.0, 0.0, 0.0]);
        let (warned, _) = limits_of(&m.run());
        println!("{warned:?}");
        warned.concat()
    };
    let one = tube(8.0, SurfacePosition::Middle);
    assert!(one.contains("only 7.5 times as wide") && !one.contains("pressure"));
    let one = tube(15.0, SurfacePosition::Middle);
    assert!(one.contains("only 4 times as wide"), "{one}");
    // Without a pressure there is no word on one; with one, see `pressure`.
    assert!(!one.contains("pressure"));
    // Drawn as a side of the wall it is the diameter of the middle too: 72 or 48 mm.
    let sides = [SurfacePosition::Top, SurfacePosition::Bottom].map(|p| tube(12.0, p));
    let has = |what: &str| sides.iter().any(|s| s.contains(what));
    assert!(
        has("only 6 times as wide") && has("only 4 times as wide"),
        "{sides:?}"
    );
    // Half a tube does not close round.
    let m = Model::new();
    let p = m.surface(
        "Half",
        "Circle(1) = {0,0,0, 30, 0, Pi};\nExtrude {0,0,300} { Curve{1}; }",
        8.0,
    );
    m.fix(m.edges(p, |x| x[2] < 1e-6), FixtureKind::Fixed);
    m.force(m.edges(p, |x| x[2] > 299.9), [10.0, 0.0, 0.0]);
    assert_eq!(limits_of(&m.run()), (vec![], vec![]));

    // A plate with a long low flange and a small tab, folded from it: one note on the tab.
    let m = Model::new();
    let p = m.surface(
        "Tray",
        "Rectangle(1) = {0,0,0, 200,100, 0};
Rectangle(2) = {0,0,0, 200,8, 0};
Rotate { {1,0,0}, {0,0,0}, Pi/2 } { Surface{2}; }
Rectangle(3) = {90,100,0, 10,10, 0};
Rotate { {1,0,0}, {0,100,0}, Pi/2 } { Surface{3}; }
BooleanFragments{ Surface{1:3}; Delete; }{}",
        4.0,
    );
    m.fix(m.edges(p, |x| x[0] < 1e-6), FixtureKind::Fixed);
    m.pressure(m.faces(p, |f| f.centroid.z.abs() < 1e-6), 0.01);
    let (warned, small) = limits_of(&m.run());
    println!("{small:?}");
    assert!(warned.is_empty(), "{warned:?}");
    assert_eq!(small.len(), 1);
    assert!(small[0].contains("1 small sheet is less than 10 times"));

    // Beams: a post with a cross-bar near its end is one long member; a short arm has a warning; too
    // short a one stops, unless it is a small part of the frame.
    let frame = |arm: f64, post: f64| {
        let m = Model::new();
        let s = m.section(
            "Bar",
            SectionShape::Rectangle {
                height: 20.0,
                width: 10.0,
            },
        );
        let at = [
            [0.0; 3],
            [0.0, 0.0, post - 25.0],
            [0.0, 0.0, post],
            [arm, 0.0, post - 25.0],
        ];
        let f = m.frame(
            "Frame",
            &at,
            vec![beam(1, 1, 2, s), beam(2, 2, 3, s), beam(3, 2, 4, s)],
        );
        m.fix(points(f, &[1]), FixtureKind::Fixed);
        m.force(points(f, &[4]), [0.0, 0.0, -10.0]);
        m
    };
    assert_eq!(limits_of(&frame(250.0, 400.0).run()), (vec![], vec![]));
    let (warned, _) = limits_of(&frame(110.0, 400.0).run());
    println!("{warned:?}");
    assert_eq!(warned.len(), 1);
    assert!(warned[0].starts_with(
        "'Frame', beam 3: only 5.5 times as long as the cross-section is high (110 mm against 20 mm)."
    ));
    let why = frame(50.0, 300.0).refused();
    println!("{why}");
    assert!(why.contains("beam 3: only 2.5 times") && why.contains("too short for a beam"));
    let (warned, small) = limits_of(&frame(50.0, 600.0).run());
    assert!(
        warned.is_empty() && small.len() == 1,
        "{warned:?} {small:?}"
    );
}

/// A tiny tab or stub does not stop the run when the rest has a warning itself (between 3 and 10
/// times); it gets the one note.
#[test]
fn a_tiny_tab_does_not_stop_a_part_with_a_warning() {
    if !gmsh() {
        return;
    }
    let bracket = {
        let m = Model::new();
        let p = m.surface(
            "Bracket",
            "Rectangle(1) = {0,0,0, 60,40, 0};
Rectangle(3) = {25,40,0, 10,10, 0};
Rotate { {1,0,0}, {0,40,0}, Pi/2 } { Surface{3}; }
BooleanFragments{ Surface{1,3}; Delete; }{}",
            7.0,
        );
        m.fix(
            m.edges(p, |x| x[0] < 1e-6 && x[2] < 1e-6),
            FixtureKind::Fixed,
        );
        m.force(
            m.edges(p, |x| x[0] > 59.9 && x[2] < 1e-6),
            [0.0, 0.0, -10.0],
        );
        m
    };
    let (warned, small) = limits_of(&bracket.run());
    assert_eq!((warned.len(), small.len()), (1, 1), "{warned:?} {small:?}");
    assert!(warned[0].contains("8.5 times as long"), "{warned:?}");
    assert!(small[0].contains("1 small sheet is less than 10 times"));
    let frame = |stub: f64| {
        let m = Model::new();
        let s = m.section("Bar", SectionShape::RoundBar { diameter: 20.0 });
        let at = [[0.0; 3], [160.0, 0.0, 0.0], [160.0, 0.0, stub]];
        let f = m.frame("Frame", &at, vec![beam(1, 1, 2, s), beam(2, 2, 3, s)]);
        m.fix(points(f, &[1]), FixtureKind::Fixed);
        m.force(points(f, &[2]), [0.0, 10.0, 0.0]);
        m
    };
    let (warned, small) = limits_of(&frame(17.0).run());
    assert_eq!((warned.len(), small.len()), (1, 1), "{warned:?} {small:?}");
    assert!(warned[0].contains("only 8 times as long"));
    // More than a tenth of the frame still stops it.
    assert!(frame(20.0).refused().contains("beam 2: only 1 times"));
}

/// One sentence for a whole part or frame, with the number of its sheets or members and the worst one; the
/// numbers of all are in the results.
#[test]
fn one_sentence_for_many_sheets_or_beams() {
    if !gmsh() {
        return;
    }
    // A box of six plates, 60 mm wide and long.
    let cube = |t: f64| {
        let m = Model::new();
        let p = m.surface(
            "Box",
            "Box(1) = {0,0,0, 60,60,60};\nDelete { Volume{1}; }",
            t,
        );
        m.fix(m.edges(p, |x| x[2] < 1e-6), FixtureKind::Fixed);
        m.force(
            m.edges(p, |x| x[2] > 59.9 && x[0] > 59.9),
            [0.0, 0.0, -10.0],
        );
        m
    };
    let r = cube(10.0).run();
    let (warned, small) = limits_of(&r);
    println!("{warned:?}");
    assert_eq!((warned.len(), small.len()), (1, 0));
    assert!(
        warned[0]
            .starts_with("Part 'Box': 6 sheets are less than 10 times as long as they are thick.")
    );
    assert!(warned[0].contains("only 6 times (60 mm against 10 mm)"));
    assert_eq!(thin(&r).slenderness.len(), 6);
    let why = cube(21.0).refused();
    println!("{why}");
    assert_eq!(why.matches("Part 'Box'").count(), 1);
    assert!(why.contains("6 sheets are less than 3 times") && why.contains("as a solid"));
    // A star of five short beams.
    let m = Model::new();
    let s = m.section("Bar", SectionShape::RoundBar { diameter: 20.0 });
    let mut at = vec![[0.0; 3]];
    at.extend((0..5).map(|i| {
        let (s, c) = (72.0 * f64::from(i)).to_radians().sin_cos();
        [100.0 * c, 100.0 * s, 0.0]
    }));
    let f = m.frame("Star", &at, (1..=5).map(|i| beam(i, 1, i + 1, s)).collect());
    m.fix(points(f, &[2]), FixtureKind::Fixed);
    m.force(points(f, &[4]), [0.0, 0.0, 10.0]);
    let (warned, _) = limits_of(&m.run());
    println!("{warned:?}");
    assert_eq!(warned.len(), 1);
    assert!(warned[0].starts_with("'Star', beams 1, 2, 3, 4, 5: only 5 times as long"));
}

/// The table of the pictures: two short rails without a load. One sentence on their length, and none on the
/// rounding of their twist. Nor do they count for the corners: a solid of the table without them moves 2.7 % more
/// than the beams with the rails standing on the legs and 7.3 % with the hollows open to each other, the
/// softer of the two (`limits_solids::table_a_table`).
#[test]
fn a_table_of_tubes() {
    let (m, _) = super::limits_solids::table_frame();
    let r = m.run();
    let (warned, _) = limits_of(&r);
    println!("{:?}", r.mesh.notes);
    assert_eq!(warned.len(), 1);
    assert!(warned[0].starts_with("'Beams 1', beams 6, 8: only 8.7 times as long"));
    assert!(thin(&r).warnings.is_empty());
    let soft = &thin(&r).soft_corners[0];
    assert!((soft.share - 0.073).abs() < 0.03, "{soft:?}");
    assert!(soft.without_number.is_empty() && !soft.in_simple_mode());
}

/// A long profile with short thick sides has a warning although it is long: against solids it moves 11 % (an
/// angle) and 37 % (a T) too much when one side is pushed (docs/BENCHMARKS.md, section 19). A small lip, a
/// flat narrow strip and a stiffening rib have none.
#[test]
fn a_long_profile_with_short_sides() {
    if !gmsh() {
        return;
    }
    // Sheets along x, as lines in (y, z), folded or joined where they touch.
    let profile = |lines: &[[f64; 4]], l: f64, t: f64| {
        let mut script = String::new();
        for (i, [y, z, v, w]) in lines.iter().enumerate() {
            let k = 10 * (i + 1);
            script += &format!(
                "Point({k}) = {{0,{y},{z}}}; Point({}) = {{0,{v},{w}}}; Line({k}) = {{{k},{}}};
Extrude {{{l},0,0}} {{ Curve{{{k}}}; }}\n",
                k + 1,
                k + 1
            );
        }
        script += "BooleanFragments{ Surface{:}; Delete; }{}";
        let m = Model::new();
        let p = m.surface("Profile", &script, t);
        m.fix(m.edges(p, |x| x[0] < 1e-6), FixtureKind::Fixed);
        m.force(m.edges(p, |x| x[0] > l - 1e-6), [0.0, 0.0, -10.0]);
        limits_of(&m.run())
    };
    let angle = [[0.0, 0.0, 30.0, 0.0], [0.0, 0.0, 0.0, 30.0]];
    let tee = [angle[0], angle[1], [-30.0, 0.0, 0.0, 0.0]];
    for (lines, count) in [(&angle[..], 2), (&tee[..], 3)] {
        let (warned, _) = profile(lines, 120.0, 10.0);
        println!("{warned:?}");
        assert_eq!(warned.len(), 1);
        assert!(warned[0].starts_with(&format!(
            "Part 'Profile': {count} sheets are less than 10 times as long or wide as they are thick."
        )));
        assert!(warned[0].contains("only 3 times (30 mm against 10 mm)"));
        // Thin enough.
        assert_eq!(profile(lines, 120.0, 3.0), (vec![], vec![]));
    }
    // A plate with a rib, a channel with a small lip, and a flat strip in two pieces.
    let rib = [
        [-50.0, 0.0, 0.0, 0.0],
        [0.0, 0.0, 50.0, 0.0],
        [0.0, 0.0, 0.0, 25.0],
    ];
    assert_eq!(profile(&rib, 300.0, 4.0), (vec![], vec![]));
    let lip = [[0.0, 0.0, 100.0, 0.0], [100.0, 0.0, 100.0, 8.0]];
    assert_eq!(profile(&lip, 300.0, 4.0), (vec![], vec![]));
    let strip = [[0.0, 0.0, 6.0, 0.0], [6.0, 0.0, 12.0, 0.0]];
    assert_eq!(profile(&strip, 300.0, 4.0), (vec![], vec![]));
}

/// Beams that go on in a line or a smooth curve are one member, also with another cross-section: shafts with
/// steps and curves of short beams run without a warning. The movements are those of solids (Tet10,
/// elements of 5 mm; 4 mm for the curve), within 2.5 %.
#[test]
fn a_row_of_short_beams_is_one_member() {
    if !gmsh() {
        return;
    }
    let row = |at: &[Point], sizes: &[f64], load: Point| {
        let m = Model::new();
        let last = at.len() as u32;
        let sections: Vec<CrossSectionId> = (sizes.iter().enumerate())
            .map(|(i, d)| m.section(&format!("D{i}"), SectionShape::RoundBar { diameter: *d }))
            .collect();
        let beams = (1..last)
            .map(|i| beam(i, i, i + 1, sections[(i as usize - 1) % sections.len()]))
            .collect();
        let f = m.frame("Shaft", at, beams);
        m.fix(points(f, &[1]), FixtureKind::Fixed);
        m.force(points(f, &[last]), load);
        m
    };
    let line = |lengths: &[f64]| -> Vec<Point> {
        let mut x = 0.0;
        let mut out = vec![[0.0; 3]];
        for l in lengths {
            x += l;
            out.push([x, 0.0, 0.0]);
        }
        out
    };
    let up = [0.0, 0.0, 100.0];
    for (lengths, sizes, solid) in [
        (vec![40.0, 300.0, 40.0], vec![20.0, 30.0, 20.0], 0.484759),
        (vec![50.0; 6], vec![20.0, 25.0], 0.432434),
    ] {
        let r = row(&line(&lengths), &sizes, up).run();
        assert_eq!(limits_of(&r), (vec![], vec![]));
        let end = r.displacement[node_at(&r, lengths.len() as u32 + 1)][2];
        near("a shaft with steps", end, solid, 2.5);
    }
    // 16 beams round 270° of R = 100 mm: 17° from one to the next.
    let arc = |radius: f64, count: usize, degrees: f64| -> Vec<Point> {
        (0..=count)
            .map(|i| {
                let (s, c) = (degrees * i as f64 / count as f64).to_radians().sin_cos();
                [radius * c, radius * s, 0.0]
            })
            .collect()
    };
    for (radius, count, degrees) in [(100.0, 16, 270.0), (60.0, 8, 180.0)] {
        let r = row(&arc(radius, count, degrees), &[10.0], [0.0, 10.0, 10.0]).run();
        assert_eq!(limits_of(&r), (vec![], vec![]));
    }
    // Short and high as a whole: a warning, and below 3 a stop.
    let (warned, _) = limits_of(&row(&line(&[40.0, 100.0, 40.0]), &[20.0, 30.0], up).run());
    println!("{warned:?}");
    assert!(warned[0].contains("The worst is beam 2: only 6 times (180 mm against 30 mm)"));
    let why = row(&line(&[20.0, 30.0]), &[20.0], up).refused();
    assert!(why.contains("only 2.5 times as long"), "{why}");
    // Collars as short as this carry little of the bending: against a solid 17 % too stiff.
    let why = row(&line(&[20.0; 10]), &[20.0, 40.0], up).refused();
    println!("{why}");
    assert!(
        why.contains("only 0.5 times as long as the cross-section is high (20 mm against 40 mm)")
    );
    // At a true corner a member ends.
    let corner = [[0.0; 3], [0.0, 0.0, 200.0], [50.0, 0.0, 200.0]];
    assert!(
        row(&corner, &[20.0], up)
            .refused()
            .contains("beam 2: only 2.5 times")
    );
}

/// A length between two supports counts by itself: a free end beyond one of them does not make it more slender.
/// Against solids of the span alone, both ends fixed and pushed in the middle, a rectangle 20 mm high moves 32,
/// 22, 16 and 6 % too much on spans of 30, 40, 50 and 100 mm (`limits_solids::table_spans`).
#[test]
fn a_length_between_two_supports_counts_by_itself() {
    if !gmsh() {
        return;
    }
    let bar = SectionShape::Rectangle {
        height: 20.0,
        width: 10.0,
    };
    // Points along x, those that are held and how.
    let run = |shape: SectionShape, at: &[f64], held: &[u32], kind: FixtureKind, pushed: u32| {
        let m = Model::new();
        let s = m.section("Bar", shape);
        let places: Vec<Point> = at.iter().map(|x| [*x, 0.0, 0.0]).collect();
        let n = at.len() as u32;
        let f = m.frame(
            "Bar",
            &places,
            (1..n).map(|i| beam(i, i, i + 1, s)).collect(),
        );
        m.fix(points(f, held), kind);
        m.force(points(f, &[pushed]), [0.0, 0.0, -100.0]);
        m
    };
    let fixed = || FixtureKind::Fixed;
    let across = || FixtureKind::Displacement {
        x: Some(0.0),
        y: Some(0.0),
        z: Some(0.0),
        system: None,
    };
    for span in [30.0, 40.0, 50.0] {
        for over in [0.0, 400.0] {
            let mut at = vec![0.0, span / 2.0, span];
            at.extend((over > 0.0).then_some(span + over));
            let m = run(bar, &at, &[1, 3], fixed(), 2);
            let count = format!("only {} times", span / 20.0);
            let why = m.refused();
            println!("{why}");
            assert!(
                why.contains("'Bar', beams 1, 2:") && why.contains(&count),
                "{why}"
            );
            assert_eq!(why.contains("Between two supports"), over > 0.0, "{why}");
        }
    }
    // The same warning with a free end and without.
    for at in [&[0.0, 50.0, 100.0][..], &[0.0, 50.0, 100.0, 500.0]] {
        let (warned, _) = limits_of(&run(bar, at, &[1, 3], fixed(), 2).run());
        assert_eq!(warned.len(), 1);
        assert!(
            warned[0].starts_with(
                "'Bar', beams 1, 2: only 5 times as long as the cross-section is high (100 mm against 20 mm)."
            ),
            "{warned:?}"
        );
    }
    // Quiet: a long pipe on many supports a usual distance apart, with a free end that is short.
    let pipe = SectionShape::RoundTube {
        diameter: 60.0,
        wall: 3.0,
    };
    let at: Vec<f64> = (0..=8)
        .map(|i| 1000.0 * f64::from(i))
        .chain([8050.0])
        .collect();
    let on = |at: &[f64], held: u32, pushed: u32| {
        let m = run(pipe, at, &(2..=held).collect::<Vec<_>>(), across(), pushed);
        let frame = m.project().study(m.study).unwrap().frames()[0];
        m.fix(points(frame, &[1]), fixed());
        limits_of(&m.run())
    };
    assert_eq!(on(&at, 9, 10), (vec![], vec![]));
    // Two clamps side by side on it, which carry little of the bending: one note.
    let (warned, small) = on(&[0.0, 1000.0, 2000.0, 2060.0, 3500.0], 5, 2);
    println!("{small:?}");
    assert!(
        warned.is_empty() && small.len() == 1,
        "{warned:?} {small:?}"
    );
    assert!(small[0].contains("1 short beam is less than 10 times"));
    // What does not hold the bar across it does not divide it.
    let m = run(bar, &[0.0, 40.0, 500.0], &[1], fixed(), 3);
    let along = FixtureKind::Displacement {
        x: Some(0.0),
        y: None,
        z: None,
        system: None,
    };
    m.fix(
        points(m.project().study(m.study).unwrap().frames()[0], &[2]),
        along,
    );
    assert_eq!(limits_of(&m.run()), (vec![], vec![]));
}

/// The sentence counts the beams, not the groups with one cross-section.
#[test]
fn the_sentence_counts_the_beams() {
    if !gmsh() {
        return;
    }
    // A corner of a member of four beams, 120 mm, and one of two, 100 mm.
    let m = Model::new();
    let s = m.section("Bar", SectionShape::RoundBar { diameter: 20.0 });
    let at = [
        [0.0; 3],
        [30.0, 0.0, 0.0],
        [60.0, 0.0, 0.0],
        [90.0, 0.0, 0.0],
        [120.0, 0.0, 0.0],
        [120.0, 50.0, 0.0],
        [120.0, 100.0, 0.0],
    ];
    let f = m.frame("Hook", &at, (1..7).map(|i| beam(i, i, i + 1, s)).collect());
    m.fix(points(f, &[1]), FixtureKind::Fixed);
    m.force(points(f, &[7]), [0.0, 0.0, 10.0]);
    let (warned, _) = limits_of(&m.run());
    println!("{warned:?}");
    assert_eq!(warned.len(), 1);
    assert!(warned[0].starts_with(
        "'Hook': 6 beams are less than 10 times as long as their cross-section is high. The worst is beams 5, 6: \
         only 5 times"
    ));
}

/// A thin beam between thicker ones, or behind one: the thick one is calculated as stiff right from the step, but
/// it gives way there. The note tells about how much. The movements of the solids are from
/// `limits_solids::table_steps`.
#[test]
fn a_step_to_a_much_thicker_beam() {
    if !gmsh() {
        return;
    }
    let run = |pieces: &[(f64, f64)]| {
        let m = Model::new();
        let mut at = vec![[0.0; 3]];
        let mut x = 0.0;
        let mut beams = Vec::new();
        for ((long, d), i) in pieces.iter().zip(1..) {
            x += long;
            at.push([x, 0.0, 0.0]);
            let s = m.section(
                &format!("D{d} {i}"),
                SectionShape::RoundBar { diameter: *d },
            );
            beams.push(beam(i, i, i + 1, s));
        }
        let end = at.len() as u32;
        let f = m.frame("Shaft", &at, beams);
        m.fix(points(f, &[1]), FixtureKind::Fixed);
        m.force(points(f, &[end]), [0.0, 0.0, -100.0]);
        let r = m.run();
        let moved = -r.displacement[node_at(&r, end)][2];
        (
            moved,
            thin(&r).soft_corners.first().cloned(),
            r.mesh.notes.clone(),
        )
    };
    let neck = |big: f64, long: f64, l: f64| run(&[(long, big), (l, 10.0), (long, big)]);
    for ((moved, soft, notes), solid) in [
        (neck(60.0, 300.0, 10.0), 1.3625),
        (neck(60.0, 300.0, 30.0), 3.38315),
        (neck(30.0, 200.0, 10.0), 0.84774),
        (neck(30.0, 200.0, 20.0), 1.32038),
        (neck(20.0, 100.0, 10.0), 0.324369),
        (run(&[(10.0, 10.0), (600.0, 60.0)]), 4.2959),
    ] {
        let soft = soft.expect("a note");
        let missing = solid / moved - 1.0;
        println!("{missing:.3} {soft:?}");
        assert!(missing > 0.1 && soft.in_simple_mode());
        assert!((soft.steps - missing).abs() < 0.15 * missing + 0.01);
        assert_eq!(soft.share, 0.0);
        assert!(soft.without_number.is_empty() && notes.contains(&soft.text));
    }
    let (_, soft, _) = neck(60.0, 300.0, 10.0);
    let text = soft.unwrap().text;
    println!("{text}");
    assert!(text.contains("at points 2, 3") && text.contains("about 40 % larger"));
    // Less than about a tenth, by the solids too (0.2 to 8 %).
    for pieces in [
        &[(100.0, 20.0), (30.0, 10.0), (100.0, 20.0)][..],
        &[(100.0, 12.0), (10.0, 10.0), (100.0, 12.0)],
        &[(200.0, 40.0), (100.0, 20.0)],
        &[(50.0, 20.0), (50.0, 25.0), (50.0, 20.0), (50.0, 25.0)],
        &[(40.0, 20.0), (300.0, 30.0), (40.0, 20.0)],
    ] {
        let (_, soft, notes) = run(pieces);
        assert!(soft.is_none(), "{soft:?}");
        assert!(!notes.iter().any(|n| n.contains("thicker one")));
    }
}

/// A bar that goes on as a tube: how it is joined to the wall is not known, so there is no number. A pole of tubes that
/// get thinner has no note.
#[test]
fn a_step_to_a_tube() {
    if !gmsh() {
        return;
    }
    let tube = |diameter: f64| SectionShape::RoundTube {
        diameter,
        wall: 2.0,
    };
    let run = |pieces: [(f64, SectionShape); 3]| {
        let m = Model::new();
        let mut at = vec![[0.0; 3]];
        let mut beams = Vec::new();
        for ((long, shape), i) in pieces.into_iter().zip(1..) {
            at.push([at[at.len() - 1][0] + long, 0.0, 0.0]);
            beams.push(beam(i, i, i + 1, m.section(&format!("S{i}"), shape)));
        }
        let f = m.frame("Pole", &at, beams);
        m.fix(points(f, &[1]), FixtureKind::Fixed);
        m.force(points(f, &[4]), [0.0, 0.0, -10.0]);
        thin(&m.run()).soft_corners.clone()
    };
    let bar = SectionShape::RoundBar { diameter: 15.0 };
    let soft = run([(300.0, tube(40.0)), (20.0, bar), (300.0, tube(40.0))]);
    println!("{soft:?}");
    assert_eq!(soft[0].without_number, [BeamPointId(2), BeamPointId(3)]);
    assert_eq!(soft[0].steps, 0.0);
    let poles = [
        (1000.0, tube(40.0)),
        (1000.0, tube(30.0)),
        (1000.0, tube(20.0)),
    ];
    assert!(run(poles).is_empty());
}

/// Only a moment that one member hands to another one bends the walls: a cantilever of a thin tube with side
/// arms that nothing loads moves as it does without them, and has no note.
#[test]
fn a_member_that_goes_straight_on_has_no_soft_corner() {
    let tube = SectionShape::RoundTube {
        diameter: 20.0,
        wall: 1.0,
    };
    let run = |arms: &[f64], pushed: bool| {
        let m = Model::new();
        let c = m.section("Tube", tube);
        let mut at = vec![[0.0; 3]];
        at.extend(arms.iter().map(|x| [*x, 0.0, 0.0]));
        at.push([400.0, 0.0, 0.0]);
        let end = at.len() as u32;
        let mut beams: Vec<Beam> = (1..end).map(|i| beam(i, i, i + 1, c)).collect();
        for (i, x) in arms.iter().enumerate() {
            at.push([*x, 80.0, 0.0]);
            beams.push(beam(end + i as u32, i as u32 + 2, at.len() as u32, c));
        }
        let f = m.frame("Frame", &at, beams);
        m.fix(points(f, &[1]), FixtureKind::Fixed);
        m.force(points(f, &[end]), [0.0, 100.0, 0.0]);
        if pushed {
            m.force(points(f, &[end + 1]), [200.0, 0.0, 0.0]);
        }
        let r = m.run();
        (
            r.displacement[node_at(&r, end)][1],
            thin(&r).soft_corners.clone(),
        )
    };
    for arms in [
        &[][..],
        &[200.0],
        &[40.0],
        &[70.0, 140.0, 210.0, 280.0, 350.0],
    ] {
        let (moved, soft) = run(arms, false);
        near("the end of the tube", moved, 3.7776, 0.01);
        assert!(soft.is_empty(), "{soft:?}");
    }
    // With a load on the arm it hands a moment to the wall of the tube, for which there is no number.
    let soft = run(&[200.0], true).1;
    println!("{soft:?}");
    assert_eq!(soft[0].without_number, [BeamPointId(2)]);
    assert_eq!(soft[0].share, 0.0);
    assert!(soft[0].text.contains("no number") && soft[0].in_simple_mode());
}

/// Two members of a thin tube at a right angle: the note tells about how much more the solid moves. The
/// movements of the solids are from `table_frame_corners`: 200 mm long, 100 N, the softer kind of corner.
#[test]
fn soft_corners() {
    let l = 200.0;
    let run = |shape, load: Point| {
        let m = Model::new();
        let c = m.section("Tube", shape);
        let f = m.frame(
            "Frame",
            &[[0.0; 3], [l, 0.0, 0.0], [l, 0.0, l]],
            vec![beam(1, 1, 2, c), beam(2, 2, 3, c)],
        );
        m.fix(points(f, &[1]), FixtureKind::Fixed);
        m.force(points(f, &[3]), load);
        let r = m.run();
        let k = usize::from(load[1] != 0.0);
        (
            r.displacement[nearest(&r, [l, 0.0, l])][k],
            thin(&r).soft_corners.clone(),
            r.mesh.notes.clone(),
        )
    };
    let round = |wall| SectionShape::RoundTube {
        diameter: HIGH,
        wall,
    };
    let square = |wall| SectionShape::RectangularTube {
        height: HIGH,
        width: HIGH,
        wall,
    };
    let (x, y) = ([100.0, 0.0, 0.0], [0.0, 100.0, 0.0]);
    for (shape, load, solid) in [
        (round(1.0), x, 2.5435),
        (round(1.0), y, 3.3145),
        (round(2.0), x, 1.2236),
        (square(1.0), x, 1.2249),
        (square(1.0), y, 3.1174),
        (square(2.0), x, 0.68948),
        (square(2.0), y, 1.2748),
    ] {
        let (moved, soft, notes) = run(shape, load);
        let (told, real) = (soft[0].share, solid / moved - 1.0);
        println!(
            "{shape:?}: told {:.1} %, solid {:.1} %",
            100.0 * told,
            100.0 * real
        );
        assert!((told - real).abs() < 0.03 + 0.12 * real);
        assert!(notes.contains(&soft[0].text));
        assert_eq!(soft[0].in_simple_mode(), told > 0.1);
    }
    // Thick walls, and a solid bar, have stiff corners.
    for shape in [
        square(4.0),
        round(4.0),
        SectionShape::RoundBar { diameter: HIGH },
    ] {
        assert!(run(shape, y).1.is_empty());
    }
}

/// If a fixture gives the movement of the end, the corners change the forces and not the movement; the notes say that, without a number.
#[test]
fn soft_corners_with_a_given_movement() {
    let l = 200.0;
    let run = |shape, l: f64, given: bool| {
        let m = Model::new();
        let c = m.section("Bar", shape);
        let f = m.frame(
            "Frame",
            &[[0.0; 3], [l, 0.0, 0.0], [l, 0.0, l]],
            vec![beam(1, 1, 2, c), beam(2, 2, 3, c)],
        );
        m.fix(points(f, &[1]), FixtureKind::Fixed);
        if given {
            let kind = FixtureKind::Displacement {
                x: Some(2.5435),
                y: None,
                z: None,
                system: None,
            };
            m.fix(points(f, &[3]), kind);
            // A run needs a load.
            m.force(points(f, &[2]), [0.0, 0.0, -0.01]);
        } else {
            m.force(points(f, &[3]), [100.0, 0.0, 0.0]);
        }
        let r = m.run();
        let force = r.reactions.last().unwrap().force[0].abs();
        (thin(&r).soft_corners[0].text.clone(), force)
    };
    let tube = SectionShape::RoundTube {
        diameter: HIGH,
        wall: 1.0,
    };
    let (text, _) = run(tube, l, false);
    assert!(text.contains("The real movement can be about"));
    // The solid of `soft_corners` moves so far with 100 N.
    let (text, force) = run(tube, l, true);
    println!("{force:.1} N instead of 100; {text}");
    assert!(force > 105.0);
    assert!(
        text.contains("The real forces that a movement given by a fixture needs can be smaller")
    );
    assert!(!text.contains('%'));
    // Solid bars, whose corner is stiffer than calculated.
    let bar = SectionShape::RoundBar { diameter: 30.0 };
    let (text, _) = run(bar, 100.0, false);
    println!("{text}");
    assert!(text.contains("the calculated movement is probably about"));
    let (text, _) = run(bar, 100.0, true);
    println!("{text}");
    assert!(text.contains("The forces that the fixture needs are usually too small"));
    assert!(!text.contains('%'));
}

/// Corners at other angles, and joints that have no number. The movements of the solids are from
/// `limits_solids::table_angles` and `table_joints` with the finest mesh: 200 mm from the corner to the held
/// end and to the load, for a T 150 mm of the member that stands on the middle of another one, 100 N.
#[test]
fn soft_corners_at_other_angles_and_joints() {
    let round = |diameter, wall| SectionShape::RoundTube { diameter, wall };
    let square = |side, wall| SectionShape::RectangularTube {
        height: side,
        width: side,
        wall,
    };
    let bent = |shape, turn: f64, out: bool| {
        let m = Model::new();
        let c = m.section("Tube", shape);
        let (s, c_) = turn.to_radians().sin_cos();
        let at = [[-200.0, 0.0, 0.0], [0.0; 3], [200.0 * c_, 200.0 * s, 0.0]];
        let f = m.frame("Frame", &at, vec![beam(1, 1, 2, c), beam(2, 2, 3, c)]);
        m.fix(points(f, &[1]), FixtureKind::Fixed);
        let way = if out { [0.0, 0.0, 1.0] } else { [-s, c_, 0.0] };
        m.force(points(f, &[3]), way.map(|v| 100.0 * v));
        let r = m.run();
        let u = r.displacement[node_at(&r, 3)];
        let moved: f64 = u.iter().zip(way).map(|(a, b)| a * b).sum();
        (moved, thin(&r).soft_corners.first().cloned())
    };
    for (shape, turn, out, solid) in [
        (round(20.0, 1.0), 20.0, false, 3.73219),
        (round(20.0, 1.0), 45.0, false, 3.51425),
        (round(20.0, 1.0), 45.0, true, 3.93072),
        (round(20.0, 1.0), 110.0, false, 2.07484),
        (round(20.0, 1.0), 110.0, true, 2.68759),
        (round(20.0, 2.0), 20.0, false, 2.12875),
        (round(20.0, 2.0), 45.0, false, 1.88473),
        (round(20.0, 2.0), 45.0, true, 2.13435),
        (round(20.0, 2.0), 110.0, false, 0.96004),
        (square(20.0, 1.0), 45.0, false, 1.94041),
        (square(20.0, 1.0), 45.0, true, 2.64235),
        (square(20.0, 2.0), 45.0, false, 1.10297),
        (square(20.0, 2.0), 110.0, false, 0.53433),
    ] {
        let (moved, soft) = bent(shape, turn, out);
        let (told, real) = (soft.as_ref().map_or(0.0, |s| s.share), solid / moved - 1.0);
        println!(
            "{shape:?}, {turn}°: told {:.1} %, solid {:.1} %",
            100.0 * told,
            100.0 * real
        );
        // Below 5 % nothing is told.
        let real = if told == 0.0 { real - 0.05 } else { real };
        assert!(told > 0.0 && (told - real).abs() < 0.03 + 0.25 * real || real < 0.01);
        assert!(soft.is_none_or(|s| s.without_number.is_empty()));
    }
    // The way turns back: no number, and a word only where it matters. The solid moves 36 and 4.6 % more.
    let (_, soft) = bent(round(20.0, 1.0), 135.0, false);
    let soft = soft.unwrap();
    assert_eq!(
        (soft.share, &soft.without_number[..]),
        (0.0, &[BeamPointId(2)][..])
    );
    assert_eq!(bent(round(20.0, 4.0), 135.0, false).1, None);
    // T joints: how much more the solid moves (%), for a load along the member below and across both.
    let bar = SectionShape::RoundBar { diameter: 12.0 };
    for (below, on, along, across) in [
        (round(20.0, 2.0), round(20.0, 2.0), 24.5, 10.2),
        (round(20.0, 1.0), round(20.0, 1.0), 71.3, 33.5),
        (round(40.0, 2.0), round(20.0, 2.0), 48.8, 144.1),
        (round(40.0, 2.0), bar, 14.5, 65.1),
        (round(60.0, 2.0), round(20.0, 2.0), 57.6, 222.7),
        (square(40.0, 2.0), square(20.0, 2.0), 273.7, 189.1),
        (round(20.0, 4.0), round(20.0, 4.0), 0.5, 0.3),
        (round(40.0, 8.0), round(20.0, 2.0), -22.5, -18.0),
    ] {
        for (load, real) in [([100.0, 0.0, 0.0], along), ([0.0, 0.0, 100.0], across)] {
            let m = Model::new();
            let (a, b) = (m.section("Below", below), m.section("On", on));
            let at = [
                [-200.0, 0.0, 0.0],
                [0.0; 3],
                [200.0, 0.0, 0.0],
                [0.0, 150.0, 0.0],
            ];
            let beams = vec![beam(1, 1, 2, a), beam(2, 2, 3, a), beam(3, 2, 4, b)];
            let f = m.frame("Frame", &at, beams);
            m.fix(points(f, &[1, 3]), FixtureKind::Fixed);
            m.force(points(f, &[4]), load);
            let r = m.run();
            let soft = thin(&r).soft_corners.first();
            println!("{on:?} on {below:?}, {load:?}: solid {real} %, {soft:?}");
            assert_eq!(soft.is_some(), real > 5.0);
            assert!(soft.is_none_or(|s| s.share == 0.0 && s.text.contains("no number")));
        }
    }
}

/// A long thin tube with a fixed edge: the automatic mesh is fine enough at that edge only. What the user
/// typed wins, and then a note says that the elements are far larger than the length in which the edge
/// bends, with a size that is right.
#[test]
fn the_mesh_at_a_held_edge() {
    if !gmsh() {
        return;
    }
    type Change<'a> = &'a dyn Fn(PartId, &mut MeshSettings);
    let tube = |change: Change| {
        let m = Model::new();
        let p = m.surface(
            "Tube",
            "Circle(1) = {0,0,0, 50};\nExtrude {0,0,600} { Curve{1}; }",
            1.0,
        );
        m.fix(m.edges(p, |x| x[2] < 1e-6), FixtureKind::Fixed);
        // Only along itself: this end does not bend.
        m.hold(m.edges(p, |x| x[2] > 599.9), [false, false, true]);
        m.pressure(m.faces(p, |_| true), 0.1);
        m.mesh(|x| change(p, x));
        let mesh = m.run().mesh;
        // The mean side of the elements at an end.
        let side = |z: f64| {
            let there = |n: &usize| (mesh.nodes[*n][2] - z).abs() < 1e-6;
            let all = mesh
                .shells
                .tris
                .iter()
                .flat_map(|t| [[t[0], t[1]], [t[1], t[2]], [t[2], t[0]]]);
            let long: Vec<f64> = all
                .filter(|e| e.iter().all(there))
                .map(|[a, b]| norm(sub(mesh.nodes[a], mesh.nodes[b])))
                .collect();
            long.iter().sum::<f64>() / long.len() as f64
        };
        let sides = [side(0.0), side(600.0)];
        let find = |n: &&String| n.contains("a curved sheet is held");
        println!("{} nodes, {sides:?}", mesh.nodes.len());
        (mesh.notes.iter().find(find).cloned(), sides)
    };
    // √(50 × 1) = 7.07 mm, and 0.3 of it is 2.1.
    let (note, [held, free]) = tube(&|_, _| ());
    assert_eq!(note, None);
    assert!((1.7..2.3).contains(&held) && free > 10.0);
    let region = |region: MeshRegion, size: f64| {
        vec![MeshControl {
            region,
            size,
            growth: 1.3,
        }]
    };
    let around = MeshRegion::Box {
        min: Vec3::new(-60.0, -60.0, -1.0),
        max: Vec3::new(60.0, 60.0, 30.0),
    };
    let ball = MeshRegion::Sphere {
        centre: Vec3::new(0.0, 0.0, 0.0),
        radius: 60.0,
    };
    let typed: [Change; 5] = [
        &|_, m| m.controls = region(around.clone(), 12.0),
        &|_, m| m.controls = region(ball.clone(), 12.0),
        &|_, m| m.size = MeshSize::Value { size: 20.0 },
        &|_, m| m.min_size = Some(15.0),
        &|part, m| {
            m.controls = vec![MeshControl {
                region: MeshRegion::Target {
                    target: Target::Faces {
                        part,
                        faces: vec![FaceId(1)],
                    },
                },
                size: 12.0,
                growth: 1.3,
            }];
        },
    ];
    for change in typed {
        let (note, [held, _]) = tube(change);
        let note = note.unwrap();
        println!("{note}");
        assert!(held > 10.0);
        // Half of √(R t).
        assert!(note.contains("about 3.5"));
    }
    let (note, _) = tube(&|_, m| m.size = MeshSize::Value { size: 3.5 });
    assert_eq!(note, None);
    // A box somewhere else changes nothing at the edge, and one that is not finer than the overall size has
    // no effect, as its note says.
    let away = MeshRegion::Box {
        min: Vec3::new(-60.0, -60.0, 300.0),
        max: Vec3::new(60.0, 60.0, 400.0),
    };
    for (where_to, size) in [(&away, 12.0), (&around, 200.0)] {
        let (note, [now, _]) = tube(&|_, m| m.controls = region(where_to.clone(), size));
        assert_eq!(note, None);
        assert!((now - held).abs() < 0.05 * held, "{now} {held}");
    }
}

/// The moment at a fixed edge of tubes 1000 mm long with the automatic mesh, against the theory for thin sheets
/// (`sheets::a_tube_with_a_fixed_edge`); at the end of a tube that a joint holds on a thick plate; and
/// beside a ring that is joined to a tube, against a fine mesh there.
#[test]
fn the_automatic_mesh_at_held_edges() {
    if !gmsh() {
        return;
    }
    let (r, p) = (100.0, 0.5);
    let tube = |m: &Model, l: f64, t: f64| {
        let script =
            format!("Circle(1) = {{0,0,0, {r}, 0, 2*Pi}};\nExtrude {{0,0,{l}}} {{ Curve{{1}}; }}");
        let part = m.surface("Tube", &script, t);
        m.pressure(m.faces(part, |_| true), p);
        part
    };
    // The highest moment along the tube at the heights that `at` takes.
    let moment = |res: &RunResults, tube: PartId, at: &dyn Fn(f64) -> bool| {
        let sheet = thin(res).shells.iter().find(|s| s.part == tube).unwrap();
        (sheet.values.iter())
            .filter(|v| at(res.mesh.nodes[v.node][2]))
            .map(|v| v.moment[2].abs())
            .fold(0.0, f64::max)
    };
    for t in [0.5, 1.0, 2.0] {
        let m = Model::new();
        let part = tube(&m, 1000.0, t);
        m.fix(m.edges(part, |x| x[2] < 1e-6), FixtureKind::Fixed);
        let res = m.run();
        let b = (3.0 * (1.0 - NU * NU) / (r * t).powi(2)).powf(0.25);
        let what = format!("t = {t}, {} nodes", res.mesh.nodes.len());
        near(
            &what,
            moment(&res, part, &|z| z < 1e-6),
            p / (2.0 * b * b),
            2.5,
        );
        assert!(res.mesh.nodes.len() < 10_000);
    }
    // On a plate that is so thick that it holds the end.
    let m = Model::new();
    let part = tube(&m, 300.0, 1.0);
    let plate = m.solid("Plate", "Cylinder(1) = {0,0,-20, 0,0,20, 130};");
    m.fix(m.faces(plate, |f| f.centroid.z < -19.9), FixtureKind::Fixed);
    assert_eq!(m.joints().len(), 1);
    let res = m.run();
    let b = (3.0 * (1.0 - NU * NU) / (r * 1.0).powi(2)).powf(0.25);
    let what = format!("on a plate, {} nodes", res.mesh.nodes.len());
    near(
        &what,
        moment(&res, part, &|z| z < 1e-6),
        p / (2.0 * b * b),
        2.5,
    );

    // Beside a ring, which ends on the face of the tube.
    let m = Model::new();
    let part = tube(&m, 300.0, 1.0);
    let script = "Disk(1) = {0,0,150, 112,112}; Disk(2) = {0,0,150, 100.5,100.5};
BooleanDifference { Surface{1}; Delete; }{ Surface{2}; Delete; }";
    m.surface("Ring", script, 6.0);
    m.fix(m.edges(part, |x| x[2] < 1e-6), FixtureKind::Fixed);
    assert_eq!(m.joints().len(), 1);
    // From half the thickness of the ring on the tube bends freely.
    let beside = |z: f64| (3.0..6.0).contains(&(z - 150.0).abs());
    let auto = m.run();
    m.mesh(|x| {
        x.controls = vec![MeshControl {
            region: MeshRegion::Box {
                min: Vec3::new(-130.0, -130.0, 142.0),
                max: Vec3::new(130.0, 130.0, 158.0),
            },
            size: 1.5,
            growth: 1.3,
        }];
    });
    let fine = m.run();
    let counts = [&auto, &fine].map(|r| r.mesh.nodes.len());
    println!("a ring on a tube: {counts:?} nodes");
    let [is, wants] = [&auto, &fine].map(|r| moment(r, part, &beside));
    near("beside the ring", is, wants, 5.0);
}

/// A few of the cases of the tables, at the limit for a warning and at the one that stops.
#[test]
fn at_the_limits_against_solids() {
    if !gmsh() {
        return;
    }
    let up = [0.0, 0.0, 100.0];
    for (ratio, moves, stress) in [(3.0, 2.5, 5.0), (10.0, 1.0, 1.5)] {
        let l = ratio * T;
        let off = cantilever("Square plate as a cantilever, bent", ratio, l, l, up);
        assert!(off[0].abs() < moves && off[1].abs() < stress, "{off:?}");
    }
    let bar = &profiles()[1];
    for (ratio, moves, stress) in [(3.0, 3.0, 1.5), (10.0, 1.0, 1.5)] {
        let off = beam_against_solid(bar, ratio, up);
        assert!(off[0].abs() < moves && off[1].abs() < stress, "{off:?}");
    }
}

/// Which edges of a curved sheet get the note on the mesh: those that are round, held by a fixture on the face
/// beside them or by a joint too, but not the straight long sides of half a tube, where nothing bends
/// within a short distance.
#[test]
fn which_edges_of_curved_sheets_need_a_fine_mesh() {
    if !gmsh() {
        return;
    }
    let told = |m: &Model| {
        m.size(20.0);
        let notes = m.run().mesh.notes.clone();
        notes.iter().any(|n| n.contains("a curved sheet is held"))
    };
    let half = Model::new();
    let p = half.surface(
        "Half",
        "Circle(1) = {0,0,0, 50, 0, Pi};\nExtrude {0,0,200} { Curve{1}; }",
        1.0,
    );
    half.fix(half.edges(p, |x| x[1].abs() < 1e-6), FixtureKind::Fixed);
    half.pressure(half.faces(p, |_| true), 0.01);
    assert!(!told(&half));
    // Two faces above each other; the lower one is held.
    let tube = Model::new();
    let p = tube.surface(
        "Tube",
        "Circle(1) = {0,0,0, 50};\nExtrude {0,0,40} { Curve{1}; }\nCircle(20) = {0,0,40, 50};
Extrude {0,0,160} { Curve{20}; }\nBooleanFragments{ Surface{:}; Delete; }{}",
        1.0,
    );
    tube.fix(tube.faces(p, |f| f.centroid.z < 30.0), FixtureKind::Fixed);
    tube.pressure(tube.faces(p, |_| true), 0.1);
    assert!(told(&tube));
    // On a thick plate, by a joint.
    let foot = Model::new();
    let p = foot.surface(
        "Tube",
        "Circle(1) = {0,0,0, 50};\nExtrude {0,0,200} { Curve{1}; }",
        1.0,
    );
    let plate = foot.solid("Plate", "Cylinder(1) = {0,0,-20, 0,0,20, 70};");
    foot.fix(
        foot.faces(plate, |f| f.centroid.z < -19.9),
        FixtureKind::Fixed,
    );
    foot.pressure(foot.faces(p, |_| true), 0.1);
    assert_eq!(foot.joints().len(), 1);
    assert!(told(&foot));
}
