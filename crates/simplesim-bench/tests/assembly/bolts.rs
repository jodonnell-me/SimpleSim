//! Bolts (issue #343).

use super::*;
use simplesim_core::assembly::{Bolt, BoltEnd, BoltSize, BoltStrength, Tightening};
use std::f64::consts::PI;

const STEEL: (f64, f64) = (210_000.0, 0.3);

/// The round edge of a part with its middle at `at` and this radius.
fn edge(m: &Model, part: usize, at: Point, radius: f64) -> Target {
    let p = &m.p.parts[part];
    let is = |e: &&PartEdge| {
        e.circle.is_some_and(|c| {
            norm(sub(c.centre.to_array(), at)) < 1e-6 && (c.radius - radius).abs() < 1e-6
        })
    };
    let edges: Vec<PartEdgeId> = p.edges.iter().filter(is).map(|e| e.id).collect();
    assert!(!edges.is_empty(), "no such edge");
    Target::PartEdges { part: p.id, edges }
}

/// An 8 mm bolt with a 14 mm head, of the steel of the model.
fn bolt(m: &Model, head: Target, end: BoltEnd, force: f64) -> ConnectorKind {
    ConnectorKind::Bolt(Bolt {
        head,
        end,
        size: BoltSize::Custom {
            diameter: 8.0,
            head_diameter: Some(14.0),
            stress_area: None,
        },
        strength: BoltStrength::Material {
            material: m.p.materials[0].id,
        },
        tightening: Tightening::Force { force },
    })
}

/// Two plates 60 × 60 × 10 on each other (z = 0…10…20) with four through holes of 9 mm.
fn plates(kind: JointKind) -> (Model, Vec<[f64; 2]>) {
    let at = vec![[15.0, 15.0], [45.0, 15.0], [15.0, 45.0], [45.0, 45.0]];
    let plate = |z: f64| {
        at.iter().fold(
            Solid::cuboid([0.0, 0.0, z], [60.0, 60.0, 10.0]),
            |s, [x, y]| s.cut(Solid::cylinder([*x, *y, z], [0.0, 0.0, 10.0], 4.5)),
        )
    };
    let mut m = Model::new(&[plate(0.0), plate(10.0)]);
    m.all_joints(kind);
    (m, at)
}

fn bolt_all(m: &mut Model, at: &[[f64; 2]], forces: &[f64]) {
    for ([x, y], f) in at.iter().zip(forces) {
        let head = edge(m, 1, [*x, *y, 20.0], 4.5);
        let nut = edge(m, 0, [*x, *y, 0.0], 4.5);
        let kind = bolt(m, head, BoltEnd::Nut { edge: nut }, *f);
        m.connect(kind);
    }
}

/// Tightening alone gives exactly the typed force in every bolt, however the bolts and the
/// plates influence each other: that is what the typed force means. The joint carries their
/// sum (statics), and the fixtures nothing.
#[test]
fn tightening_alone_gives_the_typed_force_in_every_bolt() {
    if !gmsh() {
        return;
    }
    let forces = [10_000.0, 14_000.0, 6_000.0, 0.0];
    for (kind, element) in [
        (JointKind::Sliding, ElementOrder::Linear),
        (JointKind::Sliding, ElementOrder::Quadratic),
        (JointKind::Bonded, ElementOrder::Quadratic),
    ] {
        let (mut m, at) = plates(kind);
        bolt_all(&mut m, &at, &forces);
        // The bolts stop the plates from sliding.
        m.fix(m.plane(0, 0, 0.0), FixtureKind::Fixed);
        m.mesh(5.0, element);
        let r = m.run();
        let a = assembly(&r);
        for (c, f) in a.connectors.iter().zip(forces) {
            near(
                c.pull.unwrap(),
                f,
                ROUND_OFF * 14_000.0,
                "tightening alone: pull (N)",
            );
            near(c.tightening.unwrap(), f, 1e-9, "typed force");
            near(c.ends[0].force[2], -f, 1e-4, "force of the head");
        }
        near(
            a.joints[0].force[2].abs(),
            30_000.0,
            1e-3,
            "force between the plates",
        );
        near(norm(r.reaction_total), 0.0, 1e-3, "force on the fixture");
        let glued = a
            .notes
            .iter()
            .any(|n| n.contains("carries most of the load"));
        assert_eq!(glued, kind == JointKind::Bonded);
    }
}

/// A sleeve between two stiff plates, a bolt through all three: the textbook joint. Sleeve
/// 30 long, 16 outside and 9 inside, E = 70 000 and ν = 0; plates 10 thick with
/// E = 10⁴ × steel. The plates stay flat, so sleeve and bolt are two bars side by side:
/// k_s = E_s A_s / 30 and k_b = E_b A_b / 50 (Hooke's law). After tightening with F₀ the
/// sleeve has −F₀; a pull P on the upper plate then moves it by P/(k_b + k_s), and the bolt
/// gets F₀ + P k_b/(k_b + k_s). (The same as the stiffness-constant formula of bolted joints,
/// Shigley chapter 8 — chapter to be checked.) The plates' own give is of the order
/// E_s/E_plate = 3e-5 times a few: tolerance 1e-3.
fn sleeve() -> Model {
    let ring = |z: f64, h: f64, r: f64| {
        Solid::cylinder([0.0, 0.0, z], [0.0, 0.0, h], r).cut(Solid::cylinder(
            [0.0, 0.0, z],
            [0.0, 0.0, h],
            4.5,
        ))
    };
    let mut m = Model::new(&[
        ring(0.0, 10.0, 15.0),
        ring(10.0, 30.0, 8.0),
        ring(40.0, 10.0, 15.0),
    ]);
    let hard = m.material("Hard", 1e4 * STEEL.0, 0.3);
    let soft = m.material("Soft", 70_000.0, 0.0);
    m.own(0, hard);
    m.own(1, soft);
    m.own(2, hard);
    m.fix(m.plane(0, 2, 0.0), FixtureKind::Fixed);
    m.mesh(3.0, ElementOrder::Quadratic);
    m
}

#[test]
fn a_tightened_joint_shares_a_load_by_stiffness() {
    if !gmsh() {
        return;
    }
    let area = PI / 4.0 * 64.0;
    let kb = STEEL.0 * area / 50.0;
    let ks = 70_000.0 * PI * (64.0 - 4.5 * 4.5) / 30.0;
    let (f0, p) = (12_000.0, 9_000.0);
    // The nut needs room on the fixed face: hold the lower plate at its round side instead.
    let mut m = sleeve();
    m.p.fixture_cells[0].fixtures.clear();
    let side = m.faces(0, |f| f.radius.is_some_and(|r| (r - 15.0).abs() < 1e-6));
    m.fix(side, FixtureKind::Fixed);
    let (head, nut) = (
        edge(&m, 2, [0.0, 0.0, 50.0], 4.5),
        edge(&m, 0, [0.0; 3], 4.5),
    );
    let kind = bolt(&m, head, BoltEnd::Nut { edge: nut }, f0);
    m.connect(kind);
    let on_sleeve = |r: &RunResults| {
        let j = &assembly(r).joints;
        let upper = j.iter().find(|j| (j.point[2] - 40.0).abs() < 1e-6).unwrap();
        upper.force[2].abs()
    };
    let r = m.run();
    let c = &assembly(&r).connectors[0];
    near(
        c.pull.unwrap(),
        f0,
        ROUND_OFF * f0,
        "sleeve: bolt after tightening",
    );
    near(on_sleeve(&r), f0, 1e-3, "sleeve: pressed by the bolt");
    m.force(m.plane(2, 2, 40.0), [0.0, 0.0, p]);
    let r = m.run();
    let bolt = assembly(&r).connectors[0].pull.unwrap();
    let share = kb / (kb + ks);
    near(
        (bolt - f0) / (p * share),
        1.0,
        1e-3,
        "sleeve: load that the bolt gets",
    );
    near(
        on_sleeve(&r),
        bolt - p,
        1e-3,
        "sleeve: what is left of its pressure",
    );
    // The bolt gets the same extra force whatever its tightening: the two steps are linear.
    if let ConnectorKind::Bolt(b) = &mut m.p.studies[0].assembly.connectors[0].kind {
        b.tightening = Tightening::None;
    }
    let extra = assembly(&m.run()).connectors[0].pull.unwrap();
    near(
        extra,
        bolt - f0,
        1e-6 * f0,
        "sleeve: the same without tightening",
    );
}

/// Two stiff rings with nothing but the bolt between them (no joint), the upper one pushed
/// sideways at the level of the head by F: the bolt is a cantilever of length L = 50 with the
/// load at its end, δ = F L³/(3 E I) + F L/(κ G A) and θ = F L²/(2 E I); at the nut it has the
/// shear F and the bending F L. Combined stress: σ = 32 M/(π d³), τ = 4 F/(3 A). The rings are
/// 1000 × steel; their give under the head is about (E_b I/L)/(E_r r³) = 2e-5 of the bolt's:
/// tolerance 1e-3.
#[test]
fn a_loose_bolt_bends_like_a_cantilever() {
    if !gmsh() {
        return;
    }
    let ring = |z: f64| {
        Solid::cylinder([0.0, 0.0, z], [0.0, 0.0, 10.0], 15.0).cut(Solid::cylinder(
            [0.0, 0.0, z],
            [0.0, 0.0, 10.0],
            4.5,
        ))
    };
    let mut m = Model::new(&[ring(0.0), ring(40.0)]);
    let hard = m.material("Hard", 1e3 * STEEL.0, 0.3);
    m.own(0, hard);
    m.own(1, hard);
    m.fix(m.plane(0, 2, 10.0), FixtureKind::Fixed);
    let (head, nut) = (
        edge(&m, 1, [0.0, 0.0, 50.0], 4.5),
        edge(&m, 0, [0.0; 3], 4.5),
    );
    let kind = bolt(&m, head, BoltEnd::Nut { edge: nut }, 0.0);
    m.connect(kind);
    let f = 500.0;
    // On the upper face, so the force acts at z = 50.
    m.force(m.plane(1, 2, 50.0), [f, 0.0, 0.0]);
    m.mesh(3.0, ElementOrder::Quadratic);
    let r = m.run();
    let (e, nu) = STEEL;
    let (area, inertia, l) = (PI * 16.0, PI * 8.0_f64.powi(4) / 64.0, 50.0_f64);
    let kappa = 6.0 * (1.0 + nu) / (7.0 + 6.0 * nu);
    let g = e / (2.0 * (1.0 + nu));
    let moved = f * l.powi(3) / (3.0 * e * inertia) + f * l / (kappa * g * area);
    // The middle of the upper face: mean over its hole edge.
    let target = edge(&m, 1, [0.0, 0.0, 50.0], 4.5);
    let Target::PartEdges { part, edges } = target else {
        unreachable!()
    };
    let key = r.mesh.edge_key(part, edges[0]).unwrap();
    let nodes: Vec<usize> = r.mesh.edge_lines[&key].iter().map(|l| l[0]).collect();
    let mean = nodes.iter().map(|n| r.displacement[*n][0]).sum::<f64>() / nodes.len() as f64;
    near(
        mean / moved,
        1.0,
        1e-3,
        "loose bolt: movement over a cantilever",
    );
    let c = &assembly(&r).connectors[0];
    near(
        c.shear().unwrap() / f,
        1.0,
        1e-6,
        "loose bolt: shear over F",
    );
    near(
        c.bending().unwrap() / (f * l),
        1.0,
        1e-3,
        "loose bolt: bending over F L",
    );
    let (sigma, tau) = (32.0 * f * l / (PI * 512.0), 4.0 * f / (3.0 * area));
    let stress = (sigma * sigma + 3.0 * tau * tau).sqrt();
    near(
        c.check.unwrap().stress / stress,
        1.0,
        1e-3,
        "loose bolt: combined stress",
    );
    // Tightened, nothing presses back: refused with its name.
    if let ConnectorKind::Bolt(b) = &mut m.p.studies[0].assembly.connectors[0].kind {
        b.tightening = Tightening::Force { force: 100.0 };
    }
    let e = m.try_run().unwrap_err().to_string();
    assert!(e.contains("nothing resists its tightening"), "{e}");
}

/// A bolt in a threaded hole, tightened by a torque: F = T/(K d) in the bolt, the same
/// between plate and block, and a note about the ±25 to 30 %.
#[test]
fn a_bolt_in_a_threaded_hole() {
    if !gmsh() {
        return;
    }
    let mut m = Model::new(&[
        Solid::cuboid([-20.0, -20.0, 0.0], [40.0, 40.0, 30.0]).cut(Solid::cylinder(
            [0.0, 0.0, 14.0],
            [0.0, 0.0, 16.0],
            3.4,
        )),
        Solid::cuboid([-20.0, -20.0, 30.0], [40.0, 40.0, 8.0]).cut(Solid::cylinder(
            [0.0, 0.0, 30.0],
            [0.0, 0.0, 8.0],
            4.5,
        )),
    ]);
    m.all_joints(JointKind::Sliding);
    m.fix(m.plane(0, 2, 0.0), FixtureKind::Fixed);
    let head = edge(&m, 1, [0.0, 0.0, 38.0], 4.5);
    let hole = m.round(0);
    m.connect(ConnectorKind::Bolt(Bolt {
        head,
        end: BoltEnd::Thread { hole },
        size: BoltSize::Metric { m: 8 },
        strength: BoltStrength::Class {
            class: simplesim_core::fasteners::StrengthClass::C8_8,
        },
        tightening: Tightening::Torque {
            torque: 24_000.0,
            friction_factor: 0.2,
        },
    }));
    let force = 24_000.0 / (0.2 * 8.0);
    let r = m.run();
    let a = assembly(&r);
    near(
        a.connectors[0].pull.unwrap(),
        force,
        1e-4,
        "threaded hole: pull",
    );
    near(
        a.joints[0].force[2].abs(),
        force,
        1e-3,
        "threaded hole: between the parts",
    );
    assert!(a.notes.iter().any(|n| n.contains("\u{b1}25 to 30 %")));
    // A sideways load goes through the bolt alone (the joint slides).
    m.force(m.plane(1, 0, 20.0), [900.0, 0.0, 0.0]);
    let r = m.run();
    let c = &assembly(&r).connectors[0];
    near3(
        [c.ends[1].force[0], c.ends[1].force[1], 0.0],
        [900.0, 0.0, 0.0],
        1e-4,
        "threaded hole: sideways force on the block",
    );
}

/// The head needs the flat face it presses on: an edge between the plates is refused.
#[test]
fn a_head_on_the_wrong_side_is_refused() {
    if !gmsh() {
        return;
    }
    let (mut m, _) = plates(JointKind::Sliding);
    let head = edge(&m, 1, [15.0, 15.0, 10.0], 4.5);
    let nut = edge(&m, 0, [15.0, 15.0, 0.0], 4.5);
    let kind = bolt(&m, head, BoltEnd::Nut { edge: nut }, 1_000.0);
    m.connect(kind);
    m.fix(m.plane(0, 0, 0.0), FixtureKind::Fixed);
    let e = m.try_run().unwrap_err().to_string();
    assert!(
        e.contains("no flat face round the edge under its head"),
        "{e}"
    );
}

/// A head of 14 mm over a hole of 9 mm, 5 mm from the edge of the plate. The circle's piece
/// beyond the edge is R² acos(d/R) − d √(R² − d²) = 13.49 mm² of the ring's 90.32 mm²
/// (geometry), so 85 % is left, and the results say so. The nut has its whole ring: no note.
#[test]
fn a_head_that_hangs_over_an_edge_is_named() {
    if !gmsh() {
        return;
    }
    let plate = |x: f64, z: f64| {
        Solid::cuboid([x, 0.0, z], [40.0 - x, 30.0, 10.0]).cut(Solid::cylinder(
            [5.0, 15.0, z],
            [0.0, 0.0, 10.0],
            4.5,
        ))
    };
    let mut m = Model::new(&[plate(-20.0, 0.0), plate(0.0, 10.0)]);
    let head = edge(&m, 1, [5.0, 15.0, 20.0], 4.5);
    let nut = edge(&m, 0, [5.0, 15.0, 0.0], 4.5);
    let kind = bolt(&m, head, BoltEnd::Nut { edge: nut }, 5_000.0);
    m.connect(kind);
    m.fix(m.plane(0, 0, 40.0), FixtureKind::Fixed);
    for element in [ElementOrder::Linear, ElementOrder::Quadratic] {
        m.mesh(4.0, element);
        let r = m.run();
        let notes: Vec<&String> = (assembly(&r).notes.iter())
            .filter(|n| n.contains("hangs over"))
            .collect();
        let bolt = &assembly(&r).connectors[0].name;
        let want = format!("Bolt '{bolt}': only 85 % of the area under its head");
        assert!(notes.len() == 1 && notes[0].starts_with(&want), "{notes:?}");
    }
    let (mut whole, at) = plates(JointKind::Bonded);
    bolt_all(&mut whole, &at, &[1000.0; 4]);
    whole.fix(whole.plane(0, 0, 0.0), FixtureKind::Fixed);
    whole.mesh(5.0, ElementOrder::Linear);
    let r = whole.run();
    assert!(!assembly(&r).notes.iter().any(|n| n.contains("hangs over")));
}
