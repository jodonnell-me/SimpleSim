//! Shells against plate and shell theory and against solids.

use super::*;
use std::f64::consts::PI;

/// A flat plate in the plane z = 0.
fn plate(a: f64, b: f64) -> String {
    format!("Rectangle(1) = {{0,0,0, {a},{b}, 0}};")
}

/// The values of the shell at the node nearest to a place.
fn at(r: &RunResults, x: Point) -> Vec<&SheetValue> {
    let n = nearest(r, x);
    shell_of(r).values.iter().filter(|v| v.node == n).collect()
}

/// A square plate 1000 × 1000 × 10 on supports round its rim, with an even pressure of 0.01 MPa.
/// S. Timoshenko and S. Woinowsky-Krieger, *Theory of Plates and Shells*, 2nd ed., table 8 (to be
/// checked): w = 0.00406 q a⁴/D and M = 0.0479 q a² in the middle, which are sums of Navier's series
/// for a thin plate; they are summed here again. ν = 0.3.
#[test]
fn a_square_plate_on_supports() {
    if !gmsh() {
        return;
    }
    let (a, t, q) = (1000.0, 10.0, 0.01);
    let m = Model::new();
    let p = m.surface("Plate", &plate(a, a), t);
    let rim = m.edges(p, |_| true);
    m.hold(rim, [false, false, true]);
    // Three more to keep it from sliding in its plane.
    m.hold(m.edges(p, |x| x[1] == 0.0), [false, true, false]);
    m.hold(m.edges(p, |x| x[0] == 0.0), [true, false, false]);
    let up = m.project().part(p).unwrap().faces[0].normal.unwrap().z;
    m.pressure(m.faces(p, |_| true), q);
    let r = m.run();
    let d = E * t.powi(3) / (12.0 * (1.0 - NU * NU));
    // w = 16 q a⁴/(π⁶ D) Σ sin sin /(m n (m² + n²)²); M_x + M_y = −(1 + ν) D ∇²w, and both are equal
    // in the middle.
    let (mut w, mut bend) = (0.0, 0.0);
    for i in (1..60).step_by(2) {
        for j in (1..60).step_by(2) {
            let (i, j) = (f64::from(i), f64::from(j));
            let sign = (i * PI / 2.0).sin() * (j * PI / 2.0).sin();
            let s = i * i + j * j;
            w += sign / (i * j * s * s);
            bend += sign / (i * j * s);
        }
    }
    let w = 16.0 * q * a.powi(4) / (PI.powi(6) * d) * w;
    let bend = (1.0 + NU) / 2.0 * 16.0 * q * a * a / PI.powi(4) * bend;
    near(
        "Navier's series, movement",
        w * d / (q * a.powi(4)),
        0.00406,
        0.2,
    );
    near("Navier's series, moment", bend / (q * a * a), 0.0479, 0.2);
    // The pressure pushes on the face: against its normal.
    let middle = [a / 2.0, a / 2.0, 0.0];
    let n = nearest(&r, middle);
    // Shear adds about 0.2 % to the movement: 1.2 M/(G t)... (q a²/(κ G t) × 0.0737).
    near("movement in the middle", r.displacement[n][2] * -up, w, 0.5);
    let v = at(&r, middle)[0];
    near("moment", v.moment[0].abs(), bend, 1.0);
    near("stress", v.highest().1, 6.0 * bend / (t * t), 1.0);
    // One side is pulled and the other pushed, and both count, whichever the stress of the node is.
    let p = r.principal_stresses()[n];
    near("largest pull", p[0], 6.0 * bend / (t * t), 1.0);
    near("largest push", p[2], -6.0 * bend / (t * t), 1.0);
    near("total", r.applied_total[2] * -up, q * a * a, 1e-6);
    // Pushed on the top: the top is pressed, the bottom pulled.
    assert!(v.stress(SheetSide::Top)[0] < 0.0 && v.stress(SheetSide::Bottom)[0] > 0.0);
    println!("{} nodes, {:?}", r.mesh.nodes.len(), thin(&r).slenderness);
}

/// How far the edge effects of a tube go: 1/β, β⁴ = 3 (1 − ν²)/(R² t²).
fn beta(r: f64, t: f64) -> f64 {
    (3.0 * (1.0 - NU * NU) / (r * t).powi(2)).powf(0.25)
}

fn stiffness(t: f64) -> f64 {
    E * t.powi(3) / (12.0 * (1.0 - NU * NU))
}

/// The movement away from the axis Z at a node, against that on the other side.
fn widened(r: &RunResults, radius: f64, z: f64) -> f64 {
    let u = |x: f64| r.displacement[nearest(r, [x, 0.0, z])][0];
    0.5 * (u(radius) - u(-radius))
}

/// An open tube with pressure inside and a fixed edge. Far from it the tube widens by
/// w₀ = p R²/(E t). At the edge the solution of D w'''' + E t/R² w = p is
/// w = w₀ (1 − e^(−βz) (cos βz + sin βz)), so M_z(0) = p/(2β²) and it falls as
/// e^(−βz) (cos βz − sin βz). (Derived here; also in S. Timoshenko and S. Woinowsky-Krieger, *Theory of
/// Plates and Shells*, 2nd ed., sec. 115, to be checked.)
///
/// The bending is over a few 1/β = 11 mm, so the element size there decides: with 6, 4 and 2.5 mm the
/// moment at the edge is 5.0, 3.6 and 2.6 % low. The theory itself, for thin sheets without
/// transverse shear, is right to about t/R = 2 %.
#[test]
fn a_tube_with_a_fixed_edge() {
    if !gmsh() {
        return;
    }
    let (r, l, t, p) = (100.0, 110.0, 2.0, 0.5);
    let m = Model::new();
    let script = format!(
        "Circle(1) = {{0,0,0, {r}, 0, 2*Pi}};
Extrude {{0,0,{l}}} {{ Curve{{1}}; }}"
    );
    let part = m.surface("Tube", &script, t);
    m.fix(m.edges(part, |x| x[2].abs() < 1e-6), FixtureKind::Fixed);
    let out = m.project().part(part).unwrap().faces[0].clone();
    m.pressure_on_the_middle(m.faces(part, |_| true), -p);
    // 1/β is 11 mm, so elements of 5 mm at the edge and larger ones above it.
    let near_edge = MeshControl {
        region: MeshRegion::Box {
            min: Vec3::new(-r - 5.0, -r - 5.0, -1.0),
            max: Vec3::new(r + 5.0, r + 5.0, 25.0),
        },
        size: 5.0,
        growth: 1.3,
    };
    m.mesh(|s| {
        s.size = MeshSize::Value { size: 12.0 };
        s.controls = vec![near_edge.clone()];
    });
    let res = m.run();
    println!("{} nodes; {:?}", res.mesh.nodes.len(), out.kind);
    // The pressure pushes the tube outwards, whichever side is the top.
    let way = shell_of(&res).values[0].normal;
    let first = &shell_of(&res).values[0];
    let x = res.mesh.nodes[first.node];
    let sign = if way[0] * x[0] + way[1] * x[1] > 0.0 {
        1.0
    } else {
        -1.0
    };
    let w0 = p * r * r / (E * t) * sign;
    near("far from the edge", widened(&res, r, 60.0), w0, 0.5);
    let b = beta(r, t);
    let m0 = p / (2.0 * b * b);
    let mut worst = 0.0_f64;
    let mut worst_w = 0.0_f64;
    for v in &shell_of(&res).values {
        let z = res.mesh.nodes[v.node][2];
        if z > 30.0 {
            continue;
        }
        let e = (-b * z).exp();
        let moment = m0 * e * ((b * z).cos() - (b * z).sin());
        // Above zero pulls the top: at the edge the inside is pulled when the tube widens.
        worst = worst.max((v.moment[2].abs() - moment.abs()).abs() / m0);
        let w = w0 * (1.0 - e * ((b * z).cos() + (b * z).sin()));
        let u = res.displacement[v.node];
        let x = res.mesh.nodes[v.node];
        worst_w = worst_w.max(((u[0] * x[0] + u[1] * x[1]) / r - w).abs() / w0.abs());
    }
    println!(
        "within 30 mm: moment off by {:.2} % of M₀, movement by {:.2} %",
        100.0 * worst,
        100.0 * worst_w
    );
    assert!(worst < 0.06 && worst_w < 0.02);
    let edge = at(&res, [r, 0.0, 0.0])[0];
    near("moment at the edge", edge.moment[2].abs(), m0, 6.0);
    let stress = edge.stress(SheetSide::Top)[2]
        .abs()
        .max(edge.stress(SheetSide::Bottom)[2].abs());
    near(
        "bending stress at the edge",
        stress,
        6.0 * m0 / (t * t),
        6.0,
    );
}

/// A closed skin run without fixtures: the pressure inside balances itself, and inertia relief holds
/// the tank without any force.
fn tank(script: &str, t: f64, p: f64, size: f64) -> (Model, RunResults) {
    let m = Model::new();
    let part = m.surface("Tank", script, t);
    m.ok(Command::SetSolverSettings {
        study: m.study,
        settings: SolverSettings {
            free_parts: FreeParts::InertiaRelief,
        },
    });
    // A closed skin has the outside on top.
    m.pressure_on_the_middle(m.faces(part, |_| true), -p);
    m.size(size);
    let r = m.run();
    println!("{} nodes", r.mesh.nodes.len());
    assert!(r.checks.all_ok(), "{:?}", r.checks.lines());
    (m, r)
}

/// A tank with round ends. In the middle of the tube p R/t round it and p R/2t along it, and p R/2t in the
/// ends, away from where they meet.
#[test]
fn a_tank_with_round_ends() {
    if !gmsh() {
        return;
    }
    let (r, l, t, p) = (100.0, 200.0, 1.0, 0.8);
    let script = format!(
        "Cylinder(1) = {{0,0,0, 0,0,{l}, {r}}};
Sphere(2) = {{0,0,0, {r}}};
Sphere(3) = {{0,0,{l}, {r}}};
BooleanUnion{{ Volume{{1}}; Delete; }}{{ Volume{{2,3}}; Delete; }}
Delete {{ Volume{{:}}; }}"
    );
    let (_, res) = tank(&script, t, p, 20.0);
    let (hoop, along) = (p * r / t, p * r / (2.0 * t));
    let side = at(&res, [r, 0.0, l / 2.0])[0];
    for s in [SheetSide::Top, SheetSide::Middle, SheetSide::Bottom] {
        near("round the tube", side.stress(s)[1], hoop, 1.0);
        near("along the tube", side.stress(s)[2], along, 1.0);
    }
    let pole = at(&res, [0.0, 0.0, l + r])[0];
    near("end", pole.stress(SheetSide::Middle)[0], along, 1.0);
    near("end", pole.stress(SheetSide::Middle)[1], along, 1.0);
    let w = p * r * r / (E * t) * (1.0 - NU / 2.0);
    near("the tube widens by", widened(&res, r, l / 2.0), w, 1.0);
}

/// A tank with flat ends of the same thickness. Where they meet a moment M and a pull Q act round the edge
/// (per mm). With the tube as in
/// `a_tube_with_a_fixed_edge` and the lid as a round plate,
///
/// ```text
///   tube:  w(0) = w₀ − (β M + Q)/(2 β³ D)          turn(0) = (2 β M + Q)/(2 β² D)
///   lid:   w(R) = Q R (1 − ν)/(E t)               turn(R) = (p R³/8 − M R)/(D (1 + ν))
/// ```
///
/// This theory of thin sheets is right to about t/R = 2 %; the shell settles at +0.5 % for M and −1.1 %
/// for the bulge (elements of 10, 6 and 4 mm), which is what 0.5 % more M does.
///
/// w₀ = p R²/(E t) (1 − ν/2), Q pulls the tube inwards and the lid outwards, M bends both against the
/// bulging of the lid. In the middle the lid moves out by p R⁴ (5 + ν)/(64 D (1 + ν)) −
/// M R²/(2 D (1 + ν)) from its rim.
#[test]
fn a_tank_with_flat_ends() {
    if !gmsh() {
        return;
    }
    let (r, l, t, p) = (100.0, 80.0, 2.0, 0.1);
    let script = format!("Cylinder(1) = {{0,0,0, 0,0,{l}, {r}}};\nDelete {{ Volume{{1}}; }}");
    let (_, res) = tank(&script, t, p, 8.0);
    let (d, b) = (stiffness(t), beta(r, t));
    let w0 = p * r * r / (E * t) * (1.0 - NU / 2.0);
    // Both movements and both turns are the same: two equations for M and Q.
    //   M/(2β²D) + Q (1/(2β³D) + R (1 − ν)/(E t)) = w₀
    //   M (1/(βD) + R/(D (1 + ν))) + Q/(2β²D) = p R³/(8 D (1 + ν))
    let (a11, a12) = (
        1.0 / (2.0 * b * b * d),
        1.0 / (2.0 * b.powi(3) * d) + r * (1.0 - NU) / (E * t),
    );
    let (a21, a22) = (
        1.0 / (b * d) + r / (d * (1.0 + NU)),
        1.0 / (2.0 * b * b * d),
    );
    let (b1, b2) = (w0, p * r.powi(3) / (8.0 * d * (1.0 + NU)));
    let det = a11 * a22 - a12 * a21;
    let moment = (b1 * a22 - a12 * b2) / det;
    println!(
        "moment at the rim {moment:.3} N, of {:.3} for a fixed rim",
        p * r * r / 8.0
    );
    let rim = at(&res, [r, 0.0, l]);
    // The lid and the tube each keep their own value at the rim.
    assert_eq!(rim.len(), 2);
    for v in rim {
        let about = if v.normal[2].abs() > 0.5 { 0 } else { 2 };
        near("moment at the rim", v.moment[about].abs(), moment, 3.0);
    }
    let up = |x: Point| res.displacement[nearest(&res, x)][2];
    let bulge = up([0.0, 0.0, l]) - 0.5 * (up([r, 0.0, l]) + up([-r, 0.0, l]));
    let want = p * r.powi(4) * (5.0 + NU) / (64.0 * d * (1.0 + NU))
        - moment * r * r / (2.0 * d * (1.0 + NU));
    // Shear moves it by p R²/(4 κ G t) more.
    let shear = p * r * r / (4.0 * 5.0 / 6.0 * E / (2.0 * (1.0 + NU)) * t);
    near("the lid bulges by", bulge, want + shear, 2.0);
    let middle = at(&res, [0.0, 0.0, l])[0];
    near(
        "moment in the middle",
        middle.moment[0].abs(),
        (3.0 + NU) / 16.0 * p * r * r - moment,
        1.0,
    );
}

/// A hopper: a cone from radius 200 at the top to 80, 160 high, with a flat rim 40 wide that is fixed, and
/// pressure inside. Statics away from the edges, with α the angle between the wall and the axis:
/// N round it = p r/cos α, and along it p (r² − r₁²)/(2 r cos α), as the part below hangs from there.
#[test]
fn a_hopper_with_a_rim() {
    if !gmsh() {
        return;
    }
    let (big, small, h, t, p): (f64, f64, f64, f64, f64) = (200.0, 80.0, 160.0, 1.5, 0.05);
    let m = Model::new();
    let script = format!(
        "Point(1) = {{{small},0,0}};
Point(2) = {{{big},0,{h}}};
Point(3) = {{{},0,{h}}};
Line(1) = {{1,2}};
Line(2) = {{2,3}};
Extrude {{ {{0,0,1}}, {{0,0,0}}, 2*Pi }} {{ Curve{{1,2}}; }}",
        big + 40.0
    );
    let part = m.surface("Hopper", &script, t);
    let cone = |f: &Face| f.kind == FaceKind::Cone;
    m.fix(m.faces(part, |f| !cone(f)), FixtureKind::Fixed);
    m.pressure(m.faces(part, cone), p);
    m.mesh(|s| {
        s.size = MeshSize::Value { size: 20.0 };
        s.curvature = Some(40);
    });
    let res = m.run();
    println!("{} nodes", res.mesh.nodes.len());
    let slant = (h * h + (big - small) * (big - small)).sqrt();
    let cos = h / slant;
    let (z, x) = (h / 2.0, (big + small) / 2.0);
    let v = at(&res, [x, 0.0, z])[0];
    let r = res.mesh.nodes[v.node][0];
    // Which way the pressure pushes depends on the side that is on top.
    let sign = -v.normal[0].signum();
    near("round it", v.membrane[1] * sign, p * r / cos, 1.5);
    let s = [(big - small) / slant, 0.0, cos];
    let n = &v.membrane;
    let along = s[0] * s[0] * n[0] + s[2] * s[2] * n[2] + 2.0 * s[0] * s[2] * n[5];
    near(
        "along it",
        along * sign,
        p * (r * r - small * small) / (2.0 * r * cos),
        1.5,
    );
}

/// The bent bracket of the mesher's tests: sheet metal 2 mm thick and 40 wide, arms of 60 (along X) and 50
/// (up), inside radius 3.
fn bracket(m: &Model) -> PartId {
    let (ri, ro, t) = (3.0, 5.0, 2.0);
    let script = format!(
        "Point(1) = {{60,0,0}};
Point(2) = {{0,0,0}};
Point(3) = {{0,0,{ro}}};
Point(4) = {{-{ro},0,{ro}}};
Point(5) = {{-{ro},0,55}};
Point(6) = {{-{ri},0,55}};
Point(7) = {{-{ri},0,{ro}}};
Point(8) = {{0,0,{t}}};
Point(9) = {{60,0,{t}}};
Line(1) = {{1,2}};
Circle(2) = {{2,3,4}};
Line(3) = {{4,5}};
Line(4) = {{5,6}};
Line(5) = {{6,7}};
Circle(6) = {{7,3,8}};
Line(7) = {{8,9}};
Line(8) = {{9,1}};
Curve Loop(1) = {{1,2,3,4,5,6,7,8}};
Plane Surface(1) = {{1}};
Extrude {{0,40,0}} {{ Surface{{1}}; }}
Recursive Delete {{ Surface{{1}}; }}"
    );
    m.solid("Bracket", &script)
}

/// A bent bracket, fixed at the end of one arm and pulled at the other, against a solid with a fine
/// mesh. Whichever side of the sheet is picked, it is the same shell.
#[test]
fn a_bent_bracket_against_a_solid() {
    if !gmsh() {
        return;
    }
    let f = [30.0, 10.0, 0.0];
    let flat = |axis: usize, at: f64| {
        move |f: &Face| {
            let n = f.normal.map_or([0.0; 3], |n| n.to_array());
            n[axis].abs() > 0.9 && (f.centroid.to_array()[axis] - at).abs() < 1e-6
        }
    };
    let m = Model::new();
    let p = bracket(&m);
    m.fix(m.faces(p, flat(0, 60.0)), FixtureKind::Fixed);
    m.force(m.faces(p, flat(2, 55.0)), f);
    m.mesh(|s| {
        s.size = MeshSize::Value { size: 2.0 };
        s.element = ElementOrder::Quadratic;
    });
    let solid = m.run();
    assert!(solid.thin.is_none());
    let tip = |r: &RunResults, y: f64| r.displacement[nearest(r, [-4.0, y, 55.0])];
    let mut found = Vec::new();
    for outside in [true, false] {
        let m = Model::new();
        let p = bracket(&m);
        let (radius, z, x) = if outside {
            (5.0, 0.0, -5.0)
        } else {
            (3.0, 2.0, -3.0)
        };
        let side = m.face_ids(p, |f| match f.radius {
            Some(r) => (r - radius).abs() < 1e-6,
            None => flat(2, z)(f) || flat(0, x)(f),
        });
        assert_eq!(side.len(), 3);
        m.shell_of(p, &side);
        m.fix(
            m.edges(p, |x| (x[0] - 60.0).abs() < 1e-6),
            FixtureKind::Fixed,
        );
        m.force(m.edges(p, |x| (x[2] - 55.0).abs() < 1e-6), f);
        let r = m.run();
        println!(
            "{} nodes against {}",
            r.mesh.nodes.len(),
            solid.mesh.nodes.len()
        );
        for y in [0.0, 40.0] {
            for k in 0..2 {
                near("tip", tip(&r, y)[k], tip(&solid, y)[k], 1.0);
            }
        }
        // In the middle of the lower arm, on both sides.
        let v = at(&r, [30.0, 20.0, z])[0];
        for (side, z) in [(SheetSide::Top, 0.0), (SheetSide::Bottom, 2.0)] {
            // The top is the picked side.
            let side = match (outside, side) {
                (true, s) => s,
                (false, SheetSide::Top) => SheetSide::Bottom,
                (false, _) => SheetSide::Top,
            };
            let x = r.mesh.nodes[v.node];
            let n = nearest(&solid, [x[0], x[1], z]);
            near(
                "stress along the arm",
                v.stress(side)[0],
                solid.stress[n][0],
                2.0,
            );
        }
        found.push(tip(&r, 0.0));
    }
    near("both sides picked", found[0][0], found[1][0], 0.2);
}

/// A strip of two faces, 2 and 4 mm thick, pulled with 800 N over its width of 20: 20 and 10 MPa, with
/// both values where they meet. With their tops in one plane the middles are 1 mm apart: the pull
/// through the middle of the thin end bends the thick one by F × 1 mm.
#[test]
fn two_thicknesses_in_one_strip() {
    if !gmsh() {
        return;
    }
    for flush in [false, true] {
        let m = Model::new();
        let p = m.surface(
            "Strip",
            "Rectangle(1) = {0,0,0, 60,20, 0};
Rectangle(2) = {60,0,0, 60,20, 0};
Coherence;",
            2.0,
        );
        let thick = m.face_ids(p, |f| f.centroid.x < 60.0);
        m.sheet(p, |f| {
            if thick.contains(&f.face) {
                f.typed = Some(4.0);
            }
            if flush {
                f.position = Some(SurfacePosition::Top);
            }
        });
        m.fix(m.edges(p, |x| x[0].abs() < 1e-6), FixtureKind::Fixed);
        m.force(
            m.edges(p, |x| (x[0] - 120.0).abs() < 1e-6),
            [800.0, 0.0, 0.0],
        );
        m.size(5.0);
        let r = m.run();
        assert_eq!(thin(&r).slenderness.len(), 2);
        let both = at(&r, [60.0, 10.0, 0.0]);
        assert_eq!(both.len(), 2, "one value for each side of the step");
        for v in both {
            let want = 800.0 / 20.0;
            near("force per length", v.membrane[0], want, 3.0);
            near(
                "stress in the middle",
                v.stress(SheetSide::Middle)[0],
                want / v.thickness,
                3.0,
            );
        }
        // Away from the ends: the thin part is only pulled.
        let v = at(&r, [90.0, 10.0, 0.0])[0];
        let bend = if flush { 800.0 / 20.0 } else { 0.0 };
        within("moment in the thin part", v.moment[0], 0.0, 40.0, 0.5);
        let v = at(&r, [30.0, 10.0, 0.0])[0];
        // The middle of the thick part lies lower, or higher if the top looks down.
        within(
            "moment in the thick part",
            v.moment[0].abs(),
            bend,
            40.0,
            1.0,
        );
        if flush {
            // The pull acts above the middle: it pulls the top more.
            assert!(v.moment[0] > 0.0);
        }
    }
}

/// The same tube as the middle, the top and the bottom of its sheet, with the same pressure on its top. The
/// hoop force p × r follows from the radius of the top, where the pressure acts (owner decision 2026-12-24), the
/// movement N R/(E t) from the radius of the middle.
#[test]
fn a_surface_in_the_middle_on_top_and_at_the_bottom() {
    if !gmsh() {
        return;
    }
    let (r, l, t, p) = (50.0, 60.0, 4.0, 2.0);
    for position in [
        SurfacePosition::Middle,
        SurfacePosition::Top,
        SurfacePosition::Bottom,
    ] {
        let m = Model::new();
        let script = format!(
            "Circle(1) = {{0,0,0, {r}, 0, 2*Pi}};
Extrude {{0,0,{l}}} {{ Curve{{1}}; }}"
        );
        let part = m.surface("Tube", &script, t);
        m.position(part, position);
        m.pressure(m.faces(part, |_| true), p);
        // Held where it does nothing against getting wider: along itself and round it.
        m.fix(
            m.faces(part, |_| true),
            FixtureKind::Cylindrical {
                radial: Movement::Free,
                tangential: Movement::Fixed,
                axial: Movement::Free,
            },
        );
        m.hold(m.edges(part, |x| x[2].abs() < 1e-6), [false, false, true]);
        let settings = SolverSettings {
            free_parts: FreeParts::SoftSprings,
        };
        m.ok(Command::SetSolverSettings {
            study: m.study,
            settings,
        });
        let res = m.run();
        let v = at(&res, [r, 0.0, l / 2.0])[0];
        let sign = -v.normal[0].signum();
        let to_top = position.middle_offset(t) - SurfacePosition::Top.middle_offset(t);
        let force = p * (r + v.normal[0].signum() * to_top);
        near("hoop force", v.membrane[1] * sign, force, 0.2);
        let middle = r + v.normal[0].signum() * position.middle_offset(t);
        // Thick rings are a little stiffer: ln(b/a) for t/R.
        let ring = ((middle + t / 2.0) / (middle - t / 2.0)).ln() * middle / t;
        let w = force * middle / (E * t) / ring;
        let n = v.node;
        near("movement", res.displacement[n][0] * sign, w, 0.5);
    }
}

/// Elements with 3 nodes are a choice; on a flat plate they come close with a finer mesh.
#[test]
fn draft_elements() {
    if !gmsh() {
        return;
    }
    let run = |draft: bool| {
        let m = Model::new();
        let p = m.surface("Plate", &plate(200.0, 100.0), 2.0);
        m.fix(m.edges(p, |x| x[0].abs() < 1e-6), FixtureKind::Fixed);
        m.force(m.edges(p, |x| (x[0] - 200.0).abs() < 1e-6), [0.0, 0.0, 5.0]);
        m.mesh(|s| s.draft_shells = draft);
        m.size(8.0);
        m.run()
    };
    let (high, draft) = (run(false), run(true));
    assert_eq!(
        (high.mesh.element_name(), draft.mesh.element_name()),
        ("Tri6", "Tri3")
    );
    let tip = |r: &RunResults| r.displacement[nearest(r, [200.0, 50.0, 0.0])][2];
    near("tip", tip(&draft), tip(&high), 1.0);
    let v = at(&draft, [100.0, 50.0, 0.0])[0];
    near(
        "stress half-way",
        v.highest().1,
        6.0 * 5.0 * 100.0 / (100.0 * 4.0),
        6.0,
    );
}

/// A very thin strip, held at one end and pushed at the other. Its solution is refined, so that the
/// check of the solver holds (found in the review of #364).
#[test]
fn a_very_thin_strip_is_solved_exactly() {
    if !gmsh() {
        return;
    }
    let (l, b, t) = (200.0, 50.0, 0.01);
    let m = Model::new();
    let p = m.surface("Strip", &format!("Rectangle(1) = {{0,0,0, {l},{b}}};"), t);
    m.fix(m.edges(p, |x| x[0].abs() < 1e-6), FixtureKind::Fixed);
    m.force(m.edges(p, |x| (x[0] - l).abs() < 1e-6), [0.0, 0.0, 1e-6]);
    let r = m.try_run().unwrap();
    solved(&r);
    // Between a beam (free to curve across) and a wide plate.
    let w = 1e-6 * l.powi(3) / (3.0 * E * b * t * t * t / 12.0);
    let tip = r.displacement[nearest(&r, [l, b / 2.0, 0.0])][2];
    assert!(tip < w && tip > (1.0 - NU * NU) * w, "{tip} against {w}");
}
