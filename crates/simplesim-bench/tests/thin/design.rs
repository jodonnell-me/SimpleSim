//! Design studies of shells, beams and several parts (issue #370): each row is the run that one gets by
//! typing the value, to the last bit, with the joints found again.

use super::*;
use simplesim_core::cross_section::SectionSize;
use simplesim_core::design::{self, DesignParameter, DesignRow, DesignValues, RowState, expand};
use simplesim_core::design_table::{is_out_of_date, parameter_label};
use simplesim_mesh::joints_for_row;
use simplesim_solver::design_run::{DesignEvent, run_design, run_design_row};

/// The rows of a design study over `values`, and the results of each.
fn rows(
    m: &Model,
    parameter: DesignParameter,
    values: &[f64],
) -> (DesignStudyId, Vec<(DesignRow, Option<RunResults>)>) {
    let id = DesignStudyId(
        m.ok(Command::AddDesignStudy {
            name: "Sweep".into(),
            study: m.study,
            parameter,
            values: DesignValues::List {
                values: values.to_vec(),
            },
        })[0],
    );
    let project = m.project();
    let mut out = Vec::new();
    run_design(
        &project,
        id,
        &joints_for_row,
        |p, s, c| simplesim_solver::adaptive::run(p, s, &GmshMesher, c),
        &RunControl::new(),
        |e| {
            if let DesignEvent::Row { row, results, .. } = e {
                out.push((row, results.map(|r| *r)));
            }
        },
    )
    .unwrap();
    assert_eq!(m.project(), project, "the project stays as it was");
    assert_eq!(out.len(), values.len());
    (id, out)
}

/// Each row against the run after `typed` has set the same value in the project; undone afterwards.
fn same_as_typed(
    m: &Model,
    parameter: DesignParameter,
    values: &[f64],
    typed: impl Fn(&Model, f64),
) {
    let (_, rows) = rows(m, parameter, values);
    let mut before: Option<f64> = None;
    for ((row, got), v) in rows.iter().zip(values) {
        assert_eq!(row.state, RowState::Done, "{v}");
        let got = got.as_ref().unwrap();
        let was = m.project();
        typed(m, *v);
        let want = m.run();
        m.s.borrow_mut().undo().unwrap();
        assert_eq!(m.project(), was);
        // Every movement, stress and turn to the last bit, and the number of the table.
        assert_eq!(got.mesh.nodes, want.mesh.nodes);
        assert_eq!(got.displacement, want.displacement);
        assert_eq!(got.stress, want.stress);
        assert_eq!(got.von_mises, want.von_mises);
        assert_eq!(got.thin, want.thin);
        assert_eq!(got.reactions, want.reactions);
        assert_eq!(row.max_von_mises, Some(want.highest_von_mises()));
        assert_eq!(row.min_factor_of_safety, want.lowest_factor_of_safety());
        // The value does something.
        assert_ne!(row.max_von_mises, before);
        before = row.max_von_mises;
    }
}

fn why(row: &DesignRow) -> &str {
    match &row.state {
        RowState::Failed { message } => message,
        other => panic!("{other:?}"),
    }
}

/// A plate that stands on another: two parts of sheets with a joint, whose distance goes by the thickness.
fn tee() -> (Model, PartId, PartId) {
    let m = Model::new();
    let base = m.surface("Base", "Rectangle(1) = {0,0,0, 100,80, 0};", 4.0);
    let web = m.surface(
        "Web",
        "Rectangle(1) = {0,0,0, 80,60, 0};
Rotate {{1,0,0}, {0,0,0}, Pi/2} { Surface{1}; }
Rotate {{0,0,1}, {0,0,0}, Pi/2} { Surface{1}; }
Translate {50,0,2} { Surface{1}; }",
        3.0,
    );
    m.size(10.0);
    m.fix(m.edges(base, |x| x[0].abs() < 1e-6), FixtureKind::Fixed);
    m.force(m.edges(web, |x| x[2] > 61.9), [0.0, 0.0, -60.0]);
    (m, base, web)
}

#[test]
fn thickness_of_a_part_with_a_joint() {
    if !gmsh() {
        return;
    }
    let (m, base, _) = tee();
    let joints = m.joints();
    assert_eq!(joints.len(), 1);
    let of = |part, faces| DesignParameter::Thickness { part, faces };
    same_as_typed(&m, of(base, None), &[4.0, 6.0], |m, v| {
        m.sheet(base, |f| f.typed = Some(v));
    });
    // Another thickness needs another search; a run with the old joints is refused.
    let key = |t: f64| {
        let mut p = m.project();
        let d = p.design_studies[0].clone();
        design::apply(&mut p, &d, &design::DesignValue::Number { value: t }).unwrap();
        let current = simplesim_core::assembly::joints_current(&p, m.study);
        (current, joints_for_row(&p, m.study).unwrap().unwrap())
    };
    let ((same, a), (other, b)) = (key(4.0), key(6.0));
    assert!(same && !other && a.key != b.key);
    // Thinner, the base is 0.5 mm below the web: the row says that the joint is gone.
    let (_, thin) = rows(&m, of(base, None), &[4.0, 3.0]);
    assert_eq!(thin[0].0.note, None);
    assert!(why(&thin[1].0).contains("'Web' is not held or joined"));
    let note = format!(
        "joint '{}' is gone, as the parts do not touch there with this value",
        joints[0].name
    );
    assert_eq!(thin[1].0.note.as_deref(), Some(note.as_str()));
    // A joint that is switched off stays off in every row: the web is then held by nothing.
    m.ok(Command::SetSuppressed {
        id: joints[0].id.0,
        suppressed: true,
    });
    let (_, off) = rows(&m, of(base, None), &[6.0]);
    assert!(why(&off[0].0).contains("Web"), "{:?}", off[0].0);
}

/// Too thick a sheet is a failed row with its reason, and the rows after it run.
#[test]
fn a_thickness_that_does_not_run() {
    if !gmsh() {
        return;
    }
    let (m, _, web) = tee();
    let part = DesignParameter::Thickness {
        part: web,
        faces: None,
    };
    let (id, rows) = rows(&m, part, &[3.0, 40.0, 5.0]);
    assert_eq!(rows[0].0.state, RowState::Done);
    let text = why(&rows[1].0);
    assert!(
        text.contains("Part 'Web'") && text.contains("Calculate the part as a solid"),
        "{text}"
    );
    assert_eq!(rows[2].0.state, RowState::Done);
    // The table is out of date after a change of the project, and current again when that is undone.
    for (index, (row, _)) in rows.into_iter().enumerate() {
        m.ok(Command::RecordDesignRow { id, index, row });
    }
    let stale = || {
        let p = m.project();
        is_out_of_date(&p, p.design_study(id).unwrap())
    };
    assert!(!stale());
    m.sheet(web, |f| f.typed = Some(3.5));
    assert!(stale());
    m.s.borrow_mut().undo().unwrap();
    assert!(!stale());
}

/// Two faces side by side with their own thickness, of which one is varied.
#[test]
fn thickness_of_one_face() {
    if !gmsh() {
        return;
    }
    let m = Model::new();
    let script = "Rectangle(1) = {0,0,0, 50,60, 0};
Rectangle(2) = {50,0,0, 50,60, 0};
BooleanFragments{ Surface{1:2}; Delete; }{}";
    let p = m.surface("Strip", script, 4.0);
    m.size(10.0);
    m.fix(m.edges(p, |x| x[0].abs() < 1e-6), FixtureKind::Fixed);
    m.force(m.edges(p, |x| x[0] > 99.9), [0.0, 0.0, -50.0]);
    let near = m.face_ids(p, |f| f.centroid.x < 50.0);
    let parameter = DesignParameter::Thickness {
        part: p,
        faces: Some(near.clone()),
    };
    same_as_typed(&m, parameter, &[3.0, 5.0], |m, v| {
        m.sheet(p, |f| {
            if f.face == near[0] {
                f.typed = Some(v);
            }
        });
    });
}

/// A post on a plate: the size of its tube changes where the joint holds the plate.
#[test]
fn sizes_of_a_cross_section_on_a_plate() {
    if !gmsh() {
        return;
    }
    let m = Model::new();
    let plate = m.surface("Plate", "Rectangle(1) = {-100,-100,0, 200,200, 0};", 5.0);
    let tube = |side: f64, wall: f64| SectionShape::RectangularTube {
        height: side,
        width: side,
        wall,
    };
    let s = m.section("Post", tube(30.0, 3.0));
    let ends = [[0.0, 0.0, 2.5], [0.0, 0.0, 400.0]];
    let f = m.frame("Frame", &ends, vec![beam(1, 1, 2, s)]);
    m.size(20.0);
    m.fix(m.edges(plate, |_| true), FixtureKind::Fixed);
    m.force(points(f, &[2]), [100.0, 0.0, 0.0]);
    assert_eq!(m.joints().len(), 1);
    let of = |size| DesignParameter::CrossSection {
        cross_section: s,
        size,
    };
    let set = |m: &Model, shape| {
        m.ok(Command::UpdateCrossSection { id: s, shape });
    };
    same_as_typed(&m, of(SectionSize::Side), &[30.0, 40.0], |m, v| {
        set(m, tube(v, 3.0));
    });
    same_as_typed(&m, of(SectionSize::Wall), &[2.0, 3.0], |m, v| {
        set(m, tube(30.0, v));
    });
    // A wall as thick as half the tube makes no tube.
    m.ok(Command::SetDisplayUnits {
        units: DisplayUnits::Ips,
    });
    let (id, rows) = rows(&m, of(SectionSize::Wall), &[15.24, 3.0]);
    assert_eq!(
        why(&rows[0].0),
        "Value 0.6 in: with this wall thickness, the wall must be thinner than half the shorter side."
    );
    assert_eq!(rows[1].0.state, RowState::Done);
    let p = m.project();
    assert_eq!(
        parameter_label(&p, p.design_study(id).unwrap(), p.display_units),
        "Cross-section 'Post' wall thickness (in)"
    );
}

/// The old settings with several parts: load, mesh size and material.
#[test]
fn other_settings_of_a_study_with_several_parts() {
    if !gmsh() {
        return;
    }
    let (m, base, web) = tee();
    let load = m.project().load_cells[0].loads[0].clone();
    let size = DesignParameter::Load {
        load: load.id,
        field: design::LoadField::Size,
    };
    same_as_typed(&m, size, &[60.0, 90.0], |m, v| {
        m.ok(Command::UpdateLoad {
            id: load.id,
            name: load.name.clone(),
            target: load.target.clone(),
            kind: force([0.0, 0.0, -v]),
        });
    });
    same_as_typed(&m, DesignParameter::MeshSize, &[10.0, 14.0], |m, v| {
        m.size(v);
    });
    // Material: it is that of the parts without their own, and refused when each has its own.
    let alu = m.material("Alu", 70_000.0, 0.33);
    let own = |part| Command::SetPartMaterial {
        study: m.study,
        part,
        material: Some(alu),
        orientation: None,
    };
    m.ok(own(web));
    let d = DesignStudyId(
        m.ok(Command::AddDesignStudy {
            name: "Materials".into(),
            study: m.study,
            parameter: DesignParameter::Material,
            values: DesignValues::Materials {
                materials: vec![alu],
            },
        })[0],
    );
    let row = |m: &Model| {
        let p = m.project();
        let d = p.design_study(d).unwrap();
        let solve = &mut |p: &Project, s: StudyId, c: &RunControl| {
            simplesim_solver::adaptive::run(p, s, &GmshMesher, c)
        };
        let value = expand(&d.values)[0];
        run_design_row(&p, d, value, &joints_for_row, solve, &RunControl::new())
    };
    let (_, got) = row(&m);
    m.ok(Command::SetStudyMaterial {
        study: m.study,
        material: Some(alu),
    });
    assert_eq!(got.unwrap().displacement, m.run().displacement);
    m.ok(own(base));
    let text = "every part of study 'Static' has its own material";
    assert!(why(&row(&m).0).contains(text));
    assert!(
        m.project()
            .warnings()
            .iter()
            .any(|w| w.message.contains(text))
    );
}
