//! Acceptance tests for file format version 7 (issue #299, SimpleSim 0.9.2): local
//! coordinate systems, loads by equation, force per area, the centrifugal load, the
//! cylindrical fixture, design studies and report settings; their commands with undo and
//! redo; the migration of a frozen version 6 file.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use simplesim_core::coords::{CsDefinition, Frame};
use simplesim_core::design::{
    DesignParameter, DesignRow, DesignValue, DesignValues, FixtureField, LoadField, RowState,
};
use simplesim_core::report::{
    Component, ComponentQuantity, ReportPlot, ReportSettings, ResultComponent,
};
use simplesim_core::run::{not_solved_yet, study_inputs_hash};
use simplesim_core::*;
use std::path::Path;

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn close(a: Vec3, b: Vec3) -> bool {
    a.minus(b).length() < 1e-12
}

fn plane(id: u32, centroid: Vec3, normal: Vec3) -> Face {
    Face {
        id: FaceId(id),
        kind: FaceKind::Plane,
        area: 100.0,
        centroid,
        normal: Some(normal),
        axis: None,
        radius: None,
        fingerprint: format!("plane-{id}"),
    }
}

/// A round hole of radius 5 along Z through (20, 0, 0).
fn hole(id: u32) -> Face {
    Face {
        id: FaceId(id),
        kind: FaceKind::Cylinder,
        area: 314.0,
        centroid: v(20.0, 0.0, 5.0),
        normal: None,
        axis: Some(Axis {
            origin: v(20.0, 0.0, 0.0),
            direction: v(0.0, 0.0, 2.0),
        }),
        radius: Some(5.0),
        fingerprint: format!("hole-{id}"),
    }
}

fn line_edge(id: u32, a: Vec3, b: Vec3) -> PartEdge {
    PartEdge {
        id: PartEdgeId(id),
        kind: EdgeKind::Line,
        length: b.minus(a).length(),
        start: a,
        end: b,
        midpoint: v((a.x + b.x) / 2.0, (a.y + b.y) / 2.0, (a.z + b.z) / 2.0),
        fingerprint: format!("line-{id}"),
        circle: None,
    }
}

/// The full circle at the top of the hole (z = 10), with its circle known.
fn circle_edge(id: u32) -> PartEdge {
    PartEdge {
        id: PartEdgeId(id),
        kind: EdgeKind::Arc,
        length: 31.4,
        start: v(25.0, 0.0, 10.0),
        end: v(25.0, 0.0, 10.0),
        midpoint: v(15.0, 0.0, 10.0),
        fingerprint: format!("circle-{id}"),
        circle: Some(EdgeCircle {
            centre: v(20.0, 0.0, 10.0),
            normal: v(0.0, 0.0, 1.0),
            radius: 5.0,
        }),
    }
}

/// Faces: 1 bottom (z = 0, normal -Z), 2 top (z = 10, normal +Z), 3 the hole. Edges:
/// 1 along X on the bottom, 2 along Z (a vertical corner), 3 the circle round the hole.
fn faces() -> Vec<Face> {
    vec![
        plane(1, v(20.0, 0.0, 0.0), v(0.0, 0.0, -1.0)),
        plane(2, v(20.0, 0.0, 10.0), v(0.0, 0.0, 1.0)),
        hole(3),
    ]
}

fn edges() -> Vec<PartEdge> {
    vec![
        line_edge(1, v(0.0, 0.0, 0.0), v(40.0, 0.0, 0.0)),
        line_edge(2, v(0.0, 0.0, 0.0), v(0.0, 0.0, 10.0)),
        circle_edge(3),
    ]
}

struct World {
    s: Session,
    part: PartId,
    study: StudyId,
}

fn world() -> World {
    let mut s = Session::new(Project::new("Format 7"));
    let part = PartId(
        s.apply(Command::AddPart {
            name: "Plate".into(),
            step: StepFile::new("plate.step", b"plate".to_vec()),
            faces: faces(),
            edges: edges(),
        })
        .unwrap()
        .created[0],
    );
    let study = StudyId(
        s.apply(Command::NewStudy {
            name: "Static".into(),
            dimension: Dimension::Solid3d,
            part: Some(part),
            section: None,
        })
        .unwrap()
        .created[0],
    );
    World { s, part, study }
}

fn faces_of(part: PartId, ids: &[u32]) -> Target {
    Target::Faces {
        part,
        faces: ids.iter().map(|i| FaceId(*i)).collect(),
    }
}

fn add_cs(w: &mut World, name: &str, definition: CsDefinition) -> Result<CsId, CommandError> {
    w.s.apply(Command::AddCoordinateSystem {
        name: name.into(),
        definition,
    })
    .map(|o| CsId(o.created[0]))
}

fn add_load(
    w: &mut World,
    name: &str,
    target: Target,
    kind: LoadKind,
) -> Result<LoadId, CommandError> {
    w.s.apply(Command::AddLoad {
        study: w.study,
        name: name.into(),
        target,
        kind,
    })
    .map(|o| LoadId(o.created[0]))
}

fn add_fixture(
    w: &mut World,
    name: &str,
    target: Target,
    kind: FixtureKind,
) -> Result<FixtureId, CommandError> {
    w.s.apply(Command::AddFixture {
        study: w.study,
        name: name.into(),
        target,
        kind,
    })
    .map(|o| FixtureId(o.created[0]))
}

fn equation(text: &str, system: Option<CsId>) -> Magnitude {
    Magnitude::Equation {
        text: text.into(),
        system,
    }
}

// ---------------------------------------------------------------------------------
// Coordinate systems

#[test]
fn coordinate_systems_three_ways_with_undo_redo() {
    let mut w = world();
    let part = w.part;
    let a = add_cs(
        &mut w,
        "Three points",
        CsDefinition::ThreePoints {
            origin: v(1.0, 1.0, 0.0),
            x_point: v(1.0, 5.0, 0.0),
            xy_point: v(-3.0, 1.0, 0.0),
        },
    )
    .unwrap();
    let c = w.s.project().coordinate_system(a).unwrap();
    assert!(close(c.frame.x, v(0.0, 1.0, 0.0)));
    assert!(close(c.frame.y, v(-1.0, 0.0, 0.0)));
    assert!(close(c.frame.z, v(0.0, 0.0, 1.0)));
    assert_eq!(c.name, "Three points");

    // Face + edge on a flat face: Z = the top face's normal, X along the bottom edge,
    // origin at the edge's start.
    let b = add_cs(
        &mut w,
        "Top",
        CsDefinition::FaceEdge {
            part,
            face: FaceId(2),
            edge: PartEdgeId(1),
        },
    )
    .unwrap();
    let f = w.s.project().coordinate_system(b).unwrap().frame;
    assert!(close(f.z, v(0.0, 0.0, 1.0)));
    assert!(close(f.x, v(1.0, 0.0, 0.0)));
    assert!(close(f.origin, v(0.0, 0.0, 0.0)));
    // Face + edge on a round face: Z along the hole's axis, origin on the axis.
    let h = add_cs(
        &mut w,
        "Hole",
        CsDefinition::FaceEdge {
            part,
            face: FaceId(3),
            edge: PartEdgeId(1),
        },
    )
    .unwrap();
    let f = w.s.project().coordinate_system(h).unwrap().frame;
    assert!(close(f.z, v(0.0, 0.0, 1.0)));
    assert!(close(f.origin, v(20.0, 0.0, 0.0)));
    assert!(close(f.x, v(1.0, 0.0, 0.0)));

    // Typed: 90 degrees about Z.
    let t = add_cs(
        &mut w,
        "Typed",
        CsDefinition::Typed {
            origin: v(0.0, 0.0, 5.0),
            angles_deg: [0.0, 0.0, 90.0],
        },
    )
    .unwrap();
    let before = w.s.project().clone();
    let f = before.coordinate_system(t).unwrap().frame;
    assert!(close(f.x, v(0.0, 1.0, 0.0)));

    // Edit, rename, undo, redo.
    w.s.apply(Command::UpdateCoordinateSystem {
        id: t,
        definition: CsDefinition::Typed {
            origin: v(0.0, 0.0, 5.0),
            angles_deg: [0.0, 0.0, 0.0],
        },
    })
    .unwrap();
    assert!(close(
        w.s.project().coordinate_system(t).unwrap().frame.x,
        v(1.0, 0.0, 0.0)
    ));
    let after = w.s.project().clone();
    w.s.undo().unwrap();
    assert_eq!(w.s.project(), &before);
    w.s.redo().unwrap();
    assert_eq!(w.s.project(), &after);
    let o =
        w.s.apply(Command::Rename {
            id: t.0,
            name: "Turned".into(),
        })
        .unwrap();
    // The label names the object as it is after the change (as for every rename).
    assert_eq!(
        o.description,
        "Rename coordinate system 'Turned' to 'Turned'"
    );
    assert_eq!(w.s.project().name_of(t.0), Some("Turned"));
    w.s.apply(Command::Delete { id: t.0 }).unwrap();
    assert!(w.s.project().coordinate_system(t).is_none());
    w.s.undo().unwrap();
    assert!(w.s.project().coordinate_system(t).is_some());
}

#[test]
fn bad_coordinate_systems_are_refused_in_plain_english() {
    let mut w = world();
    let part = w.part;
    let before = w.s.project().clone();
    let e = add_cs(
        &mut w,
        "Line",
        CsDefinition::ThreePoints {
            origin: v(0.0, 0.0, 0.0),
            x_point: v(1.0, 0.0, 0.0),
            xy_point: v(5.0, 0.0, 0.0),
        },
    )
    .unwrap_err();
    assert!(e.to_string().contains("on one line"), "{e}");
    let e = add_cs(
        &mut w,
        "Same",
        CsDefinition::ThreePoints {
            origin: v(1.0, 1.0, 1.0),
            x_point: v(1.0, 1.0, 1.0),
            xy_point: v(5.0, 0.0, 0.0),
        },
    )
    .unwrap_err();
    assert!(e.to_string().contains("must differ from the origin"), "{e}");
    // The vertical edge runs along the top face's normal: it cannot set X.
    let e = add_cs(
        &mut w,
        "Along",
        CsDefinition::FaceEdge {
            part,
            face: FaceId(2),
            edge: PartEdgeId(2),
        },
    )
    .unwrap_err();
    assert!(
        e.to_string().contains("runs along the face's normal"),
        "{e}"
    );
    let e = add_cs(
        &mut w,
        "Missing",
        CsDefinition::FaceEdge {
            part,
            face: FaceId(99),
            edge: PartEdgeId(1),
        },
    )
    .unwrap_err();
    assert!(e.to_string().contains("has no face 99"), "{e}");
    assert_eq!(w.s.project(), &before);
}

#[test]
fn a_coordinate_system_in_use_cannot_be_deleted() {
    let mut w = world();
    let part = w.part;
    let cs = add_cs(
        &mut w,
        "Tank",
        CsDefinition::Typed {
            origin: v(0.0, 0.0, 10.0),
            angles_deg: [0.0, 0.0, 0.0],
        },
    )
    .unwrap();
    add_load(
        &mut w,
        "Water",
        faces_of(part, &[1]),
        LoadKind::Pressure {
            value: equation("0.01 * (0 - z)", Some(cs)),
        },
    )
    .unwrap();
    add_fixture(
        &mut w,
        "Push",
        faces_of(part, &[2]),
        FixtureKind::Displacement {
            x: Some(0.1),
            y: None,
            z: None,
            system: Some(cs),
        },
    )
    .unwrap();
    let e = w.s.apply(Command::Delete { id: cs.0 }).unwrap_err();
    assert_eq!(
        e.to_string(),
        "Coordinate system 'Tank' is used by load 'Water' and fixture 'Push'. Remove those uses first."
    );
    // Changing it makes the study need a run and changes its inputs.
    let hash = study_inputs_hash(w.s.project(), w.study).unwrap();
    w.s.apply(Command::UpdateCoordinateSystem {
        id: cs,
        definition: CsDefinition::Typed {
            origin: v(0.0, 0.0, 12.0),
            angles_deg: [0.0, 0.0, 0.0],
        },
    })
    .unwrap();
    assert_ne!(study_inputs_hash(w.s.project(), w.study).unwrap(), hash);
    assert_eq!(
        w.s.project().study(w.study).unwrap().status,
        StudyStatus::NeedsReRun
    );
    // A load naming a coordinate system that does not exist is refused.
    let e = add_load(
        &mut w,
        "Ghost",
        faces_of(part, &[2]),
        LoadKind::Force {
            direction: ForceDirection::Vector {
                force: v(1.0, 0.0, 0.0),
                system: Some(CsId(999)),
            },
            distribution: ForceDistribution::Total,
        },
    )
    .unwrap_err();
    assert!(
        e.to_string()
            .contains("Load 'Ghost' uses coordinate system 999, which does not exist."),
        "{e}"
    );
}

// ---------------------------------------------------------------------------------
// Loads

#[test]
fn loads_by_equation_force_per_area_and_centrifugal() {
    let mut w = world();
    let part = w.part;
    let p = add_load(
        &mut w,
        "Tank pressure",
        faces_of(part, &[1]),
        LoadKind::Pressure {
            value: equation("0.1 + 0.02*z", None),
        },
    )
    .unwrap();
    let e = add_load(
        &mut w,
        "Typo",
        faces_of(part, &[1]),
        LoadKind::Pressure {
            value: equation("0.1 + q", None),
        },
    )
    .unwrap_err();
    assert_eq!(
        e.to_string(),
        "Load 'Typo': Unknown name 'q'. Use x, y, z or r."
    );
    let fpa = add_load(
        &mut w,
        "Wind",
        faces_of(part, &[2]),
        LoadKind::ForcePerArea {
            value: Magnitude::Value(0.2),
            direction: AreaDirection::Vector {
                direction: v(1.0, 0.0, 0.0),
                system: None,
            },
        },
    )
    .unwrap();
    let e = add_load(
        &mut w,
        "Nowhere",
        faces_of(part, &[2]),
        LoadKind::ForcePerArea {
            value: Magnitude::Value(0.2),
            direction: AreaDirection::Vector {
                direction: v(0.0, 0.0, 0.0),
                system: None,
            },
        },
    )
    .unwrap_err();
    assert!(e.to_string().contains("needs a direction"), "{e}");
    let spin = add_load(
        &mut w,
        "Spin",
        Target::Body,
        LoadKind::Centrifugal {
            rpm: 3000.0,
            axis: SpinAxis::Face {
                part,
                face: FaceId(3),
            },
            angular_acceleration: 0.0,
        },
    )
    .unwrap();
    let axis = coords::spin_axis(
        w.s.project(),
        &SpinAxis::Face {
            part,
            face: FaceId(3),
        },
    )
    .unwrap();
    assert!(close(axis.direction, v(0.0, 0.0, 1.0)));
    assert!(close(axis.origin, v(20.0, 0.0, 0.0)));
    let edge_axis = coords::spin_axis(
        w.s.project(),
        &SpinAxis::Edge {
            part,
            edge: PartEdgeId(3),
        },
    )
    .unwrap();
    assert!(close(edge_axis.origin, v(20.0, 0.0, 10.0)));
    // A flat face has no axis; a straight edge is not round; a spin load is on the body.
    let e = add_load(
        &mut w,
        "Flat spin",
        Target::Body,
        LoadKind::Centrifugal {
            rpm: 100.0,
            axis: SpinAxis::Face {
                part,
                face: FaceId(1),
            },
            angular_acceleration: 0.0,
        },
    )
    .unwrap_err();
    assert!(e.to_string().contains("Pick a round face"), "{e}");
    let e = add_load(
        &mut w,
        "Line spin",
        Target::Body,
        LoadKind::Centrifugal {
            rpm: 100.0,
            axis: SpinAxis::Edge {
                part,
                edge: PartEdgeId(1),
            },
            angular_acceleration: 0.0,
        },
    )
    .unwrap_err();
    assert!(e.to_string().contains("Pick a round edge"), "{e}");
    let e = add_load(
        &mut w,
        "Face spin",
        faces_of(part, &[1]),
        LoadKind::Centrifugal {
            rpm: 100.0,
            axis: SpinAxis::Global { axis: PartAxis::Z },
            angular_acceleration: 0.0,
        },
    )
    .unwrap_err();
    assert!(e.to_string().contains("acts on the whole part"), "{e}");

    // The solver refuses them for now, naming the first one, in plain English.
    let p_ = w.s.project();
    let loads = &p_
        .load_cell(p_.study(w.study).unwrap().load_cell)
        .unwrap()
        .loads;
    assert_eq!(
        not_solved_yet(&[], loads).unwrap(),
        "Load 'Tank pressure': a pressure given by an equation is not solved yet. Suppress it to run the study."
    );
    for id in [p.0, fpa.0] {
        w.s.apply(Command::SetSuppressed {
            id,
            suppressed: true,
        })
        .unwrap();
    }
    let p_ = w.s.project();
    let loads = &p_
        .load_cell(p_.study(w.study).unwrap().load_cell)
        .unwrap()
        .loads;
    assert_eq!(
        not_solved_yet(&[], loads).unwrap(),
        "Load 'Spin': centrifugal loads are not solved yet. Suppress it to run the study."
    );
    w.s.apply(Command::SetSuppressed {
        id: spin.0,
        suppressed: true,
    })
    .unwrap();
    let p_ = w.s.project();
    let loads = &p_
        .load_cell(p_.study(w.study).unwrap().load_cell)
        .unwrap()
        .loads;
    assert_eq!(not_solved_yet(&[], loads), None);
}

#[test]
fn a_compiled_equation_uses_its_coordinate_system() {
    let mut w = world();
    let cs = add_cs(
        &mut w,
        "Hole axis",
        CsDefinition::Typed {
            origin: v(20.0, 0.0, 0.0),
            angles_deg: [0.0, 0.0, 0.0],
        },
    )
    .unwrap();
    let m = equation("2*r + z", Some(cs));
    let c = m.compile(w.s.project()).unwrap();
    // A point 3 mm from the hole's axis, 4 mm up: r = 3 (local), z = 4.
    assert!((c.at(v(23.0, 0.0, 4.0)) - 10.0).abs() < 1e-12);
    // Global: r is the distance from global Z.
    let g = equation("r", None).compile(w.s.project()).unwrap();
    assert!((g.at(v(3.0, 4.0, 9.0)) - 5.0).abs() < 1e-12);
    assert_eq!(
        Magnitude::Value(1.5)
            .compile(w.s.project())
            .unwrap()
            .at(v(1.0, 2.0, 3.0)),
        1.5
    );
    assert!(
        equation("1", Some(CsId(77)))
            .compile(w.s.project())
            .is_err()
    );
}

// ---------------------------------------------------------------------------------
// Cylindrical fixture

#[test]
fn cylindrical_fixture_needs_round_faces_on_one_axis() {
    let mut w = world();
    let part = w.part;
    let kind = FixtureKind::Cylindrical {
        radial: Movement::Fixed,
        tangential: Movement::Given { value: 1.5 },
        axial: Movement::Free,
    };
    let id = add_fixture(&mut w, "Bearing seat", faces_of(part, &[3]), kind.clone()).unwrap();
    let e = add_fixture(&mut w, "Flat", faces_of(part, &[1]), kind.clone()).unwrap_err();
    assert!(e.to_string().contains("needs round faces"), "{e}");
    let e = add_fixture(
        &mut w,
        "On edges",
        Target::PartEdges {
            part,
            edges: vec![PartEdgeId(1)],
        },
        kind,
    )
    .unwrap_err();
    assert!(
        e.to_string()
            .contains("a cylindrical fixture holds a round face"),
        "{e}"
    );
    // Every direction free: a warning, not an error.
    w.s.apply(Command::UpdateFixture {
        id,
        name: "Bearing seat".into(),
        target: faces_of(part, &[3]),
        kind: FixtureKind::Cylindrical {
            radial: Movement::Free,
            tangential: Movement::Free,
            axial: Movement::Free,
        },
    })
    .unwrap();
    let warnings = w.s.project().warnings();
    assert!(
        warnings.iter().any(|p| p
            .message
            .starts_with("Fixture 'Bearing seat' holds nothing")),
        "{warnings:?}"
    );
    let p = w.s.project();
    let fixtures = &p
        .fixture_cell(p.study(w.study).unwrap().fixture_cell)
        .unwrap()
        .fixtures;
    assert_eq!(
        not_solved_yet(fixtures, &[]).unwrap(),
        "Fixture 'Bearing seat': cylindrical fixtures are not solved yet. Suppress it to run the study."
    );
}

// ---------------------------------------------------------------------------------
// Design studies

#[test]
fn design_study_set_up_table_and_undo() {
    let mut w = world();
    let part = w.part;
    let force = add_load(
        &mut w,
        "Pull",
        faces_of(part, &[2]),
        LoadKind::Force {
            direction: ForceDirection::Vector {
                force: v(0.0, 0.0, 100.0),
                system: None,
            },
            distribution: ForceDistribution::Total,
        },
    )
    .unwrap();
    let ds = DesignStudyId(
        w.s.apply(Command::AddDesignStudy {
            name: "Force sweep".into(),
            study: w.study,
            parameter: DesignParameter::Load {
                load: force,
                field: LoadField::Size,
            },
            values: DesignValues::Range {
                from: 100.0,
                to: 500.0,
                steps: 5,
            },
        })
        .unwrap()
        .created[0],
    );
    let d = w.s.project().design_study(ds).unwrap();
    assert_eq!(d.table.len(), 5);
    assert!(d.table.iter().all(|r| r.state == RowState::NotRun));
    assert_eq!(d.table[4].value, DesignValue::Number { value: 500.0 });

    // Recording a run, then a wrong index and a wrong value are refused.
    let row = DesignRow {
        value: DesignValue::Number { value: 300.0 },
        state: RowState::Done,
        max_von_mises: Some(12.5),
        max_displacement: Some(0.01),
        min_factor_of_safety: Some(20.0),
        pass: Some(true),
    };
    let o =
        w.s.apply(Command::RecordDesignRow {
            id: ds,
            index: 2,
            row: row.clone(),
        })
        .unwrap();
    assert_eq!(o.description, "Record run 3 of design study 'Force sweep'");
    assert_eq!(w.s.project().design_study(ds).unwrap().table[2], row);
    let e =
        w.s.apply(Command::RecordDesignRow {
            id: ds,
            index: 9,
            row: row.clone(),
        })
        .unwrap_err();
    assert_eq!(
        e.to_string(),
        "Design study 'Force sweep' has no run 10 (it has 5)."
    );
    let e =
        w.s.apply(Command::RecordDesignRow {
            id: ds,
            index: 1,
            row: row.clone(),
        })
        .unwrap_err();
    assert!(e.to_string().contains("is for another value"), "{e}");
    w.s.undo().unwrap();
    assert_eq!(
        w.s.project().design_study(ds).unwrap().table[2].state,
        RowState::NotRun
    );
    w.s.redo().unwrap();
    assert_eq!(w.s.project().design_study(ds).unwrap().table[2], row);
    w.s.apply(Command::ClearDesignTable { id: ds }).unwrap();
    assert!(
        w.s.project()
            .design_study(ds)
            .unwrap()
            .table
            .iter()
            .all(|r| r.state == RowState::NotRun)
    );

    // The load and the study it varies cannot be deleted while it does.
    let e = w.s.apply(Command::Delete { id: force.0 }).unwrap_err();
    assert_eq!(
        e.to_string(),
        "Load 'Pull' is used by design study 'Force sweep'. Remove those uses first."
    );
    let e = w.s.apply(Command::Delete { id: w.study.0 }).unwrap_err();
    assert!(e.to_string().contains("design study 'Force sweep'"), "{e}");

    // Bad values are refused; changing the set-up starts the table again.
    let e =
        w.s.apply(Command::UpdateDesignStudy {
            id: ds,
            study: w.study,
            parameter: DesignParameter::MeshSize,
            values: DesignValues::List {
                values: vec![2.0, -1.0],
            },
        })
        .unwrap_err();
    assert_eq!(
        e.to_string(),
        "Design study 'Force sweep': a mesh size must be above zero."
    );
    w.s.apply(Command::UpdateDesignStudy {
        id: ds,
        study: w.study,
        parameter: DesignParameter::MeshSize,
        values: DesignValues::List {
            values: vec![4.0, 2.0, 1.0],
        },
    })
    .unwrap();
    assert_eq!(w.s.project().design_study(ds).unwrap().table.len(), 3);
    w.s.apply(Command::Delete { id: ds.0 }).unwrap();
    w.s.apply(Command::Delete { id: force.0 }).unwrap();
}

#[test]
fn design_apply_changes_only_a_scratch_copy() {
    let mut w = world();
    let part = w.part;
    let fixture = add_fixture(
        &mut w,
        "Seat",
        faces_of(part, &[3]),
        FixtureKind::Cylindrical {
            radial: Movement::Fixed,
            tangential: Movement::Fixed,
            axial: Movement::Fixed,
        },
    )
    .unwrap();
    let ds = DesignStudyId(
        w.s.apply(Command::AddDesignStudy {
            name: "Turn".into(),
            study: w.study,
            parameter: DesignParameter::Fixture {
                fixture,
                field: FixtureField::Tangential,
            },
            values: DesignValues::List {
                values: vec![0.5, 1.0],
            },
        })
        .unwrap()
        .created[0],
    );
    let d = w.s.project().design_study(ds).unwrap().clone();
    let mut scratch = w.s.project().clone();
    design::apply(&mut scratch, &d, &DesignValue::Number { value: 1.0 }).unwrap();
    let kind = &scratch
        .fixture_cells
        .iter()
        .flat_map(|c| &c.fixtures)
        .next()
        .unwrap()
        .kind;
    assert!(matches!(
        kind,
        FixtureKind::Cylindrical {
            tangential: Movement::Given { value: 1.0 },
            ..
        }
    ));
    // The user's project is not touched.
    let kind =
        &w.s.project()
            .fixture_cells
            .iter()
            .flat_map(|c| &c.fixtures)
            .next()
            .unwrap()
            .kind;
    assert!(matches!(
        kind,
        FixtureKind::Cylindrical {
            tangential: Movement::Fixed,
            ..
        }
    ));
    // A field the fixture does not have is a warning on the project.
    w.s.apply(Command::UpdateDesignStudy {
        id: ds,
        study: w.study,
        parameter: DesignParameter::Fixture {
            fixture,
            field: FixtureField::Stiffness,
        },
        values: DesignValues::List { values: vec![1.0] },
    })
    .unwrap();
    let warnings = w.s.project().warnings();
    assert!(
        warnings.iter().any(|p| p.message
            == "Design study 'Turn': fixture 'Seat': only an elastic support has a stiffness"),
        "{warnings:?}"
    );
}

// ---------------------------------------------------------------------------------
// Report settings

#[test]
fn report_settings_with_undo() {
    let mut w = world();
    assert_eq!(w.s.project().report, ReportSettings::default());
    let cs = add_cs(
        &mut w,
        "Axis",
        CsDefinition::Typed {
            origin: v(0.0, 0.0, 0.0),
            angles_deg: [0.0, 0.0, 0.0],
        },
    )
    .unwrap();
    let settings = ReportSettings {
        title: "Bracket check".into(),
        author: "A. Engineer".into(),
        company: "Example Ltd".into(),
        notes: "Load case 1.".into(),
        plots: vec![
            ReportPlot::VonMises,
            ReportPlot::Component {
                component: ResultComponent {
                    quantity: ComponentQuantity::Stress,
                    component: Component::Hoop,
                    system: Some(cs),
                },
            },
        ],
    };
    w.s.apply(Command::SetReportSettings {
        settings: settings.clone(),
    })
    .unwrap();
    assert_eq!(w.s.project().report, settings);
    let e = w.s.apply(Command::Delete { id: cs.0 }).unwrap_err();
    assert!(e.to_string().contains("a plot of the report"), "{e}");
    w.s.undo().unwrap(); // the failed delete left nothing to undo: this undoes the settings
    assert_eq!(w.s.project().report, ReportSettings::default());
    let mut bad = settings;
    bad.plots = vec![ReportPlot::Component {
        component: ResultComponent {
            quantity: ComponentQuantity::Displacement,
            component: Component::Xy,
            system: None,
        },
    }];
    let e =
        w.s.apply(Command::SetReportSettings { settings: bad })
            .unwrap_err();
    assert!(
        e.to_string()
            .contains("a displacement has no shear component"),
        "{e}"
    );
}

// ---------------------------------------------------------------------------------
// Files

/// A project using every part of format 7.
fn everything() -> World {
    let mut w = world();
    let part = w.part;
    let cs = add_cs(
        &mut w,
        "Local",
        CsDefinition::FaceEdge {
            part,
            face: FaceId(3),
            edge: PartEdgeId(1),
        },
    )
    .unwrap();
    add_load(
        &mut w,
        "Equation",
        faces_of(part, &[1]),
        LoadKind::Pressure {
            value: equation("max(0, 1 - r/50)", Some(cs)),
        },
    )
    .unwrap();
    let pull = add_load(
        &mut w,
        "Per area",
        faces_of(part, &[2]),
        LoadKind::ForcePerArea {
            value: Magnitude::Value(0.5),
            direction: AreaDirection::Normal,
        },
    )
    .unwrap();
    add_load(
        &mut w,
        "Spin",
        Target::Body,
        LoadKind::Centrifugal {
            rpm: 1200.0,
            axis: SpinAxis::Edge {
                part,
                edge: PartEdgeId(3),
            },
            angular_acceleration: 2.0,
        },
    )
    .unwrap();
    add_load(
        &mut w,
        "Local force",
        faces_of(part, &[2]),
        LoadKind::Force {
            direction: ForceDirection::Vector {
                force: v(10.0, 0.0, 0.0),
                system: Some(cs),
            },
            distribution: ForceDistribution::Total,
        },
    )
    .unwrap();
    add_fixture(
        &mut w,
        "Seat",
        faces_of(part, &[3]),
        FixtureKind::Cylindrical {
            radial: Movement::Fixed,
            tangential: Movement::Given { value: 0.25 },
            axial: Movement::Given { value: -0.1 },
        },
    )
    .unwrap();
    w.s.apply(Command::AddDesignStudy {
        name: "Sweep".into(),
        study: w.study,
        parameter: DesignParameter::Load {
            load: pull,
            field: LoadField::Size,
        },
        values: DesignValues::List {
            values: vec![0.1, 0.2],
        },
    })
    .unwrap();
    let report = ReportSettings {
        title: "Spinning plate".into(),
        ..ReportSettings::default()
    };
    w.s.apply(Command::SetReportSettings { settings: report })
        .unwrap();
    w
}

#[test]
fn everything_round_trips_through_a_file() {
    let w = everything();
    let p = w.s.project();
    assert!(p.validate().is_empty(), "{:?}", p.validate());
    let back = file::from_bytes(&file::to_bytes(p).unwrap()).unwrap();
    assert_eq!(&back, p);
    // A plain pressure is still a plain JSON number; the equation is an object.
    let json = serde_json::to_value(p).unwrap();
    let loads = &json["load_cells"][0]["loads"];
    assert_eq!(
        loads[0]["kind"]["value"],
        serde_json::json!({"text": "max(0, 1 - r/50)", "system": p.coordinate_systems[0].id.0})
    );
    let plain = serde_json::to_value(LoadKind::Pressure {
        value: Magnitude::Value(0.5),
    })
    .unwrap();
    assert_eq!(plain, serde_json::json!({"type": "pressure", "value": 0.5}));
    // A force without a coordinate system is written exactly as in version 6.
    let force = serde_json::to_value(ForceDirection::Vector {
        force: v(1.0, 2.0, 3.0),
        system: None,
    })
    .unwrap();
    assert_eq!(
        force,
        serde_json::json!({"type": "vector", "force": {"x": 1.0, "y": 2.0, "z": 3.0}})
    );
}

#[test]
fn format_v6_sample_opens_with_the_same_meaning() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/format_v6_sample.ssim");
    let p = file::open(&path).unwrap();
    const { assert!(FORMAT_VERSION >= 7) };
    assert_eq!(p.format_version, FORMAT_VERSION);
    assert_eq!(p.name, "Format 6 sample");
    assert!(p.coordinate_systems.is_empty());
    assert!(p.design_studies.is_empty());
    assert_eq!(p.report, ReportSettings::default());
    assert!(p.validate().is_empty(), "{:?}", p.validate());
    assert_eq!(
        p.studies
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>(),
        ["A", "B"]
    );
    // Every fixture and load of the v6 file is written the same way after the
    // migration (same JSON), so it means the same and hashes the same.
    let raw: serde_json::Value = {
        let bytes = std::fs::read(&path).unwrap();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let entry = zip.by_name("project.json").unwrap();
        serde_json::from_reader(entry).unwrap()
    };
    assert_eq!(raw["format_version"], 6);
    let now = serde_json::to_value(&p).unwrap();
    for key in [
        "fixture_cells",
        "load_cells",
        "parts",
        "materials",
        "studies",
        "links",
    ] {
        assert_eq!(raw[key], now[key], "{key} changed");
    }
    let loads: Vec<&Load> = p.load_cells.iter().flat_map(|c| &c.loads).collect();
    assert!(loads.iter().any(|l| l.kind
        == LoadKind::Pressure {
            value: Magnitude::Value(0.5)
        }));
    assert!(loads.iter().any(|l| matches!(
        l.kind,
        LoadKind::Force {
            direction: ForceDirection::Vector { system: None, .. },
            ..
        }
    )));
    let fixtures: Vec<&Fixture> = p.fixture_cells.iter().flat_map(|c| &c.fixtures).collect();
    assert!(fixtures.iter().any(|f| f.kind
        == FixtureKind::Displacement {
            x: Some(0.1),
            y: None,
            z: Some(-0.2),
            system: None,
        }));
    // Nothing in it needs the new solver parts.
    for c in &p.load_cells {
        assert_eq!(not_solved_yet(&[], &c.loads), None);
    }
    // Saved again it is a version 7 file, and opens equal.
    let saved = file::to_bytes(&p).unwrap();
    let back = file::from_bytes(&saved).unwrap();
    assert_eq!(back, p);
    assert_eq!(back.format_version, FORMAT_VERSION);
}

#[test]
fn a_version_6_project_json_gets_the_new_fields() {
    let w = world();
    let mut value = serde_json::to_value(w.s.project()).unwrap();
    let obj = value.as_object_mut().unwrap();
    for key in ["coordinate_systems", "design_studies", "report"] {
        obj.remove(key);
    }
    obj.insert("format_version".into(), 6.into());
    let mut zipped = Vec::new();
    {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(&mut zipped));
        let opts = zip::write::SimpleFileOptions::default();
        z.start_file("project.json", opts).unwrap();
        std::io::Write::write_all(&mut z, serde_json::to_string(&value).unwrap().as_bytes())
            .unwrap();
        for part in &w.s.project().parts {
            z.start_file(format!("parts/{}.step", part.id.0), opts)
                .unwrap();
            std::io::Write::write_all(&mut z, &part.step.bytes).unwrap();
        }
        z.finish().unwrap();
    }
    let p = file::from_bytes(&zipped).unwrap();
    assert_eq!(p.format_version, FORMAT_VERSION);
    assert_eq!(&p, w.s.project());
}

// ---------------------------------------------------------------------------------
// Replacing the CAD file

#[test]
fn replacing_the_part_keeps_picked_axes_when_their_face_or_edge_is_gone() {
    let mut w = everything();
    let part = w.part;
    let before = w.s.project().clone();
    let cs_before = before.coordinate_systems[0].frame;
    let spin_before = coords::spin_axis(
        &before,
        &SpinAxis::Edge {
            part,
            edge: PartEdgeId(3),
        },
    )
    .unwrap();
    // The new file has no hole (face 3) and no circle (edge 3), and the bottom edge
    // moved far away, so the coordinate system's face and edge are both lost.
    let new_faces = vec![
        plane(1, v(20.0, 0.0, 0.0), v(0.0, 0.0, -1.0)),
        plane(2, v(20.0, 0.0, 10.0), v(0.0, 0.0, 1.0)),
    ];
    let new_edges = vec![line_edge(2, v(0.0, 0.0, 0.0), v(0.0, 0.0, 10.0))];
    let step = StepFile::new("plate2.step", b"plate without hole".to_vec());
    let report = reimport::plan(&before, part, &step, &new_faces, &new_edges, &[]).unwrap();
    let lines = report.lines().join("\n");
    assert!(
        lines.contains("Coordinate system 'Local' was made from a face or edge that is gone"),
        "{lines}"
    );
    assert!(
        lines.contains("Load 'Spin' spins about a face or edge that is gone"),
        "{lines}"
    );
    // The cylindrical fixture loses its only face: kept, "needs faces" (as other items).
    w.s.apply(Command::ReplacePartGeometry {
        part,
        step,
        faces: new_faces,
        edges: new_edges,
        sections: Vec::new(),
    })
    .unwrap();
    let p = w.s.project();
    let c = &p.coordinate_systems[0];
    assert!(matches!(c.definition, CsDefinition::ThreePoints { .. }));
    let f: Frame = coords::resolve(p, &c.definition).unwrap();
    assert!(
        close(f.origin, cs_before.origin) && close(f.x, cs_before.x) && close(f.z, cs_before.z)
    );
    assert_eq!(c.frame, cs_before);
    let spin = p
        .load_cells
        .iter()
        .flat_map(|c| &c.loads)
        .find(|l| l.name == "Spin")
        .unwrap();
    let LoadKind::Centrifugal { axis, .. } = &spin.kind else {
        panic!("not a centrifugal load");
    };
    assert_eq!(*axis, SpinAxis::Line { axis: spin_before });
    assert!(p.validate().is_empty(), "{:?}", p.validate());
    w.s.undo().unwrap();
    assert_eq!(w.s.project(), &before);
}
