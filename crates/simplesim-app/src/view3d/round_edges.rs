//! The round edges of the parts, drawn and picked for the bolt editor (0.9.4). They come
//! from the circles the project keeps for each part's edges, so every part of an assembly
//! is pickable at once.

use egui::{Color32, Painter, Pos2, Rect, Stroke};
use glam::Vec3;
use simplesim_core::{PartEdgeId, PartId, Project};

use super::Camera;
use crate::measure::overlay::{Projector, segment_distance};

/// How close (screen pixels) the pointer must be to an edge to pick it.
const PIXELS: f32 = 8.0;
/// Segments of a full circle.
const SEGMENTS: usize = 48;
const IDLE: Color32 = Color32::from_rgb(40, 90, 160);
const PICKED: Color32 = Color32::from_rgb(235, 120, 20);
const HOVER: Color32 = Color32::from_rgb(40, 150, 235);

/// One round edge (or arc of one) as drawn.
#[derive(Debug, Clone)]
pub struct RoundEdge {
    /// Its part.
    pub part: PartId,
    /// Its id on the part.
    pub edge: PartEdgeId,
    /// Points along it (mm), where it is drawn.
    pub points: Vec<Vec3>,
    /// Picked already.
    pub picked: bool,
}

/// The round edges shown for picking.
#[derive(Debug, Clone, Default)]
pub struct RoundEdges {
    /// The edges.
    pub items: Vec<RoundEdge>,
    /// How far behind the surface an edge still counts as visible (mm).
    pub slack: f32,
    /// The edge under the pointer (index into `items`).
    pub hover: Option<usize>,
}

fn vec3(v: simplesim_core::Vec3) -> Vec3 {
    Vec3::new(v.x as f32, v.y as f32, v.z as f32)
}

/// The points of an arc (or a full circle when it starts where it ends).
fn arc(centre: Vec3, normal: Vec3, start: Vec3, middle: Vec3, end: Vec3) -> Vec<Vec3> {
    let n = normal.normalize_or_zero();
    let u = start - centre;
    let v = n.cross(u);
    let turn = std::f32::consts::TAU;
    let angle = |p: Vec3| {
        let d = p - centre;
        d.dot(v).atan2(d.dot(u)).rem_euclid(turn)
    };
    let full = (end - start).length() < 1e-3 * u.length();
    let sweep = if full {
        turn
    } else if angle(middle) < angle(end) {
        angle(end)
    } else {
        angle(end) - turn
    };
    let steps = ((sweep.abs() / turn * SEGMENTS as f32).ceil() as usize).max(2);
    (0..=steps)
        .map(|i| {
            let a = sweep * i as f32 / steps as f32;
            centre + u * a.cos() + v * a.sin()
        })
        .collect()
}

/// The round edges of `parts`, each part moved by its offset (the exploded view).
pub fn of_parts(
    project: &Project,
    parts: &[(PartId, Vec3)],
    picked: &[(PartId, PartEdgeId)],
) -> RoundEdges {
    let mut items = Vec::new();
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for (id, offset) in parts {
        let Some(part) = project.part(*id) else {
            continue;
        };
        for e in part.edges.iter() {
            let Some(c) = e.circle else { continue };
            let points: Vec<Vec3> = arc(
                vec3(c.centre),
                vec3(c.normal),
                vec3(e.start),
                vec3(e.midpoint),
                vec3(e.end),
            )
            .into_iter()
            .map(|p| p + *offset)
            .collect();
            for p in &points {
                lo = lo.min(*p);
                hi = hi.max(*p);
            }
            items.push(RoundEdge {
                part: *id,
                edge: e.id,
                points,
                picked: picked.contains(&(*id, e.id)),
            });
        }
    }
    let slack = if items.is_empty() {
        0.0
    } else {
        (hi - lo).length() * 0.02
    };
    RoundEdges {
        items,
        slack,
        hover: None,
    }
}

impl RoundEdges {
    /// The edge under the pointer. `surface` is the depth of the face under the pointer
    /// along the view (mm), behind which edges are hidden.
    pub(crate) fn pick(
        &self,
        proj: &Projector,
        pointer: Pos2,
        surface: Option<f32>,
    ) -> Option<usize> {
        let limit = surface.map(|d| d + self.slack);
        // The nearest on screen (to the pixel), and of those the one in front: the two
        // edges of a hole lie on top of each other when seen along it.
        let mut best: Option<((f32, f32), usize)> = None;
        for (i, item) in self.items.iter().enumerate() {
            for w in item.points.windows(2) {
                let (Some((a, da)), Some((b, db))) = (proj.project(w[0]), proj.project(w[1]))
                else {
                    continue;
                };
                let (distance, t) = segment_distance(pointer, a, b);
                let depth = da + (db - da) * t;
                let score = (distance.round(), depth);
                if distance <= PIXELS
                    && limit.is_none_or(|l| depth <= l)
                    && best.is_none_or(|(b, _)| score < b)
                {
                    best = Some((score, i));
                }
            }
        }
        best.map(|b| b.1)
    }

    /// Draws the edges over the view.
    pub fn draw(&self, painter: &Painter, camera: &Camera, rect: Rect, aspect: f32) {
        let proj = Projector::new(camera, rect, aspect);
        for (i, item) in self.items.iter().enumerate() {
            let (colour, width) = if item.picked {
                (PICKED, 3.5)
            } else if self.hover == Some(i) {
                (HOVER, 3.5)
            } else {
                (IDLE, 1.2)
            };
            let points: Vec<Pos2> = (item.points.iter())
                .filter_map(|p| proj.project(*p).map(|x| x.0))
                .collect();
            painter.add(egui::Shape::line(points, Stroke::new(width, colour)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_circle_closes_and_an_arc_goes_the_way_of_its_middle() {
        let (c, n) = (Vec3::ZERO, Vec3::Z);
        let x = Vec3::X;
        let full = arc(c, n, x, -x, x);
        assert_eq!(full.len(), SEGMENTS + 1);
        assert!((full[SEGMENTS / 2] + x).length() < 1e-5);
        let lower = arc(c, n, x, -Vec3::Y, -x);
        assert!(lower.iter().all(|p| p.y < 1e-5), "{lower:?}");
    }
}
