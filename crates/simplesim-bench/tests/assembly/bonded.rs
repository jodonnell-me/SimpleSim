//! Bonded parts (issue #340).

use super::*;
use simplesim_core::assembly_results::{AreaCause, JointMethod};
use std::f64::consts::PI;

const BOTH: [ElementOrder; 2] = [ElementOrder::Linear, ElementOrder::Quadratic];

/// The largest differences (of the movement and the stress) between a study of several parts
/// and one solid on the same mesh, over the largest values.
fn difference(several: &RunResults, one: &RunResults, number: &[usize]) -> (f64, f64) {
    let top = |v: &[Point]| v.iter().map(|u| norm(*u)).fold(0.0, f64::max);
    let u = (0..number.len())
        .map(|n| norm(sub(several.displacement[n], one.displacement[number[n]])))
        .fold(0.0, f64::max);
    let s = (0..number.len())
        .flat_map(|n| (0..6).map(move |c| (n, c)))
        .map(|(n, c)| (several.stress[n][c] - one.stress[number[n]][c]).abs())
        .fold(0.0, f64::max);
    let highest = one.von_mises.iter().copied().fold(0.0, f64::max);
    (u / top(&one.displacement), s / highest)
}

/// Two bonded blocks of one material on one mesh are one solid: movement, stress and error
/// estimate are the same to round-off, because the equations are the same.
#[test]
fn two_blocks_of_one_material_are_one_solid() {
    if !gmsh() {
        return;
    }
    let mut two = Model::new(&[
        Solid::cuboid([0.0; 3], [30.0, 10.0, 12.0]),
        Solid::cuboid([30.0, 0.0, 0.0], [25.0, 10.0, 12.0]),
    ]);
    let mut one = Model::new(&[Solid::cuboid([0.0; 3], [55.0, 10.0, 12.0])]);
    let f = [200.0, 70.0, -100.0];
    two.fix(two.plane(0, 0, 0.0), FixtureKind::Fixed);
    two.force(two.plane(1, 0, 55.0), f);
    one.fix(one.plane(0, 0, 0.0), FixtureKind::Fixed);
    one.force(one.plane(0, 0, 55.0), f);
    for element in BOTH {
        two.mesh(4.0, element);
        one.mesh(4.0, element);
        let a = two.run();
        let (mesh, number) = as_one_solid(&a.mesh, &one.p.parts[0]);
        let b = run_on(&one, mesh);
        let (u, s) = difference(&a, &b, &number);
        near(u, 0.0, ROUND_OFF, "movement, two parts less one solid");
        near(s, 0.0, ROUND_OFF, "stress, two parts less one solid");
        let (ea, eb) = (a.error_estimate.as_ref(), b.error_estimate.as_ref());
        let (ea, eb) = (ea.unwrap().overall_percent, eb.unwrap().overall_percent);
        near(ea, eb, 1e-6 * eb, "error estimate (%)");
        // The joint passes on the whole load: on the first part f, about the middle of the
        // joint (25, 0, 0) × f.
        let j = &assembly(&a).joints[0];
        assert_eq!(j.method, JointMethod::SharedMesh);
        near(j.area, 120.0, 1e-6, "joined area");
        near3(j.point, [30.0, 5.0, 6.0], 1e-6, "middle of the joint");
        let sign = if j.items[0] == StudyItem::Part(two.p.parts[0].id) {
            1.0
        } else {
            -1.0
        };
        near3(j.force, f.map(|v| sign * v), 1e-5, "force in the joint");
        let m = cross([25.0, 0.0, 0.0], f).map(|v| sign * v);
        near3(j.moment, m, 1e-3, "moment in the joint");
    }
}

/// A round bar bonded in a round hole, one material: one block, also with curved faces.
#[test]
fn a_bar_bonded_in_its_hole_is_one_solid() {
    if !gmsh() {
        return;
    }
    let hole = |r| Solid::cylinder([15.0, 15.0, 0.0], [0.0, 0.0, 12.0], r);
    let block = Solid::cuboid([0.0; 3], [30.0, 30.0, 12.0]);
    let mut two = Model::new(&[block.clone().cut(hole(6.0)), hole(6.0)]);
    let mut one = Model::new(&[block]);
    let f = [100.0, 0.0, -300.0];
    for m in [&mut two, &mut one] {
        m.fix(m.plane(0, 0, 0.0), FixtureKind::Fixed);
        m.force(m.plane(0, 0, 30.0), f);
    }
    for element in BOTH {
        two.mesh(4.0, element);
        let a = two.run();
        let (mesh, number) = as_one_solid(&a.mesh, &one.p.parts[0]);
        let b = run_on(&one, mesh);
        let (u, s) = difference(&a, &b, &number);
        near(u, 0.0, ROUND_OFF, "movement, bar in hole less one solid");
        near(s, 0.0, ROUND_OFF, "stress, bar in hole less one solid");
        // Nothing holds or loads the bar but the joint.
        near(
            norm(assembly(&a).joints[0].force),
            0.0,
            1e-6,
            "force on the bar",
        );
    }
}

/// Bars with rollers on the sides at y = 0 and z = 0 and pulled by 10 MPa along x.
fn pulled(kind: JointKind) -> Model {
    let mut m = Model::new(&[
        Solid::cuboid([0.0; 3], [20.0, 10.0, 10.0]),
        Solid::cuboid([20.0, 0.0, 0.0], [20.0, 10.0, 10.0]),
    ]);
    m.all_joints(kind);
    m.fix(m.plane(0, 0, 0.0), FixtureKind::Roller);
    for part in 0..2 {
        m.fix(m.plane(part, 1, 0.0), FixtureKind::Roller);
        m.fix(m.plane(part, 2, 0.0), FixtureKind::Roller);
    }
    let value = Magnitude::Value(-10.0);
    m.load(m.plane(1, 0, 40.0), LoadKind::Pressure { value });
    m
}

/// The patch test of a tied joint: with two meshes that do not match, an even stress must
/// come out exactly (σ = 10 MPa along x, u = σ x / E). It does for ties by force per area
/// (Nitsche), because the exact stress is in the space of the elements and the ties add
/// nothing for a solution without a jump; only round-off is left.
#[test]
fn an_even_stress_passes_a_tied_joint_exactly() {
    if !gmsh() {
        return;
    }
    for (kind, element) in [JointKind::Bonded, JointKind::Sliding]
        .into_iter()
        .flat_map(|k| BOTH.map(|e| (k, e)))
    {
        let mut m = pulled(kind);
        m.mesh(4.0, element);
        for sizes in [vec![3.0, 5.0], vec![5.0, 3.0]] {
            let r = m.run_with(&Separate(sizes));
            let j = &assembly(&r).joints[0];
            assert_eq!(j.method, JointMethod::Tied);
            near(j.area, 100.0, 1e-6, "tied area");
            let mut off = 0.0_f64;
            let mut moved = 0.0_f64;
            for (n, x) in r.mesh.nodes.iter().enumerate() {
                for c in 0..6 {
                    let want = if c == 0 { 10.0 } else { 0.0 };
                    off = off.max((r.stress[n][c] - want).abs());
                }
                moved = moved.max((r.displacement[n][0] - 10.0 * x[0] / 210_000.0).abs());
            }
            near(
                off / 10.0,
                0.0,
                ROUND_OFF,
                "patch test: stress off by (share)",
            );
            near(
                moved * 210_000.0 / 400.0,
                0.0,
                ROUND_OFF,
                "patch test: movement off by",
            );
        }
    }
}

/// A cantilever of two blocks whose meshes do not match against the same with one mesh.
/// Tolerance: a tie of this kind converges as fast as the elements themselves, so the change
/// should be of the size of the mesh error. The error in the movement goes as the square of
/// the error estimate in energy (below 10 % here): 1 %.
#[test]
fn a_tied_cantilever_moves_like_one_solid() {
    if !gmsh() {
        return;
    }
    let mut m = Model::new(&[
        Solid::cuboid([0.0; 3], [30.0, 10.0, 12.0]),
        Solid::cuboid([30.0, 0.0, 0.0], [30.0, 10.0, 12.0]),
    ]);
    m.fix(m.plane(0, 0, 0.0), FixtureKind::Fixed);
    m.force(m.plane(1, 0, 60.0), [0.0, 0.0, -200.0]);
    m.mesh(3.0, ElementOrder::Quadratic);
    let end = |r: &RunResults| r.displacement_magnitude().into_iter().fold(0.0, f64::max);
    let one = end(&m.run());
    let r = m.run_with(&Separate(vec![3.0, 4.2]));
    assert!(r.error_estimate.as_ref().unwrap().overall_percent < 10.0);
    near(
        end(&r) / one,
        1.0,
        0.01,
        "end of a tied cantilever over one mesh",
    );
    let a = assembly(&r);
    let j = &a.joints[0];
    let sign = if j.items[0] == StudyItem::Part(m.p.parts[0].id) {
        1.0
    } else {
        -1.0
    };
    near3(
        j.force,
        [0.0, 0.0, -200.0 * sign],
        1e-5,
        "force in the tied joint",
    );
    near3(
        j.moment,
        [0.0, 6000.0 * sign, 0.0],
        1e-3,
        "moment in the tied joint",
    );
    assert!(
        a.notes
            .iter()
            .any(|n| n.contains("tied together by calculation"))
    );
    let causes: Vec<_> = a.unreliable.iter().map(|u| u.cause).collect();
    assert!(causes.contains(&AreaCause::TiedJoint(j.joint)));
    assert!(causes.contains(&AreaCause::JointEdge(j.joint)));
}

/// Two materials pulled in a row. The sides cannot move (rollers all round), because free
/// sides of two materials would want to shrink by different amounts, and the edge of the
/// joint would then have a stress without limit and no simple exact answer. Held, the state
/// is a plain strain along x in each part: with Hooke's law and ε_y = ε_z = 0,
/// σ_x = M ε_x with M = E(1−ν)/((1+ν)(1−2ν)) and σ_y = σ_z = σ_x ν/(1−ν), exact for any two
/// materials. The movement is linear in x in each part, so every element has it exactly.
#[test]
fn two_materials_in_a_row() {
    if !gmsh() {
        return;
    }
    let mut m = Model::new(&[
        Solid::cuboid([0.0; 3], [20.0, 10.0, 10.0]),
        Solid::cuboid([20.0, 0.0, 0.0], [15.0, 10.0, 10.0]),
    ]);
    let soft = m.material("Aluminium", 70_000.0, 0.33);
    m.own(1, soft);
    m.fix(m.plane(0, 0, 0.0), FixtureKind::Roller);
    for part in 0..2 {
        for (axis, at) in [(1, 0.0), (1, 10.0), (2, 0.0), (2, 10.0)] {
            m.fix(m.plane(part, axis, at), FixtureKind::Roller);
        }
    }
    let p = 50.0;
    let value = Magnitude::Value(-p);
    m.load(m.plane(1, 0, 35.0), LoadKind::Pressure { value });
    let stiff = |e: f64, nu: f64| e * (1.0 - nu) / ((1.0 + nu) * (1.0 - 2.0 * nu));
    let end = p * 20.0 / stiff(210_000.0, 0.3) + p * 15.0 / stiff(70_000.0, 0.33);
    for element in BOTH {
        m.mesh(4.0, element);
        for r in [m.run(), m.run_with(&Separate(vec![3.0, 5.0]))] {
            let far = r.displacement.iter().map(|u| u[0]).fold(0.0, f64::max);
            near(
                far,
                end,
                ROUND_OFF * end,
                "end of a bar of two materials (mm)",
            );
            for (part, nu) in [(0, 0.3), (1, 0.33)] {
                let side = p * nu / (1.0 - nu);
                for n in r.mesh.parts[part].nodes.clone() {
                    let want = [p, side, side, 0.0, 0.0, 0.0];
                    for c in 0..6 {
                        assert!((r.stress[n][c] - want[c]).abs() < ROUND_OFF * p);
                    }
                }
            }
        }
    }
}

/// A beam of a steel strip under an aluminium one, bent by a moment. With one Poisson's
/// ratio for both, transformed-section theory is the exact three-dimensional answer: take
/// σ_x = −E_i κ (z − z₀) and no other stress. Then ε_y = ε_z = ν κ (z − z₀) in both parts,
/// so the movement u = −κ x (z−z₀), v = ν κ y (z−z₀),
/// w = κ/2 (x² + ν (z−z₀)² − ν y²) is one smooth field through the joint; the stresses
/// balance, the sides are free of load and the joint carries none. No net force:
/// z₀ = Σ E_i A_i z_i / Σ E_i A_i; moment: κ = M / Σ E_i (I_i + A_i (z_i − z₀)²). The
/// movement is quadratic, so Tet10 has it exactly. The ends get the exact stress as a load
/// that changes with z, and the beam floats (inertia relief: the load is in balance).
/// Tet4 cannot follow it: its energy, and with it the turn κ L of the ends against each other,
/// is too small by an error that goes with h² (standard theory of linear elements). With
/// elements of half the size a quarter of it is left; asked: at most 1/2.5, because two free
/// meshes are never the same mesh made finer.
#[test]
fn a_beam_of_two_materials_bends_as_transformed_section_theory_says() {
    if !gmsh() {
        return;
    }
    let (l, b, h) = (60.0, 10.0, [6.0, 9.0]);
    let e = [210_000.0, 70_000.0];
    let mut m = Model::new(&[
        Solid::cuboid([0.0; 3], [l, b, h[0]]),
        Solid::cuboid([0.0, 0.0, h[0]], [l, b, h[1]]),
    ]);
    let soft = m.material("Aluminium", e[1], 0.3);
    m.own(1, soft);
    let zi = [h[0] / 2.0, h[0] + h[1] / 2.0];
    let ea: Vec<f64> = (0..2).map(|i| e[i] * b * h[i]).collect();
    let z0 = (ea[0] * zi[0] + ea[1] * zi[1]) / (ea[0] + ea[1]);
    let ei: f64 = (0..2)
        .map(|i| e[i] * b * h[i].powi(3) / 12.0 + ea[i] * (zi[i] - z0).powi(2))
        .sum();
    let moment = 50_000.0;
    let kappa = moment / ei;
    for part in 0..2 {
        for x in [0.0, l] {
            let text = format!("{:.17e}*(z-{:.17e})", e[part] * kappa, z0);
            let value = Magnitude::Equation { text, system: None };
            m.load(m.plane(part, 0, x), LoadKind::Pressure { value });
        }
    }
    m.p.studies[0].solver_settings.free_parts = FreeParts::InertiaRelief;
    m.mesh(5.0, ElementOrder::Quadratic);
    for (mesher, what) in [
        (&GmshMesher as &dyn StudyMesher, "one mesh"),
        (&Separate(vec![4.0, 6.0]), "tied"),
    ] {
        let r = m.run_with(mesher);
        let top = e[0] * kappa * z0.max(h[0] - z0);
        let mut off = 0.0_f64;
        for part in 0..2 {
            for n in r.mesh.parts[part].nodes.clone() {
                let want = -e[part] * kappa * (r.mesh.nodes[n][2] - z0);
                for c in 0..6 {
                    let want = if c == 0 { want } else { 0.0 };
                    off = off.max((r.stress[n][c] - want).abs());
                }
            }
        }
        println!("{what}: M = {moment} N mm, kappa = {kappa:.6e}, highest stress {top:.4} MPa");
        near(
            off / top,
            0.0,
            ROUND_OFF,
            "stress off transformed-section theory (share)",
        );
    }
    let turn = |r: &RunResults, x: f64| {
        let end = (0..r.mesh.nodes.len()).filter(|n| (r.mesh.nodes[*n][0] - x).abs() < 1e-6);
        let at: Vec<[f64; 2]> = end
            .map(|n| [r.mesh.nodes[n][2], r.displacement[n][0]])
            .collect();
        let mean: [f64; 2] =
            std::array::from_fn(|k| at.iter().map(|v| v[k]).sum::<f64>() / at.len() as f64);
        let sum = |k: usize| -> f64 {
            let each = at.iter().map(|v| (v[0] - mean[0]) * (v[k] - mean[k]));
            each.sum()
        };
        sum(1) / sum(0)
    };
    for tied in [false, true] {
        let missing = [4.0, 2.0].map(|h| {
            m.mesh(h, ElementOrder::Linear);
            let r = if tied {
                m.run_with(&Separate(vec![h, 1.3 * h]))
            } else {
                m.run()
            };
            let got = (turn(&r, l) - turn(&r, 0.0)).abs() / (kappa * l);
            println!("Tet4, tied {tied}, size {h}: turn of the ends over theory {got:.5}");
            1.0 - got
        });
        assert!(missing[0] > 0.0 && missing[1] > 0.0);
        assert!(missing[1] < missing[0] / 2.5, "{missing:?}");
    }
}

/// A round bar tied in a round hole with a mesh of its own, twisted: the torque goes through
/// the curved joint. Reference: the same with one mesh. Tolerance 1 % as for the cantilever.
#[test]
fn a_tied_round_joint_carries_a_torque() {
    if !gmsh() {
        return;
    }
    let mut m = Model::new(&[
        Solid::cuboid([-15.0, -15.0, 0.0], [30.0, 30.0, 12.0]).cut(Solid::cylinder(
            [0.0; 3],
            [0.0, 0.0, 12.0],
            6.0,
        )),
        Solid::cylinder([0.0; 3], [0.0, 0.0, 30.0], 6.0),
    ]);
    for (axis, at) in [(0, -15.0), (0, 15.0)] {
        m.fix(m.plane(0, axis, at), FixtureKind::Fixed);
    }
    let torque = 20_000.0;
    let axis = Axis {
        origin: Vec3::new(0.0, 0.0, 0.0),
        direction: Vec3::new(0.0, 0.0, 1.0),
    };
    let value = torque;
    m.load(m.plane(1, 2, 30.0), LoadKind::Torque { value, axis });
    m.mesh(2.5, ElementOrder::Quadratic);
    let turned = |r: &RunResults| r.displacement_magnitude().into_iter().fold(0.0, f64::max);
    let one = turned(&m.run());
    let r = m.run_with(&Separate(vec![3.0, 2.2]));
    near(
        turned(&r) / one,
        1.0,
        0.01,
        "turn of a tied round joint over one mesh",
    );
    let j = &assembly(&r).joints[0];
    near(
        j.area,
        2.0 * PI * 6.0 * 12.0,
        0.01 * 450.0,
        "tied round area",
    );
    near(
        j.moment[2].abs(),
        torque,
        1e-4 * torque,
        "torque through the joint",
    );
}

/// Three parts that meet along one line: two blocks side by side on a third. The one-solid
/// answer again, and each part in balance with the forces of its joints.
#[test]
fn three_parts_that_meet_on_a_line_are_one_solid() {
    if !gmsh() {
        return;
    }
    let mut three = Model::new(&[
        Solid::cuboid([0.0; 3], [30.0, 10.0, 6.0]),
        Solid::cuboid([0.0, 0.0, 6.0], [14.0, 10.0, 8.0]),
        Solid::cuboid([14.0, 0.0, 6.0], [16.0, 10.0, 8.0]),
    ]);
    assert_eq!(three.joints().len(), 3);
    let mut one = Model::new(&[Solid::cuboid([0.0; 3], [30.0, 10.0, 14.0])]);
    let f = [300.0, 40.0, 100.0];
    three.fix(three.plane(0, 2, 0.0), FixtureKind::Fixed);
    three.force(three.plane(2, 0, 30.0), f);
    one.fix(one.plane(0, 2, 0.0), FixtureKind::Fixed);
    // Only the upper part of the end face is loaded, as a force per area.
    let area = 80.0;
    let size = norm(f);
    for m in [&mut three, &mut one] {
        m.p.load_cells[0].loads.clear();
        m.load(
            m.plane(0, 1, 0.0),
            LoadKind::ForcePerArea {
                value: Magnitude::Value(size / area),
                direction: AreaDirection::Vector {
                    direction: Vec3::new(f[0], f[1], f[2]),
                    system: None,
                },
            },
        );
    }
    for part in 1..3 {
        three.load(
            three.plane(part, 1, 0.0),
            LoadKind::ForcePerArea {
                value: Magnitude::Value(size / area),
                direction: AreaDirection::Vector {
                    direction: Vec3::new(f[0], f[1], f[2]),
                    system: None,
                },
            },
        );
    }
    let a = three.run();
    let (mesh, number) = as_one_solid(&a.mesh, &one.p.parts[0]);
    let b = run_on(&one, mesh);
    let (u, s) = difference(&a, &b, &number);
    near(u, 0.0, ROUND_OFF, "movement, three parts less one solid");
    near(s, 0.0, ROUND_OFF, "stress, three parts less one solid");
    // Loads per part: f/80 per mm² of its side face. The joints of each upper part carry it.
    let res = assembly(&a);
    for (part, side) in [(1, 14.0 * 8.0), (2, 16.0 * 8.0)] {
        let id = three.p.parts[part].id;
        let mut sum = f.map(|v| v / area * side);
        for j in &res.joints {
            if j.items[0] == StudyItem::Part(id) {
                sum = add(sum, j.force);
            } else if j.items[1] == StudyItem::Part(id) {
                sum = sub(sum, j.force);
            }
        }
        near3(sum, [0.0; 3], 1e-5, "a part's load and its joints");
    }
}

/// A gap that counts as touching: the parts are tied across it as if a stiff piece bridged
/// it, so an even pull passes exactly: the end moves by σ (20 + 20) / E, the gap adds nothing.
/// Round-off is larger here, 1e-7: the gap is 1/8000 of the length.
#[test]
fn parts_with_a_small_gap_are_tied() {
    if !gmsh() {
        return;
    }
    let mut m = Model::new(&[
        Solid::cuboid([0.0; 3], [20.0, 10.0, 10.0]),
        Solid::cuboid([20.005, 0.0, 0.0], [20.0, 10.0, 10.0]),
    ]);
    m.fix(m.plane(0, 0, 0.0), FixtureKind::Roller);
    for part in 0..2 {
        m.fix(m.plane(part, 1, 0.0), FixtureKind::Roller);
        m.fix(m.plane(part, 2, 0.0), FixtureKind::Roller);
    }
    let value = Magnitude::Value(-10.0);
    m.load(m.plane(1, 0, 40.005), LoadKind::Pressure { value });
    let r = m.run();
    let a = assembly(&r);
    assert_eq!(a.joints[0].method, JointMethod::Tied);
    near(a.joints[0].gap, 0.005, 1e-6, "gap");
    let end = r.displacement.iter().map(|u| u[0]).fold(0.0, f64::max);
    let want = 10.0 * 40.0 / 210_000.0;
    near(end / want, 1.0, 1e-7, "end of a bar with a gap");
    let note = a.notes.iter().find(|n| n.contains("(gap 0.005 mm)"));
    assert!(note.is_some(), "{:?}", a.notes);
}

/// Face numbers repeat from part to part. What the results say about a place names the part
/// and the part's own face: hot spots, and where to refine.
#[test]
fn places_in_the_results_are_faces_of_their_own_part() {
    if !gmsh() {
        return;
    }
    let mut m = pulled(JointKind::Bonded);
    m.force(m.plane(1, 0, 40.0), [0.0, 50.0, 0.0]);
    m.mesh(5.0, ElementOrder::Linear);
    let r = m.run();
    let part = |id: Option<PartId>| m.p.part(id.unwrap()).unwrap();
    let u: Vec<f64> = r.displacement.iter().map(|u| u[0]).collect();
    let extreme = simplesim_core::hot_spots::Extreme::Largest;
    let spots = simplesim_core::hot_spots::hot_spots(&r.mesh, &u, 40, Some(4.0), extreme).unwrap();
    assert_eq!(spots[0].part, Some(m.p.parts[1].id));
    for s in &spots {
        assert_eq!(s.part, r.mesh.part_of_node(s.node));
        let face = part(s.part).find_face(s.face.unwrap()).unwrap();
        // All faces are flat: the node is as far from the plane as the spot says.
        let (n, c) = (face.normal.unwrap().to_array(), face.centroid.to_array());
        let d = sub(s.point, c);
        let off = (d[0] * n[0] + d[1] * n[1] + d[2] * n[2]).abs();
        assert!((off - s.distance_to_boundary).abs() < 1e-9, "{s:?}");
    }
    let hint = r
        .error_estimate
        .unwrap()
        .refine_hint(&r.mesh, r.mesh.tets.len(), 0.1);
    for p in &m.p.parts {
        assert!(hint.faces.iter().any(|(id, _)| *id == Some(p.id)));
    }
    for (id, face) in &hint.faces {
        assert!(part(*id).find_face(*face).is_some(), "{id:?} {face:?}");
    }
}
