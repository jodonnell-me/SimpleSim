//! Pins (issue #342).

use super::*;
use simplesim_core::assembly::Pin;
use std::f64::consts::PI;

const D: f64 = 10.0;
/// Middle of an ear of the fork to the middle of the eye (mm).
const S: f64 = 11.0;

/// A fork (one part: two ears at y = −15…−7 and 7…15 on a back plate) and an eye between them
/// (y = −4…4), with a hole along Y at the origin. The part numbers: 0 fork, 1 eye.
fn fork(e_parts: f64) -> Model {
    let hole = Solid::cylinder([0.0, -20.0, 0.0], [0.0, 40.0, 0.0], D / 2.0);
    let ears = Solid::cuboid([-12.0, -15.0, -12.0], [42.0, 30.0, 24.0])
        .cut(Solid::cuboid([-12.0, -7.0, -12.0], [30.0, 14.0, 24.0]));
    let mut m = Model::new(&[
        ears.cut(hole.clone()),
        Solid::cuboid([-40.0, -4.0, -12.0], [52.0, 8.0, 24.0]).cut(hole),
    ]);
    assert!(m.joints().is_empty());
    let body = m.material("Body", e_parts, 0.3);
    m.p.material_cells[0].material = Some(body);
    m.fix(m.plane(0, 0, 30.0), FixtureKind::Fixed);
    m
}

fn pin(m: &mut Model) -> &mut Pin {
    let steel = m.p.materials[0].id;
    let holes = vec![m.round(0), m.round(1)];
    m.connect(ConnectorKind::Pin(Pin {
        holes,
        diameter: None,
        material: Some(steel),
        stiff: false,
        hold_turning: false,
        hold_sliding: false,
    }));
    let list = &mut m.p.studies[0].assembly.connectors;
    match &mut list.last_mut().unwrap().kind {
        ConnectorKind::Pin(p) => p,
        _ => unreachable!(),
    }
}

/// The largest movement of the eye against the fork along `axis`, from the average of the
/// eye's hole wall.
fn eye_moves(m: &Model, r: &RunResults, axis: usize) -> f64 {
    let Target::Faces { part, faces } = m.round(1) else {
        unreachable!()
    };
    let key = r.mesh.face_key(part, faces[0]).unwrap();
    let nodes: std::collections::BTreeSet<usize> =
        r.mesh.face_tris[&key].iter().flatten().copied().collect();
    let sum: f64 = nodes.iter().map(|n| r.displacement[*n][axis]).sum();
    sum / nodes.len() as f64
}

/// A pin in a fork with stiff parts (10⁴ × the pin's E), pulled across at the eye. By
/// symmetry each half of the pin carries F/2. The holes keep its middle and its ends
/// straight, so each half is a beam of length S clamped at both ends whose one end moves:
/// M = (F/2) S/2 at both ends and δ = (F/2)(S³/(12 E I) + S/(κ G A)) (beam theory with
/// shear; κ = 6(1+ν)/(7+6ν) — Cowper 1966, to be checked). The parts' own give is of the
/// order E_pin/E_part × (12 I/S³)/t ≈ 1e-4 × 0.6: tolerance 1e-3 on all three.
#[test]
fn a_pin_in_a_stiff_fork_bends_and_shears_like_a_beam() {
    if !gmsh() {
        return;
    }
    let (e, nu) = (210_000.0, 0.3);
    let mut m = fork(e * 1e4);
    pin(&mut m);
    // The pull goes through the axis of the pin, so the eye does not want to turn or
    // slide; a fixture at its end stops both (and takes nothing).
    let f = 8_000.0;
    m.force(m.plane(1, 0, -40.0), [-f, 0.0, 0.0]);
    m.fix(m.plane(1, 0, 12.0), {
        FixtureKind::Displacement {
            x: None,
            y: Some(0.0),
            z: Some(0.0),
            system: None,
        }
    });
    let (area, inertia) = (PI * D * D / 4.0, PI * D.powi(4) / 64.0);
    let kappa = 6.0 * (1.0 + nu) / (7.0 + 6.0 * nu);
    let g = e / (2.0 * (1.0 + nu));
    let moment = f / 2.0 * S / 2.0;
    let moved = f / 2.0 * (S.powi(3) / (12.0 * e * inertia) + S / (kappa * g * area));
    let stress = {
        let sigma = 32.0 * moment / (PI * D.powi(3));
        let tau = 4.0 * (f / 2.0) / (3.0 * area);
        (sigma * sigma + 3.0 * tau * tau).sqrt()
    };
    let r = m.run();
    let c = &assembly(&r).connectors[0];
    assert_eq!(c.sections.len(), 4);
    near3(
        c.ends[1].force,
        [f, 0.0, 0.0],
        1e-3 * f,
        "pin: force on the eye",
    );
    near(
        c.shear().unwrap() / (f / 2.0),
        1.0,
        1e-3,
        "pin: shear over F/2",
    );
    near(
        c.bending().unwrap() / moment,
        1.0,
        1e-3,
        "pin: bending over F S/4",
    );
    near(c.torque().unwrap() / moment, 0.0, 1e-6, "pin: torque");
    near(c.pull.unwrap() / f, 0.0, 1e-6, "pin: pull along it");
    near(
        -eye_moves(&m, &r, 0) / moved,
        1.0,
        1e-3,
        "pin: movement over beam theory",
    );
    let check = c.check.unwrap();
    near(
        check.stress / stress,
        1.0,
        1e-3,
        "pin: combined stress over the formula",
    );
    near(
        check.factor_of_safety.unwrap(),
        355.0 / check.stress,
        1e-9,
        "pin: safety",
    );
    // Fully stiff: the same forces; the eye does not move any more.
    let ConnectorKind::Pin(p) = &mut m.p.studies[0].assembly.connectors[0].kind else {
        unreachable!()
    };
    p.stiff = true;
    let r = m.run();
    let c = &assembly(&r).connectors[0];
    near(
        c.shear().unwrap() / (f / 2.0),
        1.0,
        1e-3,
        "stiff pin: shear over F/2",
    );
    near(
        eye_moves(&m, &r, 0) / moved,
        0.0,
        1e-3,
        "stiff pin: movement over the real pin's",
    );
}

/// Real steel parts, Tet4 and Tet10: the shares are F/2 by symmetry of the shapes; the mesh
/// is not symmetric, which a tolerance of 1 % covers. Everything balances to round-off
/// (checked in every run).
#[test]
fn a_pin_in_a_steel_fork() {
    if !gmsh() {
        return;
    }
    let mut m = fork(210_000.0);
    let p = pin(&mut m);
    (p.hold_turning, p.hold_sliding) = (true, true);
    m.force(m.plane(1, 0, -40.0), [-8_000.0, 0.0, 0.0]);
    for element in [ElementOrder::Linear, ElementOrder::Quadratic] {
        m.mesh(3.0, element);
        let r = m.run();
        let a = assembly(&r);
        let c = &a.connectors[0];
        near(
            c.shear().unwrap() / 4_000.0,
            1.0,
            0.01,
            "steel fork: shear over F/2",
        );
        // The marked area goes to one hole diameter from the wall of the hole.
        for (n, x) in r.mesh.nodes.iter().enumerate() {
            if x[0].hypot(x[2]) <= 1.5 * D {
                assert!(a.unreliable_nodes[n]);
            }
        }
        assert!(a.parts[1].highest_stress_elsewhere.is_some());
        assert!(
            a.notes
                .iter()
                .any(|n| n.contains("contact is not calculated"))
        );
    }
}

/// The eye can turn about the pin and slide along it. Without a tick the run stops and says
/// so; with the ticks the pin carries a pull along it and a torque, by statics: the force P
/// along Y and its moment about the middle of the eye (−40, 0, 0) × P, and T about Y.
#[test]
fn a_pin_holds_turning_and_sliding_only_with_the_ticks() {
    if !gmsh() {
        return;
    }
    let mut m = fork(210_000.0);
    pin(&mut m);
    let p = [0.0, 700.0, 0.0];
    let t = [0.0, 0.0, 90.0];
    m.force(m.plane(1, 0, -40.0), add(p, t));
    let name = m.p.parts[1].name.clone();
    let e = m.try_run().unwrap_err().to_string();
    let want = format!("The part '{name}' can slide in Y and turn about Y");
    assert!(e.contains(&want), "{e}");
    let ConnectorKind::Pin(x) = &mut m.p.studies[0].assembly.connectors[0].kind else {
        unreachable!()
    };
    (x.hold_sliding, x.hold_turning) = (true, true);
    let r = m.run();
    let c = &assembly(&r).connectors[0];
    let on_eye = &c.ends[1];
    near3(
        on_eye.force,
        add(p, t).map(|v| -v),
        1e-6,
        "held pin: force on the eye",
    );
    let moment = cross([-40.0, 0.0, 0.0], add(p, t)).map(|v| -v);
    near3(on_eye.moment, moment, 1e-3, "held pin: moment on the eye");
}

/// Nothing holds the eye but the pin and a spring to the ground (a part that K holds only
/// with helper springs). The helper springs must leave no trace: the pin carries what
/// statics says. Load Q across at −40, spring k at x = 12: both along Z.
#[test]
fn a_part_held_by_connectors_only() {
    if !gmsh() {
        return;
    }
    let mut m = fork(210_000.0);
    pin(&mut m).hold_sliding = true;
    let s = Spring {
        a: m.plane(1, 0, 12.0),
        b: None,
        stiffness: 20_000.0,
        sideways_stiffness: 0.0,
        turning_stiffness: 0.0,
        start_force: 0.0,
        direction: Some(Vec3::new(0.0, 0.0, 1.0)),
    };
    m.connect(ConnectorKind::Spring(s));
    let q = 300.0;
    m.force(m.plane(1, 0, -40.0), [0.0, 0.0, -q]);
    let r = m.run();
    let c = &assembly(&r).connectors;
    // Moments about the pin: 40 Q (down, left) = 12 S (down, right) → the spring pulls the
    // eye down on the right with S = 40/12 Q; the pin pushes up with Q + S.
    let s = q * 40.0 / 12.0;
    near3(c[1].ends[0].force, [0.0, 0.0, -s], 1e-6, "lever: spring");
    near3(c[0].ends[1].force, [0.0, 0.0, q + s], 1e-6, "lever: pin");
}
