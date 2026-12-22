//! Drawing the 2D shape: the flat, face-on view of a 2D study, and the preview of the cut
//! over the 3D part while the 2D shape panel is open.
//!
//! Nothing here uses the 3D renderer. The shape is a coarse triangulation and one
//! polyline per edge ([`simplesim_mesh::SectionShape`]); both are drawn with egui's
//! painter through the view's camera, the same way the Measure tool draws CAD edges. The
//! camera looks straight at the shape ([`face_on`]), orbiting is off ([`ViewState::flat`]),
//! and edges are picked on the screen within a few pixels ([`pick_edge`]).

use std::collections::BTreeSet;

use egui::{
    Align2, Color32, FontId, Mesh, Painter, Pos2, Rect, Shape, Stroke, Vec2, epaint::Vertex,
};
use glam::{Mat3, Quat, Vec3};
use simplesim_core::run::PlaneFrame;
use simplesim_core::{EdgeId, FixtureKind, ForceDirection, LoadKind, Project, Study, Target};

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
    // A change kept aside for a glide comes back before the fit (the glide itself starts
    // when the view is drawn).
    view.glide.release(&mut view.camera);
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
    /// A load by equation being set up: its edges are coloured by the formula.
    pub preview: Option<&'a super::preview::LoadPreview>,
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
/// selected ones heavier) and, for an axisymmetric shape, the dash-dot axis.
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
        if let Some(preview) = marks.preview.filter(|p| p.edges.contains(&edge.id)) {
            draw_preview_edge(painter, &proj, points, preview);
        }
    }
    if computed.axis.is_some() {
        draw_axis(painter, &proj, computed);
    }
}

/// An edge of a load by equation, drawn heavy in the colours of the formula, piece by
/// piece along the edge.
fn draw_preview_edge(
    painter: &Painter,
    proj: &Projector,
    points: &[[f64; 3]],
    preview: &super::preview::LoadPreview,
) {
    for pair in points.windows(2) {
        let (Some((a, _)), Some((b, _))) = (
            proj.project(to_vec3(pair[0])),
            proj.project(to_vec3(pair[1])),
        ) else {
            continue;
        };
        let mid = [
            ((pair[0][0] + pair[1][0]) * 0.5) as f32,
            ((pair[0][1] + pair[1][1]) * 0.5) as f32,
            ((pair[0][2] + pair[1][2]) * 0.5) as f32,
        ];
        let [r, g, b_] = preview.rgb_at(mid);
        let color = Color32::from_rgb(
            (r * 255.0).round() as u8,
            (g * 255.0).round() as u8,
            (b_ * 255.0).round() as u8,
        );
        painter.line_segment([a, b], Stroke::new(5.0, color));
    }
}

/// The two ends of the symmetry axis (mm, in the section plane), a little longer than the
/// shape. `None` for a plane study (no axis) or a shape without points.
pub fn axis_segment(computed: &Computed) -> Option<[Vec3; 2]> {
    computed.axis.as_ref()?;
    let frame = &computed.shape.frame;
    let (o, v) = (to_vec3(frame.origin), to_vec3(frame.v));
    let (lo, hi) = axis_range(computed)?;
    let margin = 0.08 * (hi - lo).max(1e-3);
    Some([o + v * (lo - margin), o + v * (hi + margin)])
}

/// A dash-dot pattern on the screen from `a` to `b`: long dash, gap, dot, gap (in points),
/// the usual line for an axis of symmetry. Returns the drawn pieces; the line starts and
/// ends with a long dash where it fits.
pub fn dash_dot(a: Pos2, b: Pos2) -> Vec<[Pos2; 2]> {
    const PATTERN: [(f32, bool); 4] = [(12.0, true), (4.0, false), (2.0, true), (4.0, false)];
    let total = (b - a).length();
    if total < 1e-3 {
        return Vec::new();
    }
    let dir = (b - a) / total;
    let mut pieces = Vec::new();
    let mut at = 0.0;
    let mut step = 0;
    while at < total {
        let (length, drawn) = PATTERN[step % PATTERN.len()];
        let end = (at + length).min(total);
        if drawn {
            pieces.push([a + dir * at, a + dir * end]);
        }
        at += length;
        step += 1;
    }
    pieces
}

/// The symmetry axis as a dash-dot line, a little longer than the shape.
fn draw_axis(painter: &Painter, proj: &Projector, computed: &Computed) {
    let Some([a, b]) = axis_segment(computed) else {
        return;
    };
    if let (Some((a, _)), Some((b, _))) = (proj.project(a), proj.project(b)) {
        for [from, to] in dash_dot(a, b) {
            painter.line_segment([from, to], Stroke::new(1.5, AXIS));
        }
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

/// The edges within [`EDGE_PIXELS`] of the pointer, nearest first.
pub fn pick_edge_candidates(
    camera: &Camera,
    rect: Rect,
    computed: &Computed,
    pointer: Pos2,
) -> Vec<EdgeId> {
    let proj = Projector::new(camera, rect, aspect_of(rect));
    pick_edges(&proj, computed, pointer)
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

/// How long the arrows of loads are (screen pixels).
const ARROW_LENGTH: f32 = 26.0;
/// How far apart the symbols on an edge are (screen pixels): hatch ticks, roller wheels,
/// load arrows.
const HATCH_SPACING: f32 = 9.0;
const ROLLER_SPACING: f32 = 18.0;
const ARROW_SPACING: f32 = 42.0;

fn color_of(c: [f32; 3]) -> Color32 {
    Color32::from_rgb(
        (c[0] * 255.0) as u8,
        (c[1] * 255.0) as u8,
        (c[2] * 255.0) as u8,
    )
}

/// Points at even spacing along a polyline (screen pixels), each with the unit direction
/// of the line there. About one point per `spacing`, always at least one (the middle).
pub fn sample_along(points: &[Pos2], spacing: f32) -> Vec<(Pos2, Vec2)> {
    let lengths: Vec<f32> = points.windows(2).map(|w| (w[1] - w[0]).length()).collect();
    let total: f32 = lengths.iter().sum();
    if total <= 1e-3 {
        return Vec::new();
    }
    let n = ((total / spacing.max(1.0)).round() as usize).max(1);
    let mut out = Vec::with_capacity(n);
    for k in 0..n {
        let mut at = (k as f32 + 0.5) * total / n as f32;
        for (w, len) in points.windows(2).zip(&lengths) {
            if at <= *len && *len > 1e-6 {
                out.push((w[0] + (w[1] - w[0]) * (at / len), (w[1] - w[0]) / *len));
                break;
            }
            at -= len;
        }
    }
    out
}

/// The shape on the screen: its display triangles, to tell which side of an edge is
/// material.
struct ScreenShape {
    triangles: Vec<[Pos2; 3]>,
}

impl ScreenShape {
    fn new(proj: &Projector, computed: &Computed) -> Self {
        let shape = &computed.shape;
        let screen: Vec<Option<Pos2>> = shape
            .positions
            .iter()
            .map(|p| proj.project(to_vec3(*p)).map(|(s, _)| s))
            .collect();
        let triangles = shape
            .triangles
            .iter()
            .filter_map(|t| {
                let c = t.map(|i| screen.get(i as usize).copied().flatten());
                Some([c[0]?, c[1]?, c[2]?])
            })
            .collect();
        Self { triangles }
    }

    fn contains(&self, p: Pos2) -> bool {
        self.triangles.iter().any(|[a, b, c]| {
            let side =
                |p: Pos2, a: Pos2, b: Pos2| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
            let (d1, d2, d3) = (side(p, *a, *b), side(p, *b, *c), side(p, *c, *a));
            let negative = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
            let positive = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
            !(negative && positive)
        })
    }

    /// The unit normal at `p` (on an edge running along `tangent`) that points into the
    /// material. Falls back to the left-hand normal when neither side is material.
    fn material_side(&self, p: Pos2, tangent: Vec2) -> Vec2 {
        let n = Vec2::new(-tangent.y, tangent.x);
        if self.contains(p + n * 4.0) {
            n
        } else if self.contains(p - n * 4.0) {
            -n
        } else {
            n
        }
    }

    fn centre(&self) -> Option<Pos2> {
        if self.triangles.is_empty() {
            return None;
        }
        let sum = self
            .triangles
            .iter()
            .flatten()
            .fold(Vec2::ZERO, |acc, p| acc + p.to_vec2());
        Some((sum / (self.triangles.len() * 3) as f32).to_pos2())
    }
}

/// An arrow from `tail` to `head`.
fn arrow(painter: &Painter, tail: Pos2, head: Pos2, color: Color32) {
    painter.line_segment([tail, head], Stroke::new(2.0, color));
    let dir = (head - tail).normalized();
    let side = Vec2::new(-dir.y, dir.x);
    let base = head - dir * 8.0;
    painter.add(Shape::convex_polygon(
        vec![head, base + side * 4.0, base - side * 4.0],
        color,
        Stroke::NONE,
    ));
}

/// The edges a fixture or load acts on.
fn target_edges(project: &Project, target: &Target) -> Vec<EdgeId> {
    match target {
        Target::Edges { edges, .. } => edges.clone(),
        Target::EdgeGroup { group } => project
            .edge_group(*group)
            .map(|g| g.edges.clone())
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Draws the symbols of the study's fixtures and loads on the edges of the face-on view:
/// a green hatch for Fixed, blue wheels for Roller, red arrows for forces and pressure
/// (pointing the way they push), and one purple arrow for gravity.
pub fn draw_symbols(
    painter: &Painter,
    camera: &Camera,
    rect: Rect,
    computed: &Computed,
    project: &Project,
    study: &Study,
) {
    draw_symbols_only(
        painter,
        camera,
        rect,
        computed,
        project,
        study,
        &|_| true,
        &|_| true,
        None,
    );
}

/// Like [`draw_symbols`], but only for the fixtures and loads that `fixture_ok` and
/// `load_ok` accept, in the ghost colours of `ghost` when given (the preview of a
/// suggestion).
#[allow(clippy::too_many_arguments)]
pub fn draw_symbols_only(
    painter: &Painter,
    camera: &Camera,
    rect: Rect,
    computed: &Computed,
    project: &Project,
    study: &Study,
    fixture_ok: &dyn Fn(simplesim_core::FixtureId) -> bool,
    load_ok: &dyn Fn(simplesim_core::LoadId) -> bool,
    ghost: Option<crate::view3d::symbols::GhostKind>,
) {
    let color_of = |c: [f32; 3]| color_of(ghost.map_or(c, |g| g.tint(c)));
    use crate::view3d::symbols::{FIXTURE_COLOR, GRAVITY_COLOR, LOAD_COLOR, ROLLER_COLOR};
    let proj = Projector::new(camera, rect, aspect_of(rect));
    let screen = ScreenShape::new(&proj, computed);
    let (u, v) = (
        to_vec3(computed.shape.frame.u),
        to_vec3(computed.shape.frame.v),
    );
    let polyline = |id: EdgeId| -> Vec<Pos2> {
        computed
            .shape
            .edges
            .iter()
            .position(|e| e.id == id)
            .and_then(|i| computed.shape.outline.get(i))
            .map(|points| screen_polyline(&proj, points))
            .unwrap_or_default()
    };
    if let Some(cell) = project.fixture_cell(study.fixture_cell) {
        for fixture in cell
            .fixtures
            .iter()
            .filter(|f| !f.suppressed && fixture_ok(f.id))
        {
            let (color, spacing) = match fixture.kind {
                FixtureKind::Roller => (color_of(ROLLER_COLOR), ROLLER_SPACING),
                _ => (color_of(FIXTURE_COLOR), HATCH_SPACING),
            };
            for id in target_edges(project, &fixture.target) {
                for (p, t) in sample_along(&polyline(id), spacing) {
                    let out = -screen.material_side(p, t);
                    if fixture.kind == FixtureKind::Roller {
                        painter.circle_stroke(p + out * 5.0, 3.5, Stroke::new(1.5, color));
                    } else {
                        painter.line_segment([p, p + out * 7.0 + t * 4.0], Stroke::new(1.5, color));
                    }
                }
            }
        }
    }
    let Some(cell) = project.load_cell(study.load_cell) else {
        return;
    };
    for load in cell.loads.iter().filter(|l| !l.suppressed && load_ok(l.id)) {
        // Gravity: one arrow in the middle of the shape.
        if let (LoadKind::Gravity { acceleration }, Target::Body) = (&load.kind, &load.target) {
            let a = Vec3::new(
                acceleration.x as f32,
                acceleration.y as f32,
                acceleration.z as f32,
            );
            let dir = Vec2::new(a.dot(u), -a.dot(v));
            if let (Some(c), true) = (screen.centre(), dir.length() > 1e-6) {
                let dir = dir.normalized();
                let (tail, head) = (c - dir * 20.0, c + dir * 20.0);
                arrow(painter, tail, head, color_of(GRAVITY_COLOR));
                painter.text(
                    head + dir * 8.0,
                    Align2::CENTER_CENTER,
                    "g",
                    FontId::proportional(13.0),
                    color_of(GRAVITY_COLOR),
                );
            }
            continue;
        }
        // Centrifugal load: the spin axis, in the colour of the other body load.
        if let (
            LoadKind::Centrifugal {
                rpm,
                axis,
                angular_acceleration,
            },
            Target::Body,
        ) = (&load.kind, &load.target)
        {
            draw_spin(
                painter,
                &proj,
                computed,
                project,
                (axis, *rpm, *angular_acceleration),
                color_of(GRAVITY_COLOR),
            );
            continue;
        }
        // The sign of "pushes into the edge" for pressure and normal forces.
        let push = match &load.kind {
            // An equation's sign is not known here: drawn as pushing in.
            LoadKind::Pressure { value } => Some(value.constant().unwrap_or(1.0).signum() as f32),
            LoadKind::Force {
                direction: ForceDirection::Normal { magnitude },
                ..
            } => Some(magnitude.signum() as f32),
            _ => None,
        };
        let vector = match &load.kind {
            LoadKind::Force {
                direction: ForceDirection::Vector { force, system },
                ..
            } => {
                // Components along a local system are turned into world ones.
                let world =
                    system
                        .and_then(|id| project.coordinate_system(id))
                        .map_or(*force, |c| {
                            let (x, y, z) = (c.frame.x, c.frame.y, c.frame.z);
                            simplesim_core::Vec3::new(
                                force.x * x.x + force.y * y.x + force.z * z.x,
                                force.x * x.y + force.y * y.y + force.z * z.y,
                                force.x * x.z + force.y * y.z + force.z * z.z,
                            )
                        });
                let f = Vec3::new(world.x as f32, world.y as f32, world.z as f32);
                Some(Vec2::new(f.dot(u), -f.dot(v)))
            }
            _ => None,
        };
        if push.is_none() && vector.is_none() {
            continue;
        }
        let color = color_of(LOAD_COLOR);
        for id in target_edges(project, &load.target) {
            for (p, t) in sample_along(&polyline(id), ARROW_SPACING) {
                let into = screen.material_side(p, t);
                let dir = match (push, vector) {
                    (Some(sign), _) => into * sign,
                    (None, Some(d)) if d.length() > 1e-6 => d.normalized(),
                    _ => continue,
                };
                let toward = dir.dot(into);
                let (tail, head) = if toward > 0.2 {
                    (p - dir * ARROW_LENGTH, p)
                } else if toward < -0.2 {
                    (p, p + dir * ARROW_LENGTH)
                } else {
                    (p - dir * ARROW_LENGTH * 0.5, p + dir * ARROW_LENGTH * 0.5)
                };
                arrow(painter, tail, head, color);
            }
        }
    }
}

/// The symbol of a centrifugal load on the flat view. Axisymmetric: the symmetry axis
/// drawn heavy, with the speed. Plane studies: a curved arrow round the point where the
/// axis meets the plane, turning the way the speed (or, from rest, the acceleration)
/// turns, with the speed.
fn draw_spin(
    painter: &Painter,
    proj: &Projector,
    computed: &Computed,
    project: &Project,
    (axis, rpm, accel): (&simplesim_core::SpinAxis, f64, f64),
    color: Color32,
) {
    let label = if rpm != 0.0 {
        format!("{} rpm", crate::summary::fmt_number(rpm))
    } else {
        String::new()
    };
    if computed.axis.is_some() {
        let Some([a, b]) = axis_segment(computed) else {
            return;
        };
        let (Some((a, _)), Some((b, _))) = (proj.project(a), proj.project(b)) else {
            return;
        };
        painter.line_segment([a, b], Stroke::new(3.0, color));
        painter.text(
            a + (b - a) * 0.5 + Vec2::new(30.0, 0.0),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(13.0),
            color,
        );
        return;
    }
    let Ok(line) = simplesim_core::coords::spin_axis(project, axis) else {
        return;
    };
    let frame = &computed.shape.frame;
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let (u, v) = (frame.u, frame.v);
    let n = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    let (o, d) = (line.origin.to_array(), line.direction.to_array());
    let dn = dot(d, n);
    if dn.abs() < 1e-6 {
        return;
    }
    let t = dot(std::array::from_fn(|k| frame.origin[k] - o[k]), n) / dn;
    let on_axis: [f64; 3] = std::array::from_fn(|k| o[k] + t * d[k]);
    let rel: [f64; 3] = std::array::from_fn(|k| on_axis[k] - frame.origin[k]);
    let world: [f64; 3] =
        std::array::from_fn(|k| frame.origin[k] + u[k] * dot(rel, u) + v[k] * dot(rel, v));
    let Some((c, _)) = proj.project(to_vec3(world)) else {
        return;
    };
    let turning = if rpm != 0.0 { rpm } else { accel };
    let way = (dn.signum() * turning.signum()) as f32;
    if way == 0.0 {
        return;
    }
    let radius = 22.0;
    let at = |angle: f32| c + Vec2::new(radius * angle.cos(), -radius * angle.sin() * way);
    let steps = 24;
    let sweep = std::f32::consts::TAU * 0.75;
    let points: Vec<Pos2> = (0..=steps)
        .map(|i| at(sweep * i as f32 / steps as f32))
        .collect();
    painter.add(Shape::line(points.clone(), Stroke::new(2.5, color)));
    if let [.., before, last] = points.as_slice() {
        arrow(painter, *before, *last, color);
    }
    painter.circle_filled(c, 3.0, color);
    painter.text(
        c + Vec2::new(0.0, radius + 12.0),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(13.0),
        color,
    );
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

    /// The segments the painter was asked to draw in the axis colour.
    fn axis_pieces(c: &Computed, view: &ViewState) -> Vec<[Pos2; 2]> {
        let ctx = egui::Context::default();
        let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
            let painter = ctx.layer_painter(egui::LayerId::background());
            draw_flat(&painter, &view.camera, rect(), c, Marks::default(), false);
        });
        let pieces = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::LineSegment { points, stroke } if stroke.color == AXIS => Some(*points),
                _ => None,
            })
            .collect();
        out.drop_without_applying_deltas();
        pieces
    }

    #[test]
    fn an_axisymmetric_view_draws_the_axis_as_dash_dot_and_a_plane_study_has_none() {
        let mut c = rectangle();
        let mut view = ViewState::new();
        face_on(&mut view.camera, &c.shape.frame);
        apply_fit(&mut view, rect(), &c);
        assert!(
            axis_pieces(&c, &view).is_empty(),
            "a plane study has no axis"
        );
        assert!(axis_segment(&c).is_none());

        // The axis is the line x = -3 along Y, in the section plane; the frame's v runs along it.
        c.axis = Some(simplesim_core::Axis {
            origin: CoreVec3::new(-3.0, 0.0, 1.0),
            direction: CoreVec3::new(0.0, 1.0, 0.0),
        });
        c.shape.frame.origin = [-3.0, 0.0, 1.0];
        view.zoom_to_fit();
        apply_fit(&mut view, rect(), &c);
        let [a, b] = axis_segment(&c).unwrap();
        assert!(
            (a.x + 3.0).abs() < 1e-5 && (b.x + 3.0).abs() < 1e-5,
            "{a:?} {b:?}"
        );
        assert!((a.z - 1.0).abs() < 1e-5 && (b.z - 1.0).abs() < 1e-5);
        // A little longer than the shape (y from 0 to 4).
        assert!(a.y < 0.0 && b.y > 4.0, "{a:?} {b:?}");

        let pieces = axis_pieces(&c, &view);
        assert!(pieces.len() >= 4, "{} pieces", pieces.len());
        let screen_a = project_point(&view.camera, rect(), a).unwrap();
        let screen_b = project_point(&view.camera, rect(), b).unwrap();
        // Every piece lies on the screen line from one end of the axis to the other.
        for [p, q] in &pieces {
            for e in [p, q] {
                assert!(
                    segment_distance(*e, screen_a, screen_b).0 < 0.01,
                    "{e:?} is off the axis line"
                );
            }
        }
        // Dash-dot: long dashes and short dots alternate, with gaps between.
        let lengths: Vec<f32> = pieces.iter().map(|[p, q]| (*q - *p).length()).collect();
        assert!(
            (lengths[0] - 12.0).abs() < 0.01 && (lengths[1] - 2.0).abs() < 0.01,
            "{lengths:?}"
        );
        assert!((lengths[2] - 12.0).abs() < 0.01, "{lengths:?}");
        let gap = (pieces[1][0] - pieces[0][1]).length();
        assert!((gap - 4.0).abs() < 0.01, "gap {gap}");
        // Not one solid line: the pieces together are shorter than the axis on the screen.
        let drawn: f32 = lengths.iter().sum();
        assert!(drawn < 0.8 * (screen_b - screen_a).length());
    }

    #[test]
    fn dash_dot_pieces_follow_the_pattern_and_stop_at_the_end() {
        let pieces = dash_dot(Pos2::new(0.0, 0.0), Pos2::new(40.0, 0.0));
        // 0-12 dash, 16-18 dot, 22-34 dash, 38-40 dot (cut at the end).
        let xs: Vec<(f32, f32)> = pieces.iter().map(|[p, q]| (p.x, q.x)).collect();
        assert_eq!(
            xs,
            vec![(0.0, 12.0), (16.0, 18.0), (22.0, 34.0), (38.0, 40.0)]
        );
        assert!(dash_dot(Pos2::new(1.0, 1.0), Pos2::new(1.0, 1.0)).is_empty());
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

#[cfg(test)]
mod symbol_tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn square() -> ScreenShape {
        ScreenShape {
            triangles: vec![
                [
                    Pos2::new(0.0, 0.0),
                    Pos2::new(100.0, 0.0),
                    Pos2::new(100.0, 100.0),
                ],
                [
                    Pos2::new(0.0, 0.0),
                    Pos2::new(100.0, 100.0),
                    Pos2::new(0.0, 100.0),
                ],
            ],
        }
    }

    #[test]
    fn symbols_are_spread_evenly_along_an_edge_with_one_at_least() {
        let line = [Pos2::new(0.0, 0.0), Pos2::new(90.0, 0.0)];
        let samples = sample_along(&line, 9.0);
        assert_eq!(samples.len(), 10);
        assert!((samples[0].0.x - 4.5).abs() < 1e-4);
        assert!((samples[9].0.x - 85.5).abs() < 1e-4);
        assert!((samples[0].1 - Vec2::X).length() < 1e-6);
        // A short edge still gets one symbol, in the middle.
        let short = sample_along(&[Pos2::new(0.0, 0.0), Pos2::new(3.0, 0.0)], 40.0);
        assert_eq!(short.len(), 1);
        assert!((short[0].0.x - 1.5).abs() < 1e-5);
        // Along a bend the direction follows the segment.
        let bent = [
            Pos2::new(0.0, 0.0),
            Pos2::new(10.0, 0.0),
            Pos2::new(10.0, 10.0),
        ];
        let samples = sample_along(&bent, 10.0);
        assert_eq!(samples.len(), 2);
        assert!((samples[1].1 - Vec2::Y).length() < 1e-6);
        // Nothing to draw on a point.
        assert!(sample_along(&[Pos2::new(1.0, 1.0)], 10.0).is_empty());
    }

    #[test]
    fn the_normal_points_into_the_material_whichever_way_the_edge_runs() {
        let shape = square();
        // The bottom edge of the square (y = 100 on screen is the top of the drawing, so
        // use the edge at y = 0): material is below it on the screen (y grows down).
        let p = Pos2::new(50.0, 0.0);
        let right = shape.material_side(p, Vec2::X);
        let left = shape.material_side(p, -Vec2::X);
        assert!((right - Vec2::Y).length() < 1e-6, "{right:?}");
        assert!((left - Vec2::Y).length() < 1e-6, "{left:?}");
        // The edge at x = 100: material is to the left.
        let side = shape.material_side(Pos2::new(100.0, 50.0), Vec2::Y);
        assert!((side + Vec2::X).length() < 1e-6, "{side:?}");
        assert!(shape.contains(Pos2::new(50.0, 50.0)));
        assert!(!shape.contains(Pos2::new(150.0, 50.0)));
        let c = shape.centre().unwrap();
        assert!((c.x - 50.0).abs() < 20.0 && (c.y - 50.0).abs() < 20.0);
    }
}
