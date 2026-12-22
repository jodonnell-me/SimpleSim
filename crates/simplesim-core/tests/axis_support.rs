#![allow(clippy::unwrap_used)]
//! The warning for 2D supports saved by an earlier version with a movement out of the
//! plane of the shape (review of PR #336).

use simplesim_core::model::{EdgeKind, InPlaneAxes, SectionEdge, SectionSource, StepFile};
use simplesim_core::{
    Command, Dimension, EdgeId, FixtureKind, PartId, Project, SectionId, Session, StudyId, Target,
    Vec3,
};

const X: Vec3 = Vec3::new(1.0, 0.0, 0.0);
const Y: Vec3 = Vec3::new(0.0, 1.0, 0.0);
const Z: Vec3 = Vec3::new(0.0, 0.0, 1.0);

/// The warnings of a plane stress study on a shape with axes `u`, `v` with one set movement.
fn warnings(u: Vec3, v: Vec3, stored: [Option<f64>; 3]) -> Vec<String> {
    let mut s = Session::new(Project::new("T"));
    let part = s
        .apply(Command::AddPart {
            name: "P".into(),
            step: StepFile::new("p.step", Vec::new()),
            faces: Vec::new(),
            edges: Vec::new(),
        })
        .unwrap()
        .created[0];
    let edge = SectionEdge {
        id: EdgeId(0),
        kind: EdgeKind::Line,
        length: 1.0,
        start: Vec3::new(0.0, 0.0, 0.0),
        end: u,
        midpoint: u,
        fingerprint: "e".into(),
    };
    s.apply(Command::NewStudy2d {
        name: "S".into(),
        dimension: Dimension::PlaneStress { thickness: 1.0 },
        part: PartId(part),
        section_name: "Cut".into(),
        source: SectionSource::Plane {
            origin: Vec3::new(0.0, 0.0, 0.0),
            normal: u.cross(v),
        },
        axes: InPlaneAxes { u, v },
        axis: None,
        edges: vec![edge],
    })
    .unwrap();
    let study: StudyId = s.project().studies[0].id;
    let section: SectionId = s.project().sections[0].id;
    let [x, y, z] = stored;
    s.apply(Command::AddFixture {
        study,
        name: "Base".into(),
        target: Target::Edges {
            section,
            edges: vec![s.project().sections[0].edges[0].id],
        },
        kind: FixtureKind::Displacement {
            x,
            y,
            z,
            system: None,
        },
    })
    .unwrap();
    s.project()
        .warnings()
        .into_iter()
        .map(|w| w.message)
        .filter(|m| m.contains("'Base'") && m.contains("out of the plane"))
        .collect()
}

#[test]
fn plane_shapes_cut_across_y_or_x_warn_about_an_unheld_direction() {
    // Cut across Y: "up = 0" was saved as Y, out of the plane.
    let w = warnings(X, Z, [None, Some(0.0), None]);
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(w[0].contains("both directions on screen"), "{w:?}");
    // Cut across X: "right = 0" was saved as X, out of the plane.
    let w = warnings(Y, Z, [Some(0.0), None, None]);
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(w[0].starts_with("Check support"), "{w:?}");
    // Right and up typed: X is lost, Y holds "right" and Z (up) is left free.
    let w = warnings(Y, Z, [Some(0.0), Some(0.0), None]);
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(w[0].contains("leaves up on screen free"), "{w:?}");
}

#[test]
fn no_warning_where_nothing_was_lost_or_nothing_can_be_told() {
    // A shape in the XY plane: the old editor stored correctly.
    assert!(warnings(X, Y, [None, None, Some(0.0)]).is_empty());
    assert!(warnings(X, Y, [Some(0.0), None, Some(0.0)]).is_empty());
    // Both in-plane directions are held.
    assert!(warnings(X, Z, [Some(0.0), Some(0.0), Some(0.0)]).is_empty());
    // Nothing out of the plane.
    assert!(warnings(X, Z, [Some(0.0), None, None]).is_empty());
}
