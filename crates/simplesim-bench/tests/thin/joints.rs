//! Joints between sheets, sheets and solids, and beams and sheets (0.9.6, issue #366), run the way
//! the program runs them.

use super::*;
use simplesim_core::assembly::JointKind;
use simplesim_core::assembly_results::JointResult;
use simplesim_core::thin_results::{BeamForces, BeamStation};

/// The largest movement of the nodes of a part that `is` accepts, in a direction.
fn mean_moved(r: &RunResults, part: PartId, k: usize, is: impl Fn(Point) -> bool) -> f64 {
    let own = r.mesh.parts.iter().find(|p| p.keys.part == part);
    // A single part has no list.
    let own = own.map_or(0..r.mesh.nodes.len(), |p| p.nodes.clone());
    let list: Vec<f64> = own
        .filter(|n| is(r.mesh.nodes[*n]))
        .map(|n| r.displacement[n][k])
        .collect();
    assert!(!list.is_empty());
    list.iter().sum::<f64>() / list.len() as f64
}

fn only_joint(r: &RunResults) -> JointResult {
    let a = r.assembly.as_deref().unwrap();
    assert_eq!(a.joints.len(), 1);
    a.joints[0].clone()
}

/// Elements for a solid that is a reference.
fn fine(m: &Model, size: f64) {
    m.mesh(|s| {
        s.size = MeshSize::Value { size };
        s.element = ElementOrder::Quadratic;
    });
}

/// Its own size of elements for a part.
fn finer(m: &Model, part: PartId, size: f64) {
    let target = m.faces(part, |_| true);
    m.mesh(|s| {
        s.controls.push(MeshControl {
            region: MeshRegion::Target {
                target: target.clone(),
            },
            size,
            growth: 1.3,
        })
    });
}

/// A plate (100 × 60 × 4 mm, held at both short edges) and a web that stands on it (40 mm high, 3 mm
/// thick), without cross-contraction, so that beam theory is exact.
fn tee(load: Point, size: f64, web_size: f64) -> (Model, PartId, PartId) {
    let m = Model::new();
    let soft = m.material("Nu 0", E, 0.0);
    m.ok(Command::SetStudyMaterial {
        study: m.study,
        material: Some(soft),
    });
    let base = m.surface("Base", "Rectangle(1) = {-50,0,0, 100,60, 0};", 4.0);
    let web = m.surface(
        "Web",
        "Rectangle(1) = {0,0,0, 60,40, 0};
Rotate { {1,0,0}, {0,0,0}, Pi/2 } { Surface{1}; }
Rotate { {0,0,1}, {0,0,0}, Pi/2 } { Surface{1}; }
Translate { 0, 0, 2 } { Surface{1}; }",
        3.0,
    );
    m.fix(m.edges(base, |x| x[0].abs() > 49.0), FixtureKind::Fixed);
    m.force(m.edges(web, |x| x[2] > 41.9), load);
    m.size(size);
    finer(&m, web, web_size);
    (m, base, web)
}

/// Movement (mm) of the top of [`tee`] per N in X. The web as a cantilever of 40 mm; the plate, 100 mm
/// long and built in at both ends, turns under the moment in its middle on an arm of 42 mm. Each half
/// has M/2 and does not move in the middle: θ = (M/2) a/(4 E I) (1 + φ)/(1 + φ/4), φ = 12 E I/(κ G A a²)
/// (slope-deflection of a beam with shear; from memory, to be checked). `arm`: of the plate's half
/// thickness.
fn tee_moves(arm: f64) -> f64 {
    let (b, h, g) = (60.0, 40.0_f64, E / 2.0);
    let i = |t: f64| b * t.powi(3) / 12.0;
    let area = |t: f64| 5.0 / 6.0 * b * t;
    let phi = 12.0 * E * i(4.0) / (g * area(4.0) * 2500.0);
    let turn = 0.5 * (h + arm) * 50.0 / (4.0 * E * i(4.0)) * (1.0 + phi) / (1.0 + phi / 4.0);
    h.powi(3) / (3.0 * E * i(3.0)) + h / (g * area(3.0)) + (h + arm) * turn
}

#[test]
fn a_tee_bends_as_beams_do() {
    if !gmsh() {
        return;
    }
    let want = 10.0 * tee_moves(2.0);
    // Without the arm it would move 1.7 % less.
    println!("without the arm {:.6e}", 10.0 * tee_moves(0.0));
    // The third with meshes that do not match, the last with a finer plate below.
    for (size, web_size, limit) in [(12.0, 12.0, 1.0), (4.0, 4.0, 0.1), (12.0, 5.0, 1.0)] {
        let (m, _, web) = tee([10.0, 0.0, 0.0], size, web_size);
        let r = m.run();
        let j = only_joint(&r);
        near("tip", mean_moved(&r, web, 0, |x| x[2] > 41.9), want, limit);
        same3("force", j.force, [-10.0, 0.0, 0.0], 10.0);
        same3("moment", j.moment, [0.0, -400.0, 0.0], 400.0);
        assert!((j.length.unwrap() - 60.0).abs() < 1e-6 && j.area == 0.0);
        assert!((j.distance.unwrap() - 2.0).abs() < 1e-6);
        // Along the joint nothing changes, with any meshes.
        let web_top: Vec<f64> = {
            let own = r.mesh.parts.iter().find(|p| p.keys.part == web).unwrap();
            let on = own.nodes.clone().filter(|n| r.mesh.nodes[*n][2] > 41.9);
            on.map(|n| r.displacement[n][0]).collect()
        };
        let (lo, hi) =
            (web_top.iter()).fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
        println!("uneven along the web: {:.3} %", 100.0 * (hi - lo) / want);
    }
    // A pull goes through without loss.
    let (m, base, web) = tee([0.0, 0.0, 200.0], 12.0, 5.0);
    let r = m.run();
    same3("pull", only_joint(&r).force, [0.0, 0.0, -200.0], 200.0);
    let below = mean_moved(&r, base, 2, |x| x[0].abs() < 6.0);
    let top = mean_moved(&r, web, 2, |x| x[2] > 41.9);
    println!("pulled: plate {below:.5e}, web {top:.5e}");
}

/// A turn of everything together changes no force.
#[test]
fn a_rigid_turn_needs_no_force() {
    if !gmsh() {
        return;
    }
    let turned = |by: f64| {
        let (m, base, _) = tee([3.0, 5.0, 7.0], 12.0, 5.0);
        let p = m.project();
        m.ok(Command::Delete {
            id: p.fixture_cells[0].fixtures[0].id.0,
        });
        m.hold(m.edges(base, |x| x[1] < 0.1), [true; 3]);
        m.fix(
            m.edges(base, |x| x[1] > 59.9),
            FixtureKind::Displacement {
                x: None,
                y: None,
                z: Some(60.0 * by),
                system: None,
            },
        );
        let r = m.try_run().unwrap();
        solved(&r);
        r
    };
    let (still, moved) = (turned(0.0), turned(0.001));
    let (a, b) = (only_joint(&still), only_joint(&moved));
    println!("{:?}", sub(a.force, b.force));
    // Against what the plate alone would need for a movement of 0.06 mm of its edge along itself.
    let scale = E * 100.0 * 4.0 / 60.0 * 0.06;
    same3("force", b.force, a.force, scale);
    same3("moment", b.moment, a.moment, 40.0 * scale);
    for (n, x) in still.mesh.nodes.iter().enumerate() {
        let more = sub(moved.displacement[n], still.displacement[n]);
        same3("movement", more, [0.0, -0.001 * x[2], 0.001 * x[1]], 1.0);
    }
}

/// Swapping the two sides changes nothing but the sign of the forces.
#[test]
fn the_order_of_the_sides_does_not_matter() {
    if !gmsh() {
        return;
    }
    let run = |swap: bool| {
        let (m, _, web) = tee([10.0, 5.0, 20.0], 12.0, 5.0);
        let j = m.joints()[0].clone();
        if swap {
            m.ok(Command::SetSuppressed {
                id: j.id.0,
                suppressed: true,
            });
            m.ok(Command::AddJoint {
                study: m.study,
                name: "Swapped".into(),
                a: j.b,
                b: j.a,
                kind: JointKind::Bonded,
                gap_limit: None,
            });
        }
        (m.run(), web)
    };
    let ((r, web), (s, _)) = (run(false), run(true));
    let (a, b) = (only_joint(&r), only_joint(&s));
    same3("force", a.force, b.force.map(|v| -v), 20.0);
    same3("moment", a.moment, b.moment.map(|v| -v), 400.0);
    let tip = |r: &RunResults| mean_moved(r, web, 0, |x| x[2] > 41.9);
    near("tip", tip(&s), tip(&r), 1e-6);
}

/// The same T as two surfaces, as a thin solid whose faces are picked, and as a solid.
#[test]
fn a_tee_against_a_solid() {
    if !gmsh() {
        return;
    }
    let script = "Box(1) = {-50,0,-2, 100,60,4};
Box(2) = {-1.5,0,2, 3,60,40};
BooleanUnion{ Volume{1}; Delete; }{ Volume{2}; Delete; }";
    for load in [[10.0, 0.0, 0.0], [0.0, 0.0, 200.0]] {
        let k = if load[0] > 0.0 { 0 } else { 2 };
        let top = |x: Point| x[2] > 41.9;
        let steel = |m: &Model| {
            m.ok(Command::SetStudyMaterial {
                study: m.study,
                material: Some(m.project().materials[0].id),
            });
        };
        let (m, _, web) = tee(load, 5.0, 5.0);
        steel(&m);
        let two = mean_moved(&m.run(), web, k, top);

        let m = Model::new();
        let part = m.solid("Tee", script);
        let picked = m.face_ids(part, |f| {
            f.centroid.z < -1.9
                || (f.normal.is_some_and(|n| n.x > 0.9) && f.centroid.x < 2.0 && f.centroid.x > 1.0)
        });
        assert_eq!(picked.len(), 2);
        m.shell_of(part, &picked);
        m.fix(m.edges(part, |x| x[0].abs() > 49.0), FixtureKind::Fixed);
        m.force(m.edges(part, top), load);
        m.size(5.0);
        let one = mean_moved(&m.run(), part, k, top);

        let m = Model::new();
        let part = m.solid("Tee", script);
        m.fix(
            m.faces(part, |f| f.centroid.x.abs() > 49.0),
            FixtureKind::Fixed,
        );
        m.force(m.faces(part, |f| f.centroid.z > 41.9), load);
        fine(&m, 2.0);
        let solid = mean_moved(&m.run(), part, k, top);
        near("one part against two", one, two, 0.2);
        // The solid also gives way where the web meets the plate, which sheets cannot show.
        near("against the solid", two, solid, 4.0);
    }
}

/// An L of two sheets, the upright one on the edge of the flat one.
#[test]
fn a_corner_against_a_solid() {
    if !gmsh() {
        return;
    }
    let (load, tip) = ([20.0, 0.0, 10.0], |x: Point| x[2] > 41.9);
    let m = Model::new();
    let flat = m.surface("Flat", "Rectangle(1) = {0,0,0, 80,60, 0};", 4.0);
    let up = m.surface(
        "Up",
        "Rectangle(1) = {0,0,0, 60,40, 0};
Rotate { {1,0,0}, {0,0,0}, Pi/2 } { Surface{1}; }
Rotate { {0,0,1}, {0,0,0}, Pi/2 } { Surface{1}; }
Translate { 78, 0, 2 } { Surface{1}; }",
        4.0,
    );
    m.fix(m.edges(flat, |x| x[0] < 0.1), FixtureKind::Fixed);
    m.force(m.edges(up, tip), load);
    m.size(6.0);
    let r = m.run();
    println!("{}", only_joint(&r).name);
    let moved = |r: &RunResults, part| [0, 2].map(|k| mean_moved(r, part, k, tip));
    let two = moved(&r, up);
    let m = Model::new();
    let part = m.solid(
        "Ell",
        "Box(1) = {0,0,-2, 80,60,4};
Box(2) = {76,0,2, 4,60,40};
BooleanUnion{ Volume{1}; Delete; }{ Volume{2}; Delete; }",
    );
    m.fix(m.faces(part, |f| f.centroid.x < 0.1), FixtureKind::Fixed);
    m.force(m.faces(part, |f| f.centroid.z > 41.9), load);
    fine(&m, 2.5);
    let solid = moved(&m.run(), part);
    near("sideways", two[0], solid[0], 3.0);
    near("up", two[1], solid[1], 3.0);
}

/// Two strips (100 × 30 × 2 mm) that overlap by 30 mm, held at one end and pulled at the other.
/// The pull is not in one line, so they bend: with the free end nothing is unknown, and the overlap
/// is a beam of twice the thickness.
#[test]
fn a_lap_joint_bends() {
    if !gmsh() {
        return;
    }
    let pull = 100.0;
    let end = |x: Point| x[0] > 169.9;
    let script = |x: f64| format!("Rectangle(1) = {{{x},0,0, 100,30, 0}};");
    let i = |t: f64| 30.0 * t.powi(3) / 12.0;
    // The moment about the middle: F × 2 in the first strip, F × 1 in the overlap, 0 in the second.
    let (m1, m2) = (pull * 2.0 / (E * i(2.0)), pull / (E * i(4.0)));
    let want = -(m1 * 70.0 * (35.0 + 100.0) + m2 * 30.0 * (15.0 + 70.0));
    for (size, other) in [(10.0, 10.0), (10.0, 4.0), (4.0, 10.0), (5.0, 5.0)] {
        let m = Model::new();
        let soft = m.material("Nu 0", E, 0.0);
        m.ok(Command::SetStudyMaterial {
            study: m.study,
            material: Some(soft),
        });
        let a = m.surface("A", &script(0.0), 2.0);
        let b = m.surface(
            "B",
            &format!("{}\nTranslate {{0,0,2}} {{ Surface{{1}}; }}", script(70.0)),
            2.0,
        );
        m.fix(m.edges(a, |x| x[0] < 0.1), FixtureKind::Fixed);
        m.force(m.edges(b, end), [pull, 0.0, 0.0]);
        m.size(f64::max(size, other));
        finer(&m, a, size);
        finer(&m, b, other);
        let r = m.run();
        let j = only_joint(&r);
        near("area", j.area, 900.0, 1e-6);
        same3("force", j.force, [pull, 0.0, 0.0], pull);
        near("bends by", mean_moved(&r, b, 2, end), want, 3.0);
    }
}

/// A square tube (middles 60 × 40 mm, 2 mm thick, 400 mm long) welded of four plates, twisted.
#[test]
fn a_box_of_four_plates_twists() {
    if !gmsh() {
        return;
    }
    let (l, w, h, t) = (400.0, 60.0, 40.0, 2.0_f64);
    let torque = 1e5;
    // Bredt: q = T/(2 A), J = 4 A² t/s, and what each wall adds by itself, s t³/3.
    let (area, s) = (w * h, 2.0 * (w + h));
    let q = torque / (2.0 * area);
    let inertia = 4.0 * area * area * t / s + s * t.powi(3) / 3.0;
    let want = torque * 200.0 / (E / 2.6 * inertia);
    // The same as one beam.
    let m = Model::new();
    let shape = SectionShape::RectangularTube {
        height: h + t,
        width: w + t,
        wall: t,
    };
    let tube = m.section("Tube", shape);
    let f = m.frame(
        "Tube",
        &[[0.0; 3], [l, 0.0, 0.0]],
        vec![beam(1, 1, 2, tube)],
    );
    m.fix(points(f, &[1]), FixtureKind::Fixed);
    m.load(
        points(f, &[2]),
        LoadKind::Torque {
            value: torque,
            axis: Axis {
                origin: vec3([0.0; 3]),
                direction: vec3([1.0, 0.0, 0.0]),
            },
        },
    );
    let r = m.run();
    let turn = thin(&r).rotation.iter().map(|t| t[0]).fold(0.0, f64::max);
    println!("as a beam {:.5e}", turn / 2.0);
    for size in [20.0, 8.0] {
        let m = Model::new();
        let flat = |name: &str, z: f64| {
            let script = format!("Rectangle(1) = {{0,{},{z}, {l},{w}, 0}};", -w / 2.0);
            m.surface(name, &script, t)
        };
        let up = |name: &str, y: f64| {
            let script = format!(
                "Rectangle(1) = {{0,0,0, {l},{}, 0}};
Rotate {{ {{1,0,0}}, {{0,0,0}}, Pi/2 }} {{ Surface{{1}}; }}
Translate {{ 0, {y}, {} }} {{ Surface{{1}}; }}",
                h - t,
                -(h - t) / 2.0
            );
            m.surface(name, &script, t)
        };
        let (bottom, top) = (flat("Bottom", -h / 2.0), flat("Top", h / 2.0));
        let (left, right) = (up("Left", -w / 2.0), up("Right", w / 2.0));
        assert_eq!(m.joints().len(), 4);
        for (p, f) in [
            (bottom, [0.0, q * w, 0.0]),
            (top, [0.0, -q * w, 0.0]),
            (left, [0.0, 0.0, -q * h]),
            (right, [0.0, 0.0, q * h]),
        ] {
            m.fix(m.edges(p, |x| x[0] < 0.1), FixtureKind::Fixed);
            m.force(m.edges(p, |x| x[0] > l - 0.1), f);
        }
        m.size(size);
        let r = m.run();
        // The turn between x = 100 and 300 from the middles of the top and bottom.
        let turn = |x0: f64| {
            let near_x = move |x: Point| (x[0] - x0).abs() < 12.0;
            let at = |part| {
                let own = r.mesh.parts.iter().find(|p| p.keys.part == part).unwrap();
                // A line through the movements across: at x0.
                let (mut n, mut sx, mut su, mut sxx, mut sxu) = (0.0, 0.0, 0.0, 0.0, 0.0);
                for i in own.nodes.clone().filter(|i| near_x(r.mesh.nodes[*i])) {
                    let (x, u) = (r.mesh.nodes[i][0] - x0, r.displacement[i][1]);
                    n += 1.0;
                    sx += x;
                    su += u;
                    sxx += x * x;
                    sxu += x * u;
                }
                (sxx * su - sx * sxu) / (n * sxx - sx * sx)
            };
            (at(bottom) - at(top)) / h
        };
        near("twist", turn(300.0) - turn(100.0), want, 5.0);
    }
}

/// A sheet (60 mm wide, 40 mm high, 3 mm thick) that stands on a thick block.
#[test]
fn a_sheet_on_a_block() {
    if !gmsh() {
        return;
    }
    let block = "Box(1) = {-30,0,-30, 60,60,30};";
    let top = |x: Point| x[2] > 39.9;
    let below = |f: &Face| f.centroid.z < -29.9;
    let mut solids = Vec::new();
    let loads = [[10.0, 0.0, 0.0], [0.0, 1000.0, 0.0], [0.0, 0.0, 1000.0]];
    let axis = |f: Point| (0..3).find(|k| f[*k] != 0.0).unwrap();
    for load in loads {
        let m = Model::new();
        let script = format!(
            "{block}\nBox(2) = {{-1.5,0,0, 3,60,40}};
BooleanUnion{{ Volume{{1}}; Delete; }}{{ Volume{{2}}; Delete; }}"
        );
        let part = m.solid("Both", &script);
        m.fix(m.faces(part, below), FixtureKind::Fixed);
        m.force(m.faces(part, |f| f.centroid.z > 39.9), load);
        fine(&m, 3.0);
        solids.push(mean_moved(&m.run(), part, axis(load), top));
    }
    for size in [20.0, 10.0, 5.0] {
        for (load, solid) in loads.into_iter().zip(&solids) {
            let m = Model::new();
            let low = m.solid("Block", block);
            let sheet = m.surface(
                "Sheet",
                "Rectangle(1) = {0,0,0, 60,40, 0};
Rotate { {1,0,0}, {0,0,0}, Pi/2 } { Surface{1}; }
Rotate { {0,0,1}, {0,0,0}, Pi/2 } { Surface{1}; }",
                3.0,
            );
            m.fix(m.faces(low, below), FixtureKind::Fixed);
            m.force(m.edges(sheet, top), load);
            fine(&m, size);
            let r = m.run();
            let j = only_joint(&r);
            let big = norm(load);
            same3("force", j.force, load.map(|v| -v), big);
            // About the middle of the joint, (0, 30, 0): the load is at (0, 30, 40).
            let moment = [40.0 * load[1], -40.0 * load[0], 0.0];
            same3("moment", j.moment, moment, 40.0 * big);
            near(
                "against the solid",
                mean_moved(&r, sheet, axis(load), top),
                *solid,
                5.0,
            );
        }
    }
}

/// A round tube (Ø 20 × 2 mm, 100 mm high) that stands in the middle of a plate (100 × 100 × 4 mm).
#[test]
fn a_post_on_a_plate() {
    if !gmsh() {
        return;
    }
    let sides = |x: Point| x[0].abs() > 49.9;
    let loads = [[100.0, 0.0, 0.0], [0.0, 100.0, 0.0], [0.0, 0.0, -1000.0]];
    let axis = |f: Point| (0..3).find(|k| f[*k] != 0.0).unwrap();
    let mut solids = Vec::new();
    for load in loads {
        let m = Model::new();
        let part = m.solid(
            "Both",
            "Box(1) = {-50,-50,-2, 100,100,4};
Cylinder(2) = {0,0,2, 0,0,100, 10};
Cylinder(3) = {0,0,2, 0,0,100, 8};
BooleanDifference(4) = { Volume{2}; Delete; }{ Volume{3}; Delete; };
BooleanUnion{ Volume{1}; Delete; }{ Volume{4}; Delete; }",
        );
        m.fix(
            m.faces(part, |f| f.centroid.x.abs() > 49.9),
            FixtureKind::Fixed,
        );
        m.force(m.faces(part, |f| f.centroid.z > 101.9), load);
        fine(&m, 2.5);
        let r = m.run();
        solids.push(mean_moved(&r, part, axis(load), |x| x[2] > 101.9));
    }
    for size in [20.0, 10.0, 5.0, 2.5] {
        for (load, solid) in loads.into_iter().zip(&solids) {
            let m = Model::new();
            let plate = m.surface("Plate", "Rectangle(1) = {-50,-50,0, 100,100, 0};", 4.0);
            let tube = SectionShape::RoundTube {
                diameter: 20.0,
                wall: 2.0,
            };
            let s = m.section("Tube", tube);
            let at = [[0.0, 0.0, 2.0], [0.0, 0.0, 102.0]];
            let f = m.frame("Post", &at, vec![beam(1, 1, 2, s)]);
            m.fix(m.edges(plate, sides), FixtureKind::Fixed);
            m.force(points(f, &[2]), load);
            m.size(size);
            let r = m.run();
            let j = only_joint(&r);
            same3(
                "force",
                j.force,
                load.map(|v| v * if j.names[0] == "Post" { -1.0 } else { 1.0 }),
                norm(load),
            );
            let node = nearest(&r, at[1]);
            let moved = r.displacement[node][axis(load)];
            near("against the solid", moved, *solid, 5.0);
        }
    }
    // The tube as a sheet with its round edge on the plate.
    for size in [10.0, 5.0] {
        for (load, solid) in loads.into_iter().zip(&solids) {
            let m = Model::new();
            let plate = m.surface("Plate", "Rectangle(1) = {-50,-50,0, 100,100, 0};", 4.0);
            let round = "Circle(1) = {0,0,2, 9};
Extrude {0,0,100} { Curve{1}; }";
            let post = m.surface("Post", round, 2.0);
            m.fix(m.edges(plate, sides), FixtureKind::Fixed);
            m.force(m.edges(post, |x| x[2] > 101.9), load);
            m.size(size);
            let r = m.run();
            let j = only_joint(&r);
            near(
                "length",
                j.length.unwrap(),
                std::f64::consts::PI * 18.0,
                0.1,
            );
            let moved = mean_moved(&r, post, axis(load), |x| x[2] > 101.9);
            near("as a sheet", moved, *solid, 6.0);
        }
    }
}

fn nearest(r: &RunResults, x: Point) -> usize {
    let far = |n: &usize| norm(sub(r.mesh.nodes[*n], x));
    let all = 0..r.mesh.nodes.len();
    all.min_by(|a, b| far(a).total_cmp(&far(b))).unwrap()
}

/// A plate (600 × 40 × 5 mm) with a flat bar (30 × 6 mm) standing along its middle, as a cantilever:
/// the bar as a beam, as a second sheet, and by the theory of composite sections.
#[test]
fn a_stiffened_plate() {
    if !gmsh() {
        return;
    }
    let (l, b, t, h, w) = (600.0_f64, 40.0, 5.0_f64, 30.0_f64, 6.0);
    let (a1, a2) = (b * t, h * w);
    let far = 0.5 * (t + h);
    let i = b * t.powi(3) / 12.0 + w * h.powi(3) / 12.0 + a1 * a2 / (a1 + a2) * far * far;
    let want = 100.0 * l.powi(3) / (3.0 * E * i);
    let apart = 100.0 * l.powi(3) / (3.0 * E * (b * t.powi(3) / 12.0 + w * h.powi(3) / 12.0));
    println!("composite {want:.5e}, not joined {apart:.5e}");
    let end = |x: Point| x[0] > l - 0.1;
    let plate = |m: &Model| {
        let soft = m.material("Nu 0", E, 0.0);
        m.ok(Command::SetStudyMaterial {
            study: m.study,
            material: Some(soft),
        });
        let script = format!("Rectangle(1) = {{0,{},0, {l},{b}, 0}};", -b / 2.0);
        let p = m.surface("Plate", &script, t);
        m.fix(m.edges(p, |x| x[0] < 0.1), FixtureKind::Fixed);
        m.force(m.edges(p, end), [0.0, 0.0, -100.0]);
        p
    };
    for size in [40.0, 20.0, 10.0] {
        let m = Model::new();
        let p = plate(&m);
        let bar = m.section(
            "Bar",
            SectionShape::Rectangle {
                height: h,
                width: w,
            },
        );
        let f = m.frame(
            "Rib",
            &[[0.0, 0.0, far], [l, 0.0, far]],
            vec![beam(1, 1, 2, bar)],
        );
        m.fix(points(f, &[1]), FixtureKind::Fixed);
        m.size(size);
        let r = m.run();
        let j = only_joint(&r);
        println!("{} {:?} {:?}", j.name, j.length, j.distance);
        near("with a beam", -mean_moved(&r, p, 2, end), want, 1.5);
    }
    let m = Model::new();
    let p = plate(&m);
    let web = m.surface(
        "Web",
        &format!(
            "Rectangle(1) = {{0,0,0, {l},{h}, 0}};
Rotate {{ {{1,0,0}}, {{0,0,0}}, Pi/2 }} {{ Surface{{1}}; }}
Translate {{ 0, 0, {} }} {{ Surface{{1}}; }}",
            t / 2.0
        ),
        w,
    );
    m.fix(m.edges(web, |x| x[0] < 0.1), FixtureKind::Fixed);
    m.size(10.0);
    let r = m.run();
    near("with two sheets", -mean_moved(&r, p, 2, end), want, 1.0);
}

/// A torque on the post goes into the plate over the post's cross-section: its turn does not depend on
/// the mesh, as it would if one node held it.
#[test]
fn a_torque_on_a_post() {
    if !gmsh() {
        return;
    }
    let turn = |size: f64| {
        let m = Model::new();
        let plate = m.surface("Plate", "Rectangle(1) = {-50,-50,0, 100,100, 0};", 4.0);
        let bar = SectionShape::Rectangle {
            height: 20.0,
            width: 12.0,
        };
        let s = m.section("Bar", bar);
        let at = [[0.0, 0.0, 2.0], [0.0, 0.0, 102.0]];
        let f = m.frame("Post", &at, vec![beam(1, 1, 2, s)]);
        m.fix(m.edges(plate, |x| x[0].abs() > 49.9), FixtureKind::Fixed);
        m.load(points(f, &[2]), torque(1e4, [0.0; 3], [0.0, 0.0, 1.0]));
        m.size(size);
        let r = m.run();
        let j = only_joint(&r);
        let sign = if j.names[0] == "Post" { -1.0 } else { 1.0 };
        same3("moment", j.moment, [0.0, 0.0, sign * 1e4], 1e4);
        let turn = thin(&r).rotation[nearest(&r, at[0])][2];
        println!("{size}: {turn:.5e} rad");
        turn
    };
    let fine = turn(2.0);
    for size in [10.0, 5.0] {
        near("turn", turn(size), fine, 5.0);
    }
}

/// Two strips on each other (200 × 30 mm, 2 mm each), held at one end and loaded at the other: joined
/// they bend as one of 4 mm, sliding as two. A solid strip instead of the lower sheet does the same.
#[test]
fn strips_on_each_other() {
    if !gmsh() {
        return;
    }
    let (l, b, t) = (200.0_f64, 30.0, 2.0_f64);
    let end = |x: Point| x[0] > l - 0.1;
    let i = |t: f64| b * t.powi(3) / 12.0;
    for solid in [false, true] {
        for (kind, i) in [
            (JointKind::Bonded, i(2.0 * t)),
            (JointKind::Sliding, 2.0 * i(t)),
        ] {
            for up in [-1.0, 1.0] {
                let m = Model::new();
                let soft = m.material("Nu 0", E, 0.0);
                m.ok(Command::SetStudyMaterial {
                    study: m.study,
                    material: Some(soft),
                });
                let script = format!("Rectangle(1) = {{0,0,0, {l},{b}, 0}};");
                let top = m.surface("Top", &script, t);
                m.fix(m.edges(top, |x| x[0] < 0.1), FixtureKind::Fixed);
                m.force(m.edges(top, end), [0.0, 0.0, up * 5.0]);
                if solid {
                    let low = m.solid("Low", &format!("Box(1) = {{0,0,-3, {l},{b},{t}}};"));
                    m.fix(m.faces(low, |f| f.centroid.x < 0.1), FixtureKind::Fixed);
                } else {
                    let script = format!("Rectangle(1) = {{0,0,-2, {l},{b}, 0}};");
                    let low = m.surface("Low", &script, t);
                    m.fix(m.edges(low, |x| x[0] < 0.1), FixtureKind::Fixed);
                    finer(&m, low, 7.0);
                }
                let mut j = m.joints()[0].clone();
                j.kind = kind;
                m.ok(Command::UpdateJoint {
                    id: j.id,
                    name: j.name,
                    a: j.a,
                    b: j.b,
                    kind,
                    gap_limit: None,
                });
                fine(&m, 10.0);
                let r = m.run();
                let j = only_joint(&r);
                let want = up * 5.0 * l.powi(3) / (3.0 * E * i);
                println!("{kind:?} {solid} {:?}", j.pulls);
                near("tip", mean_moved(&r, top, 2, end), want, 0.2);
                near("area", j.area, l * b, 1e-6);
                if kind == JointKind::Sliding {
                    assert!(j.force[0].abs() < 1e-6 && j.force[1].abs() < 1e-6);
                    // Loaded away from the lower strip it would open.
                    assert!(up < 0.0 || j.pulls.is_some());
                }
            }
        }
    }
}

/// Two sheets on each other (120 × 40 mm, 2 mm each), both held at one end, and the other end of one of
/// them **moved** by 1 mm. The joint has more than a thousand conditions, so most of them have unknowns of
/// their own. The solver used to count the prescribed movement twice there and to say that a right answer was
/// off by three times the loads.
///
/// The references need no formula for the sheets:
/// * the sum of a run with the movement and one with the force is the run with both;
/// * the work of the forces of one run along the movements of another one is the same the other way round (E.
///   Betti; S. P. Timoshenko, J. N. Goodier, *Theory of Elasticity* — to be checked). So the force that holds
///   the end still under a load, which needs no prescribed movement, tells how far the sheets move under
///   the load's place when the end moves.
#[test]
fn a_moved_end_of_joined_sheets() {
    if !gmsh() {
        return;
    }
    let (l, b, t) = (120.0, 40.0, 2.0);
    let push = -10.0;
    for (kind, on_top) in [
        (JointKind::Bonded, false),
        (JointKind::Bonded, true),
        (JointKind::Sliding, false),
    ] {
        let run = |down: f64, push: f64| {
            let m = Model::new();
            let sheet = |z: f64| format!("Rectangle(1) = {{0,0,{z}, {l},{b}, 0}};");
            let low = m.surface("Low", &sheet(0.0), t);
            let top = m.surface("Top", &sheet(t), t);
            let j = m.joints()[0].clone();
            m.ok(Command::UpdateJoint {
                id: j.id,
                name: j.name,
                a: j.a,
                b: j.b,
                kind,
                gap_limit: None,
            });
            for p in [low, top] {
                m.fix(m.edges(p, |x| x[0] < 0.1), FixtureKind::Fixed);
            }
            let moved = if on_top { top } else { low };
            let way = FixtureKind::Displacement {
                x: None,
                y: None,
                z: Some(-down),
                system: None,
            };
            let end = m.fix(m.edges(moved, |x| x[0] > l - 0.1), way);
            m.force(m.faces(low, |_| true), [0.0, 0.0, push]);
            m.size(4.0);
            // Checks the residual and the balance of the reactions.
            let r = m.run();
            let at_end = r.reactions.iter().find(|x| x.fixture == end).unwrap();
            let holds = at_end.force[2];
            (r, low, holds)
        };
        // Next to no load: a study without one does not run.
        let tiny = 1e-9;
        let (moved, low, _) = run(1.0, -tiny);
        let (pushed, _, holds) = run(0.0, push);
        let (both, _, _) = run(1.0, push);
        let size = both.displacement.iter().map(|u| norm(*u));
        let size = size.fold(0.0, f64::max);
        for ((a, b), c) in
            (moved.displacement.iter().zip(&pushed.displacement)).zip(&both.displacement)
        {
            let sum = std::array::from_fn(|k| a[k] + b[k]);
            same3("the sum", sum, *c, size);
        }
        // The mean movement of the face under the load.
        let faces = &moved.mesh.shells;
        let part = moved.mesh.parts.iter().find(|p| p.keys.part == low);
        let own = part.unwrap().nodes.clone();
        let (mut area, mut sum) = (0.0, 0.0);
        for (tri, mid) in (faces.tris.iter().zip(&faces.tri_mid)).filter(|t| own.contains(&t.0[0]))
        {
            let [p, q, s] = tri.map(|n| moved.mesh.nodes[n]);
            let (u, v) = (sub(q, p), sub(s, p));
            let a = 0.5 * (u[0] * v[1] - u[1] * v[0]).abs();
            area += a;
            // Exact for the elements with six nodes.
            sum += a / 3.0 * mid.iter().map(|n| moved.displacement[*n][2]).sum::<f64>();
        }
        near("area", area, l * b, 1e-6);
        // Forces of the first run along the movements of the second: only at places that do not move there.
        // The other way: the load, and the force that holds the end, along −1.
        within("work", push * sum / area, holds, push, 1e-3);
    }
}

/// A frame of square tubes (320 × 220 mm outside, 20 × 20 × 2 mm) with a sheet of 3 mm on it.
#[test]
fn a_frame_with_a_cover() {
    if !gmsh() {
        return;
    }
    let shape = SectionShape::RectangularTube {
        height: 20.0,
        width: 20.0,
        wall: 2.0,
    };
    for covered in [false, true] {
        let m = Model::new();
        let mut script = String::from(
            "Box(1) = {-160,-110,-10, 320,220,20};
Box(2) = {-140,-90,-10, 280,180,20};
Box(3) = {-158,-108,-8, 316,216,16};
Box(4) = {-142,-92,-8, 284,184,16};
BooleanDifference(5) = { Volume{1}; Delete; }{ Volume{2}; Delete; };
BooleanDifference(6) = { Volume{3}; Delete; }{ Volume{4}; Delete; };
BooleanDifference(7) = { Volume{5}; Delete; }{ Volume{6}; Delete; };\n",
        );
        if covered {
            script += "Box(8) = {-160,-110,10, 320,220,3};
BooleanUnion{ Volume{7}; Delete; }{ Volume{8}; Delete; }";
        }
        let part = m.solid("Both", &script);
        m.fix(m.faces(part, |f| f.centroid.x < -159.9), FixtureKind::Fixed);
        let side = |f: &Face| f.centroid.y > 109.9 && f.centroid.z.abs() < 3.0;
        m.force(m.faces(part, side), [0.0, 0.0, -400.0]);
        fine(&m, 6.0);
        let r = m.run();
        let corner =
            |y: f64| move |x: Point| x[0] > 145.0 && (x[1] - y).abs() < 15.0 && x[2].abs() < 10.1;
        let solid = [100.0, -100.0].map(|y| mean_moved(&r, part, 2, corner(y)));

        let m = Model::new();
        let s = m.section("Tube", shape);
        let at = [
            [-150.0, -100.0, 0.0],
            [150.0, -100.0, 0.0],
            [150.0, 100.0, 0.0],
            [-150.0, 100.0, 0.0],
        ];
        let list = vec![
            beam(1, 1, 2, s),
            beam(2, 2, 3, s),
            beam(3, 3, 4, s),
            beam(4, 4, 1, s),
        ];
        let f = m.frame("Frame", &at, list);
        m.fix(beams(f, &[4]), FixtureKind::Fixed);
        m.force(beams(f, &[3]), [0.0, 0.0, -400.0]);
        if covered {
            let cover = m.surface("Cover", "Rectangle(1) = {-160,-110,11.5, 320,220, 0};", 3.0);
            m.fix(m.edges(cover, |x| x[0] < -159.9), FixtureKind::Fixed);
        }
        m.size(15.0);
        let r = m.run();
        if covered {
            println!(
                "{:?}",
                m.joints()
                    .iter()
                    .map(|j| (&j.name, j.facts))
                    .collect::<Vec<_>>()
            );
        }
        let got = [2, 1].map(|p: usize| r.displacement[nearest(&r, at[p])][2]);
        println!("covered {covered}: frame {got:?}, solid {solid:?}");
        // The corners of thin tubes give way more than beams that meet in a point: without the cover
        // the frame moves 15 % less than the solid already. The cover must not make that worse.
        for (a, b) in got.into_iter().zip(solid) {
            within("corner", a, b, solid[0], if covered { 12.0 } else { 16.0 });
        }
    }
}

/// What the results say about a joint: the area round it, the stress away from it, the notes.
#[test]
fn the_results_name_the_joint() {
    if !gmsh() {
        return;
    }
    let (m, base, web) = tee([10.0, 0.0, 0.0], 5.0, 5.0);
    let r = m.run();
    let a = r.assembly.as_deref().unwrap();
    let j = only_joint(&r);
    assert_eq!(
        j.items,
        [web, base].map(simplesim_core::assembly::StudyItem::Part)
    );
    assert_eq!(j.names, ["Web", "Base"]);
    let area = &a.unreliable[0];
    assert!(area.elements.is_empty() && !area.shells.is_empty());
    assert!(area.text.contains(&j.name));
    for e in &area.shells {
        for n in r.mesh.shells.nodes_of(*e) {
            assert!(a.unreliable_nodes[n]);
            assert_eq!(a.areas_at(&r.mesh, n).len(), 1);
        }
    }
    assert!((r.mesh.notes.iter()).any(|n| n.contains(&j.name) && n.contains("less exact")));
    for (part, volume) in [(base, 24_000.0), (web, 7200.0)] {
        near("volume", a.part(part).unwrap().volume, volume, 1e-6);
        let i = thin(&r)
            .items
            .iter()
            .find(|i| i.name == a.part(part).unwrap().name)
            .unwrap();
        let (all, away) = (
            i.highest_stress.unwrap(),
            i.highest_stress_elsewhere.unwrap(),
        );
        assert!(away.value <= all.value && away.value > 0.0);
        near(
            "the same",
            a.part(part)
                .unwrap()
                .highest_stress_elsewhere
                .unwrap()
                .value,
            away.value,
            1e-9,
        );
    }
}

/// A pull on the web of the T without any fixture speeds both plates up together: the joint passes on
/// what the lower plate needs, its share of the volume. Without the joint it is refused.
#[test]
fn joined_sheets_without_fixtures() {
    if !gmsh() {
        return;
    }
    let (m, _, _) = tee([0.0, 0.0, 200.0], 12.0, 5.0);
    let p = m.project();
    m.ok(Command::Delete {
        id: p.fixture_cells[0].fixtures[0].id.0,
    });
    m.ok(Command::SetSolverSettings {
        study: m.study,
        settings: SolverSettings {
            free_parts: FreeParts::InertiaRelief,
        },
    });
    let j = only_joint(&m.run());
    let want = -200.0 * 24_000.0 / (24_000.0 + 7200.0);
    // The accelerations come from the loads of the elements, whose volume is right to 1e-7.
    near("speeds up", j.force[2], want, 1e-4);
    m.ok(Command::SetSuppressed {
        id: m.joints()[0].id.0,
        suppressed: true,
    });
    let why = m.refused();
    assert!(why.contains("not all joined to each other"), "{why}");
}

/// Another thickness moves the middle, and with it the joint: the program looks for the joints again,
/// and refuses the old ones if nobody did.
#[test]
fn a_new_thickness_is_a_new_distance() {
    if !gmsh() {
        return;
    }
    let (m, base, web) = tee([10.0, 0.0, 0.0], 12.0, 12.0);
    let old = m.joints()[0].clone();
    let shell = |t: f64| {
        let p = m.project();
        let mut s = p.part(base).unwrap().shell.clone().unwrap();
        s.faces.iter_mut().for_each(|f| f.typed = Some(t));
        Command::SetPartShell {
            part: base,
            faces: s.faces,
            edges: s.edges,
        }
    };
    let thinner = shell(3.99);
    m.s.borrow_mut().apply(thinner).unwrap();
    let why = m.refused();
    assert!(why.contains("Find the joints again"), "{why}");
    m.ok(shell(3.98));
    let new = m.joints()[0].clone();
    assert_eq!((old.id, m.joints().len()), (new.id, 1));
    assert!((new.facts.unwrap().gap - 0.01).abs() < 1e-6);
    assert!(mean_moved(&m.run(), web, 0, |x| x[2] > 41.9) > 0.0);
    // Too thin to touch any more.
    m.ok(shell(3.0));
    assert!(m.joints().is_empty());
    let why = m.refused();
    assert!(why.contains("is not held or joined"), "{why}");
}

/// Two tubes, the end of one in the other: pulled, twisted and bent, with draft elements too.
#[test]
fn a_sleeve_on_a_tube() {
    if !gmsh() {
        return;
    }
    let pi = std::f64::consts::PI;
    let tube = |x: f64, r: f64| {
        format!(
            "Circle(1) = {{0,0,0, {r}}};
Rotate {{ {{0,1,0}}, {{0,0,0}}, Pi/2 }} {{ Curve{{1}}; }}
Extrude {{100,0,0}} {{ Curve{{1}}; }}
Translate {{ {x}, 0, 0 }} {{ Surface{{1}}; }}"
        )
    };
    for (draft, size) in [(false, 10.0), (false, 5.0), (true, 4.0)] {
        for pull in [true, false] {
            let m = Model::new();
            let a = m.surface("Inner", &tube(0.0, 20.0), 2.0);
            let b = m.surface("Outer", &tube(70.0, 22.0), 2.0);
            m.fix(m.edges(a, |x| x[0] < 0.1), FixtureKind::Fixed);
            let end = m.edges(b, |x| x[0] > 169.9);
            if pull {
                m.force(end, [1000.0, 0.0, 0.0]);
            } else {
                m.load(end, torque(1e5, [0.0; 3], [1.0, 0.0, 0.0]));
            }
            m.size(size);
            m.mesh(|s| s.draft_shells = draft);
            let r = m.run();
            let j = only_joint(&r);
            // Measured on the middle of one of them.
            near("area", j.area, 2.0 * pi * 21.0 * 30.0, 5.0);
            println!("{draft} {size} {} {:?} {:?}", j.area, j.force, j.moment);
            // Thin walls: each tube over its own length, both together over the overlap.
            let load = if pull { 1000.0 } else { 1e5 };
            let stiff = |r: f64| match pull {
                true => E * 2.0 * pi * r * 2.0,
                false => E / 2.6 * 2.0 * pi * r.powi(3) * 2.0,
            };
            let (p, q) = (stiff(20.0), stiff(22.0));
            let want = load * (70.0 / p + 30.0 / (p + q) + 70.0 / q);
            let got = if pull {
                mean_moved(&r, b, 0, |x| x[0] > 169.9)
            } else {
                let turned = thin(&r).rotation.iter().zip(&r.mesh.nodes);
                let at_end: Vec<f64> = turned
                    .filter(|(_, x)| x[0] > 169.9)
                    .map(|(t, _)| t[0])
                    .collect();
                at_end.iter().sum::<f64>() / at_end.len() as f64
            };
            // Pulled, the step between the tubes bends them too, which thin-wall theory leaves out.
            let (what, limit) = if pull {
                ("stretch", 3.0)
            } else {
                ("twist", 0.5)
            };
            near(what, got, want, limit);
        }
    }
}

/// One side of a joint 15 to 20 times as fine as the other, both ways, on edges, faces, beams and a solid:
/// the conditions stay small (a joint with one of more than 1000 nodes is refused) and the movement is that of
/// even meshes.
#[test]
fn a_very_fine_side() {
    if !gmsh() {
        return;
    }
    let tip = |r: &RunResults, part| mean_moved(r, part, 2, |x| x[0] > 119.9);
    // Two strips on each other, one of them sheet or solid; a web below; a bar along it.
    for kind in ["sheets", "solid", "web", "web on solid", "bar"] {
        let run = |fine_top: Option<bool>| {
            let m = Model::new();
            let top = m.surface("Top", "Rectangle(1) = {0,0,0, 120,40, 0};", 2.0);
            m.fix(m.edges(top, |x| x[0] < 1e-6), FixtureKind::Fixed);
            m.force(m.edges(top, |x| x[0] > 119.9), [0.0, 0.0, -10.0]);
            let upright = "Rectangle(1) = {0,0,0, 120,20, 0};
Rotate { {1,0,0}, {0,0,0}, -Pi/2 } { Surface{1}; }";
            let mut low = None;
            match kind {
                "sheets" => {
                    low = Some(m.surface("Low", "Rectangle(1) = {0,0,-2, 120,40, 0};", 2.0))
                }
                "solid" => low = Some(m.solid("Low", "Box(1) = {0,0,-5, 120,40,4};")),
                "web" => {
                    let at = format!("{upright}\nTranslate {{0,20,-1}} {{ Surface{{1}}; }}");
                    low = Some(m.surface("Low", &at, 2.0));
                }
                "web on solid" => {
                    // The top is the sheet that stands on the narrow side of a block.
                    low = Some(m.solid("Low", "Box(1) = {-10,-10,-10, 10,60,20};"));
                }
                _ => {
                    let s = m.section(
                        "Bar",
                        SectionShape::Rectangle {
                            height: 10.0,
                            width: 4.0,
                        },
                    );
                    let f = m.frame(
                        "Bar",
                        &[[0.0, 20.0, -6.0], [120.0, 20.0, -6.0]],
                        vec![beam(1, 1, 2, s)],
                    );
                    m.fix(points(f, &[1]), FixtureKind::Fixed);
                }
            }
            if let Some(low) = low {
                let is_solid = kind.contains("solid");
                if is_solid {
                    m.fix(
                        m.faces(low, |f| {
                            f.centroid.x < -9.9 || f.centroid.x < 1e-6 && kind == "solid"
                        }),
                        FixtureKind::Fixed,
                    );
                } else {
                    m.fix(m.edges(low, |x| x[0] < 1e-6), FixtureKind::Fixed);
                }
            }
            if kind == "web on solid" {
                let p = m.project();
                m.ok(Command::Delete {
                    id: p.fixture_cells[0].fixtures[0].id.0,
                });
            }
            fine(&m, if fine_top.is_some() { 30.0 } else { 6.0 });
            match (fine_top, low) {
                (Some(false), Some(low)) => finer(&m, low, 2.0),
                (Some(_), _) => finer(&m, top, 2.0),
                _ => {}
            }
            let r = m.run();
            assert_eq!(only_joint(&r).names.len(), 2);
            println!(
                "{kind} {fine_top:?}: {:.5e}, {} nodes",
                tip(&r, top),
                r.mesh.nodes.len()
            );
            tip(&r, top)
        };
        let even = run(None);
        for fine_top in [true, false] {
            if kind != "bar" || fine_top {
                near(kind, run(Some(fine_top)), even, 3.0);
            }
        }
    }
}

/// The forces along a bar that stands along a plate, the cantilever of [`a_stiffened_plate`]. The joint acts on
/// the nodes of the bar, so its forces go in steps, and both sides of every step are in the results. The bar has 96
/// elements, or more if it is drawn as several beams in one line, also where those of the plate are far longer: the
/// joint used to pull and push from node to node then (fixture 115 N for 2317 N, draft elements of 40 mm).
#[test]
fn the_forces_along_a_stiffener() {
    use simplesim_core::thin_results::BeamQuantity;
    if !gmsh() {
        return;
    }
    let (l, b, t, h, w) = (600.0_f64, 40.0, 5.0_f64, 30.0_f64, 6.0);
    let (a1, a2, f) = (b * t, h * w, 100.0);
    let far = 0.5 * (t + h);
    let i = b * t.powi(3) / 12.0 + w * h.powi(3) / 12.0 + a1 * a2 / (a1 + a2) * far * far;
    // Theory of composite sections: the pull of the bar and its bending moment are shares of the moment
    // F (l - x) of both.
    let theory = |x: f64| {
        let bent = f * (l - x) / i;
        [
            bent * a2 * far * a1 / (a1 + a2),
            bent * w * h.powi(3) / 12.0,
        ]
    };
    let [top, moment_top] = theory(0.0);
    let mut all_moves = Vec::new();
    let meshes = [(false, 25.0), (false, 5.0), (true, 40.0), (true, 20.0)];
    let cases = meshes
        .into_iter()
        .flat_map(|m| [1_u32, 2, 4].map(|n| (n, m)));
    for (count, (draft, size)) in cases {
        // Limits in % of the highest: pull and bending moment at a node, moment inside an element. And
        // how uneven the force per length of the joint may be.
        let (pull_at_node, bent_at_node, bent_inside, uneven) = if draft {
            (1.5, 3.5, 1.8, 0.5)
        } else {
            (1.0, 1.6, 1.0, 0.2)
        };
        let m = Model::new();
        let soft = m.material("Nu 0", E, 0.0);
        m.ok(Command::SetStudyMaterial {
            study: m.study,
            material: Some(soft),
        });
        let script = format!("Rectangle(1) = {{0,{},0, {l},{b}, 0}};", -b / 2.0);
        let p = m.surface("Plate", &script, t);
        m.fix(m.edges(p, |x| x[0] < 0.1), FixtureKind::Fixed);
        m.force(m.edges(p, |x| x[0] > l - 0.1), [0.0, 0.0, -f]);
        let shape = SectionShape::Rectangle {
            height: h,
            width: w,
        };
        let bar = m.section("Bar", shape);
        let long = l / f64::from(count);
        let at: Vec<Point> = (0..=count)
            .map(|i| [long * f64::from(i), 0.0, far])
            .collect();
        let row = (1..=count).map(|i| beam(i, i, i + 1, bar)).collect();
        let rib = m.frame("Rib", &at, row);
        m.fix(points(rib, &[1]), FixtureKind::Fixed);
        m.size(size);
        m.mesh(|s| s.draft_shells = draft);
        let r = m.run();
        let j = only_joint(&r);
        let row = &thin(&r).frames[0].beams;
        // All stations with their distance from the fixture.
        let s: Vec<BeamStation> = (row.iter())
            .flat_map(|b| {
                b.stations.iter().map(|s| BeamStation {
                    at: b.start[0] + s.at,
                    ..*s
                })
            })
            .collect();
        let name = format!("{count} beams, draft {draft}, {size} mm");
        assert!(s.windows(2).all(|w| w[0].at < w[1].at + 1e-9));
        // Nothing acts at the free end, and the fixture takes all that the joint gives.
        let end = s.last().unwrap();
        for (i, v) in end.forces.list().into_iter().enumerate() {
            let scale = if i < 3 { top } else { moment_top };
            assert!(v.abs() < 1e-6 * scale, "{i}: {v}");
        }
        near("at the fixture", s[0].forces.pull, j.force[0].abs(), 1e-6);
        // Inside an element nothing acts on the bar but at its ends: the pull stays, and the moment
        // follows the shear. All of the joint's force is in the steps.
        let mut steps = 0.0;
        let moment = |x: &BeamStation| -x.forces.moment_z;
        for w in s.windows(2) {
            let (a, b) = (&w[0], &w[1]);
            if b.at - a.at < 1e-9 {
                steps += b.forces.pull - a.forces.pull;
                continue;
            }
            near("pull", b.forces.pull, a.forces.pull, 1e-6);
            let fall = moment(a) - moment(b);
            let want = -a.forces.shear_y * (b.at - a.at);
            assert!((fall - want).abs() < 1e-6 * moment_top, "{fall} {want}");
            // In the middle of an element both are those of the theory, away from the ends.
            let inside = |x: &BeamStation| x.at > h && x.at < l - h;
            if !inside(a) || !inside(b) {
                continue;
            }
            if a.node.is_none() || b.node.is_none() {
                let mid = if a.node.is_none() { a } else { b };
                let [pull, bent] = theory(mid.at);
                within("pull", mid.forces.pull, pull, top, 1.0);
                within("moment", moment(mid), bent, moment_top, bent_inside);
            }
        }
        near("steps", -steps, j.force[0].abs(), 1e-6);
        // At a node each side is off by half a step.
        let worst = [0, 1].map(|k| {
            let off = |x: &BeamStation| {
                let is = [x.forces.pull, moment(x)][k];
                100.0 * (is - theory(x.at)[k]).abs() / [top, moment_top][k]
            };
            let away = |x: &&BeamStation| x.node.is_some() && x.at > h && x.at < l - h;
            s.iter().filter(away).map(off).fold(0.0, f64::max)
        });
        // At the fixture too, where the plate and the bar do not bend as one.
        let highest = [0, 1].map(|k| {
            let all = s.iter().map(|x| [x.forces.pull, moment(x)][k]);
            let highest = all.fold(0.0, f64::max);
            100.0 * (highest / [top, moment_top][k] - 1.0)
        });
        // The force per length of the joint is even: no pushing back and forth from node to node.
        let flow: Vec<f64> = (s.windows(2))
            .filter(|w| w[1].at - w[0].at < 1e-9 && w[0].at > h && w[0].at < l - h)
            .map(|w| (w[0].forces.pull - w[1].forces.pull) * f64::from(96 * count) / top)
            .collect();
        let even = flow.iter().map(|q| (q - 1.0).abs()).fold(0.0, f64::max);
        let moves = -mean_moved(&r, p, 2, |x| x[0] > l - 0.1);
        println!(
            "| {name} | {:.0} N | {:.1}, {:.1} % | {:.2}, {:.2} % | {even:.2} | {moves:.5} |",
            s[0].forces.pull, highest[0], highest[1], worst[0], worst[1]
        );
        assert!(
            worst[0] < pull_at_node && worst[1] < bent_at_node,
            "{name}: {worst:?}"
        );
        assert!(
            highest[0].abs() < 1.5 && highest[1].abs() < 3.0,
            "{name}: {highest:?}"
        );
        assert!(flow.len() > 80 && even < uneven, "{name}: {even}");
        all_moves.push(moves);
        // The range counts both sides.
        for b in row {
            let pulls = || b.stations.iter().map(|x| x.forces.pull);
            let range = b.range(BeamQuantity::Pull);
            assert_eq!(range.largest, pulls().fold(f64::NEG_INFINITY, f64::max));
            assert_eq!(range.smallest, pulls().fold(f64::INFINITY, f64::min));
        }
    }
    // The movement does not depend on how the bar is drawn, nor on the mesh.
    let finest = all_moves[5];
    for moves in all_moves {
        near("moves", moves, finest, 0.4);
    }
}

/// The same joint on other shapes: a short bar on elements as long as half of it, a bar that goes on beyond the
/// sheet, one on a curved sheet, and one over elements of very different sizes. Drawn as one beam it moves and
/// carries as when it is drawn as four, with four times the elements.
#[test]
fn a_bar_along_other_sheets() {
    if !gmsh() {
        return;
    }
    let (b, t, h) = (40.0, 5.0, 30.0);
    let far = 0.5 * (t + h);
    let flat = |l: f64| format!("Rectangle(1) = {{0,{},0, {l},{b}, 0}};", -b / 2.0);
    let round = "Circle(1) = {0,0,0, 100, -0.3, 0.3}; Extrude {0,0,600} { Curve{1}; }";
    for (name, script, l, long, fine) in [
        ("short", flat(100.0), 100.0, 100.0, false),
        ("beyond", flat(600.0), 600.0, 660.0, false),
        ("curved", round.to_string(), 600.0, 600.0, false),
        ("uneven", flat(600.0), 600.0, 600.0, true),
    ] {
        // Along Z on the curved sheet, along X on the others.
        let k = if name == "curved" { 2 } else { 0 };
        for (draft, size) in [(false, 40.0), (true, 40.0), (false, 10.0), (true, 10.0)] {
            let run = |count: u32| {
                let m = Model::new();
                let p = m.surface("Sheet", &script, t);
                m.fix(m.edges(p, |x| x[k] < 0.1), FixtureKind::Fixed);
                let across: Point = std::array::from_fn(|i| if i == 2 - k { -100.0 } else { 0.0 });
                m.force(m.edges(p, |x| x[k] > l - 0.1), across);
                let shape = SectionShape::Rectangle {
                    height: h,
                    width: 6.0,
                };
                let bar = m.section("Bar", shape);
                let at: Vec<Point> = (0..=count)
                    .map(|i| {
                        let s = long * f64::from(i) / f64::from(count);
                        if k == 2 {
                            [100.0 + far, 0.0, s]
                        } else {
                            [s, 0.0, far]
                        }
                    })
                    .collect();
                let row = (1..=count).map(|i| beam(i, i, i + 1, bar)).collect();
                let rib = m.frame("Rib", &at, row);
                m.fix(points(rib, &[1]), FixtureKind::Fixed);
                m.size(size);
                m.mesh(|s| {
                    s.draft_shells = draft;
                    if fine {
                        s.controls = vec![MeshControl {
                            region: MeshRegion::Box {
                                min: Vec3::new(280.0, -30.0, -1.0),
                                max: Vec3::new(320.0, 30.0, 1.0),
                            },
                            size: 2.0,
                            growth: 1.3,
                        }];
                    }
                });
                let r = m.run();
                let moves = norm(r.displacement[nearest(&r, at[count as usize])]);
                let row = &thin(&r).frames[0].beams;
                let all = || row.iter().flat_map(|b| &b.stations).map(|s| s.forces);
                let pull = all().map(|f| f.pull.abs()).fold(0.0, f64::max);
                let bent = |f: BeamForces| f.moment_y.hypot(f.moment_z);
                [moves, pull, all().map(bent).fold(0.0, f64::max)]
            };
            let [one, four] = [1, 4].map(run);
            println!("| {name} | {draft} | {size} | {one:.5?} | {four:.5?} |");
            for (is, want, limit) in [
                (one[0], four[0], 0.2),
                (one[1], four[1], 1.0),
                (one[2], four[2], 3.0),
            ] {
                near(name, is, want, limit);
            }
        }
    }
}
