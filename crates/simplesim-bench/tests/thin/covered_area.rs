//! A pressure counts only where the real sheets leave a face open: not below a sheet that stands on it, whether as a
//! fold of the same part or as another part with a joint, and never on less than nothing (`simplesim_solver`,
//! `thin/cover.rs`; docs/BENCHMARKS.md, section 19). All wanted areas follow from the drawings: the area
//! of the pushed face less that of the end of the other sheet. 1 MPa everywhere.

use super::*;

const PI: f64 = std::f64::consts::PI;

/// Pushes with 1 MPa on the faces of a part that `is` accepts, along `way` (at the middle of every element's face).
fn push_along(m: &Model, part: PartId, is: impl Fn(&Face) -> bool, way: impl Fn(Point) -> Point) {
    let ids = m.face_ids(part, is);
    // Which way the normals point is found from a run.
    let trial = m.force(m.faces(part, |_| true), [0.0, 0.0, 1.0]);
    let first = m.try_run().unwrap();
    m.ok(Command::Delete { id: trial.0 });
    let of_part = |s: &&ShellResult| s.part == part;
    let sheet = thin(&first).shells.iter().find(of_part).unwrap();
    for id in ids {
        let v = sheet.values.iter().find(|v| v.face == id).unwrap();
        let w = way(first.mesh.nodes[v.node]);
        let sign = -(0..3).map(|k| w[k] * v.normal[k]).sum::<f64>().signum();
        m.pressure(m.faces(part, |f| f.id == id), sign);
    }
}

fn down(_: Point) -> Point {
    [0.0, 0.0, -1.0]
}
fn up(_: Point) -> Point {
    [0.0, 0.0, 1.0]
}

/// Walls on a lid at z = 0 that goes on beyond them, 200 mm high and held at the top: a tube (radius 100) or a square
/// box (half as wide as 100 mm), and the lid the same shape with the half width `lid`.
struct Pot {
    m: Model,
    lid: PartId,
}

fn pot(round: bool, one: bool, t: f64, lid: f64, size: f64) -> Pot {
    let m = Model::new();
    m.size(size);
    let (walls, floor) = if round {
        (
            "Circle(1) = {0,0,0, 100};\nExtrude {0,0,200} { Curve{1}; }".to_string(),
            format!("Disk(100) = {{0,0,0, {lid}}};"),
        )
    } else {
        let w = 2.0 * lid;
        (
            "Rectangle(50) = {-100,-100,0, 200,200};\nExtrude {0,0,200} { Curve{:}; }
Delete { Surface{50}; }"
                .to_string(),
            format!("Rectangle(100) = {{-{lid},-{lid},0, {w},{w}}};"),
        )
    };
    let (wall, lid) = if one {
        let script = format!("{walls}\n{floor}\nBooleanFragments{{ Surface{{:}}; Delete; }}{{}}");
        let p = m.surface("Pot", &script, t);
        (p, p)
    } else {
        let wall = m.surface("Wall", &walls, t);
        let lid = m.surface("Lid", &floor, t);
        assert_eq!(m.joints().len(), if round { 1 } else { m.joints().len() });
        (wall, lid)
    };
    m.position(wall, SurfacePosition::Middle);
    m.position(lid, SurfacePosition::Middle);
    m.fix(m.edges(wall, |x| x[2] > 199.0), FixtureKind::Fixed);
    Pot { m, lid }
}

fn at_the_floor(f: &Face) -> bool {
    f.centroid.z.abs() < 1e-6
}

/// The open area of the lid of a [`Pot`] on the side of the walls: inside them, and beside them.
fn open(round: bool, t: f64, lid: f64) -> [f64; 2] {
    let whole = |r: f64| if round { PI * r * r } else { 4.0 * r * r };
    let outer = 100.0 + t / 2.0;
    let beside = (whole(lid) - whole(outer)).max(0.0);
    [whole(100.0 - t / 2.0), beside]
}

/// The lid of one part and that of two parts, narrower and wider than the wall: the load is that on the open area, and
/// the same for both, without a jump where the joint goes from the edge of the lid to its face.
#[test]
fn a_lid_that_goes_on_beyond_the_wall() {
    if !gmsh() {
        return;
    }
    let mut off = Vec::new();
    for (round, t, lids) in [
        (true, 10.0, &[101.0, 102.0, 104.0, 105.0, 106.0, 110.0][..]),
        (true, 20.0, &[105.0, 111.0]),
        (true, 4.0, &[101.0, 103.0]),
        (false, 10.0, &[102.0, 106.0]),
    ] {
        for &lid in lids {
            for one in [true, false] {
                let p = pot(round, one, t, lid, 12.0);
                push_along(&p.m, p.lid, at_the_floor, down);
                let got = -p.m.run().applied_total[2];
                let want: f64 = open(round, t, lid).iter().sum();
                let e = 100.0 * (got / want - 1.0);
                println!(
                    "round {round}, wall {t}, lid {lid}, one part {one}: {got:.0} N, not {want:.0}: {e:+.3} %"
                );
                if e.abs() > 0.05 {
                    off.push((round, t, lid, one, e));
                }
            }
        }
    }
    assert!(off.is_empty(), "{off:#?}");
}

/// The strip beyond the wall alone, below the wall as a whole: no load, not one the other way. And the floor inside
/// alone, and a ring of its own beside the wall that the wall covers in part.
#[test]
fn single_faces_beside_a_wall() {
    if !gmsh() {
        return;
    }
    let small = |f: &Face| at_the_floor(f) && f.area < 1e4;
    let p = pot(true, true, 10.0, 101.0, 12.0);
    push_along(&p.m, p.lid, small, down);
    let r = p.m.run();
    println!("strip: {:?}; {:?}", r.applied_total, thin(&r).pushed_sides);
    assert!(norm(r.applied_total) < 1e-6);
    assert!(r.displacement.iter().all(|u| norm(*u) < 1e-12));
    let [note] = &thin(&r).pushed_sides[..] else {
        panic!("one note");
    };
    assert!((note.share + 1.0).abs() < 1e-9);
    assert!(
        note.text.contains("cover all of this face"),
        "{}",
        note.text
    );
    // From below it is open up to the outside of the wall.
    p.m.set_pressure(p.m.project().load_cells[0].loads[0].id, {
        let LoadKind::Pressure {
            value: Magnitude::Value(v),
        } = p.m.project().load_cells[0].loads[0].kind
        else {
            panic!("a pressure");
        };
        -v
    });
    let up = p.m.run().applied_total[2];
    near("from below", up, PI * (101.0_f64.powi(2) - 1e4), 0.01);

    let p = pot(true, true, 10.0, 101.0, 12.0);
    push_along(&p.m, p.lid, |f| at_the_floor(f) && !small(f), down);
    let inside = PI * 95.0 * 95.0;
    near("inside", p.m.run().applied_total[2], -inside, 0.01);

    // A line on the lid at a radius of 97 mm, below the wall, or 90, beside it.
    for line in [97.0, 90.0] {
        let m = Model::new();
        m.size(12.0);
        let script = format!(
            "Circle(1) = {{0,0,0, 100}};\nExtrude {{0,0,200}} {{ Curve{{1}}; }}\nDisk(100) = {{0,0,0, 100}};
Disk(101) = {{0,0,0, {line}}};\nBooleanFragments{{ Surface{{:}}; Delete; }}{{}}"
        );
        let part = m.surface("Pot", &script, 10.0);
        m.fix(m.edges(part, |x| x[2] > 199.0), FixtureKind::Fixed);
        push_along(&m, part, small, down);
        let want = (inside - PI * line * line).max(0.0);
        let r = m.run();
        within("ring", -r.applied_total[2], want, inside, 0.005);
        m.ok(Command::Delete {
            id: m.project().load_cells[0].loads[0].id.0,
        });
        push_along(&m, part, |f| at_the_floor(f) && !small(f), down);
        near("disc", -m.run().applied_total[2], inside - want, 0.01);
    }
}

/// A narrow floor between two walls that are thicker than half of it; a short leg in a sharp corner; and a lid that is
/// not in the middle, so that the strip beyond the wall is wide on one side and narrow on the other.
#[test]
fn narrow_and_sharp_and_crooked() {
    if !gmsh() {
        return;
    }
    // Two walls 8 mm apart, 10 mm thick, on a floor: the walls touch, so nothing of it is open.
    for (apart, size) in [(8.0, 8.0), (8.0, 3.0), (14.0, 6.0), (14.0, 3.0)] {
        let m = Model::new();
        m.size(size);
        let script = format!(
            "Point(1) = {{0,0,60}}; Point(2) = {{0,0,0}}; Point(3) = {{{apart},0,0}}; Point(4) = {{{apart},0,60}};
Line(1) = {{1,2}}; Line(2) = {{2,3}}; Line(3) = {{3,4}};\nExtrude {{0,40,0}} {{ Curve{{1:3}}; }}"
        );
        let part = m.surface("Channel", &script, 10.0);
        m.position(part, SurfacePosition::Middle);
        m.fix(m.edges(part, |x| x[2] > 59.0), FixtureKind::Fixed);
        push_along(&m, part, at_the_floor, down);
        let got = -m.run().applied_total[2];
        within(
            "floor of a channel",
            got,
            f64::max(apart - 10.0, 0.0) * 40.0,
            400.0,
            1e-6,
        );
    }
    // Legs at 40°: the inner sides meet 5/tan 20° = 13.7 mm from the corner.
    let hidden = 5.0 / 20.0_f64.to_radians().tan();
    for (leg, open) in [(12.0, 0.0), (30.0, 30.0 - hidden)] {
        let m = Model::new();
        m.size(5.0);
        let (s, c) = 40.0_f64.to_radians().sin_cos();
        let script = format!(
            "Point(1) = {{80,0,0}}; Point(2) = {{0,0,0}}; Point(3) = {{{},0,{}}};
Line(1) = {{1,2}}; Line(2) = {{2,3}};\nExtrude {{0,40,0}} {{ Curve{{1:2}}; }}",
            leg * c,
            leg * s
        );
        let part = m.surface("Sharp", &script, 10.0);
        m.position(part, SurfacePosition::Middle);
        m.fix(m.edges(part, |x| x[0] > 79.0), FixtureKind::Fixed);
        // From inside the corner outwards.
        push_along(&m, part, |f| !at_the_floor(f), |_| [-s, 0.0, c]);
        let got = norm(m.run().applied_total);
        within("leg", got, open * 40.0, 1200.0, 1e-6);
    }
    // The lid is 3 mm beside the middle of the wall. The open part of it outside is the disc less the
    // part that it has in common with the outside of the wall (two circles, R and r, their middles d apart).
    let (outer, d) = (105.0_f64, 3.0_f64);
    for lid in [104.0_f64, 106.0, 107.0, 109.0] {
        let common = if lid + d <= outer {
            PI * lid * lid
        } else if outer + d <= lid {
            PI * outer * outer
        } else {
            let half = |a: f64, b: f64| ((d * d + a * a - b * b) / (2.0 * d * a)).acos();
            let (p, q) = (half(lid, outer), half(outer, lid));
            lid * lid * (p - p.sin() * p.cos()) + outer * outer * (q - q.sin() * q.cos())
        };
        let want = PI * 95.0 * 95.0 + PI * lid * lid - common;
        // As two parts only where all of the edge is on the face: else the program finds a joint along
        // only a part of the wall, and what is not joined covers nothing.
        for one in [true, false].into_iter().filter(|one| *one || lid > 108.0) {
            let m = Model::new();
            m.size(12.0);
            let wall = "Circle(1) = {0,0,0, 100};\nExtrude {0,0,200} { Curve{1}; }";
            let disc = format!("Disk(100) = {{{d},0,0, {lid}}};");
            let (wall, lid_part) = if one {
                let both = "BooleanFragments{ Surface{:}; Delete; }{}";
                let p = m.surface("Pot", &format!("{wall}\n{disc}\n{both}"), 10.0);
                (p, p)
            } else {
                (m.surface("Wall", wall, 10.0), m.surface("Lid", &disc, 10.0))
            };
            m.fix(m.edges(wall, |x| x[2] > 199.0), FixtureKind::Fixed);
            push_along(&m, lid_part, at_the_floor, down);
            let got = -m.run().applied_total[2];
            println!("beside the middle, lid {lid}, one part {one}");
            near("load", got, want, 0.05);
        }
    }
}

/// The moment of a pressure that grows with x on a lid that goes on beyond the wall: it acts where the lid is open.
/// ∫ x² dA of a ring is π (R⁴ − r⁴)/4. And forces with a direction: square to the lid like a pressure, along it on all of
/// the drawn face, and at 45° in between (|n·d| of the way).
#[test]
fn where_the_load_acts_and_which_way() {
    if !gmsh() {
        return;
    }
    let lid: f64 = 110.0;
    for one in [true, false] {
        for draft in [false, true] {
            if one && draft {
                continue;
            }
            let p = pot(true, one, 10.0, lid, 12.0);
            p.m.mesh(|s| {
                s.draft_shells = draft;
                if draft {
                    s.curvature = Some(90);
                }
            });
            push_along(&p.m, p.lid, at_the_floor, down);
            let loads = p.m.project().load_cells[0].loads.clone();
            for l in &loads {
                let LoadKind::Pressure {
                    value: Magnitude::Value(sign),
                } = l.kind
                else {
                    panic!("a pressure");
                };
                p.m.ok(Command::UpdateLoad {
                    id: l.id,
                    name: l.name.clone(),
                    target: l.target.clone(),
                    kind: LoadKind::Pressure {
                        value: Magnitude::Equation {
                            text: format!("{sign}*0.001*(x + 300)"),
                            system: None,
                        },
                    },
                });
            }
            let r = p.m.run();
            let ring = |k: i32| 95.0_f64.powi(k) + lid.powi(k) - 105.0_f64.powi(k);
            near("force", -r.applied_total[2], 0.3 * PI * ring(2), 0.1);
            // −x F_z about Y.
            let m = r.checks.moment_balance.unwrap();
            let arm = m.reference[0] * r.applied_total[2] - m.reference[2] * r.applied_total[0];
            let turn = m.applied[1] - arm;
            near("moment", turn, 0.001 * PI * ring(4) / 4.0, 0.2);
        }
        let whole = PI * lid * lid;
        let covered = PI * (105.0_f64.powi(2) - 95.0_f64.powi(2));
        for way in [0.0_f64, 45.0, 90.0] {
            let (s, c) = way.to_radians().sin_cos();
            let p = pot(true, one, 10.0, lid, 12.0);
            let load = LoadKind::ForcePerArea {
                value: Magnitude::Value(1.0),
                direction: AreaDirection::Vector {
                    direction: vec3([s, 0.0, -c]),
                    system: None,
                },
            };
            p.m.load(p.m.faces(p.lid, at_the_floor), load);
            let f = p.m.run().applied_total;
            println!("{way}° from the normal, one part {one}: {f:?}");
            near("size", s * f[0] - c * f[2], whole - c * covered, 0.02);
            assert!((c * f[0] + s * f[2]).abs() < 1e-9 * whole);
        }
    }
}

/// A cone with two flat lids that are wider than it, as three parts, with pressure inside: all in balance but for what
/// pushes on the lids beside the cone. The walls lean, so they cover more than their thickness, and end at the lids.
#[test]
fn a_cone_with_wide_lids() {
    if !gmsh() {
        return;
    }
    let (t, l): (f64, f64) = (6.0, 150.0);
    let (low, high): (f64, f64) = (100.0, 60.0);
    // Half as wide as the wall across Z, and how much it goes in for 1 mm up.
    let slope = (low - high) / l;
    let half = t / 2.0 * slope.hypot(1.0);
    let m = Model::new();
    m.size(12.0);
    let script = format!(
        "Point(1) = {{{low},0,0}};\nPoint(2) = {{{high},0,{l}}};\nLine(1) = {{1,2}};
Extrude {{ {{0,0,1}}, {{0,0,0}}, 2*Pi }} {{ Curve{{1}}; }}"
    );
    let wall = m.surface("Cone", &script, t);
    let floor = m.surface("Floor", "Disk(1) = {0,0,0, 112};", t);
    let roof = m.surface("Roof", &format!("Disk(1) = {{0,0,{l}, 72}};"), t);
    assert_eq!(m.joints().len(), 2);
    m.fix(m.edges(floor, |_| true), FixtureKind::Fixed);
    push_along(&m, floor, |_| true, down);
    push_along(&m, roof, |_| true, up);
    push_along(&m, wall, |_| true, |x| [x[0], x[1], 0.0]);
    let r = m.run();
    // The outside of the wall at the top of the floor and at the bottom of the roof.
    let (a, b) = (low - slope * t / 2.0 + half, high + slope * t / 2.0 + half);
    let want = PI * (72.0 * 72.0 - b * b) - PI * (112.0 * 112.0 - a * a);
    println!("{:?}, not {want}", r.applied_total);
    let off = norm(sub(r.applied_total, [0.0, 0.0, want]));
    assert!(off < 2e-4 * PI * a * a, "{off}");
}

/// A ball with a pipe on it, pressure outside on the ball: only the ring below the wall of the pipe is not pushed, so
/// the ball is pushed towards the pipe by p times the area of the pipe's wall.
#[test]
fn a_pipe_on_a_ball() {
    if !gmsh() {
        return;
    }
    let m = Model::new();
    m.size(10.0);
    m.mesh(|s| s.curvature = Some(48));
    let ball = m.surface(
        "Ball",
        "Sphere(1) = {0,0,0, 100};\nDelete { Volume{1}; }",
        6.0,
    );
    // From the ball, whose surface is lower at the pipe.
    let z = (100.0_f64.powi(2) - 900.0).sqrt();
    let script = format!("Circle(1) = {{0,0,{z}, 30}};\nExtrude {{0,0,100}} {{ Curve{{1}}; }}");
    let pipe = m.surface("Pipe", &script, 8.0);
    assert_eq!(m.joints().len(), 1);
    m.fix(m.edges(pipe, |x| x[2] > z + 99.0), FixtureKind::Fixed);
    push_along(&m, ball, |_| true, |x| x.map(|c| -c));
    let r = m.run();
    let ring = PI * (34.0 * 34.0 - 26.0 * 26.0);
    println!("{:?}, ring {ring}", r.applied_total);
    // The mesh of the whole ball counts in it: 0.01 % of its cross-section.
    assert!(norm(sub(r.applied_total, [0.0, 0.0, ring])) < 1e-4 * PI * 1e4 * 1.03_f64.powi(2));
}

/// One note for a lid with four walls on it, with the sum of them, and in Simple mode above 10 %. The load is what the
/// note says: the pressure times the drawn area less that share.
#[test]
fn one_note_for_all_walls() {
    if !gmsh() {
        return;
    }
    for (lid, simple) in [(106.0, true), (190.0, false)] {
        let m = Model::new();
        m.size(12.0);
        // Four walls as four parts.
        for (i, [x, y, a, b]) in [
            [-100, -100, 200, 0],
            [100, -100, 0, 200],
            [100, 100, -200, 0],
            [-100, 100, 0, -200],
        ]
        .into_iter()
        .enumerate()
        {
            let script = format!(
                "Point(1) = {{{x},{y},0}}; Point(2) = {{{},{},0}}; Line(1) = {{1,2}};
Extrude {{0,0,200}} {{ Curve{{1}}; }}",
                x + a,
                y + b
            );
            let wall = m.surface(&format!("Wall {i}"), &script, 10.0);
            m.fix(m.edges(wall, |x| x[2] > 199.0), FixtureKind::Fixed);
        }
        let w = 2.0 * lid;
        let script = format!("Rectangle(1) = {{-{lid},-{lid},0, {w},{w}}};");
        let part = m.surface("Lid", &script, 10.0);
        push_along(&m, part, |_| true, down);
        let r = m.run();
        let want = open(false, 10.0, lid).iter().sum::<f64>();
        near("load", -r.applied_total[2], want, 1e-6);
        let [c] = &thin(&r).covered[..] else {
            panic!("{:#?}", thin(&r).covered);
        };
        println!("{}", c.text);
        near("share", c.share, 1.0 - want / (w * w), 1e-6);
        let percent = format!("takes off {:.0} % of the pressure", 100.0 * c.share);
        assert!(c.text.contains(&percent) && c.text.contains("Part 'Lid'"));
        assert_eq!(r.mesh.notes.iter().filter(|n| **n == c.text).count(), 1);
        let shown = thin(&r).simple_mode_warnings().contains(&c.text.as_str());
        assert_eq!((shown, c.in_simple_mode()), (simple, simple));
        // From the other side nothing is covered.
        let id = m.project().load_cells[0].loads[0].id;
        let LoadKind::Pressure {
            value: Magnitude::Value(v),
        } = m.project().load_cells[0].loads[0].kind
        else {
            panic!("a pressure");
        };
        m.set_pressure(id, -v);
        let r = m.run();
        near("from below", r.applied_total[2], w * w, 1e-6);
        assert_eq!(thin(&r).covered, []);
    }
}

/// A web on a plate, square to it or leaning at 45°, with pressure on the plate and on the web: below the web the plate is
/// not pushed, and the web is pushed up to the plate. The same whether it is drawn up to the middle of the plate or
/// up to its surface.
#[test]
fn a_web_on_a_plate() {
    if !gmsh() {
        return;
    }
    let (t, w) = (10.0, 60.0);
    for lean in [0.0_f64, 45.0] {
        let (s, c) = lean.to_radians().sin_cos();
        for from in [0.0, 2.0] {
            let m = Model::new();
            m.size(6.0);
            let plate = m.surface("Plate", "Rectangle(1) = {0,0,0, 100,60, 0};", 4.0);
            m.position(plate, SurfacePosition::Middle);
            let at = |z: f64| 40.0 + z * s / c;
            let script = format!(
                "Point(1) = {{{},0,{from}}}; Point(2) = {{{},0,52}}; Line(1) = {{1,2}};
Extrude {{0,{w},0}} {{ Curve{{1}}; }}",
                at(from),
                at(52.0)
            );
            let web = m.surface("Web", &script, t);
            m.position(web, SurfacePosition::Middle);
            assert_eq!(m.joints().len(), 1);
            m.fix(m.edges(plate, |x| x[0] < 1e-6), FixtureKind::Fixed);
            push_along(&m, plate, |_| true, down);
            let r = m.run();
            println!("leaning {lean}, from {from}: {:?}", r.applied_total);
            near("plate", -r.applied_total[2], (100.0 - t / c) * w, 1e-6);
            m.ok(Command::Delete {
                id: m.project().load_cells[0].loads[0].id.0,
            });
            // On the web along its normal, from the plate's top: 50 mm up, and the sides end t/2 tan(lean) apart.
            push_along(&m, web, |_| true, |_| [c, 0.0, -s]);
            let f = m.run().applied_total;
            println!("{f:?}");
            // This side is the upper left one, which starts farther up along the web.
            let long = 50.0 / c + t / 2.0 * s / c;
            near("web", norm(f), long * w, 1e-6);
        }
    }
}
