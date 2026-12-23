//! Adaptive meshing of several parts and what a study with several parts refuses (issue
//! #344).

use super::*;
use simplesim_core::adaptive::{AdaptiveOutcome, AdaptiveStop};
use simplesim_core::assembly::Pin;
use simplesim_core::assembly_results::AreaCause;
use simplesim_core::design::{DesignParameter, DesignStudy, DesignValues};

fn adaptive(m: &mut Model, target: f64) {
    m.p.mesh_cells[0].settings.adaptive = Some(AdaptiveSettings {
        target_percent: target,
        ..AdaptiveSettings::default()
    });
}

/// Nodes of part number `p` in a mesh.
fn nodes_of(r: &RunResults, p: usize) -> usize {
    r.mesh.parts[p].nodes.len()
}

fn outcome(r: &RunResults) -> &AdaptiveOutcome {
    r.adaptive.as_deref().unwrap()
}

/// The mean movement under an even load f on `face`: f · u is the work of the load.
fn mean(r: &RunResults, target: &Target, axis: usize) -> f64 {
    let Target::Faces { part, faces } = target else {
        unreachable!()
    };
    let key = r.mesh.face_key(*part, faces[0]).unwrap();
    let (mut sum, mut area) = (0.0, 0.0);
    for t in &r.mesh.face_tris[&key] {
        let x = t.map(|n| r.mesh.nodes[n]);
        let a = 0.5 * norm(cross(sub(x[1], x[0]), sub(x[2], x[0])));
        area += a;
        sum += a * t.iter().map(|n| r.displacement[*n][axis]).sum::<f64>() / 3.0;
    }
    sum / area
}

/// An upright on a base plate, bonded, against the same shape as one solid on a fine even
/// mesh. The work of the load is twice the strain energy, and the energy that a mesh misses
/// is the square of its relative error (‖e‖²/‖u‖², Galerkin orthogonality): a target of 5 %
/// allows 0.25 %. The estimate may be off by a factor of 1.5 in energy norm (its measured
/// range is in docs/BENCHMARKS.md, section 12), and the edge of the joint, left out, is an
/// inside corner of 270°: the tolerance is 4 × 0.25 % = 1 %.
#[test]
fn all_parts_are_refined_together_and_joint_edges_are_left_out() {
    if !gmsh() {
        return;
    }
    let base = Solid::cuboid([0.0; 3], [60.0, 30.0, 10.0]);
    let upright = Solid::cuboid([0.0, 0.0, 10.0], [10.0, 30.0, 40.0]);
    let mut m = Model::new(&[upright.clone(), base.clone()]);
    m.fix(m.plane(1, 0, 60.0), FixtureKind::Fixed);
    let top = m.plane(0, 2, 50.0);
    m.force(top.clone(), [-500.0, 0.0, 0.0]);
    m.mesh(12.0, ElementOrder::Linear);
    adaptive(&mut m, 12.0);
    // How many passes it takes depends on the mesh that this computer's Gmsh makes (on Windows
    // the 5 passes of the start settings end just above 12 %); the target is what is tested.
    if let Some(a) = &mut m.p.mesh_cells[0].settings.adaptive {
        a.max_passes = 10;
    }
    let first = m.run();
    let o = outcome(&first);
    println!("{:?}", o.messages(DisplayUnits::MmNMpa));
    for p in &o.passes {
        println!("Tet4: {} nodes, {:.3} %", p.nodes, p.error_percent);
    }
    assert_eq!(o.stop, AdaptiveStop::TargetReached, "Tet4");
    m.mesh(12.0, ElementOrder::Quadratic);
    adaptive(&mut m, 5.0);
    let r = m.run();
    let o = outcome(&r);
    println!("{:?}", o.messages(DisplayUnits::MmNMpa));
    assert_eq!(o.stop, AdaptiveStop::TargetReached, "Tet10");
    assert!(o.passes.len() > 1);
    // The edge of the joint is left out and named.
    let a = assembly(&r);
    let edge = (a.unreliable.iter())
        .find(|x| matches!(x.cause, AreaCause::JointEdge(_)))
        .unwrap();
    assert!(!edge.elements.is_empty());
    assert!(edge.elements.iter().all(|e| o.left_out.contains(e)));
    let text = o.left_out_text().unwrap();
    assert!(text.contains(&edge.text), "{text}");
    // The error of each part, and the border of the fixture on the second part was seen.
    for p in &a.parts {
        println!("{}: error {:?} %", p.name, p.error_percent);
        assert!(p.error_percent.unwrap() > 0.0);
    }

    let mut one = Model::new(&[base.fuse(upright)]);
    one.fix(one.plane(0, 0, 60.0), FixtureKind::Fixed);
    let end = one.plane(0, 2, 50.0);
    one.force(end.clone(), [-500.0, 0.0, 0.0]);
    one.mesh(3.0, ElementOrder::Quadratic);
    let fine = one.run();
    let want = mean(&fine, &end, 0);
    near(
        mean(&r, &top, 0) / want,
        1.0,
        0.01,
        "adaptive: work of the load",
    );
}

/// Two lugs with a pin and different sizes for each part: the pin's area is left out and
/// named, both parts get finer, and a tied joint stays in the target. Statics holds in every
/// pass (the run checks the balance of the last one).
#[test]
fn connector_areas_are_left_out_and_tied_joints_are_not() {
    if !gmsh() {
        return;
    }
    let hole = |z: f64, h: f64| Solid::cylinder([15.0, 15.0, z], [0.0, 0.0, h], 4.0);
    let mut m = Model::new(&[
        Solid::cuboid([0.0; 3], [100.0, 30.0, 8.0]).cut(hole(0.0, 8.0)),
        Solid::cuboid([-70.0, 0.0, 8.0], [100.0, 30.0, 8.0]).cut(hole(8.0, 8.0)),
    ]);
    m.all_joints(JointKind::Sliding);
    let steel = m.p.materials[0].id;
    m.connect(ConnectorKind::Pin(Pin {
        holes: vec![m.round(0), m.round(1)],
        diameter: None,
        material: Some(steel),
        stiff: false,
        hold_turning: false,
        hold_sliding: false,
    }));
    m.fix(m.plane(0, 0, 100.0), FixtureKind::Fixed);
    // Pulled along x and guided, so that the lug does not turn about the pin.
    m.fix(m.plane(1, 1, 0.0), FixtureKind::Roller);
    m.force(m.plane(1, 0, -70.0), [-3_000.0, 0.0, 0.0]);
    let name = m.p.studies[0].assembly.connectors[0].name.clone();
    let start = {
        m.mesh(8.0, ElementOrder::Quadratic);
        [m.run(), m.run_with(&Separate(vec![8.0, 7.0]))]
    };
    adaptive(&mut m, 2.0);
    let end = [m.run(), m.run_with(&Separate(vec![8.0, 7.0]))];
    for (tied, (first, last)) in start.iter().zip(&end).enumerate() {
        let (o, a) = (outcome(last), assembly(last));
        println!("{:?}", o.messages(DisplayUnits::MmNMpa));
        assert!(o.passes.len() > 1);
        assert!(o.last().unwrap().error_percent < o.passes[0].error_percent);
        for p in 0..2 {
            println!("part {p}: {} to {}", nodes_of(first, p), nodes_of(last, p));
        }
        assert!(o.left_out_areas.contains(&format!("pin '{name}'")));
        for area in &a.unreliable {
            let out = area.elements.iter().all(|e| o.left_out.contains(e));
            assert_eq!(
                out,
                !matches!(area.cause, AreaCause::TiedJoint(_)),
                "{}",
                area.text
            );
        }
        let is_tied = a
            .unreliable
            .iter()
            .any(|x| matches!(x.cause, AreaCause::TiedJoint(_)));
        assert_eq!(is_tied, tied == 1);
    }
}

/// The commands refuse these (`simplesim-core/tests/assembly.rs`); the run does so too, for a
/// project that was made another way.
#[test]
fn the_run_refuses_what_does_not_work_with_several_parts() {
    let blocks = || {
        Model::new(&[
            Solid::cuboid([0.0; 3], [10.0; 3]),
            Solid::cuboid([10.0, 0.0, 0.0], [10.0; 3]),
        ])
    };
    if !gmsh() {
        return;
    }
    let ready = || {
        let mut m = blocks();
        m.fix(m.plane(0, 0, 0.0), FixtureKind::Fixed);
        m.force(m.plane(1, 0, 20.0), [10.0, 0.0, 0.0]);
        m
    };
    let run = |m: &Model| {
        simplesim_solver::adaptive::run(&m.p, m.study, &GmshMesher, &RunControl::new())
            .unwrap_err()
            .to_string()
    };
    // Split lines.
    let mut m = ready();
    let sample = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../simplesim-core/tests/data/format_v9_sample.ssim"
    );
    let cut = simplesim_core::file::open(std::path::Path::new(sample)).unwrap();
    let lines = cut
        .parts
        .iter()
        .find(|p| !p.split_lines.is_empty())
        .unwrap();
    m.p.parts[1].split_lines = lines.split_lines.clone();
    let e = run(&m);
    assert!(e.contains("has split lines, which do not work yet"), "{e}");
    // 2D.
    let mut m = ready();
    m.p.studies[0].dimension = Dimension::PlaneStress { thickness: 1.0 };
    m.p.studies[0].section = cut.sections.first().map(|s| s.id);
    m.p.sections = cut.sections.clone();
    let e = run(&m);
    println!("{e}");
    assert!(e.contains("2D study works with one part only"), "{e}");
    // A design study.
    let mut m = ready();
    let id = DesignStudyId(m.id());
    m.p.design_studies.push(DesignStudy {
        id,
        name: "Sweep".into(),
        study: m.study,
        parameter: DesignParameter::MeshSize,
        values: DesignValues::List { values: vec![2.0] },
        table: Vec::new(),
        adaptive_in_each_run: true,
    });
    let e = simplesim_solver::design_run::run_design(
        &m.p,
        id,
        |_, _, _| unreachable!(),
        &RunControl::new(),
        |_| {},
    )
    .unwrap_err();
    assert!(
        e.contains("A design study does not work yet with several parts"),
        "{e}"
    );
}
