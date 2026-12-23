//! Every kind of load and fixture on shells and beams: the total force and moment that reach the
//! model, against integrals over the shape by hand.

use super::*;
use simplesim_core::run::OwnReaction;
use simplesim_core::thin_results::{BeamQuantity, SheetSide};
use std::f64::consts::PI;

const RHO: f64 = 7.85e-9;
/// Radii and length of a quarter of a tube about Z.
const IN: f64 = 48.0;
const OUT: f64 = 50.0;
const L: f64 = 120.0;

fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn add(a: Point, b: Point) -> Point {
    std::array::from_fn(|k| a[k] + b[k])
}

/// The applied force, and the moment about the origin.
fn total(r: &RunResults) -> (Point, Point) {
    let m = r.checks.moment_balance.unwrap();
    let f = r.applied_total;
    (f, add(m.applied, cross(m.reference, f)))
}

/// Checks force and moment to `percent` of the given sizes.
#[track_caller]
fn is(what: &str, r: &RunResults, force: Point, moment: Point, percent: f64) {
    let (f, m) = total(r);
    let scale = norm(force).max(norm(moment) / L).max(1e-9);
    println!("{what}: force {f:?} of {force:?}, moment {m:?} of {moment:?}");
    let off = norm(sub(f, force)).max(norm(sub(m, moment)) / L) / scale;
    println!("    off by {:.1e} %", 100.0 * off);
    assert!(100.0 * off <= percent, "{what}: {:e} %", 100.0 * off);
}

/// The quarter tube, its shell made of the inside face, fixed at the foot.
fn quarter() -> (Model, PartId, Target) {
    let m = Model::new();
    let p = m.solid(
        "Tube",
        &format!(
            "Cylinder(1) = {{0,0,0, 0,0,{L}, {OUT}, Pi/2}};
Cylinder(2) = {{0,0,0, 0,0,{L}, {IN}, Pi/2}};
BooleanDifference{{ Volume{{1}}; Delete; }}{{ Volume{{2}}; Delete; }}"
        ),
    );
    let inside = m.face_ids(p, |f| f.radius.is_some_and(|r| (r - IN).abs() < 1e-6));
    m.shell_of(p, &inside);
    let edge = m.edges(p, |x| x[2].abs() < 1e-6);
    m.fix(edge, FixtureKind::Fixed);
    let face = m.faces(p, |_| true);
    (m, p, face)
}

#[test]
fn loads_on_the_face_of_a_shell() {
    if !gmsh() {
        return;
    }
    // The mesh follows the round face to about 1e-5 with elements of 9°.
    let fine = |m: &Model| m.mesh(|s| s.curvature = Some(40));
    let one = |kind: LoadKind| {
        let (m, _, face) = quarter();
        fine(&m);
        m.load(face, kind);
        m.run()
    };
    // The middle of the face: at 45°, 2 IN √2/π from the axis.
    let c = 2.0 * IN / PI;
    let centre = [c, c, L / 2.0];
    let f = [100.0, -40.0, 30.0];
    is("force", &one(force(f)), f, cross(centre, f), 1e-3);
    // Above zero pushes on the face: from the inside outwards. Through the axis at half height.
    let p = 2.0;
    let half = p * IN * L;
    let out = [half, half, 0.0];
    let value = |v: f64| Magnitude::Value(v);
    let push = one(LoadKind::Pressure { value: value(p) });
    is(
        "pressure",
        &push,
        out,
        cross([0.0, 0.0, L / 2.0], out),
        1e-3,
    );
    let square = LoadKind::Force {
        direction: ForceDirection::Normal { magnitude: 500.0 },
        distribution: ForceDistribution::Total,
    };
    // 500 N spread over the area π/2 IN L, square to the face.
    let each = 500.0 / (PI / 2.0);
    let out = [each, each, 0.0];
    is(
        "force square to the face",
        &one(square),
        out,
        cross([0.0, 0.0, L / 2.0], out),
        1e-3,
    );
    // p = z/100: ∫ z dz = L²/2 and ∫ z² dz = L³/3.
    let equation = |text: &str| Magnitude::Equation {
        text: text.into(),
        system: None,
    };
    let up = one(LoadKind::Pressure {
        value: equation("z/100"),
    });
    let out = [IN * L * L / 200.0, IN * L * L / 200.0, 0.0];
    is(
        "pressure by equation",
        &up,
        out,
        cross([0.0, 0.0, 2.0 * L / 3.0], out),
        1e-3,
    );
    let along = one(LoadKind::ForcePerArea {
        value: equation("z/100"),
        direction: AreaDirection::Vector {
            direction: Vec3::new(0.0, 0.0, 1.0),
            system: None,
        },
    });
    let up = [0.0, 0.0, PI / 2.0 * IN * L * L / 200.0];
    is("force per area", &along, up, cross(centre, up), 1e-3);
    // A torque about the tube: the forces run round it, T/(IN · area) each; on a quarter they do not
    // cancel, but their moment about the axis is T.
    let turn = one(torque(1000.0, [0.0; 3], [0.0, 0.0, 1.0]));
    let round = 1000.0 / IN / (PI / 2.0);
    let around = [-round, round, 0.0];
    let moment = add(cross([0.0, 0.0, L / 2.0], around), [0.0, 0.0, 1000.0]);
    is("torque", &turn, around, moment, 1e-3);
    // A remote load, whose moment is that about its point plus the arm.
    let (at, own) = ([10.0, 20.0, 300.0], [500.0, 0.0, -900.0]);
    let r = one(remote(at, f, own, RemoteConnection::Flexible));
    is("remote, flexible", &r, f, add(own, cross(at, f)), 1e-6);
    // Pushed on by a pin, towards the middle of the quarter.
    let pin = [60.0, 60.0, 0.0];
    let (f, m) = total(&one(LoadKind::Bearing { force: vec3(pin) }));
    same3("bearing", f, pin, norm(pin));
    // All forces go through the axis at half height.
    let off = norm(sub(m, cross([0.0, 0.0, L / 2.0], pin))) / (norm(pin) * L);
    assert!(off < 2e-3, "{off}");
}

fn remote(point: Point, force: Point, moment: Point, connection: RemoteConnection) -> LoadKind {
    LoadKind::Remote {
        point: vec3(point),
        force: vec3(force),
        moment: vec3(moment),
        mass: None,
        connection,
    }
}

/// A flange that is kept stiff: a flat ring round a tube of a shell, held at the other end, with a
/// remote load 300 mm above. The tube then bends as a beam does.
#[test]
fn a_rigid_remote_load_on_a_shell() {
    if !gmsh() {
        return;
    }
    let (r, l, t): (f64, f64, f64) = (50.0, 600.0, 2.0);
    let m = Model::new();
    let tube = format!(
        "Circle(1) = {{0,0,0, {r}, 0, 2*Pi}};
Extrude {{0,0,{l}}} {{ Curve{{1}}; }}
Circle(5) = {{0,0,{l}, {r2}, 0, 2*Pi}};
Curve Loop(5) = {{5}};
Curve Loop(6) = {{3}};
Plane Surface(5) = {{5, 6}};",
        r2 = r + 30.0
    );
    let p = m.surface("Post", &tube, t);
    m.fix(m.edges(p, |x| x[2].abs() < 1e-6), FixtureKind::Fixed);
    let ring = m.faces(p, |f| f.kind == FaceKind::Plane);
    let (at, f) = ([0.0, 0.0, l + 300.0], [200.0, 0.0, 0.0]);
    m.load(ring, remote(at, f, [0.0; 3], RemoteConnection::Rigid));
    let res = m.run();
    // The centre of the flange moves as the end of a beam with F and M = 300 F; the middle of the
    // ring is where the opposite sides meet. I = π R³ t (1 + (t/2R)²), κ about 0.53.
    let i = PI * r.powi(3) * t * (1.0 + (t / (2.0 * r)).powi(2));
    let g = E / (2.0 * (1.0 + NU));
    let u = 200.0 * l.powi(3) / (3.0 * E * i)
        + 200.0 * 300.0 * l * l / (2.0 * E * i)
        + 200.0 * l / (0.53 * g * 2.0 * PI * r * t);
    let turn = 200.0 * l * l / (2.0 * E * i) + 200.0 * 300.0 * l / (E * i);
    let side = |x: f64| nearest(&res, [x, 0.0, l]);
    let mean = 0.5 * (res.displacement[side(80.0)][0] + res.displacement[side(-80.0)][0]);
    // The feet of a real tube cannot narrow: some 0.5 % stiffer.
    near("movement of the flange", mean, u, 1.0);
    // It stays flat and turns as a whole, and so do its nodes.
    let slope = (res.displacement[side(-80.0)][2] - res.displacement[side(80.0)][2]) / 160.0;
    near("turn of the flange", slope, turn, 1.0);
    near(
        "turn of its nodes",
        thin(&res).rotation[side(80.0)][1],
        slope,
        1e-6,
    );
    let base = &res.reactions[0];
    same3("reaction", base.force, [-200.0, 0.0, 0.0], 200.0);
    same3(
        "moment",
        base.moment,
        [0.0, -200.0 * (l + 300.0), 0.0],
        200.0 * l,
    );

    // On points that are held it is refused.
    let m = Model::new();
    let p = m.surface("Post", &tube, t);
    m.fix(m.edges(p, |x| (x[2] - l).abs() < 1e-6), FixtureKind::Fixed);
    let ring = m.faces(p, |f| f.kind == FaceKind::Plane);
    m.load(ring, remote(at, f, [0.0; 3], RemoteConnection::Rigid));
    let why = m.refused();
    assert!(why.contains("faces that touch a support"), "{why}");
}

#[test]
fn loads_on_edges_and_on_the_whole_shell() {
    if !gmsh() {
        return;
    }
    // The middle of the sheet at the upper edge.
    let mid = (IN + OUT) / 2.0;
    let c = 2.0 * mid / PI;
    let one = |on: &dyn Fn(&Model, PartId) -> Target, kind: LoadKind| {
        let (m, p, _) = quarter();
        m.mesh(|s| s.curvature = Some(40));
        m.load(on(&m, p), kind);
        m.run()
    };
    let top = |m: &Model, p: PartId| m.edges(p, |x| (x[2] - L).abs() < 1e-6);
    let f = [30.0, 0.0, 80.0];
    is(
        "force on an edge",
        &one(&top, force(f)),
        f,
        cross([c, c, L], f),
        1e-3,
    );
    let around = 1000.0 / mid / (PI / 2.0);
    let g = [-around, around, 0.0];
    let turn = one(&top, torque(1000.0, [0.0; 3], [0.0, 0.0, 1.0]));
    is(
        "torque on an edge",
        &turn,
        g,
        add(cross([0.0, 0.0, L], g), [0.0, 0.0, 1000.0]),
        1e-3,
    );
    // Each of two edges gets all of it.
    let sides = |m: &Model, p: PartId| {
        m.edges(p, |x| {
            x[0].abs().min(x[1].abs()) < 1e-6 && (x[2] - 1.0).abs() > 1e-9
        })
    };
    let each = LoadKind::Force {
        direction: ForceDirection::Vector {
            force: vec3([0.0, 0.0, 10.0]),
            system: None,
        },
        distribution: ForceDistribution::PerFace,
    };
    let (f, _) = total(&one(&sides, each));
    same3("one force for each edge", f, [0.0, 0.0, 20.0], 20.0);

    // Weight and spinning: the whole volume, π/4 (OUT² − IN²) L.
    let whole = |_: &Model, _: PartId| Target::Body;
    let area = PI / 4.0 * (OUT * OUT - IN * IN);
    let first = (OUT.powi(3) - IN.powi(3)) / 3.0; // ∫ x dA = ∫ y dA
    let g = 9806.65;
    let down = LoadKind::Gravity {
        acceleration: Vec3::new(0.0, 0.0, -g),
    };
    let r = one(&whole, down);
    let w = [0.0, 0.0, -RHO * g * area * L];
    let at = [first / area, first / area, L / 2.0];
    is("weight", &r, w, cross(at, w), 1e-3);
    near("mass", thin(&r).items[0].mass, RHO * area * L, 1e-3);
    near("area", shell_of(&r).area, PI / 2.0 * mid * L, 1e-3);
    let (rpm, alpha) = (3000.0, 5000.0);
    let omega = rpm * 2.0 * PI / 60.0;
    let spin = LoadKind::Centrifugal {
        rpm,
        axis: SpinAxis::Global { axis: PartAxis::Z },
        angular_acceleration: alpha,
    };
    let r = one(&whole, spin);
    // b = ρ (ω² r − α z × r), z × (x, y) = (−y, x); the moment about Z is −ρ α ∫ r² dV.
    let (cf, sp) = (RHO * omega * omega * first * L, RHO * alpha * first * L);
    let f = [cf + sp, cf - sp, 0.0];
    let polar = PI / 8.0 * (OUT.powi(4) - IN.powi(4));
    let m = add(
        cross([0.0, 0.0, L / 2.0], f),
        [0.0, 0.0, -RHO * alpha * polar * L],
    );
    is("spinning", &r, f, m, 1e-3);
}

/// The loads on frames, about the origin. A bar 20 × 40 along X from x = 100 to 400 at z = 30.
#[test]
fn loads_on_frames() {
    if !gmsh() {
        return;
    }
    let (x0, x1, z, w, h) = (100.0, 400.0, 30.0, 20.0, 40.0);
    let made = |points_: &[Point], h: f64| {
        let m = Model::new();
        let s = m.section(
            "Bar",
            SectionShape::Rectangle {
                height: h,
                width: w,
            },
        );
        let beams = (1..points_.len() as u32)
            .map(|i| beam(i, i, i + 1, s))
            .collect();
        let f = m.frame("Bar", points_, beams);
        m.fix(points(f, &[1]), FixtureKind::Fixed);
        (m, f)
    };
    let bar = |points_: &[Point]| made(points_, h);
    let straight = [[x0, 0.0, z], [x1, 0.0, z]];
    let area = w * h;
    let g = 9806.65;
    let (m, _) = bar(&straight);
    m.load(
        Target::Body,
        LoadKind::Gravity {
            acceleration: Vec3::new(0.0, 0.0, -g),
        },
    );
    let r = m.run();
    let weight = [0.0, 0.0, -RHO * g * area * (x1 - x0)];
    let middle = [(x0 + x1) / 2.0, 0.0, z];
    is("weight", &r, weight, cross(middle, weight), 1e-6);
    near("mass", thin(&r).items[0].mass, RHO * area * (x1 - x0), 1e-9);

    // Spinning about Z: b = ρ (ω² (x, y, 0) − α (−y, x, 0)). With the depth w across (along Y) and h
    // up, ∫ y² dA = h w³/12 and ∫ y z dA = 0:
    //   F = ρ A (ω², −α, 0) ∫ x dx,   M_x = −∫ z b_y = ρ α z A ∫ x dx,   M_y = ∫ z b_x,
    //   M_z = ∫ x b_y − y b_x = −ρ α (A ∫ x² dx + L h w³/12).
    let (rpm, alpha) = (3000.0, 2000.0);
    let omega = rpm * 2.0 * PI / 60.0;
    let spin = |axis| LoadKind::Centrifugal {
        rpm,
        axis: SpinAxis::Global { axis },
        angular_acceleration: alpha,
    };
    let (m, _) = bar(&straight);
    m.load(Target::Body, spin(PartAxis::Z));
    let r = m.run();
    let (one, two) = ((x1 * x1 - x0 * x0) / 2.0, (x1.powi(3) - x0.powi(3)) / 3.0);
    let f = [omega * omega, -alpha, 0.0].map(|v| v * RHO * area * one);
    let polar = area * two + (x1 - x0) * h * w.powi(3) / 12.0;
    let moment = [-z * f[1], z * f[0], -RHO * alpha * polar];
    is("spinning", &r, f, moment, 1e-6);
    // The pull at a cut is that of everything beyond it, exactly at the nodes.
    let pull = beam_of(&r, 1).range(BeamQuantity::Pull);
    near("pull at the axis", pull.largest, f[0], 1e-6);
    // The bending at the wall: ρ A α ∫ x (x − x0) dx, and the small part of the depth.
    let arm = area * (two - x0 * one) + (x1 - x0) * h * w.powi(3) / 12.0;
    let b = beam_of(&r, 1);
    let most = |q: BeamQuantity| b.range(q).largest.max(-b.range(q).smallest);
    near(
        "bending at the wall",
        most(BeamQuantity::MomentY),
        RHO * alpha * arm,
        0.2,
    );

    // A shaft in its own axis that is speeded up: the torque is ρ α I_p L at the wall.
    let (m, _) = bar(&[[0.0; 3], [300.0, 0.0, 0.0]]);
    m.load(Target::Body, spin(PartAxis::X));
    let r = m.run();
    let ip = w * h * (w * w + h * h) / 12.0;
    is(
        "a shaft",
        &r,
        [0.0; 3],
        [-RHO * alpha * ip * 300.0, 0.0, 0.0],
        1e-6,
    );

    // Moments and forces at points and along beams.
    let corner = [[0.0; 3], [200.0, 0.0, 0.0], [200.0, 100.0, 0.0]];
    // Lower, as a beam must be 3 times as long as high; the forces do not depend on it.
    let bent = |points_: &[Point]| made(points_, 30.0);
    let (m, f) = bent(&corner);
    m.load(
        points(f, &[2, 3]),
        torque(5000.0, [9.0, 9.0, 9.0], [0.0, 3.0, 4.0]),
    );
    is("moment", &m.run(), [0.0; 3], [0.0, 3000.0, 4000.0], 1e-6);
    let (m, f) = bent(&corner);
    let v = [0.0, 0.0, -90.0];
    m.force(beams(f, &[1, 2]), v);
    // By length: 60 N on the first and 30 N on the second.
    let by_length = add(
        cross([100.0, 0.0, 0.0], [0.0, 0.0, -60.0]),
        cross([200.0, 50.0, 0.0], [0.0, 0.0, -30.0]),
    );
    is("along beams", &m.run(), v, by_length, 1e-6);
    for (on, want) in [(beams(f, &[1, 2]), -20.0), (points(f, &[2, 3]), -20.0)] {
        let (m, _) = bent(&corner);
        m.load(
            on,
            LoadKind::Force {
                direction: ForceDirection::Vector {
                    force: vec3([0.0, 0.0, -10.0]),
                    system: None,
                },
                distribution: ForceDistribution::PerFace,
            },
        );
        same3(
            "one force for each",
            total(&m.run()).0,
            [0.0, 0.0, want],
            20.0,
        );
    }

    // A beam that is fixed along its length carries nothing itself.
    let (m, f) = bent(&corner);
    m.fix(beams(f, &[1]), FixtureKind::Fixed);
    m.force(beams(f, &[1, 2]), v);
    let r = m.run();
    assert!(beam_of(&r, 1).highest_stress.von_mises < 1e-9);
    near(
        "the free one",
        beam_of(&r, 2).range(BeamQuantity::MomentZ).smallest,
        -30.0 * 50.0,
        1e-6,
    );
}

/// A strip 100 × 20 × 2 that is pulled and stretched in several ways: always the same even stress.
#[test]
fn fixtures_on_a_strip() {
    if !gmsh() {
        return;
    }
    let (l, b, t) = (100.0, 20.0, 2.0);
    let strip = || {
        let m = Model::new();
        let p = m.solid("Strip", &format!("Box(1) = {{0,0,0, {l},{b},{t}}};"));
        let top = m.face_ids(p, |f| f.normal.is_some_and(|n| n.z > 0.9));
        m.shell_of(p, &top);
        m.size(10.0);
        (m, p)
    };
    let end = |m: &Model, p, x: f64| m.edges(p, move |y| (y[0] - x).abs() < 1e-6);
    let side = |m: &Model, p| m.edges(p, |y| y[1].abs() < 1e-6);
    let even = |r: &RunResults, want: f64| {
        for v in &shell_of(r).values {
            for s in [SheetSide::Top, SheetSide::Middle, SheetSide::Bottom] {
                let s = v.stress(s);
                let other = s[1..].iter().fold(0.0_f64, |m, x| m.max(x.abs()));
                assert!(
                    (s[0] - want).abs() < 1e-6 * want && other < 1e-6 * want,
                    "{s:?}"
                );
            }
        }
    };
    // Held at one end and pulled at the other. The edges are those of the top face, but they stand
    // for the end of the sheet: nothing bends.
    let (m, p) = strip();
    m.hold(end(&m, p, 0.0), [true, false, true]);
    m.hold(end(&m, p, l), [false, false, true]);
    m.hold(side(&m, p), [false, true, false]);
    m.force(end(&m, p, l), [400.0, 0.0, 0.0]);
    let r = m.run();
    even(&r, 400.0 / (b * t));
    // Moved instead: σ = E u/l. On a roller, which does the same as holding both ends down.
    let (m, p) = strip();
    m.hold(end(&m, p, 0.0), [true, false, false]);
    m.hold(side(&m, p), [false, true, false]);
    m.fix(m.faces(p, |_| true), FixtureKind::Roller);
    m.fix(
        end(&m, p, l),
        FixtureKind::Displacement {
            x: Some(0.1),
            y: None,
            z: None,
            system: None,
        },
    );
    m.force(side(&m, p), [0.0, 1.0, 0.0]);
    let r = m.run();
    even(&r, E * 0.1 / l);
    // On springs, pushed down evenly: p/k down everywhere and no stress.
    let (m, p) = strip();
    m.hold(end(&m, p, 0.0), [true, false, false]);
    m.hold(side(&m, p), [false, true, false]);
    let all = m.faces(p, |_| true);
    m.fix(
        all.clone(),
        FixtureKind::Elastic {
            stiffness_per_area: 5.0,
        },
    );
    m.pressure(all, 0.2);
    let r = m.run();
    for u in &r.displacement {
        assert!((u[2] + 0.04).abs() < 1e-9, "{u:?}");
    }
    assert!(r.highest_von_mises() < 1e-6);
    near("springs", r.reactions[2].force[2], 0.2 * l * b, 1e-6);
}

/// A tube of a shell in its bore: a hinge lets it turn, a cylindrical fixture can press it outwards
/// or turn it.
#[test]
fn fixtures_on_a_tube() {
    if !gmsh() {
        return;
    }
    let (r, l, t): (f64, f64, f64) = (40.0, 100.0, 1.0);
    let tube = || {
        let m = Model::new();
        let script = format!(
            "Circle(1) = {{0,0,0, {r}, 0, 2*Pi}};
Extrude {{0,0,{l}}} {{ Curve{{1}}; }}"
        );
        let p = m.surface("Tube", &script, t);
        let all = m.faces(p, |_| true);
        (m, p, all)
    };
    let (m, p, all) = tube();
    m.fix(all.clone(), FixtureKind::Hinge);
    m.load(all.clone(), torque(100.0, [0.0; 3], [0.0, 0.0, 1.0]));
    let why = m.refused();
    assert!(why.contains("The part 'Tube' can turn about Z"), "{why}");
    // Stopped at one end, it twists: θ = T L/(2 G J) for an even torque, J = 2π R³ t (1 + (t/2R)²).
    m.fix(m.edges(p, |x| x[2].abs() < 1e-6), FixtureKind::Fixed);
    let res = m.run();
    let g = E / (2.0 * (1.0 + NU));
    let j = 2.0 * PI * r.powi(3) * t * (1.0 + (t / (2.0 * r)).powi(2));
    let n = nearest(&res, [r, 0.0, l]);
    near(
        "twist",
        res.displacement[n][1] / r,
        100.0 * l / (2.0 * g * j),
        0.2,
    );

    // Pressed out by 0.01, free to get shorter: σ = E u/R round it.
    let (m, p, all) = tube();
    m.fix(
        all.clone(),
        FixtureKind::Cylindrical {
            radial: Movement::Given { value: 0.01 },
            tangential: Movement::Fixed,
            axial: Movement::Free,
        },
    );
    m.hold(m.edges(p, |x| x[2].abs() < 1e-6), [false, false, true]);
    m.force(all, [0.0, 0.0, 1e-9]);
    let res = m.run();
    for v in &shell_of(&res).values {
        let vm = v.von_mises(SheetSide::Middle);
        assert!((vm / (E * 0.01 / r) - 1.0).abs() < 1e-3, "{vm}");
    }
    // Its own directions: the radial force is 2π R l p with p = σ t/R.
    let own = res.reactions[0].own.unwrap();
    let OwnReaction::Cylindrical { radial, .. } = own else {
        panic!("{own:?}");
    };
    near("radial force", radial, 2.0 * PI * l * t * E * 0.01 / r, 0.1);
}

/// A bearing load on a tube whose CAD face is its inside, up to a flange that is drawn as its bottom.
/// The nodes at the flange are where the two middles meet, beside the picked face: the forces there
/// need their lever arm, or the moment is wrong.
#[test]
fn a_bearing_load_next_to_a_flange() {
    if !gmsh() {
        return;
    }
    let script = "Circle(1) = {0,0,0, 20, 0, 2*Pi};
Extrude {0,0,30} { Curve{1}; }
Disk(9) = {0,0,0, 60};
Disk(10) = {0,0,0, 20};
BooleanDifference(11) = { Surface{9}; Delete; }{ Surface{10}; Delete; };
Coherence;";
    let m = Model::new();
    let p = m.surface("Bush", script, 8.0);
    let round = |f: &Face| f.kind == FaceKind::Cylinder;
    let flat = m.face_ids(p, |f| !round(f));
    let flange = m
        .project()
        .part(p)
        .unwrap()
        .faces
        .iter()
        .find(|f| f.id == flat[0])
        .cloned();
    let up = flange.unwrap().normal.unwrap().z > 0.0;
    m.sheet(p, |f| {
        // The flange is 8 below the plane z = 0, the wall outside the radius 20.
        f.position = Some(match (flat.contains(&f.face), up) {
            (true, true) => SurfacePosition::Top,
            (true, false) => SurfacePosition::Bottom,
            _ => SurfacePosition::Middle,
        });
    });
    m.fix(m.edges(p, |x| x[0].hypot(x[1]) > 59.0), FixtureKind::Fixed);
    m.size(6.0);
    m.load(
        m.faces(p, round),
        LoadKind::Bearing {
            force: Vec3::new(500.0, 0.0, 0.0),
        },
    );
    let r = m.run();
    let hold = &r.reactions[0];
    same3("force", hold.force, [-500.0, 0.0, 0.0], 500.0);
    // The load is even along the tube, so it acts at z = 15; the mesh shares it out a little unevenly.
    near("moment", hold.moment[1], -7500.0, 0.01);
}
