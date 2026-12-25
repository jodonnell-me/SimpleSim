//! The stress of a pressure through the thickness of a sheet: which side it is on, for which loads, and
//! against solids and Lamé's tubes (`simplesim_solver`, `thin/push.rs`; docs/BENCHMARKS.md, section 19).

use super::limits::{Pressed, pressed_tube};
use super::*;

/// The stress along the normal at the top, in the middle and at the bottom (MPa).
fn across(v: &SheetValue) -> Point {
    let n = v.normal;
    [SheetSide::Top, SheetSide::Middle, SheetSide::Bottom].map(|side| {
        let s = v.stress(side);
        s[0] * n[0] * n[0]
            + s[1] * n[1] * n[1]
            + s[2] * n[2] * n[2]
            + 2.0 * (s[3] * n[0] * n[1] + s[4] * n[1] * n[2] + s[5] * n[2] * n[0])
    })
}

/// A sheet 100 × 100 × 4 of two faces side by side, held at x = 0.
fn halves() -> (Model, PartId, [Target; 2]) {
    let m = Model::new();
    let script = "Rectangle(1) = {0,0,0, 50,100, 0};
Rectangle(2) = {50,0,0, 50,100, 0};
BooleanFragments{ Surface{1:2}; Delete; }{}";
    let p = m.surface("Sheet", script, 4.0);
    m.fix(m.edges(p, |x| x[0].abs() < 1e-6), FixtureKind::Fixed);
    m.size(12.0);
    let on = [
        m.faces(p, |f| f.centroid.x < 50.0),
        m.faces(p, |f| f.centroid.x > 50.0),
    ];
    (m, p, on)
}

fn pressure(p: f64) -> LoadKind {
    LoadKind::Pressure {
        value: Magnitude::Value(p),
    }
}

fn equation(text: &str) -> Magnitude {
    Magnitude::Equation {
        text: text.into(),
        system: None,
    }
}

/// Runs the two halves with loads on them and checks the stress across the sheet at every node:
/// `want` for a node of a half, at the edge between them the mean over the elements there.
fn check(what: &str, loads: &[(usize, LoadKind)], want: impl Fn(usize, Point) -> Point) {
    let (m, _, on) = halves();
    for (half, kind) in loads {
        m.load(on[*half].clone(), kind.clone());
    }
    let r = m.run();
    for v in &shell_of(&r).values {
        let x = r.mesh.nodes[v.node];
        let got = across(v);
        // The normal of the drawing is z.
        assert!(v.normal[2] > 0.999);
        let [a, b] = [0, 1].map(|half| want(half, x));
        for k in 0..3 {
            let (lo, hi) = if (x[0] - 50.0).abs() < 1e-6 {
                (a[k].min(b[k]), a[k].max(b[k]))
            } else if x[0] < 50.0 {
                (a[k], a[k])
            } else {
                (b[k], b[k])
            };
            assert!(
                got[k] > lo - 1e-9 && got[k] < hi + 1e-9,
                "{what}: {got:?}, not {a:?} or {b:?} at {x:?}"
            );
        }
        // What the pictures and the highest stress are made of is the same.
        let (side, value) = v.highest();
        assert!((r.von_mises[v.node] - value).abs() <= 2e-6 * value);
        assert_eq!(&r.stress[v.node], v.stress(side));
    }
}

#[test]
fn which_side_and_which_loads() {
    if !gmsh() {
        return;
    }
    let none = [0.0; 3];
    check("on one half", &[(1, pressure(3.0))], |half, _| {
        [none, [-3.0, -1.5, 0.0]][half]
    });
    check("from below", &[(0, pressure(-3.0))], |half, _| {
        [[0.0, -1.5, -3.0], none][half]
    });
    let both = [
        (0, pressure(3.0)),
        (0, pressure(-2.0)),
        (0, pressure(0.5)),
        (1, pressure(1.0)),
    ];
    check("both sides, several", &both, |half, _| {
        [[-3.5, -2.75, -2.0], [-1.0, -0.5, 0.0]][half]
    });
    // From above on one part and from below on the other.
    let value = equation("(x - 25)/10");
    check(
        "equation",
        &[(0, LoadKind::Pressure { value })],
        |half, x| {
            let p = (x[0] - 25.0) / 10.0;
            [[-p.max(0.0), -p.abs() / 2.0, p.min(0.0)], none][half]
        },
    );
    // No value on the nodes at x = 0: that in the middle of the element stands in.
    {
        let (m, _, on) = halves();
        let value = equation("1/x");
        m.load(on[0].clone(), LoadKind::Pressure { value });
        let r = m.run();
        for v in &shell_of(&r).values {
            let x = r.mesh.nodes[v.node][0];
            let got = across(v)[0];
            assert!(x > 1e-6 || (got < -1.0 / 12.0 && got > -1.0), "{got}");
        }
    }
    // Forces spread over the face: their normal part, whatever they are called.
    let area = 5000.0;
    let direct = |direction| LoadKind::Force {
        direction,
        distribution: ForceDistribution::Total,
    };
    let square = direct(ForceDirection::Normal {
        magnitude: 3.0 * area,
    });
    let slanted = force([700.0, 100.0, -3.0 * area]);
    let per_area = LoadKind::ForcePerArea {
        value: Magnitude::Value(5.0),
        direction: AreaDirection::Vector {
            direction: Vec3::new(4.0, 0.0, -3.0),
            system: None,
        },
    };
    for load in [square, slanted, per_area] {
        check("force", &[(1, load)], |half, _| {
            [none, [-3.0, -1.5, 0.0]][half]
        });
    }
    let along = force([1000.0, 500.0, 0.0]);
    let round = torque(1e4, [75.0, 50.0, 0.0], [0.0, 0.0, 1.0]);
    check("along the sheet", &[(1, along), (0, round)], |_, _| none);
}

/// A support on the same face takes the pressure there, as on a solid.
#[test]
fn a_support_on_the_pressed_face() {
    if !gmsh() {
        return;
    }
    let run = |kind: FixtureKind| {
        let (m, _, on) = halves();
        m.fix(on[1].clone(), kind);
        m.load(on[1].clone(), pressure(3.0));
        m.run()
    };
    // Inside the loaded half; `want` for the movement there.
    let each = |r: &RunResults, want: &dyn Fn(f64) -> f64| {
        for v in &shell_of(r).values {
            let n = v.node;
            if r.mesh.nodes[n][0] > 50.0 + 1e-6 {
                let (got, want) = (across(v)[0], want(r.displacement[n][2]));
                assert!((got - want).abs() < 1e-9, "{got}, not {want}");
            }
        }
    };
    each(&run(FixtureKind::Fixed), &|_| 0.0);
    let moved = |x: Option<f64>, z: Option<f64>| FixtureKind::Displacement {
        x,
        y: None,
        z,
        system: None,
    };
    each(&run(moved(None, Some(0.1))), &|_| 0.0);
    // Held along the sheet it takes nothing.
    each(&run(moved(Some(0.0), None)), &|_| -3.0);
    let springs = run(FixtureKind::Elastic {
        stiffness_per_area: 10.0,
    });
    each(&springs, &|u| (-3.0 - 10.0 * u).min(0.0));
}

/// Two fixtures that hold the pressed face together take all of the pressure, whatever the angle of the sheet:
/// one along X, one along Y and Z.
#[test]
fn two_supports_on_the_pressed_face_count_together() {
    if !gmsh() {
        return;
    }
    let push = |second_on_face: bool| -> Vec<f64> {
        let m = Model::new();
        let script = "Rectangle(1) = {0,0,0, 60,60, 0};
Rotate { {0,1,0}, {0,0,0}, -Pi/4 } { Surface{1}; }";
        let p = m.surface("Sheet", script, 4.0);
        let all = m.faces(p, |_| true);
        m.pressure(all.clone(), 10.0);
        m.hold(all.clone(), [true, false, false]);
        let edge = m.edges(p, |x| x[0].abs() < 1e-6);
        m.hold(if second_on_face { all } else { edge }, [false, true, true]);
        let r = m.run();
        let values = &shell_of(&r).values;
        values.iter().map(|v| across(v)[0] + across(v)[2]).collect()
    };
    // The one along X alone takes half.
    assert!(push(false).iter().all(|s| (s + 5.0).abs() < 1e-6));
    assert!(push(true).iter().all(|s| s.abs() < 1e-6));
}

/// The note on a pressure on a curved sheet whose drawn surface is not the pushed side: how much more or less
/// area that side has, against the areas of cylinders and spheres. The result is right, so Simple mode does
/// not have it.
#[test]
fn the_note_on_the_pushed_side() {
    if !gmsh() {
        return;
    }
    // A tube or half a ball with a wall of 10 mm and the middle at `radius`; `drawn` and `pushed`: -1 the
    // inside, 0 the middle, 1 the outside.
    let told = |ball: bool, radius: f64, drawn: f64, pushed: f64| {
        let m = Model::new();
        let r = radius + 5.0 * drawn;
        let script = if ball {
            format!(
                "Sphere(1) = {{0,0,0, {r}, 0, Pi/2, 2*Pi}};
Delete {{ Volume{{1}}; }} Delete {{ Surface{{2}}; }}"
            )
        } else {
            format!("Circle(1) = {{0,0,0, {r}}};\nExtrude {{0,0,100}} {{ Curve{{1}}; }}")
        };
        let p = m.surface("Part", &script, 1.0);
        m.fix(m.edges(p, |x| x[2] < 1e-6), FixtureKind::Fixed);
        let load = m.pressure(m.faces(p, |_| true), 1.0);
        m.size(r / 4.0);
        // Which way the normal points.
        let first = m.run();
        let v = &shell_of(&first).values[0];
        let x = first.mesh.nodes[v.node];
        let outwards = (0..3).map(|k| x[k] * v.normal[k]).sum::<f64>().signum();
        m.sheet(p, |f| f.typed = Some(10.0));
        m.position(
            p,
            match drawn * outwards {
                0.0 => SurfacePosition::Middle,
                s if s > 0.0 => SurfacePosition::Top,
                _ => SurfacePosition::Bottom,
            },
        );
        // Above zero it pushes from the side that the normal points to.
        m.set_pressure(load, pushed * outwards);
        let r = m.run();
        let t = thin(&r);
        for d in &t.pushed_sides {
            println!("{}", d.text);
            assert!(r.mesh.notes.contains(&d.text));
            assert!(!t.simple_mode_warnings().contains(&d.text.as_str()));
            let side = if d.share < 0.0 { "inside" } else { "outside" };
            assert!(
                d.text
                    .contains(&format!("acts on the {side} of the real sheet"))
            );
        }
        assert!(t.pushed_sides.len() < 2);
        t.pushed_sides.first().map(|d| d.share)
    };
    for (ball, radius) in [(false, 25.0), (false, 100.0), (true, 25.0), (true, 50.0)] {
        for drawn in [-1.0, 0.0, 1.0] {
            for pushed in [-1.0, 1.0] {
                let share = told(ball, radius, drawn, pushed);
                if drawn == pushed {
                    assert_eq!(share, None);
                    continue;
                }
                let ratio: f64 = (radius + 5.0 * pushed) / (radius + 5.0 * drawn);
                let want = ratio.powi(if ball { 2 } else { 1 }) - 1.0;
                println!("ball {ball}, radius {radius}, drawn {drawn}, pushed {pushed}: {share:?}");
                assert!((share.unwrap() - want).abs() < 0.01 + 0.03 * want.abs());
            }
        }
    }
    // Not on a flat sheet, and not for a force: that does not go with the area.
    let (m, _, on) = halves();
    m.load(on[1].clone(), pressure(3.0));
    assert_eq!(thin(&m.run()).pushed_sides, []);
    let m = Model::new();
    let script = "Circle(1) = {0,0,0, 25};\nExtrude {0,0,100} { Curve{1}; }";
    let p = m.surface("Part", script, 10.0);
    m.fix(m.edges(p, |x| x[2] < 1e-6), FixtureKind::Fixed);
    let direction = ForceDirection::Normal { magnitude: 100.0 };
    let distribution = ForceDistribution::Total;
    m.load(
        m.faces(p, |_| true),
        LoadKind::Force {
            direction,
            distribution,
        },
    );
    assert_eq!(thin(&m.run()).pushed_sides, []);
}

/// A square of side `a` round the origin, divided so that a node is in the middle.
fn quarters(a: f64) -> String {
    let h = a / 2.0;
    format!(
        "Rectangle(1) = {{0,0,0, {h},{h}, 0}};
Rectangle(2) = {{-{h},0,0, {h},{h}, 0}};
Rectangle(3) = {{0,-{h},0, {h},{h}, 0}};
Rectangle(4) = {{-{h},-{h},0, {h},{h}, 0}};
BooleanFragments{{ Surface{{1:4}}; Delete; }}{{}}"
    )
}

/// A square plate held all round, five times as wide as it is thick, against the solid: von Mises stress in
/// the middle, at the pressed side and at the other.
#[test]
fn a_thick_plate_against_the_solid() {
    if !gmsh() {
        return;
    }
    let (a, t, p) = (50.0, 10.0, 10.0);
    let rim = |x: f64, y: f64| x.abs() > a / 2.0 - 1e-6 || y.abs() > a / 2.0 - 1e-6;
    let m = Model::new();
    let box_ = format!("Box(1) = {{0,0,{},{},{},{t}}};", -t / 2.0, a / 2.0, a / 2.0);
    let part = m.solid("Solid", &box_);
    m.fix(
        m.faces(part, |f| rim(f.centroid.x, f.centroid.y)),
        FixtureKind::Fixed,
    );
    m.hold(m.faces(part, |f| f.centroid.x < 1e-6), [true, false, false]);
    m.hold(m.faces(part, |f| f.centroid.y < 1e-6), [false, true, false]);
    m.pressure(m.faces(part, |f| f.centroid.z > t / 2.0 - 1e-6), p);
    m.mesh(|s| {
        s.size = MeshSize::Value { size: 3.4 };
        s.element = ElementOrder::Quadratic;
    });
    let solid = m.try_run().unwrap();
    let m = Model::new();
    let part = m.surface("Sheet", &quarters(a), t);
    m.fix(m.edges(part, |x| rim(x[0], x[1])), FixtureKind::Fixed);
    m.pressure(m.faces(part, |_| true), p);
    m.size(4.0);
    let sheet = m.try_run().unwrap();
    let v = &shell_of(&sheet).values;
    let v = v
        .iter()
        .find(|v| v.node == nearest(&sheet, [0.0; 3]))
        .unwrap();
    // At the pressed side theory for thin plates misses more: 14 % too low, and 19 % too high without the
    // pressure. The highest stress is at the other side.
    for (side, z, percent) in [
        (SheetSide::Top, t / 2.0, 15.0),
        (SheetSide::Bottom, -t / 2.0, 1.5),
    ] {
        let want = solid.von_mises[nearest(&solid, [0.0, 0.0, z])];
        near(side.label(), v.von_mises(side), want, percent);
    }
    assert_eq!(v.highest().0, SheetSide::Bottom);
}

/// Tubes against Lamé: the highest stress, at the inside. Without the stress of the pressure
/// through the thickness it is 24, 12 and 6 % too low with pressure from inside.
#[test]
fn tubes_against_lame() {
    if !gmsh() {
        return;
    }
    for (ratio, percent) in [(5.0, 4.5), (10.0, 2.0), (20.0, 1.0)] {
        let [u, s] = pressed_tube(ratio, Pressed::Inside);
        println!("{ratio}: movement {u:+.2} %, stress {s:+.2} %");
        assert!(s.abs() < percent, "{ratio}: {s:+.2} %");
    }
}
