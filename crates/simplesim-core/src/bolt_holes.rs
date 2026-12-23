//! Helpers for bolts that the window, the command line and MCP share: the size a hole
//! suggests, the arcs that make one round edge, and the same bolt in all equal holes
//! (docs/UI.md, "0.9.4 — owner decisions 2026-12-22", section 3).

use std::collections::BTreeSet;

use crate::assembly::{Bolt, BoltEnd, Connector, ConnectorKind, connector_problems};
use crate::coords::face_axis;
use crate::fasteners::MetricSize;
use crate::geom::Vec3;
use crate::ids::{PartEdgeId, PartId, StudyId};
use crate::model::{EdgeCircle, FaceKind, Part, Project, Target};

/// Two holes are equal when their places and radii agree within this (mm).
const SAME: f64 = 0.01;
/// Largest sine of the angle between two parallel axes.
const PARALLEL: f64 = 1e-3;

fn add(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(a.x + b.x, a.y + b.y, a.z + b.z)
}

fn parallel(a: Vec3, b: Vec3) -> bool {
    a.cross(b).length() < PARALLEL
}

/// The circle that the edges of a [`Target::PartEdges`] lie on (the first edge's).
pub fn circle_of(p: &Project, t: &Target) -> Option<(PartId, EdgeCircle)> {
    let Target::PartEdges { part, edges } = t else {
        return None;
    };
    let circle = p.part(*part)?.edge(*edges.first()?)?.circle?;
    Some((*part, circle))
}

/// All edges of `part` on the same circle as `edge` (a circle cut in arcs has several),
/// or `None` when `edge` is not round.
pub fn round_edge(part: &Part, edge: PartEdgeId) -> Option<Vec<PartEdgeId>> {
    let c = part.edge(edge)?.circle?;
    Some(
        part.edges
            .iter()
            .filter(|e| {
                e.circle.is_some_and(|x| {
                    x.centre.minus(c.centre).length() < SAME && (x.radius - c.radius).abs() < SAME
                })
            })
            .map(|e| e.id)
            .collect(),
    )
}

/// Every circle of a part once, with its edges.
fn circles(part: &Part) -> Vec<(EdgeCircle, Vec<PartEdgeId>)> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for e in part.edges.iter() {
        let Some(c) = e.circle else { continue };
        if seen.contains(&e.id) {
            continue;
        }
        let edges = round_edge(part, e.id).unwrap_or_default();
        seen.extend(edges.iter().copied());
        out.push((c, edges));
    }
    out
}

/// The largest metric size that fits through the hole whose round edge is `head`.
pub fn suggested_size(p: &Project, head: &Target) -> Option<MetricSize> {
    MetricSize::for_hole(2.0 * circle_of(p, head)?.1.radius)
}

/// The circle of `part` at `centre` with this radius and axis.
fn circle_at(part: &Part, centre: Vec3, radius: f64, axis: Vec3) -> Option<Vec<PartEdgeId>> {
    circles(part)
        .into_iter()
        .find(|(c, _)| {
            c.centre.minus(centre).length() < SAME
                && (c.radius - radius).abs() < SAME
                && parallel(c.normal, axis)
        })
        .map(|x| x.1)
}

/// The end of the bolt at a hole that is `shift` away from the given one.
fn end_at(p: &Project, b: &Bolt, shift: Vec3, axis: Vec3) -> Option<BoltEnd> {
    match &b.end {
        BoltEnd::Nut { edge } => {
            let (part, c) = circle_of(p, edge)?;
            let edges = circle_at(p.part(part)?, add(c.centre, shift), c.radius, axis)?;
            Some(BoltEnd::Nut {
                edge: Target::PartEdges { part, edges },
            })
        }
        BoltEnd::Thread { hole } => {
            let id = p.target_part(hole)?;
            let part = p.part(id)?;
            let mut faces = Vec::new();
            for picked in p.target_faces(hole) {
                let (radius, line) = (picked.radius?, face_axis(picked).ok()?);
                let at = add(picked.centroid, shift);
                let origin = add(line.origin, shift);
                let found = part.faces.iter().find(|f| {
                    f.kind == FaceKind::Cylinder
                        && f.radius.is_some_and(|r| (r - radius).abs() < SAME)
                        && f.centroid.minus(at).length() < SAME
                        && face_axis(f).is_ok_and(|a| {
                            parallel(a.direction, line.direction)
                                && a.origin.minus(origin).cross(line.direction).length() < SAME
                        })
                })?;
                faces.push(found.id);
            }
            Some(BoltEnd::Thread {
                hole: Target::Faces { part: id, faces },
            })
        }
    }
}

/// The same bolt in every other hole equal to the one of `b`: a round edge on the head's
/// part with the same size, axis and level, with the matching end, that holds no bolt yet
/// and takes this one. In the order of the part's edges.
pub fn equal_bolts(p: &Project, study: StudyId, b: &Bolt) -> Vec<Bolt> {
    let Some((head_part, head)) = circle_of(p, &b.head) else {
        return Vec::new();
    };
    let Some(part) = p.part(head_part) else {
        return Vec::new();
    };
    let Some(axis) = head.normal.normalized() else {
        return Vec::new();
    };
    let taken = |centre: Vec3| {
        let bolted = |c: &Connector| match &c.kind {
            ConnectorKind::Bolt(x) => circle_of(p, &x.head)
                .is_some_and(|(q, o)| q == head_part && o.centre.minus(centre).length() < SAME),
            _ => false,
        };
        p.study(study)
            .is_some_and(|s| s.assembly.connectors.iter().any(bolted))
    };
    let mut out = Vec::new();
    for (c, edges) in circles(part) {
        let shift = c.centre.minus(head.centre);
        let same_hole = (c.radius - head.radius).abs() < SAME
            && parallel(c.normal, axis)
            && shift.dot(axis).abs() < SAME;
        if !same_hole || shift.length() < SAME || taken(c.centre) {
            continue;
        }
        let Some(end) = end_at(p, b, shift, axis) else {
            continue;
        };
        let bolt = Bolt {
            head: Target::PartEdges {
                part: head_part,
                edges,
            },
            end,
            ..b.clone()
        };
        if connector_problems(p, &ConnectorKind::Bolt(bolt.clone())).is_empty() {
            out.push(bolt);
        }
    }
    out
}
