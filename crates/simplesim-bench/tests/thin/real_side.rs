//! The force of a pressure on a sheet is the pressure times the area of the side that it pushes on, with the
//! thickness (owner decision 2026-12-24; `simplesim_solver`, `thin/sides.rs`; docs/BENCHMARKS.md,
//! section 19). `drawn` and `pushed`: -1 the inside, 0 the middle, 1 the outside.

use super::*;

/// A surface as a sheet with the thickness `t`, whose drawn surface is the inside, the middle or the
/// outside. `out`: a direction that points outwards at a point of it. The second value is 1 where the
/// normal points outwards, else -1.
fn skin(script: &str, t: f64, drawn: f64, size: f64, out: impl Fn(Point) -> Point) -> Skin {
    let m = Model::new();
    let part = m.surface("Skin", script, t);
    m.size(size);
    m.mesh(|s| s.curvature = Some(32));
    m.ok(Command::SetSolverSettings {
        study: m.study,
        settings: SolverSettings {
            free_parts: FreeParts::InertiaRelief,
        },
    });
    // Which way the normal points is found from a run.
    let trial = m.force(m.faces(part, |_| true), [0.0, 0.0, 1.0]);
    let r = m.try_run().unwrap();
    m.ok(Command::Delete { id: trial.0 });
    let v = &shell_of(&r).values[0];
    let o = out(r.mesh.nodes[v.node]);
    let outwards = (0..3).map(|k| o[k] * v.normal[k]).sum::<f64>().signum();
    m.position(
        part,
        match drawn * outwards {
            0.0 => SurfacePosition::Middle,
            s if s > 0.0 => SurfacePosition::Top,
            _ => SurfacePosition::Bottom,
        },
    );
    Skin { m, part, outwards }
}

struct Skin {
    m: Model,
    part: PartId,
    outwards: f64,
}

impl Skin {
    /// Holds it at some edges.
    fn fix(&self, at: impl Fn(Point) -> bool) {
        self.m.ok(Command::SetSolverSettings {
            study: self.m.study,
            settings: SolverSettings::default(),
        });
        self.m.fix(self.m.edges(self.part, at), FixtureKind::Fixed);
    }

    /// A pressure on all faces from the inside (-1) or the outside (1).
    fn push(&self, p: f64, pushed: f64) {
        let all = self.m.faces(self.part, |_| true);
        self.m.pressure(all, p * pushed * self.outwards);
    }
}

/// The moment of the loads about the origin.
fn moment(r: &RunResults) -> Point {
    let m = r.checks.moment_balance.unwrap();
    let ([x, y, z], [a, b, c]) = (m.reference, r.applied_total);
    let arm = [y * c - z * b, z * a - x * c, x * b - y * a];
    std::array::from_fn(|k| m.applied[k] + arm[k])
}

const EACH: [(f64, f64); 6] = [
    (-1.0, -1.0),
    (0.0, -1.0),
    (1.0, -1.0),
    (-1.0, 1.0),
    (0.0, 1.0),
    (1.0, 1.0),
];

/// A tube or ball with the middle radius `ratio` times its wall of 10 mm: how much more it moves and how
/// much higher its highest stress is than by Lamé's formulas (%). Tube: see `limits::pressed_tube`. Ball with
/// the inner and outer radius a and b (S. P. Timoshenko, J. N. Goodier, *Theory of Elasticity*, 3rd ed.,
/// §136, section to be checked; at the pressed side σr = −p, at the other 0):
///
/// ```text
///   inside:   c = p a³/(b³ − a³),   σθ = c (1 + b³/2r³),   σr = c (1 − b³/r³)
///   outside:  c = −p b³/(b³ − a³),  σθ = c (1 + a³/2r³),   σr = c (1 − a³/r³)
///   u = r ((1 − ν) σθ − ν σr)/E
/// ```
fn lame(ball: bool, ratio: f64, drawn: f64, pushed: f64) -> [f64; 2] {
    let (t, p) = (10.0, 10.0);
    let middle = ratio * t;
    let (a, b) = (middle - t / 2.0, middle + t / 2.0);
    let k = if ball { 3 } else { 2 };
    let whole = b.powi(k) - a.powi(k);
    let (c, other) = if pushed < 0.0 {
        (p * a.powi(k) / whole, b)
    } else {
        (-p * b.powi(k) / whole, a)
    };
    let stress = |r: f64| {
        let q = (other / r).powi(k);
        let half = if ball { q / 2.0 } else { q };
        (c * (1.0 + half), c * (1.0 - q))
    };
    let (hoop, radial) = stress(a);
    let highest = if ball {
        (hoop - radial).abs()
    } else {
        (hoop * hoop + radial * radial - hoop * radial).sqrt()
    };
    let (h, s) = stress(middle);
    let hoops = if ball { (1.0 - NU) * h } else { h };
    let moved = middle * (hoops - NU * s) / E;
    let r = middle + drawn * t / 2.0;
    let l = 8.0 * middle;
    let script = if ball {
        format!("Sphere(1) = {{0,0,0, {r}}};\nDelete {{ Volume{{1}}; }}")
    } else {
        format!("Circle(1) = {{0,0,0, {r}}};\nExtrude {{0,0,{l}}} {{ Curve{{1}}; }}")
    };
    let flat = if ball { 1.0 } else { 0.0 };
    let radius = move |x: Point| [x[0], x[1], flat * x[2]];
    let skin = skin(&script, t, drawn, middle / 2.0, radius);
    if !ball {
        skin.fix(|x| x[2] < 1e-6);
    }
    skin.push(p, pushed);
    let run = skin.m.run();
    // Away from the ends of the tube.
    let on: Vec<usize> = (0..run.mesh.nodes.len())
        .filter(|n| ball || (run.mesh.nodes[*n][2] - l / 2.0).abs() < 0.1 * l)
        .collect();
    let mean = |f: &dyn Fn(usize) -> f64| on.iter().map(|n| f(*n)).sum::<f64>() / on.len() as f64;
    // The movement w outwards, without how far the whole ball moves (nothing holds it, and its nodes are not
    // spread evenly): the best fit of u = w x/|x| + c.
    let way = |n: usize| {
        let x = radius(run.mesh.nodes[n]);
        x.map(|v| v / norm(x))
    };
    let middle =
        |of: &dyn Fn(usize) -> Point| -> Point { std::array::from_fn(|k| mean(&|n| of(n)[k])) };
    let (way0, u0) = (middle(&way), middle(&|n| run.displacement[n]));
    let dot = |a: Point, b: Point| (0..3).map(|k| a[k] * b[k]).sum::<f64>();
    let u = mean(&|n| dot(sub(way(n), way0), sub(run.displacement[n], u0)))
        / mean(&|n| dot(sub(way(n), way0), sub(way(n), way0)));
    let s = mean(&|n| run.von_mises[n]);
    [u / moved, s / highest].map(|x| 100.0 * (x - 1.0))
}

/// Tubes and balls against Lamé, whichever surface is drawn. The limits are about 1.3 times what the
/// sheets showed before when the pushed side was the drawn one, and all three must agree.
#[test]
fn tubes_and_balls_against_lame_wherever_they_are_drawn() {
    if !gmsh() {
        return;
    }
    let mut off = Vec::new();
    for (ball, ratio, [movement, stress]) in [
        (false, 10.0, [2.0, 1.0]),
        (false, 20.0, [1.0, 0.5]),
        (true, 10.0, [5.5, 1.0]),
        (true, 20.0, [2.8, 0.5]),
    ] {
        for pushed in [-1.0, 1.0] {
            let own = lame(ball, ratio, pushed, pushed);
            for drawn in [-1.0, 0.0, 1.0] {
                let [u, s] = lame(ball, ratio, drawn, pushed);
                println!(
                    "ball {ball}, R/t {ratio}, drawn {drawn}, pushed {pushed}: {u:+.2}; {s:+.2}"
                );
                let same = (u - own[0]).abs() < 0.2 && (s - own[1]).abs() < 0.2;
                if u.abs() > movement || s.abs() > stress || !same {
                    off.push((ball, ratio, drawn, pushed, u, s));
                }
            }
        }
    }
    assert!(off.is_empty(), "{off:?}");
}

/// The table of docs/BENCHMARKS.md, by diameter over thickness.
#[test]
#[ignore = "the table of docs/BENCHMARKS.md, minutes"]
fn table_of_the_pushed_side() {
    for ball in [false, true] {
        for (drawn, pushed) in EACH {
            let row = [5.0, 10.0, 20.0, 40.0].map(|d| lame(ball, d / 2.0, drawn, pushed));
            println!("| ball {ball}, drawn {drawn}, pushed {pushed} | {row:+.1?}");
        }
    }
}

/// Runs open pieces of a round shape under pressure for every drawn and pushed side, and checks the whole force
/// and its moment about the origin. `script` gets the offset of the drawn surface, `want` that of the pushed side.
fn piece(
    what: &str,
    script: impl Fn(f64) -> String,
    out: impl Fn(Point) -> Point + Copy,
    want: impl Fn(f64) -> (Point, Point),
) {
    let (t, p) = (8.0, 2.0);
    let mut off = Vec::new();
    for (drawn, pushed) in EACH {
        let skin = skin(&script(drawn * t / 2.0), t, drawn, 15.0, out);
        skin.push(p, pushed);
        let r = skin.m.run();
        let (pull, turn) = want(pushed * t / 2.0);
        // From the outside it pushes inwards.
        let [f, m] = [pull, turn].map(|v| v.map(|c| -p * pushed * c));
        let far = |got: Point, want: Point, size: f64| 100.0 * norm(sub(got, want)) / size;
        let e = [
            far(r.applied_total, f, norm(f)),
            far(moment(&r), m, 100.0 * norm(f)),
        ];
        println!(
            "{what}, drawn {drawn}, pushed {pushed}: force {:.3} %, moment {:.3} %",
            e[0], e[1]
        );
        if e.iter().any(|e| *e > 0.1) {
            off.push((drawn, pushed, e));
        }
    }
    assert!(off.is_empty(), "{what}: {off:?}");
}

/// ∫ n dA of a surface with an edge, and ∫ x × n dA, depend only on that edge (theorem of Stokes). So
/// they follow from the ends of each piece:
/// * a quarter of a tube of radius r and length l: (r l, r l, 0); the normals meet the axis;
/// * a cone: the discs at its ends, π (r₂² − r₁²) along the axis;
/// * a quarter of a bent pipe: π r² across each end.
#[test]
fn pieces_of_tubes_cones_and_bends() {
    if !gmsh() {
        return;
    }
    let l = 90.0;
    let quarter = |d: f64| {
        let r = 60.0 + d;
        format!("Circle(1) = {{0,0,0, {r}, 0, Pi/2}};\nExtrude {{0,0,{l}}} {{ Curve{{1}}; }}")
    };
    piece(
        "quarter of a tube",
        quarter,
        |x| [x[0], x[1], 0.0],
        |d| {
            let f = (60.0 + d) * l;
            // Halfway up: (0, 0, l/2) × (f, f, 0).
            ([f, f, 0.0], [-f * l / 2.0, f * l / 2.0, 0.0])
        },
    );
    // From radius 50 at the bottom to 90 at the top, 60 high, moved by d along its normal.
    let long = 40.0_f64.hypot(60.0);
    let (nr, nz) = (60.0 / long, -40.0 / long);
    let cone = |d: f64| {
        format!(
            "Point(1) = {{{},0,{}}};\nPoint(2) = {{{},0,{}}};\nLine(1) = {{1,2}};
Extrude {{ {{0,0,1}}, {{0,0,0}}, 2*Pi }} {{ Curve{{1}}; }}",
            50.0 + d * nr,
            d * nz,
            90.0 + d * nr,
            60.0 + d * nz
        )
    };
    piece(
        "cone",
        cone,
        |x| [x[0], x[1], 0.0],
        |d| {
            let area = |r: f64| std::f64::consts::PI * (r + d * nr).powi(2);
            ([0.0, 0.0, area(50.0) - area(90.0)], [0.0; 3])
        },
    );
    let bend = |d: f64| {
        format!(
            "Circle(1) = {{100,0,0, {}}};\nExtrude {{ {{0,1,0}}, {{0,0,0}}, -Pi/2 }} {{ Curve{{1}}; }}",
            40.0 + d
        )
    };
    piece(
        "bent pipe",
        bend,
        |x| {
            let far = x[0].hypot(x[2]);
            [x[0] * (1.0 - 100.0 / far), x[1], x[2] * (1.0 - 100.0 / far)]
        },
        |d| {
            // The ends look to -Z at (100, 0, 0) and to -X at (0, 0, 100); their moments cancel out.
            let area = std::f64::consts::PI * (40.0 + d).powi(2);
            ([area, 0.0, area], [0.0; 3])
        },
    );
}

/// Half a tube, held at both edges: the reaction is p times the width and length of the real side.
#[test]
fn the_reaction_of_half_a_tube() {
    if !gmsh() {
        return;
    }
    let (r, l, t, p) = (50.0, 60.0, 5.0, 2.0);
    for (drawn, pushed) in EACH {
        let script = format!(
            "Circle(1) = {{0,0,0, {}, 0, Pi}};\nExtrude {{0,0,{l}}} {{ Curve{{1}}; }}",
            r + drawn * t / 2.0
        );
        let skin = skin(&script, t, drawn, 12.0, |x| [x[0], x[1], 0.0]);
        skin.fix(|x| x[1].abs() < 1e-6);
        skin.push(p, pushed);
        let run = skin.m.run();
        let want = pushed * p * 2.0 * (r + pushed * t / 2.0) * l;
        near("reaction", run.reaction_total[1], want, 0.05);
    }
}

/// A bracket with a rounding of 6 mm at the outside, drawn there, and 5 mm thick, so 1 mm at the inside. (The program
/// refuses a sheet that is thicker than the radius of its bend.) The force of a pressure inside follows from
/// the ends of the legs.
#[test]
fn a_tight_rounding() {
    if !gmsh() {
        return;
    }
    let (r, t, w, p) = (6.0, 5.0, 40.0, 2.0);
    let script = format!(
        "Point(1) = {{60,0,0}};\nPoint(2) = {{{r},0,0}};\nPoint(3) = {{{r},0,{r}}};
Point(4) = {{0,0,{r}}};\nPoint(5) = {{0,0,50}};
Line(1) = {{1,2}};\nCircle(2) = {{2,3,4}};\nLine(3) = {{4,5}};
Extrude {{0,{w},0}} {{ Curve{{1:3}}; }}"
    );
    // From (20, y, 20) on the inside to the sheet.
    let skin = skin(&script, t, 1.0, 6.0, |x| [x[0] - 20.0, 0.0, x[2] - 20.0]);
    skin.push(p, -1.0);
    let f = skin.m.run().applied_total;
    let want = [-p * (50.0 - t) * w, 0.0, -p * (60.0 - t) * w];
    assert!(
        norm(sub(f, want)) < 1e-3 * norm(want),
        "{f:?}, not {want:?}"
    );
}

/// Closed shapes: an even pressure is in balance, and one that falls with the height lifts the shape by the
/// weight of what its outside displaces (Archimedes). The folds between tube and lid count.
#[test]
fn closed_shapes_stay_in_balance() {
    if !gmsh() {
        return;
    }
    let (l, t) = (120.0, 8.0);
    let drum = |d: f64| {
        format!(
            "Cylinder(1) = {{0,0,{}, 0,0,{}, {}}};\nDelete {{ Volume{{1}}; }}",
            -d,
            l + 2.0 * d,
            50.0 + d
        )
    };
    // One flat end and one round.
    let tank = |d: f64| {
        format!(
            "Cylinder(1) = {{0,0,{}, 0,0,{}, {r}}};\nSphere(2) = {{0,0,{l}, {r}}};
BooleanUnion{{ Volume{{1}}; Delete; }}{{ Volume{{2}}; Delete; }}\nDelete {{ Volume{{:}}; }}",
            -d,
            l + d,
            r = 50.0 + d
        )
    };
    let block = |d: f64| {
        format!(
            "Box(1) = {{{0},{0},{0}, {1},{2},{3}}};\nDelete {{ Volume{{1}}; }}",
            -d,
            80.0 + 2.0 * d,
            100.0 + 2.0 * d,
            l + 2.0 * d
        )
    };
    let pi = std::f64::consts::PI;
    type Script<'a> = &'a dyn Fn(f64) -> String;
    let volumes: [(&str, Script, f64); 3] = [
        ("drum", &drum, pi * 54.0_f64.powi(2) * (l + 8.0)),
        (
            "tank",
            &tank,
            pi * 54.0_f64.powi(2) * (l + 4.0) + 2.0 / 3.0 * pi * 54.0_f64.powi(3),
        ),
        ("box", &block, 88.0 * 108.0 * (l + 8.0)),
    ];
    let mut off = Vec::new();
    for (what, script, volume) in volumes {
        for (drawn, pushed) in EACH {
            // A closed skin has the outside on top.
            let skin = skin(&script(drawn * t / 2.0), t, drawn, 20.0, |_| [0.0; 3]);
            skin.push(2.0, pushed);
            let r = skin.m.run();
            // About ∫ p dA, as the program's own check has it.
            let size = 2.0 * 5e4;
            let (f, m) = (
                norm(r.applied_total) / size,
                norm(moment(&r)) / size / 100.0,
            );
            println!("{what}, drawn {drawn}, pushed {pushed}: {f:.1e}, moment {m:.1e}");
            // The edge of a round end and that of a flat one differ by next to nothing between the
            // nodes, also without a thickness: then 5e-7.
            let limit = if what == "tank" { 1e-6 } else { 1e-9 };
            if f > limit || m > limit {
                off.push(format!(
                    "{what}, drawn {drawn}, pushed {pushed}: {f:.1e} {m:.1e}"
                ));
            }
            if pushed > 0.0 {
                let id = skin.m.project().load_cells[0].loads[0].id;
                skin.m.ok(Command::Delete { id: id.0 });
                let value = Magnitude::Equation {
                    text: "0.001*(500 - z)".into(),
                    system: None,
                };
                let all = skin.m.faces(skin.part, |_| true);
                skin.m.load(all, LoadKind::Pressure { value });
                let r = skin.m.run();
                let e = 100.0 * (r.applied_total[2] / (0.001 * volume) - 1.0);
                println!("{what}, drawn {drawn}: lift {e:+.3} %");
                if e.abs() > 0.1 {
                    off.push(format!("{what}, drawn {drawn}: lift {e:+.3} %"));
                }
            }
        }
    }
    assert!(off.is_empty(), "{off:#?}");
}

/// Only the floor of a box is pushed: its real side ends at the real walls. And beside a wall that stands on a
/// plate the pushed area ends at that wall.
#[test]
fn the_real_side_ends_at_the_next_wall() {
    if !gmsh() {
        return;
    }
    let t = 6.0;
    for (pushed, d) in [(-1.0, -3.0), (1.0, 3.0)] {
        let m = Model::new();
        let part = m.surface(
            "Box",
            "Box(1) = {0,0,0, 80,100,60};\nDelete { Volume{1}; }",
            t,
        );
        m.position(part, SurfacePosition::Middle);
        m.size(15.0);
        m.fix(m.edges(part, |x| x[2] > 59.0), FixtureKind::Fixed);
        m.pressure(m.faces(part, |f| f.centroid.z < 1e-6), 2.0 * pushed);
        let r = m.run();
        // From inside down, from outside up.
        let want = 2.0 * pushed * (80.0 + 2.0 * d) * (100.0 + 2.0 * d);
        near("floor", r.applied_total[2], want, 1e-6);
        let arm = moment(&r)[0] / r.applied_total[2];
        near("in its middle", arm, 50.0, 1e-6);
    }
    let m = Model::new();
    let script = "Rectangle(1) = {0,0,0, 40,50, 0};\nRectangle(2) = {40,0,0, 60,50, 0};
Rectangle(3) = {0,0,0, 30,50, 0};
Rotate { {0,1,0}, {0,0,0}, -Pi/2 } { Surface{3}; }\nTranslate {40,0,0} { Surface{3}; }
BooleanFragments{ Surface{1:3}; Delete; }{}";
    let part = m.surface("Plate", script, t);
    m.position(part, SurfacePosition::Middle);
    m.size(10.0);
    m.fix(m.edges(part, |x| x[0].abs() < 1e-6), FixtureKind::Fixed);
    let load = m.pressure(m.faces(part, |f| f.centroid.z.abs() < 1e-6), 2.0);
    let r = m.run();
    // On the side of the wall, or on the other.
    let up = shell_of(&r)
        .values
        .iter()
        .find(|v| r.mesh.nodes[v.node][2] < 1e-9)
        .unwrap()
        .normal[2];
    for from_above in [1.0, -1.0] {
        m.set_pressure(load, 2.0 * from_above * up);
        let r = m.run();
        let long = if from_above > 0.0 { 100.0 - t } else { 100.0 };
        near(
            "plate",
            r.applied_total[2],
            -2.0 * from_above * long * 50.0,
            1e-6,
        );
    }
}

/// A force per area with a direction: the part along the normal acts on the pushed side, the part along the
/// sheet on the drawn one. On a quarter of a tube from 0 to 90° with p along X, ∫ cos² = π/4 and
/// ∫ cos sin = 1/2. A force in N stays what was typed.
#[test]
fn forces_with_a_direction() {
    if !gmsh() {
        return;
    }
    let (r, l, t, p) = (60.0, 90.0, 8.0, 2.0);
    let pi = std::f64::consts::PI;
    for drawn in [-1.0, 0.0, 1.0] {
        for way in [-1.0, 1.0] {
            let own = r + drawn * t / 2.0;
            let script = format!(
                "Circle(1) = {{0,0,0, {own}, 0, Pi/2}};\nExtrude {{0,0,{l}}} {{ Curve{{1}}; }}"
            );
            let s = skin(&script, t, drawn, 15.0, |x| [x[0], x[1], 0.0]);
            let all = s.m.faces(s.part, |_| true);
            let kind = LoadKind::ForcePerArea {
                value: Magnitude::Value(p),
                direction: AreaDirection::Vector {
                    direction: Vec3::new(way, 0.0, 0.0),
                    system: None,
                },
            };
            let load = s.m.load(all.clone(), kind);
            let run = s.m.run();
            // Outwards it pushes on the inside.
            let more = r - way * t / 2.0 - own;
            let want = [own * pi / 2.0 + more * pi / 4.0, more / 2.0, 0.0].map(|v| way * p * l * v);
            let e = 100.0 * norm(sub(run.applied_total, want)) / norm(want);
            println!(
                "drawn {drawn}, way {way}: {e:.3} %, across {:.2} %",
                100.0 * want[1] / want[0]
            );
            assert!(e < 0.1);
            s.m.ok(Command::Delete { id: load.0 });
            let direction = ForceDirection::Normal { magnitude: 500.0 };
            let distribution = ForceDistribution::Total;
            s.m.load(
                all.clone(),
                LoadKind::Force {
                    direction,
                    distribution,
                },
            );
            s.m.force(all, [3.0, 4.0, 5.0]);
            let f = s.m.run().applied_total;
            // The normal part: 500 N over the drawn area, whose ∫ n dA is (r l, r l, 0).
            let n = -s.outwards * 500.0 / (pi / 2.0);
            assert!(norm(sub(f, [n + 3.0, n + 4.0, 5.0])) < 0.5, "{f:?}");
        }
    }
}

/// Half a ring with pressure inside, held at one end, against the solid: how far the free end moves, and the
/// highest stress halfway round, at the inside.
#[test]
fn an_open_ring_against_the_solid() {
    if !gmsh() {
        return;
    }
    let (r, l, t, p) = (100.0, 30.0, 10.0, 1.0);
    let a = r - t / 2.0;
    let m = Model::new();
    let script = format!(
        "Rectangle(1) = {{{a},0,0, {t},{l}, 0}};
Extrude {{ {{0,1,0}}, {{0,0,0}}, Pi }} {{ Surface{{1}}; }}\nRecursive Delete {{ Surface{{1}}; }}"
    );
    let part = m.solid("Ring", &script);
    let end = |f: &Face, side: f64| f.kind == FaceKind::Plane && f.centroid.x * side > 0.9 * r;
    m.fix(m.faces(part, |f| end(f, 1.0)), FixtureKind::Fixed);
    let inner =
        |f: &Face| f.kind == FaceKind::Cylinder && f.centroid.x.hypot(f.centroid.z) < 0.62 * r;
    m.pressure(m.faces(part, inner), p);
    m.mesh(|s| {
        s.size = MeshSize::Value { size: 3.4 };
        s.element = ElementOrder::Quadratic;
    });
    let solid = m.try_run().unwrap();
    let below = if solid.mesh.nodes.iter().any(|x| x[2] < -1.0) {
        -1.0
    } else {
        1.0
    };
    let value = |run: &RunResults, middle: f64, inside: f64| {
        let tip = run.displacement[nearest(run, [-middle, l / 2.0, 0.0])];
        [
            norm(tip),
            run.von_mises[nearest(run, [0.0, l / 2.0, below * inside])],
        ]
    };
    let want = value(&solid, r, a);
    // The solid itself: p times the width of the inside, along Z.
    near("solid", solid.applied_total[2].abs(), p * 2.0 * a * l, 0.1);
    let mut off = Vec::new();
    for drawn in [-1.0, 0.0, 1.0] {
        let own = r + drawn * t / 2.0;
        let script = format!(
            "Point(1) = {{{own},0,0}};\nPoint(2) = {{{own},{l},0}};\nLine(1) = {{1,2}};
Extrude {{ {{0,1,0}}, {{0,0,0}}, Pi }} {{ Curve{{1}}; }}"
        );
        let s = skin(&script, t, drawn, 8.0, |x| [x[0], 0.0, x[2]]);
        s.fix(|x| x[2].abs() < 1e-6 && x[0] > 0.0);
        s.push(p, -1.0);
        let run = s.m.run();
        let got = value(&run, own, own);
        let e = [0, 1].map(|k| 100.0 * (got[k] / want[k] - 1.0));
        println!(
            "drawn {drawn}: movement {:+.2} %, stress {:+.2} %",
            e[0], e[1]
        );
        if e.iter().any(|e| e.abs() > 2.0) {
            off.push((drawn, e));
        }
    }
    assert!(off.is_empty(), "{off:?}");
}
