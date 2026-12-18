//! Drawing the 2D shape: the flat, face-on view of a 2D study, and the preview of the cut
//! over the 3D part while the 2D shape panel is open.
//!
//! Nothing here uses the 3D renderer. The shape is a coarse triangulation and one
//! polyline per edge ([`simplesim_mesh::SectionShape`]); both are drawn with egui's
//! painter through the view's camera, the same way the Measure tool draws CAD edges. The
//! camera looks straight at the shape ([`face_on`]), orbiting is off ([`ViewState::flat`]),
//! and edges are picked on the screen within a few pixels ([`pick_edge`]).

use std::collections::BTreeSet;

use egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, epaint::Vertex};
use glam::{Mat3, Quat, Vec3};
use simplesim_core::EdgeId;
use simplesim_core::run::PlaneFrame;

use super::{Camera, ViewState};
use crate::editors::section::Computed;
use crate::measure::overlay::{Projector, segment_distance};

/// How close (screen pixels) the pointer must be to an edge to pick it.
pub const EDGE_PIXELS: f32 = 7.0;

fn to_vec3(p: [f64; 3]) -> Vec3 {
    Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32)
}

/// Turns the camera to look straight at the shape: the in-plane axes u and v point right
/// and up on the screen and the camera sits on the side the plane's normal points to.
pub fn face_on(camera: &mut Camera, frame: &PlaneFrame) {
    let (right, up) = (to_vec3(frame.u), to_vec3(frame.v));
    let back = right.cross(up).normalize_or_zero();
    if back == Vec3::ZERO {
        return;
    }
    camera.rot = Quat::from_mat3(&Mat3::from_cols(right, up, back)).normalize();
}

/// The centre and the radius of the sphere around the shape's drawn points.
pub fn bounds(computed: &Computed) -> Option<(Vec3, f32)> {
    let mut points: Vec<Vec3> = computed
        .shape
        .positions
        .iter()
        .map(|p| to_vec3(*p))
        .collect();
    // An axisymmetric shape is framed together with its axis.
    if computed.axis.is_some()
        && let Some((lo, hi)) = axis_range(computed)
    {
        let frame = &computed.shape.frame;
        let (o, v) = (to_vec3(frame.origin), to_vec3(frame.v));
        points.push(o + v * lo);
        points.push(o + v * hi);
    }
    let first = *points.first()?;
    let (mut lo, mut hi) = (first, first);
    for p in &points {
        lo = lo.min(*p);
        hi = hi.max(*p);
    }
    Some((0.5 * (lo + hi), (0.5 * (hi - lo).length()).max(1e-3)))
}

/// How far along the axis (from the frame's origin, mm) the shape reaches: lowest and
/// highest.
fn axis_range(computed: &Computed) -> Option<(f32, f32)> {
    let frame = &computed.shape.frame;
    let (o, v) = (to_vec3(frame.origin), to_vec3(frame.v));
    let mut range: Option<(f32, f32)> = None;
    for p in &computed.shape.positions {
        let t = (to_vec3(*p) - o).dot(v);
        range = Some(match range {
            Some((lo, hi)) => (lo.min(t), hi.max(t)),
            None => (t, t),
        });
    }
    range
}

/// Frames the shape when the view has asked for it (F, or the Fit button).
pub fn apply_fit(view: &mut ViewState, rect: Rect, computed: &Computed) {
    if !view.fit_requested() {
        return;
    }
    if let Some((center, radius)) = bounds(computed) {
        let aspect = (rect.width() / rect.height().max(1.0)).max(1e-3);
        view.camera.fit(center, radius, aspect);
        view.fit_done();
    }
}

/// Which edges are marked. Hovered and selected edges are drawn heavier in their own
/// colours.
#[derive(Debug, Clone, Copy, Default)]
pub struct Marks<'a> {
    /// The edge under the pointer.
    pub hover: Option<EdgeId>,
    /// The edges that are selected.
    pub selected: Option<&'a BTreeSet<EdgeId>>,
    /// Leave the inside of the shape unpainted (result colours are drawn there).
    pub clear: bool,
}

const SELECTED: Color32 = Color32::from_rgb(235, 120, 20);
const HOVER: Color32 = Color32::from_rgb(40, 150, 235);
const AXIS: Color32 = Color32::from_rgb(230, 190, 40);

fn aspect_of(rect: Rect) -> f32 {
    (rect.width() / rect.height().max(1.0)).max(1e-3)
}

fn screen_polyline(proj: &Projector, points: &[[f64; 3]]) -> Vec<Pos2> {
    points
        .iter()
        .filter_map(|p| proj.project(to_vec3(*p)).map(|(s, _)| s))
        .collect()
}

fn fill(painter: &Painter, proj: &Projector, computed: &Computed, color: Color32) {
    let shape = &computed.shape;
    let screen: Vec<Option<Pos2>> = shape
        .positions
        .iter()
        .map(|p| proj.project(to_vec3(*p)).map(|(s, _)| s))
        .collect();
    let mut mesh = Mesh::default();
    for t in &shape.triangles {
        let corners = t.map(|i| screen.get(i as usize).copied().flatten());
        let [Some(a), Some(b), Some(c)] = corners else {
            continue;
        };
        let base = mesh.vertices.len() as u32;
        for p in [a, b, c] {
            mesh.vertices.push(Vertex {
                pos: p,
                uv: egui::epaint::WHITE_UV,
                color,
            });
        }
        mesh.indices.extend([base, base + 1, base + 2]);
    }
    painter.add(Shape::mesh(mesh));
}

/// Draws the flat, face-on view of the shape: the filled shape, its edges (hovered and
/// selected ones heavier) and, for an axisymmetric shape, the dashed axis.
pub fn draw_flat(
    painter: &Painter,
    camera: &Camera,
    rect: Rect,
    computed: &Computed,
    marks: Marks<'_>,
    dark: bool,
) {
    let proj = Projector::new(camera, rect, aspect_of(rect));
    let (body, line) = if dark {
        (Color32::from_rgb(70, 100, 140), Color32::from_gray(225))
    } else {
        (Color32::from_rgb(150, 185, 225), Color32::from_gray(40))
    };
    if !marks.clear {
        fill(painter, &proj, computed, body);
    }
    for (edge, points) in computed.shape.edges.iter().zip(&computed.shape.outline) {
        let screen = screen_polyline(&proj, points);
        let selected = marks.selected.is_some_and(|s| s.contains(&edge.id));
        let hover = marks.hover == Some(edge.id);
        let stroke = if selected {
            Stroke::new(4.0, SELECTED)
        } else if hover {
            Stroke::new(3.5, HOVER)
        } else {
            Stroke::new(1.5, line)
        };
        painter.add(Shape::line(screen, stroke));
    }
    if computed.axis.is_some() {
        draw_axis(painter, &proj, computed);
    }
}

/// The dashed symmetry axis, a little longer than the shape.
fn draw_axis(painter: &Painter, proj: &Projector, computed: &Computed) {
    let frame = &computed.shape.frame;
    let (o, v) = (to_vec3(frame.origin), to_vec3(frame.v));
    let Some((lo, hi)) = axis_range(computed) else {
        return;
    };
    let margin = 0.08 * (hi - lo).max(1e-3);
    let (a, b) = (o + v * (lo - margin), o + v * (hi + margin));
    if let (Some((a, _)), Some((b, _))) = (proj.project(a), proj.project(b)) {
        painter.extend(Shape::dashed_line(
            &[a, b],
            Stroke::new(1.5, AXIS),
            8.0,
            5.0,
        ));
    }
}

/// Draws the preview of a cut over the 3D part: the cut face tinted and its outline.
pub fn draw_preview(painter: &Painter, camera: &Camera, rect: Rect, computed: &Computed) {
    let proj = Projector::new(camera, rect, aspect_of(rect));
    fill(
        painter,
        &proj,
        computed,
        Color32::from_rgba_unmultiplied(235, 120, 20, 110),
    );
    for points in &computed.shape.outline {
        painter.add(Shape::line(
            screen_polyline(&proj, points),
            Stroke::new(2.5, SELECTED),
        ));
    }
    if computed.axis.is_some() {
        draw_axis(painter, &proj, computed);
    }
}

/// The edge under the pointer (within [`EDGE_PIXELS`]), nearest first.
pub fn pick_edge(
    camera: &Camera,
    rect: Rect,
    computed: &Computed,
    pointer: Pos2,
) -> Option<EdgeId> {
    let proj = Projector::new(camera, rect, aspect_of(rect));
    pick_edges(&proj, computed, pointer).into_iter().next()
}

/// Every edge within [`EDGE_PIXELS`] of the pointer, nearest first. Alt-click uses the
/// second when two edges overlap.
pub(crate) fn pick_edges(proj: &Projector, computed: &Computed, pointer: Pos2) -> Vec<EdgeId> {
    let mut hits: Vec<(f32, EdgeId)> = Vec::new();
    for (edge, points) in computed.shape.edges.iter().zip(&computed.shape.outline) {
        let screen = screen_polyline(proj, points);
        let nearest = screen
            .windows(2)
            .map(|w| segment_distance(pointer, w[0], w[1]).0)
            .fold(f32::INFINITY, f32::min);
        if nearest <= EDGE_PIXELS {
            hits.push((nearest, edge.id));
        }
    }
    hits.sort_by(|a, b| a.0.total_cmp(&b.0));
    hits.into_iter().map(|(_, id)| id).collect()
}

/// A convenience for the screen: where a world point lands, ignoring depth.
pub fn project_point(camera: &Camera, rect: Rect, p: Vec3) -> Option<Pos2> {
    Projector::new(camera, rect, aspect_of(rect))
        .project(p)
        .map(|(s, _)| s)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::editors::section::Computed;
    use simplesim_core::run::PlaneFrame;
    use simplesim_core::{
        EdgeId, EdgeKind, InPlaneAxes, SectionEdge, SectionSource, Vec3 as CoreVec3,
    };
    use simplesim_mesh::SectionShape;

    /// A 10 x 4 rectangle in the plane z = 1 with u = X, v = Y, four straight edges.
    fn rectangle() -> Computed {
        let corners = [
            [0.0, 0.0, 1.0],
            [10.0, 0.0, 1.0],
            [10.0, 4.0, 1.0],
            [0.0, 4.0, 1.0],
        ];
        let edges: Vec<SectionEdge> = (0..4)
            .map(|i| {
                let (a, b) = (corners[i], corners[(i + 1) % 4]);
                SectionEdge {
                    id: EdgeId(i as u32 + 1),
                    kind: EdgeKind::Line,
                    length: 1.0,
                    start: CoreVec3::new(a[0], a[1], a[2]),
                    end: CoreVec3::new(b[0], b[1], b[2]),
                    midpoint: CoreVec3::new(0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1]), 1.0),
                    fingerprint: format!("e{i}"),
                }
            })
            .collect();
        let outline = (0..4)
            .map(|i| vec![corners[i], corners[(i + 1) % 4]])
            .collect();
        Computed {
            source: SectionSource::Plane {
                origin: CoreVec3::new(0.0, 0.0, 1.0),
                normal: CoreVec3::new(0.0, 0.0, 1.0),
            },
            axes: InPlaneAxes {
                u: CoreVec3::new(1.0, 0.0, 0.0),
                v: CoreVec3::new(0.0, 1.0, 0.0),
            },
            axis: None,
            shape: SectionShape {
                frame: PlaneFrame {
                    origin: [0.0, 0.0, 1.0],
                    u: [1.0, 0.0, 0.0],
                    v: [0.0, 1.0, 0.0],
                },
                area: 40.0,
                edges,
                outline,
                positions: corners.to_vec(),
                triangles: vec![[0, 1, 2], [0, 2, 3]],
                notes: Vec::new(),
            },
        }
    }

    fn rect() -> Rect {
        Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0))
    }

    #[test]
    fn face_on_puts_u_to_the_right_and_v_up() {
        let c = rectangle();
        let mut camera = Camera::default();
        face_on(&mut camera, &c.shape.frame);
        assert!((camera.right() - Vec3::X).length() < 1e-5);
        assert!((camera.up() - Vec3::Y).length() < 1e-5);
        // The camera sits on the side the normal (u × v = +Z) points to.
        assert!((camera.back() - Vec3::Z).length() < 1e-5);
    }

    #[test]
    fn the_fit_frames_the_whole_shape() {
        let c = rectangle();
        let (centre, radius) = bounds(&c).unwrap();
        assert!((centre - Vec3::new(5.0, 2.0, 1.0)).length() < 1e-5);
        assert!((radius - 0.5 * (116.0_f32).sqrt()).abs() < 1e-4);
        let mut view = ViewState::new();
        face_on(&mut view.camera, &c.shape.frame);
        apply_fit(&mut view, rect(), &c);
        assert!(!view.fit_requested());
        for p in &c.shape.positions {
            let s = project_point(&view.camera, rect(), to_vec3(*p)).unwrap();
            assert!(rect().contains(s), "{s:?} is outside the view");
        }
    }

    #[test]
    fn an_axis_is_framed_with_the_shape() {
        let mut c = rectangle();
        let without = bounds(&c).unwrap().1;
        c.axis = Some(simplesim_core::Axis {
            origin: CoreVec3::new(-30.0, 0.0, 1.0),
            direction: CoreVec3::new(0.0, 1.0, 0.0),
        });
        c.shape.frame.origin = [-30.0, 0.0, 1.0];
        let with = bounds(&c).unwrap().1;
        assert!(with > without, "{with} should be larger than {without}");
    }

    #[test]
    fn edges_are_picked_within_a_few_pixels_nearest_first() {
        let c = rectangle();
        let mut view = ViewState::new();
        face_on(&mut view.camera, &c.shape.frame);
        apply_fit(&mut view, rect(), &c);
        let at =
            |x: f32, y: f32| project_point(&view.camera, rect(), Vec3::new(x, y, 1.0)).unwrap();
        // On the bottom edge (id 1), a few pixels off it, and well inside the shape.
        let near = at(5.0, 0.0) + egui::vec2(0.0, 3.0);
        assert_eq!(pick_edge(&view.camera, rect(), &c, near), Some(EdgeId(1)));
        let far = at(5.0, 2.0);
        assert_eq!(pick_edge(&view.camera, rect(), &c, far), None);
        // At the corner two edges are close: the nearer one wins, both are listed.
        let proj = Projector::new(&view.camera, rect(), 800.0 / 600.0);
        let corner = at(10.0, 0.0) + egui::vec2(-2.0, 0.0);
        let hits = pick_edges(&proj, &c, corner);
        assert_eq!(hits.first(), Some(&EdgeId(1)));
        assert!(hits.contains(&EdgeId(2)));
    }
}
