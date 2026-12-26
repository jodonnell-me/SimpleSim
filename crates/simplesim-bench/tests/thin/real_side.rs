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

fn unit3(a: Point) -> Point {
    a.map(|c| c / norm(a))
}

fn pressure(p: f64) -> LoadKind {
    LoadKind::Pressure {
        value: Magnitude::Value(p),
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

/// A force per area along the unit vector `d`.
fn along(p: f64, d: Point) -> LoadKind {
    LoadKind::ForcePerArea {
        value: Magnitude::Value(p),
        direction: AreaDirection::Vector {
            direction: vec3(d),
            system: None,
        },
    }
}

/// A force per area with a direction grows by f = 1 + (real area/drawn area − 1) |n·d| and keeps its
/// direction. On a quarter of a tube from 0 to 90° with d along X and |n·d| = cos φ, drawn at r and pushed at s,
///
/// ```text
///   F = p l (r π/2 + (s − r)) ,      M_y = F l/2 ,   M_z = −p l (r²/2 + s²/2)
/// ```
///
/// as the share cos φ acts at s and the rest at r. A force in N stays what was typed.
#[test]
fn forces_with_a_direction() {
    if !gmsh() {
        return;
    }
    let (r, l, t, p) = (60.0, 90.0, 8.0, 2.0);
    let pi = std::f64::consts::PI;
    for drawn in [-1.0, 0.0, 1.0] {
        let own = r + drawn * t / 2.0;
        let script = format!(
            "Circle(1) = {{0,0,0, {own}, 0, Pi/2}};\nExtrude {{0,0,{l}}} {{ Curve{{1}}; }}"
        );
        let s = skin(&script, t, drawn, 15.0, |x| [x[0], x[1], 0.0]);
        let all = s.m.faces(s.part, |_| true);
        for way in [-1.0, 1.0] {
            let load = s.m.load(all.clone(), along(p, [way, 0.0, 0.0]));
            let run = s.m.run();
            // Outwards it pushes on the inside.
            let side = r - way * t / 2.0;
            let f = way * p * l * (own * pi / 2.0 + side - own);
            let turn = -way * p * l * (own * own + side * side) / 2.0;
            let [fx, fy, fz] = run.applied_total;
            let m = moment(&run);
            println!("drawn {drawn}, way {way}: {fx} {fy:.1e} {fz:.1e}, not {f}; {m:?}");
            assert!((fx / f - 1.0).abs() < 1e-3 && fy.hypot(fz) < 1e-10 * f.abs());
            assert!(norm(sub(m, [0.0, f * l / 2.0, turn])) < 1e-3 * turn.abs());
            // The note has how much more the load is than on the drawn surface.
            let share = f / (way * p * l * own * pi / 2.0) - 1.0;
            let notes = &thin(&run).pushed_sides;
            if side == own {
                assert_eq!(*notes, []);
            } else {
                assert!(notes.len() == 1 && (notes[0].share - share).abs() < 1e-4);
                assert!(
                    notes[0]
                        .text
                        .contains("where a force per area pushes on the sheet")
                );
                println!("{}", notes[0].text);
            }
            s.m.ok(Command::Delete { id: load.0 });
        }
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

/// On a cone and a box, with their folds, any direction is kept. On the floor of the box a force per area square to
/// it is the same as a pressure. And nothing jumps when the direction turns through that along a wall.
#[test]
fn a_direction_is_kept() {
    if !gmsh() {
        return;
    }
    let cone = "Point(1) = {50,0,0};\nPoint(2) = {90,0,60};\nLine(1) = {1,2};
Extrude { {0,0,1}, {0,0,0}, 2*Pi } { Curve{1}; }";
    let block = "Box(1) = {0,0,0, 80,100,60};\nDelete { Volume{1}; }";
    let d = unit3([0.3, -0.5, 0.8]);
    for (what, script) in [("cone", cone), ("box", block)] {
        let s = skin(script, 6.0, 0.0, 15.0, |_| [0.0; 3]);
        s.m.load(s.m.faces(s.part, |_| true), along(2.0, d));
        let f = s.m.run().applied_total;
        let size = (0..3).map(|k| f[k] * d[k]).sum::<f64>();
        let off = norm(sub(f, d.map(|c| size * c))) / size;
        println!("{what}: {size}, across {off:.1e}");
        assert!(size > 1e4 && off < 1e-12);
    }
    let floor = |kind: LoadKind| {
        let s = skin(block, 6.0, 0.0, 15.0, |_| [0.0; 3]);
        s.m.load(s.m.faces(s.part, |f| f.centroid.z < 1e-6), kind);
        s.m.run()
    };
    // The outside is on top: a pressure above zero pushes on it, up here.
    for (value, up) in [(2.0, 1.0), (-2.0, -1.0)] {
        let (a, b) = (floor(pressure(value)), floor(along(2.0, [0.0, 0.0, up])));
        let size = a.displacement.iter().map(|u| norm(*u)).fold(0.0, f64::max);
        for (u, v) in a.displacement.iter().zip(&b.displacement) {
            assert!(norm(sub(*u, *v)) < 1e-8 * size);
        }
        let highest = a.von_mises.iter().copied().fold(0.0, f64::max);
        for (u, v) in a.von_mises.iter().zip(&b.von_mises) {
            assert!((u - v).abs() < 1e-6 * highest, "{u} {v}");
        }
    }
    // A wall across X; the direction turns from Y towards both sides.
    let wall = |turn: f64| {
        let s = skin(block, 6.0, 0.0, 15.0, |_| [0.0; 3]);
        let on = s.m.faces(s.part, |f| f.centroid.x < 1e-6);
        s.m.load(on, along(2.0, [turn.sin(), turn.cos(), 0.0]));
        let r = s.m.run();
        [r.applied_total, moment(&r)]
    };
    let [f, m] = wall(0.0);
    near("along the wall", f[1], 2.0 * 100.0 * 60.0, 1e-6);
    for turn in [-1e-5, 1e-5] {
        let [g, n] = wall(turn);
        assert!(norm(sub(f, g)) < 3e-5 * norm(f) && norm(sub(m, n)) < 3e-5 * norm(m));
    }
}

/// The same loads on elements with three nodes: a quarter of a tube has its ends at the right places, and the
/// sides of closed shapes are closed.
#[test]
fn draft_elements_on_the_real_side() {
    if !gmsh() {
        return;
    }
    let (r, l, t, p) = (60.0, 90.0, 8.0, 2.0);
    let quarter =
        format!("Circle(1) = {{0,0,0, {r}, 0, Pi/2}};\nExtrude {{0,0,{l}}} {{ Curve{{1}}; }}");
    let drum = "Cylinder(1) = {0,0,0, 0,0,120, 50};\nDelete { Volume{1}; }";
    let block = "Box(1) = {0,0,0, 80,100,60};\nDelete { Volume{1}; }";
    for pushed in [-1.0, 1.0] {
        let s = skin(&quarter, t, 0.0, 15.0, |x| [x[0], x[1], 0.0]);
        s.m.mesh(|m| m.draft_shells = true);
        s.push(p, pushed);
        let run = s.m.run();
        assert_eq!(run.mesh.element_name(), "Tri3");
        let f = -p * pushed * (r + pushed * t / 2.0) * l;
        let e = [0, 1].map(|k| run.applied_total[k] / f - 1.0);
        println!("draft, pushed {pushed}: {e:?}");
        assert!(e.iter().all(|e| e.abs() < 1e-3));
        for script in [drum, block] {
            let s = skin(script, t, 0.0, 20.0, |_| [0.0; 3]);
            s.m.mesh(|m| m.draft_shells = true);
            s.push(p, pushed);
            let run = s.m.run();
            let left = [norm(run.applied_total), norm(moment(&run)) / 100.0];
            println!("draft, closed, pushed {pushed}: {left:?}");
            assert!(left.iter().all(|f| *f < 1e-9 * p * 5e4));
        }
    }
}

/// A tube of two thicknesses in one smooth sheet, drawn at the middle. The step is a ring that the pressure pushes on
/// along the tube: π (r₁² − r₂²) for the radii of the pushed side. With lids the whole stays in balance.
#[test]
fn a_step_in_the_thickness() {
    if !gmsh() {
        return;
    }
    let pi = std::f64::consts::PI;
    let tube = "Circle(1) = {0,0,0, 50};\nExtrude {0,0,60} { Curve{1}; }
Circle(20) = {0,0,60, 50};\nExtrude {0,0,60} { Curve{20}; }\nBooleanFragments{ Surface{:}; Delete; }{}";
    let drum = "Cylinder(1) = {0,0,0, 0,0,60, 50};\nCylinder(2) = {0,0,60, 0,0,60, 50};
BooleanFragments{ Volume{1:2}; Delete; }{}\nDelete { Volume{:}; }
s() = Surface In BoundingBox {-60,-60,59, 60,60,61};\nDelete { Surface{s()}; }";
    for (what, script) in [("tube", tube), ("drum", drum)] {
        for pushed in [-1.0, 1.0] {
            let out = |x: Point| {
                if what == "tube" {
                    [x[0], x[1], 0.0]
                } else {
                    [0.0; 3]
                }
            };
            let s = skin(script, 6.0, 0.0, 12.0, out);
            let upper = s.m.face_ids(s.part, |f| f.centroid.z > 61.0);
            s.m.sheet(s.part, |f| {
                if upper.contains(&f.face) {
                    f.typed = Some(10.0);
                }
            });
            s.push(2.0, pushed);
            let r = s.m.run();
            let [lower, upper] = [3.0, 5.0].map(|d: f64| 50.0 + pushed * d);
            // Inside and outside the ring is the end of the thicker wall, which looks down: it is pushed up.
            let step = 2.0 * pi * (lower * lower - upper * upper).abs();
            let want = if what == "tube" { step } else { 0.0 };
            let off = norm(sub(r.applied_total, [0.0, 0.0, want])) / step.abs();
            println!(
                "{what}, pushed {pushed}: {:?}, step {step}",
                r.applied_total
            );
            assert!(off < 2e-3, "{off}");
        }
    }
}

/// A dome or a tube with a flat lid, as two parts with a joint, against both as one part: with pressure inside. Their
/// real sides end at each other, though the meshes do not match (the lid has smaller elements). The dome is in balance
/// without fixtures; the tube is held at its far end, and the wall carries p a² / (b² − a²) along it (statics), with a
/// and b its radii. A lid that is wider than the tube has pressure beside the wall too, but not below it: a note tells
/// how much that is.
#[test]
fn two_parts_with_a_joint() {
    if !gmsh() {
        return;
    }
    let (middle, l, p) = (100.0, 300.0, 1.0);
    let dome = "Sphere(1) = {0,0,0, 100, 0, Pi/2, 2*Pi};\nDelete { Volume{1}; }";
    let tube = "Cylinder(1) = {0,0,0, 0,0,300, 100};\nDelete { Volume{1}; }
s() = Surface In BoundingBox {-110,-110,299, 110,110,301};\nDelete { Surface{s()}; }";
    let no_lid =
        "\ns() = Surface In BoundingBox {-110,-110,-1, 110,110,1};\nDelete { Surface{s()}; }";
    let run = |script: &str, t: f64, lid: Option<f64>| {
        let m = Model::new();
        m.size(15.0);
        m.mesh(|s| s.curvature = Some(32));
        let mut parts = Vec::new();
        match lid {
            None => parts.push(m.surface("One", script, t)),
            Some(r) => {
                parts.push(m.surface("Wall", &format!("{script}{no_lid}"), t));
                let disc = m.surface("Lid", &format!("Disk(1) = {{0,0,0, {r}}};"), t);
                m.mesh(|s| {
                    s.controls = vec![MeshControl {
                        region: MeshRegion::Target {
                            target: m.faces(disc, |_| true),
                        },
                        size: 11.0,
                        growth: 1.3,
                    }];
                });
                parts.push(disc);
                assert_eq!(m.joints().len(), 1);
            }
        }
        if script == dome {
            m.ok(Command::SetSolverSettings {
                study: m.study,
                settings: SolverSettings {
                    free_parts: FreeParts::InertiaRelief,
                },
            });
        } else {
            m.fix(m.edges(parts[0], |x| x[2] > l - 1.0), FixtureKind::Fixed);
        }
        // Which way the normals point is found from a run.
        let trial = m.force(m.faces(parts[0], |_| true), [0.0, 0.0, 1.0]);
        let first = m.try_run().unwrap();
        m.ok(Command::Delete { id: trial.0 });
        for part in &parts {
            let sheet = thin(&first)
                .shells
                .iter()
                .find(|s| s.part == *part)
                .unwrap();
            for id in m.face_ids(*part, |_| true) {
                let of_face = |v: &&SheetValue| v.face == id;
                let v = sheet.values.iter().find(of_face).unwrap();
                let inwards = sub([0.0, 0.0, 20.0], first.mesh.nodes[v.node]);
                let way = (0..3).map(|k| inwards[k] * v.normal[k]).sum::<f64>();
                m.pressure(m.faces(*part, |f| f.id == id), p * way.signum());
            }
        }
        m.try_run().unwrap()
    };
    // Along the wall halfway up, and von Mises in the middle of the lid.
    let along = |r: &RunResults, t: f64| {
        let values = thin(r).shells.iter().flat_map(|s| &s.values);
        let on = values.filter(|v| (r.mesh.nodes[v.node][2] - l / 2.0).abs() < 15.0);
        let all: Vec<f64> = on.map(|v| v.membrane[2] / t).collect();
        all.iter().sum::<f64>() / all.len() as f64
    };
    let lid = |r: &RunResults| r.von_mises[nearest(r, [0.0; 3])];
    for t in [10.0, 5.0] {
        let (a, b) = (middle - t / 2.0, middle + t / 2.0);
        let inner = std::f64::consts::PI * a * a * p;
        let (one, two) = (run(dome, t, None), run(dome, t, Some(middle)));
        let left = [&one, &two].map(|r| norm(r.applied_total) / inner);
        println!(
            "dome, t = {t}: {left:?}, stress {} {}",
            lid(&two),
            lid(&one)
        );
        assert!(left[0] < 1e-6 && left[1] < 1e-3);
        near("dome: the lid", lid(&two), lid(&one), 1.0);
        let one = run(tube, t, None);
        let want = p * a * a / (b * b - a * a);
        for r in [middle, 1.05 * middle] {
            let two = run(tube, t, Some(r));
            let note =
                (two.mesh.notes.iter()).find(|n| n.contains("does not count below the edges"));
            println!(
                "tube, t = {t}, lid {r}: {}, {note:?}",
                two.applied_total[2] / inner
            );
            // At 5 mm the joint is on the face of the wide lid, not at its edge.
            if t < 6.0 && r > middle {
                assert!(note.unwrap().contains("Part 'Lid'"));
                // Without the 5 % below the wall, which counted before (issue #364, 0.9.6).
                let beside = std::f64::consts::PI * (r * r - b * b) * p;
                near("tube: the load", two.applied_total[2], -inner - beside, 0.1);
                continue;
            }
            assert_eq!(note, None);
            near("tube: the load", two.applied_total[2], -inner, 0.1);
            near("tube: along the wall", along(&two, t), want, 0.5);
            // The wide lid is held at its edge, 5 mm outside the wall, so it is another plate: 6 % more stress.
            if r == middle {
                near("tube: the lid", lid(&two), lid(&one), 1.0);
            }
        }
    }
}

/// A web on a plate of 100 mm with a pressure on that side: the strip below the web is its thickness over 100 mm of
/// the load. Above 10 % Simple mode tells it too, below only the details.
#[test]
fn a_pressure_below_a_web() {
    if !gmsh() {
        return;
    }
    for (web, simple) in [(8.0, false), (12.0, true)] {
        let mut told = 0;
        for sign in [1.0, -1.0] {
            let m = Model::new();
            let plate = m.surface("Plate", "Rectangle(1) = {0,0,0, 100,60, 0};", 4.0);
            let script = "Point(1) = {50,0,2}; Point(2) = {50,0,62}; Line(1) = {1,2};
Extrude {0,60,0} { Curve{1}; }";
            m.surface("Web", script, web);
            assert_eq!(m.joints().len(), 1);
            m.fix(m.edges(plate, |x| x[0] < 1e-6), FixtureKind::Fixed);
            m.pressure(m.faces(plate, |_| true), sign * 0.01);
            m.size(5.0);
            let r = m.run();
            let Some(c) = thin(&r).covered.first() else {
                continue;
            };
            told += 1;
            println!("{}", c.text);
            within("share", c.share, web / 100.0, 1.0, 1.0);
            assert_eq!(c.part, plate);
            assert!(r.mesh.notes.contains(&c.text));
            let shown = thin(&r).simple_mode_warnings().contains(&c.text.as_str());
            assert_eq!((shown, c.in_simple_mode()), (simple, simple));
        }
        assert_eq!(told, 1, "only on the side of the web");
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
