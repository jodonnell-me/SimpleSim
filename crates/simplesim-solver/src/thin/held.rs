//! Where fixtures and joints hold sheets, for the mesher ([`simplesim_core::adaptive::StudyToMesh::held`]).

use super::AXES;
use crate::coupling::cross;
use crate::loads::FaceLoad;
use crate::solve::{area_load, point_conditions};
use crate::surface::{add_scaled, dot, norm, sub, unit};
use simplesim_core::adaptive::{HeldOn, HeldSheet};
use simplesim_core::run::{FeMesh, Point};
use simplesim_core::{Fixture, FixtureKind, PartEdge, Project, Study, Target, Vec3};
use std::collections::BTreeMap;
use std::f64::consts::TAU;

/// Everything in a study that holds shells at their edges or on their faces, or pushes on an edge.
pub(crate) fn held_sheets(project: &Project, study: &Study) -> Vec<HeldSheet> {
    let mut out = Vec::new();
    let mut add = |target: &Target, directions: &[Vec3]| {
        let Some(part) = (project.target_part(target)).filter(|id| project.is_shell(*id)) else {
            return;
        };
        let on: Vec<HeldOn> = match target {
            Target::PartEdges { edges, .. } => edges.iter().map(|e| HeldOn::Edge(*e)).collect(),
            _ => (project.target_faces(target).iter())
                .map(|f| HeldOn::Face(f.id))
                .collect(),
        };
        out.extend(on.into_iter().map(|on| HeldSheet {
            part,
            on,
            directions: directions.to_vec(),
        }));
    };
    let fixtures = project.fixture_cell(study.fixture_cell);
    for f in (fixtures.iter().flat_map(|c| &c.fixtures)).filter(|f| !f.suppressed) {
        if let Some(directions) = directions(project, f) {
            add(&f.target, &directions);
        }
    }
    // A force across the sheet at its edge bends it there in the same way.
    let loads = project.load_cell(study.load_cell);
    for l in (loads.iter().flat_map(|c| &c.loads)).filter(|l| !l.suppressed) {
        if matches!(l.target, Target::PartEdges { .. })
            && let Ok((FaceLoad::Vector(f), _)) = area_load(l, &project.coordinate_systems, None)
            && let Some([x, y, z]) = unit(f)
        {
            add(&l.target, &[Vec3::new(x, y, z)]);
        }
    }
    // The end of a sheet on something else, or two ends on each other.
    let joints = || study.active_joints().filter(|j| j.holds());
    for t in joints().flat_map(|j| [&j.a, &j.b]) {
        if matches!(t, Target::PartEdges { .. }) {
            add(t, &[]);
        }
    }
    // The sheet that an edge of another one stands on, as a ring round a tube.
    for (a, b) in joints().flat_map(|j| [(&j.a, &j.b), (&j.b, &j.a)]) {
        let Some(part) = (project.target_part(b)).filter(|id| project.is_shell(*id)) else {
            continue;
        };
        let Target::PartEdges { part: other, edges } = a else {
            continue;
        };
        let own = project.part(*other).into_iter().flat_map(|p| &p.edges[..]);
        for points in (own.filter(|e| edges.contains(&e.id))).filter_map(along) {
            out.extend(project.target_faces(b).iter().map(|f| HeldSheet {
                part,
                on: HeldOn::Line(f.id, points.clone()),
                directions: Vec::new(),
            }));
        }
    }
    out
}

/// Places along a round edge, at most 5° apart; `None` for other kinds. Along a straight one no sheet is
/// curved, and free-form ones are not covered.
fn along(e: &PartEdge) -> Option<Vec<Vec3>> {
    const STEPS: u32 = 72;
    let share = |i: u32| f64::from(i) / f64::from(STEPS);
    let [start, middle, end] = [e.start, e.midpoint, e.end].map(|p| p.to_array());
    let c = e.circle?;
    let centre = c.centre.to_array();
    let x = unit(sub(start, centre))?;
    let y = cross(c.normal.to_array(), x);
    let angle = |p: Point| {
        let d = sub(p, centre);
        dot(d, y).atan2(dot(d, x)).rem_euclid(TAU)
    };
    let whole = norm(sub(end, start)) < 1e-9 * c.radius;
    // From the start over the middle to the end, whichever way round that is.
    let to = match (whole, angle(middle), angle(end)) {
        (true, ..) => TAU,
        (_, m, e) if m < e => e,
        (.., e) => e - TAU,
    };
    let at = |i: u32| {
        let (s, k) = (to * share(i)).sin_cos();
        let [x, y, z] = add_scaled(add_scaled(centre, c.radius * k, x), c.radius * s, y);
        Vec3::new(x, y, z)
    };
    Some((0..=STEPS).map(at).collect())
}

/// The nodes on the edges among [`held_sheets`], with the directions.
pub(super) fn nodes(
    project: &Project,
    study: &Study,
    mesh: &FeMesh,
) -> BTreeMap<usize, Vec<Point>> {
    let mut out: BTreeMap<usize, Vec<Point>> = BTreeMap::new();
    for h in held_sheets(project, study) {
        let HeldOn::Edge(edge) = h.on else { continue };
        let lines = mesh
            .edge_key(h.part, edge)
            .and_then(|k| mesh.edge_lines.get(&k));
        for n in lines.into_iter().flatten().flatten() {
            let to = out.entry(*n).or_default();
            if h.directions.is_empty() {
                to.extend(AXES);
            } else {
                to.extend(h.directions.iter().map(|d| d.to_array()));
            }
        }
    }
    out
}

/// The directions in which a fixture holds a sheet, empty for any; `None` when it holds none.
fn directions(project: &Project, f: &Fixture) -> Option<Vec<Vec3>> {
    match &f.kind {
        FixtureKind::Fixed | FixtureKind::Roller | FixtureKind::Hinge => Some(Vec::new()),
        FixtureKind::Cylindrical { radial, .. } => {
            (*radial != simplesim_core::Movement::Free).then(Vec::new)
        }
        FixtureKind::Displacement { .. } => {
            // One that cannot be read is refused when the study is solved.
            let held = point_conditions(&f.kind, &project.coordinate_systems, &f.name).ok()?;
            let all = held.into_iter().map(|([x, y, z], _)| Vec3::new(x, y, z));
            Some(all.collect::<Vec<_>>()).filter(|d| !d.is_empty())
        }
        _ => None,
    }
}
