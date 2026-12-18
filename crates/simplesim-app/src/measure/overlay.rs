//! What the Measure tool draws over the 3D view, and picking of CAD edges and corners.
//!
//! The view already picks faces with a ray ([`PartDisplay::pick`](crate::view3d::PartDisplay));
//! edges and corners are thin, so they are picked on the screen instead: the pointer must
//! be within a few pixels of the projected edge or corner, and the edge must not be hidden
//! behind the face under the pointer. Corners win over edges, edges over faces.

use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, pos2};
use glam::{Mat4, Vec2, Vec3};
use simplesim_core::{FaceId, PartId};
use simplesim_mesh::{CadTopology, Pick};

use crate::view3d::Camera;

/// How close (screen pixels) the pointer must be to a corner to pick it.
const VERTEX_PIXELS: f32 = 10.0;
/// How close (screen pixels) the pointer must be to an edge to pick it.
const EDGE_PIXELS: f32 = 6.0;
/// An edge or corner counts as visible when it is no deeper than the face under the
/// pointer plus this fraction of the part's radius (the drawn surface is a coarse mesh,
/// so a curved face's real edge lies a little off it).
const DEPTH_SLACK: f32 = 0.02;

/// The picked-pair line drawn between the two closest points.
#[derive(Debug, Clone, PartialEq)]
pub struct PairLine {
    /// Closest point on the first pick (mm).
    pub from: Vec3,
    /// Closest point on the second pick (mm).
    pub to: Vec3,
    /// Text drawn at the middle, e.g. "100 mm".
    pub label: String,
}

/// The CAD edges and corners of the measured part, and what is picked or hovered.
#[derive(Debug, Clone, Default)]
pub struct Overlay {
    /// The part the geometry belongs to.
    pub part: Option<PartId>,
    /// Edges as polylines (mm), with their ids.
    pub edges: Vec<(u32, Vec<Vec3>)>,
    /// Corners (mm), with their ids.
    pub vertices: Vec<(u32, Vec3)>,
    /// Radius of the part's bounding sphere (mm).
    pub radius: f32,
    /// What is picked, in order.
    pub picked: Vec<Pick>,
    /// What is under the pointer.
    pub hover: Option<Pick>,
    /// The shortest-distance line, when two things are picked.
    pub pair: Option<PairLine>,
}

fn to_vec3(p: [f64; 3]) -> Vec3 {
    Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32)
}

impl Overlay {
    /// An overlay for a part's CAD edges and corners.
    pub fn new(part: PartId, topology: &CadTopology, radius: f32) -> Self {
        Self {
            part: Some(part),
            edges: topology
                .edges
                .iter()
                .map(|e| (e.id, e.points.iter().map(|p| to_vec3(*p)).collect()))
                .collect(),
            vertices: topology
                .vertices
                .iter()
                .map(|v| (v.id, to_vec3(v.position)))
                .collect(),
            radius: radius.max(1e-6),
            ..Self::default()
        }
    }
}

/// World to screen for one frame.
pub(crate) struct Projector {
    view_proj: Mat4,
    centre: Pos2,
    half: Vec2,
    eye: Vec3,
    forward: Vec3,
}

impl Projector {
    pub(crate) fn new(camera: &Camera, rect: Rect, aspect: f32) -> Self {
        Self {
            view_proj: camera.view_proj(aspect),
            centre: rect.center(),
            half: Vec2::new(rect.width() * 0.5, rect.height() * 0.5),
            eye: camera.eye(),
            forward: -camera.back(),
        }
    }

    /// Screen position and depth along the view direction (mm); `None` behind the eye.
    pub(crate) fn project(&self, p: Vec3) -> Option<(Pos2, f32)> {
        let clip = self.view_proj * p.extend(1.0);
        if clip.w <= 1e-6 {
            return None;
        }
        let ndc = Vec2::new(clip.x / clip.w, clip.y / clip.w);
        Some((
            pos2(
                self.centre.x + ndc.x * self.half.x,
                self.centre.y - ndc.y * self.half.y,
            ),
            (p - self.eye).dot(self.forward),
        ))
    }
}

/// Distance from `p` to the segment `a`-`b` (screen pixels) and where along it (0 to 1).
pub(crate) fn segment_distance(p: Pos2, a: Pos2, b: Pos2) -> (f32, f32) {
    let ab = b - a;
    let len2 = ab.length_sq();
    let t = if len2 <= 1e-12 {
        0.0
    } else {
        ((p - a).dot(ab) / len2).clamp(0.0, 1.0)
    };
    ((p - (a + ab * t)).length(), t)
}

/// What is under the pointer: a corner, else an edge, else the face the ray hit.
///
/// `face` is the face under the pointer (its distance along the ray `dir`), if any; edges
/// and corners deeper than it are hidden and are not picked.
pub fn hover_pick(
    overlay: &Overlay,
    camera: &Camera,
    rect: Rect,
    aspect: f32,
    pointer: Pos2,
    dir: Vec3,
    face: Option<(f32, FaceId)>,
) -> Option<Pick> {
    let proj = Projector::new(camera, rect, aspect);
    let limit = face.map(|(dist, _)| dist * dir.dot(proj.forward) + DEPTH_SLACK * overlay.radius);
    let visible = |depth: f32| limit.is_none_or(|l| depth <= l);

    let mut best_vertex: Option<(f32, u32)> = None;
    for (id, p) in &overlay.vertices {
        if let Some((s, depth)) = proj.project(*p) {
            let d = (s - pointer).length();
            if d <= VERTEX_PIXELS && visible(depth) && best_vertex.is_none_or(|(b, _)| d < b) {
                best_vertex = Some((d, *id));
            }
        }
    }
    if let Some((_, id)) = best_vertex {
        return Some(Pick::Vertex(id));
    }

    let mut best_edge: Option<(f32, u32)> = None;
    for (id, points) in &overlay.edges {
        for w in points.windows(2) {
            let (Some((sa, da)), Some((sb, db))) = (proj.project(w[0]), proj.project(w[1])) else {
                continue;
            };
            let (d, t) = segment_distance(pointer, sa, sb);
            let depth = da + (db - da) * t;
            if d <= EDGE_PIXELS && visible(depth) && best_edge.is_none_or(|(b, _)| d < b) {
                best_edge = Some((d, *id));
            }
        }
    }
    if let Some((_, id)) = best_edge {
        return Some(Pick::Edge(id));
    }
    face.map(|(_, f)| Pick::Face(f))
}

const PICKED: Color32 = Color32::from_rgb(235, 120, 20);
const HOVER: Color32 = Color32::from_rgb(40, 150, 235);
const PAIR: Color32 = Color32::from_rgb(200, 40, 140);

/// Draws the corners, the picked and hovered edges and corners, and the shortest-distance
/// line over the 3D view.
pub fn draw(
    painter: &Painter,
    camera: &Camera,
    rect: Rect,
    aspect: f32,
    overlay: &Overlay,
    dark: bool,
) {
    let proj = Projector::new(camera, rect, aspect);
    let hint = if dark {
        Color32::from_gray(150)
    } else {
        Color32::from_gray(110)
    };
    let edge_line = |id: u32, color: Color32, width: f32| {
        if let Some((_, points)) = overlay.edges.iter().find(|(e, _)| *e == id) {
            let screen: Vec<Pos2> = points
                .iter()
                .filter_map(|p| proj.project(*p).map(|(s, _)| s))
                .collect();
            painter.add(egui::Shape::line(screen, Stroke::new(width, color)));
        }
    };
    let dot = |id: u32, color: Color32, radius: f32| {
        if let Some((_, p)) = overlay.vertices.iter().find(|(v, _)| *v == id)
            && let Some((s, _)) = proj.project(*p)
        {
            painter.circle_filled(s, radius, color);
            painter.circle_stroke(s, radius, Stroke::new(1.0, Color32::WHITE));
        }
    };
    for (_, p) in &overlay.vertices {
        if let Some((s, _)) = proj.project(*p) {
            painter.circle_filled(s, 2.5, hint);
        }
    }
    if let Some(hover) = overlay.hover
        && !overlay.picked.contains(&hover)
    {
        match hover {
            Pick::Edge(id) => edge_line(id, HOVER, 3.0),
            Pick::Vertex(id) => dot(id, HOVER, 5.5),
            Pick::Face(_) => {}
        }
    }
    for pick in &overlay.picked {
        match pick {
            Pick::Edge(id) => edge_line(*id, PICKED, 4.0),
            Pick::Vertex(id) => dot(*id, PICKED, 6.0),
            Pick::Face(_) => {}
        }
    }
    if let Some(pair) = &overlay.pair
        && let (Some((a, _)), Some((b, _))) = (proj.project(pair.from), proj.project(pair.to))
    {
        painter.line_segment([a, b], Stroke::new(2.0, PAIR));
        painter.circle_filled(a, 3.5, PAIR);
        painter.circle_filled(b, 3.5, PAIR);
        let mid = a + (b - a) * 0.5;
        let text_color = if dark { Color32::WHITE } else { Color32::BLACK };
        let galley =
            painter.layout_no_wrap(pair.label.clone(), FontId::proportional(13.0), text_color);
        let at = mid + egui::vec2(6.0, -6.0);
        painter.rect_filled(
            Align2::LEFT_BOTTOM
                .anchor_size(at, galley.size())
                .expand(2.0),
            0.0,
            if dark {
                Color32::from_black_alpha(190)
            } else {
                Color32::from_white_alpha(220)
            },
        );
        painter.galley(
            Align2::LEFT_BOTTOM.anchor_size(at, galley.size()).min,
            galley,
            text_color,
        );
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::view3d::StandardView;
    use egui::vec2;

    /// A front view of a 100 x 50 rectangle's edges: the camera looks along +Y at the XZ
    /// plane, so X is to the right and Z is up on the screen.
    fn setup() -> (Overlay, Camera, Rect) {
        let mut camera = Camera::default();
        camera.set_view(StandardView::Front);
        camera.fit(Vec3::new(50.0, 0.0, 25.0), 56.0, 1.6);
        let corners = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(100.0, 0.0, 0.0),
            Vec3::new(100.0, 0.0, 50.0),
            Vec3::new(0.0, 0.0, 50.0),
        ];
        let overlay = Overlay {
            part: Some(PartId(1)),
            edges: vec![
                (1, vec![corners[0], corners[1]]),
                (2, vec![corners[1], corners[2]]),
            ],
            vertices: corners
                .iter()
                .enumerate()
                .map(|(i, p)| (10 + i as u32, *p))
                .collect(),
            radius: 56.0,
            ..Overlay::default()
        };
        (
            overlay,
            camera,
            Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 500.0)),
        )
    }

    fn screen_of(camera: &Camera, rect: Rect, p: Vec3) -> Pos2 {
        Projector::new(camera, rect, rect.width() / rect.height())
            .project(p)
            .unwrap()
            .0
    }

    #[test]
    fn a_corner_beats_an_edge_and_a_face() {
        let (overlay, camera, rect) = setup();
        let aspect = rect.width() / rect.height();
        let at = screen_of(&camera, rect, Vec3::new(100.0, 0.0, 0.0)) + vec2(3.0, -2.0);
        let (_, dir) = camera.ray(Vec2::ZERO, aspect);
        let pick = hover_pick(
            &overlay,
            &camera,
            rect,
            aspect,
            at,
            dir,
            Some((camera.distance(), FaceId(7))),
        );
        assert_eq!(pick, Some(Pick::Vertex(11)));
    }

    #[test]
    fn an_edge_is_picked_near_its_middle_and_a_face_elsewhere() {
        let (overlay, camera, rect) = setup();
        let aspect = rect.width() / rect.height();
        let (_, dir) = camera.ray(Vec2::ZERO, aspect);
        let face = Some((camera.distance(), FaceId(7)));
        let on_edge = screen_of(&camera, rect, Vec3::new(50.0, 0.0, 0.0)) + vec2(0.0, 4.0);
        assert_eq!(
            hover_pick(&overlay, &camera, rect, aspect, on_edge, dir, face),
            Some(Pick::Edge(1))
        );
        let inside = screen_of(&camera, rect, Vec3::new(50.0, 0.0, 25.0));
        assert_eq!(
            hover_pick(&overlay, &camera, rect, aspect, inside, dir, face),
            Some(Pick::Face(FaceId(7)))
        );
        assert_eq!(
            hover_pick(&overlay, &camera, rect, aspect, inside, dir, None),
            None
        );
    }

    #[test]
    fn an_edge_behind_the_face_under_the_pointer_is_not_picked() {
        let (overlay, camera, rect) = setup();
        let aspect = rect.width() / rect.height();
        let (_, dir) = camera.ray(Vec2::ZERO, aspect);
        let on_edge = screen_of(&camera, rect, Vec3::new(50.0, 0.0, 0.0));
        // A face one part-radius closer to the viewer than the edge hides it.
        let nearer = Some((camera.distance() - 56.0, FaceId(7)));
        assert_eq!(
            hover_pick(&overlay, &camera, rect, aspect, on_edge, dir, nearer),
            Some(Pick::Face(FaceId(7)))
        );
    }
}
