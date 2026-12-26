//! The 3D view as an egui widget: mouse and keyboard, hover and click picking, drawing
//! and the axis triad. Ported from FEASolver (`fea-gui/src/viewport.rs`, same owner, GPL).

use std::collections::BTreeSet;

use egui::{Align2, Color32, FontId, PointerButton, Pos2, Rect, Response, Sense, Stroke, Ui, pos2};
use egui_wgpu::wgpu;
use glam::{Vec2, Vec3};
use simplesim_core::{FaceId, PartId};

use super::assembly::{Marks, SceneSignature};
use super::preview::LoadPreview;
use super::render::{ContourParams, Renderer, Uniforms};
use super::scene::{
    HOVER_TINT, NO_TINT, PartDisplay, ResultsSurface, SELECTED_TINT, wireframe_fill,
};
use super::slice::Axis;
use super::style::DisplayStyle;
use super::symbols::{Symbol, symbol_vertices};
use super::{StandardView, ViewEvent, ViewState};
use crate::keys::DragAction;

/// What the view needs from the app each frame.
pub struct ViewInput<'a> {
    /// The part to show and its display mesh, once it is ready.
    pub part: Option<(PartId, &'a PartDisplay)>,
    /// Symbols for the study's fixtures and loads.
    pub symbols: &'a [Symbol],
    /// Dark mode?
    pub dark: bool,
    /// A note drawn in the middle (loading, or why the part cannot be shown); `true` marks
    /// it as a problem.
    pub message: Option<(String, bool)>,
}

/// Everything that decides what the triangle buffers hold; when it changes, they are
/// rebuilt.
#[derive(PartialEq)]
struct SceneKey {
    part: Option<(PartId, usize)>,
    hover: Option<FaceId>,
    selected: BTreeSet<FaceId>,
    hidden: BTreeSet<FaceId>,
    symbols: Vec<Symbol>,
    show_symbols: bool,
    style: DisplayStyle,
    results_rev: u64,
    /// The grey part round the results, by address.
    context: Option<usize>,
    marked: BTreeSet<FaceId>,
    deformed: bool,
    scale_bits: u64,
    preview: Option<LoadPreview>,
    /// The parts and marks of a scene with several parts.
    assembly: Option<AssemblyKey>,
}

#[derive(PartialEq)]
struct AssemblyKey {
    parts: SceneSignature,
    face_part: Option<PartId>,
    hover_part: Option<PartId>,
    lit_part: Option<PartId>,
    extra: BTreeSet<(PartId, FaceId)>,
}

/// The section plane as last cut into the results surface (axis, flip, offset bits).
type CutKey = Option<(Axis, bool, u32)>;

/// The drawing state kept inside [`ViewState`].
#[derive(Default)]
pub struct GpuScene {
    pub(crate) renderer: Option<Renderer>,
    key: Option<SceneKey>,
    /// The results surface as drawn (picked by the probe).
    pub(crate) results_surface: Option<ResultsSurface>,
    /// The plane the results surface was last cut with (`None`: not cut yet). The surface and its buffers are
    /// kept while the plane moves; only the cut face is made again. (For the plain part
    /// the shader does the cut and nothing is rebuilt.)
    cut_key: Option<CutKey>,
    /// How many times the results surface was built from scratch (a test counts these).
    pub(crate) surface_builds: u32,
    /// How many times the cut face was made.
    pub(crate) cap_builds: u32,
    shown_part: Option<PartId>,
    /// The parts of the last scene with several parts, so that going between one and
    /// several parts does not turn the view.
    scene_parts: Vec<PartId>,
    /// Bounding box of what is drawn (mm), for the range of the section slider.
    pub(crate) bounds: Option<(Vec3, Vec3)>,
}

impl GpuScene {
    /// Makes the next frame rebuild everything and treat the part as new.
    pub(crate) fn forget_part(&mut self) {
        self.key = None;
        self.shown_part = None;
    }
}

impl ViewState {
    /// Brings the scene up to date for this frame: fits the camera if asked, rebuilds the
    /// geometry if anything changed, and returns the shader values. Shared by the window
    /// and the screenshot command.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        renderer: &mut Renderer,
        input: &ViewInput<'_>,
        aspect: f32,
    ) -> Uniforms {
        // A different part: look at it from the isometric view.
        let shown = input.part.map(|(id, _)| id);
        let known = shown.is_some_and(|id| self.gpu.scene_parts.contains(&id));
        if shown.is_some() && shown != self.gpu.shown_part && !known && !self.point_clicks {
            // Another assembly (or one more part) keeps the direction of view.
            if self.assembly.is_none() || self.gpu.shown_part.is_none() {
                self.stop_glide();
                self.camera.set_view(StandardView::Isometric);
                self.zoom_to_fit();
            }
        }
        if let Some(scene) = &self.assembly {
            self.gpu.scene_parts.clone_from(&scene.all);
        }
        let keep = input.part.is_none() && self.assembly.is_some();
        if !keep && (shown.is_some() || input.part.is_none()) {
            self.gpu.shown_part = shown;
        }
        self.apply_view_request();

        let key = SceneKey {
            part: input
                .part
                .map(|(id, p)| (id, std::sync::Arc::as_ptr(&p.mesh) as usize)),
            hover: self.hover_face,
            selected: self.selected_faces.clone(),
            hidden: self.hidden_faces.clone(),
            symbols: input.symbols.to_vec(),
            show_symbols: self.show_symbols,
            style: self.style,
            results_rev: self.results_revision(),
            context: (self.context.as_ref())
                .filter(|_| self.results.is_some())
                .map(|c| std::sync::Arc::as_ptr(c) as usize),
            marked: self.marked_faces.clone(),
            deformed: self.drawn_scale().is_some(),
            scale_bits: self.drawn_scale().unwrap_or(0.0).to_bits(),
            preview: self.preview.clone(),
            assembly: self.assembly.as_ref().map(|a| AssemblyKey {
                parts: a.signature(),
                face_part: self.face_part,
                hover_part: self.hover_part,
                lit_part: self.lit_part,
                extra: self.extra_selected.clone(),
            }),
        };
        let cut_key: CutKey = self
            .results
            .as_ref()
            .and(self.section_plane())
            .map(|p| (p.axis, p.flip, p.offset.to_bits()));
        let (plan, note) = self.style.plan(self.results.is_some());
        self.style_note = note;
        if self.gpu.key.as_ref() != Some(&key) {
            let mut tris;
            let mut lines = Vec::new();
            if let Some(res) = &self.results {
                let surface = simplesim_core::timing::time("draw: results surface", || {
                    ResultsSurface::new(res, self.drawn_scale())
                });
                self.gpu.bounds = surface.bounding_box();
                tris = simplesim_core::timing::time("draw: vertices and colours", || {
                    surface.vertices(&res.values)
                });
                if plan.mesh_edges {
                    lines = surface.mesh_edge_vertices();
                }
                super::context::mark(&mut tris, &res.mesh, &self.marked_faces);
                super::context::grey_out(&mut tris, &res.mesh, &self.plain_faces);
                if let Some(iso) = &self.iso_overlay {
                    tris.extend(iso.ghost_vertices(&surface.pos));
                    tris.extend(iso.surface_vertices());
                    lines.extend(iso.line_vertices(&surface.pos));
                    lines.extend(iso.iso_line_vertices());
                }
                self.gpu.results_surface = Some(surface);
                self.gpu.surface_builds += 1;
                // The cut face is made (again) just below.
                self.gpu.cut_key = None;
            } else {
                self.gpu.results_surface = None;
                self.gpu.cut_key = None;
                tris = Vec::new();
                self.gpu.bounds = input.part.and_then(|(_, p)| p.bounding_box());
                if let Some(scene) = &self.assembly {
                    self.gpu.bounds = scene.bounds();
                    tris = scene.vertices(&Marks {
                        face_part: self.face_part,
                        hover: self.hover_part.zip(self.hover_face),
                        selected: &self.selected_faces,
                        extra: &self.extra_selected,
                        hidden_faces: &self.hidden_faces,
                        lit: self.lit_part,
                        preview: self.preview.as_ref(),
                    });
                    if plan.fill_only_marked {
                        tris = wireframe_fill(&tris);
                    }
                    if self.show_symbols {
                        tris.extend(symbol_vertices(input.symbols, scene.symbol_size()));
                    }
                    if plan.cad_edges {
                        lines = scene.edge_vertices();
                    }
                } else if let Some((_, part)) = input.part {
                    let selected = &self.selected_faces;
                    let hover = self.hover_face;
                    let preview = self.preview.as_ref();
                    tris = part.vertices_at(
                        |f, pos| {
                            if let Some(p) = preview.filter(|p| p.faces.contains(&f)) {
                                p.tint_at(pos)
                            } else if selected.contains(&f) {
                                SELECTED_TINT
                            } else if hover == Some(f) {
                                HOVER_TINT
                            } else {
                                NO_TINT
                            }
                        },
                        &self.hidden_faces,
                    );
                    if plan.fill_only_marked {
                        // Wireframe: only the selected and hovered faces stay filled.
                        tris = wireframe_fill(&tris);
                    }
                    if self.show_symbols {
                        tris.extend(symbol_vertices(input.symbols, part.radius));
                    }
                    if plan.cad_edges {
                        lines = part.edge_vertices();
                    }
                }
            }
            let grey = (self.context.as_ref())
                .filter(|_| self.results.is_some())
                .map(|c| super::context::grey_vertices(c, self.drawn_scale()))
                .unwrap_or_default();
            simplesim_core::timing::time("draw: upload the buffers", || {
                renderer.set_geometry(device, &tris, &lines);
                renderer.set_context(device, &grey);
            });
            self.gpu.key = Some(key);
        }
        let plane = self.section_plane();
        // Moving the section plane over results: keep the surface and its buffers, make
        // only the cut face again.
        if let (Some(res), Some(surface)) = (&self.results, self.gpu.results_surface.as_mut())
            && self.gpu.cut_key != Some(cut_key)
        {
            surface.set_section(res, plane);
            renderer.set_cap(device, &surface.cap_vertices());
            let cut_lines = match plane {
                Some(plane) if plan.mesh_edges => surface.cut_line_vertices(res, &plane),
                _ => Vec::new(),
            };
            renderer.set_cut_lines(device, &cut_lines);
            self.gpu.cap_builds += 1;
            self.gpu.cut_key = Some(cut_key);
        }

        // The bounds are only worked out when a fit was asked for.
        let bounds = match (&self.gpu.results_surface, input.part) {
            _ if !self.fit_requested() => None,
            // With the part round it the area is fitted with some of the part in view.
            (Some(s), _) => {
                let wider = if self.context.is_some() { 1.7 } else { 1.0 };
                s.bounds().map(|(c, r)| (c, r * wider))
            }
            (None, part) => match &self.assembly {
                Some(scene) => scene.sphere(),
                None => part.map(|(_, p)| (p.center, p.radius)),
            },
        };
        self.update_camera(bounds, aspect);

        let contour = self.results.as_ref().map(|r| ContourParams {
            min: r.range[0] as f32,
            max: r.range[1] as f32,
            bands: r.bands,
            reverse: r.reverse,
            color_map: r.color_map,
        });
        Uniforms::new(
            self.camera.view_proj(aspect),
            self.camera.eye(),
            contour,
            self.section_plane(),
            input.dark,
        )
    }
}

/// True when the person acts on the view this frame: a mouse button pressed on it (a
/// click or the start of a drag, any button) or the wheel or a pinch over it.
pub(crate) fn stops_glide(response: &Response, ui: &Ui) -> bool {
    let pressed = response.is_pointer_button_down_on() || response.dragged();
    let wheel = response.hovered()
        && ui.input(|i| i.smooth_scroll_delta().y != 0.0 || i.zoom_delta() != 1.0);
    pressed || wheel
}

/// Draws the 3D view into `rect` and handles the mouse and keyboard.
///
/// * Mouse drags rotate, pan and zoom as [`ViewState::controls`] says (by default
///   middle-drag or right-drag orbits, Ctrl + middle-drag pans). Wheel: zoom towards the
///   cursor (or the middle). Keys (F, Ctrl+1 to Ctrl+7) are in `crate::keys::dispatch`.
/// * Left click: pushes a [`ViewEvent`] (see [`ViewState::take_events`]).
pub fn show(
    view: &mut ViewState,
    ui: &mut Ui,
    rs: Option<&egui_wgpu::RenderState>,
    rect: Rect,
    input: &ViewInput<'_>,
) -> Response {
    let response = ui.allocate_rect(rect, Sense::click_and_drag());
    let aspect = (rect.width() / rect.height().max(1.0)).max(1e-3);
    let ndc = |p: Pos2| {
        Vec2::new(
            (p.x - rect.center().x) / (rect.width() * 0.5),
            -(p.y - rect.center().y) / (rect.height() * 0.5),
        )
    };

    // Any click or drag in the view (or the wheel over it) stops a glide at once: the
    // camera stays where it is shown and the hand takes over from there.
    if stops_glide(&response, ui) {
        view.stop_glide();
    }

    // Camera: the mouse controls come from the binding table (`crate::keys`).
    let controls = &view.controls;
    let delta = response.drag_delta();
    let delta = Vec2::new(delta.x, delta.y);
    let modifiers = ui.input(|i| i.modifiers);
    // The left button also picks faces: a press that stays inside the dead zone is a click,
    // a press that leaves it is a drag (egui alone would wait for 6 points).
    let (pressed_now, left_down, origin, latest) = ui.input(|i| {
        (
            i.pointer.button_pressed(PointerButton::Primary),
            i.pointer.button_down(PointerButton::Primary),
            i.pointer.press_origin(),
            i.pointer.latest_pos(),
        )
    });
    let left_pressed_here = response.is_pointer_button_down_on() || response.dragged();
    let left_bound = controls
        .drag_action(crate::keys::MouseButton::Left, modifiers)
        .is_some();
    let left_dragging = if left_bound {
        view.left_drag
            .update(pressed_now, left_down && left_pressed_here, origin, latest)
    } else {
        view.left_drag = Default::default();
        false
    };
    let left_action = if left_dragging {
        controls.drag_action(crate::keys::MouseButton::Left, modifiers)
    } else {
        None
    };
    let delta = if left_action.is_some() {
        let d = ui.input(|i| i.pointer.delta());
        Vec2::new(d.x, d.y)
    } else {
        delta
    };
    let drag = left_action.or_else(|| {
        crate::keys::MouseButton::ALL
            .into_iter()
            .filter(|b| *b != crate::keys::MouseButton::Left)
            .find(|b| response.dragged_by(b.egui()))
            .and_then(|b| controls.drag_action(b, modifiers))
    });
    let cursor = response.hover_pos().map(ndc).unwrap_or(Vec2::ZERO);
    match drag {
        Some(DragAction::Pan) => view.camera.pan(controls.pan_delta(delta), rect.height()),
        Some(DragAction::Rotate) if !view.flat => view.camera.orbit(controls.rotate_delta(delta)),
        Some(DragAction::Zoom) => {
            let at = controls.zoom_anchor(cursor);
            view.camera
                .zoom(controls.drag_zoom_factor(delta.y), at, aspect);
        }
        _ => {}
    }
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta().y);
        let pinch = ui.input(|i| i.zoom_delta());
        let at = controls.zoom_anchor(cursor);
        if scroll != 0.0 {
            view.camera
                .zoom(controls.wheel_zoom_factor(scroll), at, aspect);
        }
        if pinch != 1.0 {
            view.camera
                .zoom(controls.pinch_zoom_factor(pinch), at, aspect);
        }
    }

    // Hover and click.
    let ray = response
        .hover_pos()
        .filter(|_| !response.dragged())
        .map(|p| view.camera.ray(ndc(p), aspect));
    let mut hover = None;
    let mut picked = None;
    let mut measure_pick = None;
    // The part the pick is on; with one part, that part.
    let mut picked_part = input.part.map(|(id, _)| id);
    let mut hover_part = None;
    if view.results.is_none()
        && let Some((o, d)) = ray
    {
        let plane = view.section_plane();
        if let Some(scene) = &view.assembly {
            let hit = scene.pick(o, d, plane.as_ref(), view.face_part, &view.hidden_faces);
            if let Some((part, hit, face)) = hit {
                picked_part = Some(part);
                hover_part = Some(part);
                picked = Some((hit, face));
            }
        } else if let Some((_, part)) = input.part {
            picked = part.pick_filtered(o, d, plane.as_ref(), &view.hidden_faces);
        }
        hover = picked.map(|(_, f)| f);
    }
    // The edges and corners drawn for picking belong to one part (the parts are not moved
    // apart while they are drawn, see `parts_scene`).
    let overlay_part = view.measure.as_ref().and_then(|o| o.part);
    let mut other_part = false;
    if view.assembly.is_some() && view.measure.is_some() {
        other_part = hover_part.is_some() && hover_part != overlay_part;
        if !other_part {
            picked_part = overlay_part.or(view.face_part);
        }
    }
    if let Some(overlay) = view.measure.as_mut() {
        // The Measure tool also picks edges and corners.
        let pointer = response.hover_pos().filter(|_| !response.dragged());
        measure_pick = match (pointer, ray) {
            (Some(p), Some((_, d))) if view.results.is_none() => {
                crate::measure::overlay::hover_pick(
                    overlay,
                    &view.camera,
                    rect,
                    aspect,
                    p,
                    d,
                    picked.map(|(hit, f)| (hit.dist, f)),
                )
            }
            _ => None,
        };
        // A face of another part is not one of these: it is reported as a face click,
        // so that the tool can change to that part or say why not.
        if other_part && matches!(measure_pick, Some(simplesim_mesh::Pick::Face(_))) {
            measure_pick = None;
        } else if other_part && measure_pick.is_some() {
            // An edge or corner of the overlay's part in front of another part.
            other_part = false;
            picked_part = overlay_part;
            hover_part = overlay_part;
        }
        overlay.hover = measure_pick;
        if !other_part {
            hover = match measure_pick {
                Some(simplesim_mesh::Pick::Face(f)) => Some(f),
                _ => None,
            };
        }
    }
    let mut edge_hit = None;
    if view.results.is_none()
        && let Some(edges) = view.round_edges.as_mut()
    {
        let proj = crate::measure::overlay::Projector::new(&view.camera, rect, aspect);
        let pointer = response.hover_pos().filter(|_| !response.dragged());
        let surface = ray.and_then(|(o, d)| {
            let (hit, _) = picked?;
            proj.project(o + d * hit.dist).map(|x| x.1)
        });
        edges.hover = pointer.and_then(|p| edges.pick(&proj, p, surface));
        edge_hit = edges
            .hover
            .map(|i| (edges.items[i].part, edges.items[i].edge));
        if edge_hit.is_some() {
            hover = None;
            hover_part = None;
        }
    }
    if hover != view.hover_face || hover_part != view.hover_part {
        view.hover_face = hover;
        view.hover_part = hover_part;
        ui.ctx().request_repaint();
    }
    if response.clicked_by(PointerButton::Secondary) {
        view.menu_face = if view.results.is_none() && input.part.is_some() {
            picked.map(|(_, f)| f)
        } else {
            None
        };
        view.menu_part = view.menu_face.and(view.hover_part);
        ui.ctx().request_repaint();
    }
    // A left press that became a drag (more than the dead zone) never picks.
    if response.clicked_by(PointerButton::Primary) && !view.left_drag.was_drag() {
        let add = view.controls.adds_to_selection(modifiers);
        let hide = modifiers.alt;
        if view.results.is_some() {
            if let Some(p) = response.interact_pointer_pos()
                && let Some(hit) = view.probe(ndc(p), aspect)
            {
                view.push_event(ViewEvent::NodeProbe {
                    node: hit.node,
                    point: hit.point.to_array().map(f64::from),
                    value: hit.value,
                });
            }
        } else if view.point_clicks {
            if let Some(p) = response.interact_pointer_pos() {
                let (origin, dir) = view.camera.ray(ndc(p), aspect);
                view.push_event(ViewEvent::PointClick {
                    origin,
                    dir,
                    hit: picked_part.zip(picked.map(|(_, f)| f)),
                });
            }
        } else if let Some((part, edge)) = edge_hit {
            view.push_event(ViewEvent::EdgeOfPart { part, edge });
        } else if let Some(part) = picked_part
            && view.measure.is_some()
            && !other_part
        {
            view.push_event(ViewEvent::MeasureClick {
                part,
                pick: measure_pick,
                hide,
            });
        } else if let Some(part) = picked_part {
            view.push_event(ViewEvent::FaceClick {
                part,
                face: picked.map(|(_, f)| f),
                add,
                hide,
            });
        }
        ui.ctx().request_repaint();
    }

    // Draw.
    let painter = ui.painter_at(rect);
    let Some(rs) = rs else {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "The 3D view needs a graphics card that supports it, and none was found.",
            FontId::proportional(16.0),
            Color32::from_rgb(200, 60, 60),
        );
        // Nothing is drawn, but the camera still takes the changes asked for.
        if view.update_camera(None, aspect) {
            ui.ctx().request_repaint();
        }
        return response;
    };
    let mut renderer = view
        .gpu
        .renderer
        .take()
        .unwrap_or_else(|| Renderer::new(&rs.device));
    let uniforms = view.prepare(&rs.device, &mut renderer, input, aspect);
    if view.gliding() {
        ui.ctx().request_repaint();
    }
    let ppp = ui.ctx().pixels_per_point();
    let size = [
        (rect.width() * ppp).round() as u32,
        (rect.height() * ppp).round() as u32,
    ];
    renderer.draw(&rs.device, &rs.queue, size, &uniforms);
    let texture = renderer.egui_texture(&rs.device, &mut rs.renderer.write());
    view.gpu.renderer = Some(renderer);
    if let Some(tex) = texture {
        painter.image(
            tex,
            rect,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }

    if view.show_symbols
        && let Some((_, part)) = input.part
    {
        super::symbols::draw_labels(
            &painter,
            &view.camera,
            rect,
            aspect,
            input.symbols,
            view.assembly
                .as_ref()
                .map_or(part.radius, |a| a.symbol_size()),
            input.dark,
        );
    }
    if let Some(overlay) = &view.measure {
        crate::measure::overlay::draw(&painter, &view.camera, rect, aspect, overlay, input.dark);
    }
    if let Some(edges) = &view.round_edges
        && view.results.is_none()
    {
        edges.draw(&painter, &view.camera, rect, aspect);
    }
    draw_triad(&painter, rect, view);
    if let Some(note) = view.style_note {
        painter.text(
            rect.center_bottom() + egui::vec2(0.0, -16.0),
            Align2::CENTER_BOTTOM,
            note,
            FontId::proportional(14.0),
            Color32::from_gray(if input.dark { 200 } else { 70 }),
        );
    }
    if let Some((text, problem)) = &input.message {
        let color = if *problem {
            Color32::from_rgb(200, 60, 60)
        } else {
            Color32::from_gray(if input.dark { 190 } else { 80 })
        };
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            text,
            FontId::proportional(16.0),
            color,
        );
    }
    response
}

/// Where the triad's origin is: 48 points in from the bottom left corner, or 50 points
/// right of the work tree overlay when that reaches further (`inset` from the left edge).
pub fn triad_origin(rect: Rect, inset: f32) -> Pos2 {
    let x = if inset > 0.0 {
        (inset + 50.0).max(48.0)
    } else {
        48.0
    };
    rect.left_bottom() + egui::vec2(x, -48.0)
}

/// The X, Y, Z triad at the bottom left. It follows the camera rotation: X red, Y green,
/// Z blue.
pub(crate) fn draw_triad(painter: &egui::Painter, rect: Rect, view: &ViewState) {
    let origin = triad_origin(rect, view.triad_inset);
    let length = 30.0;
    let cam = &view.camera;
    let mut axes = [
        (Vec3::X, "X", Color32::from_rgb(220, 50, 50)),
        (Vec3::Y, "Y", Color32::from_rgb(40, 170, 60)),
        (Vec3::Z, "Z", Color32::from_rgb(50, 90, 230)),
    ];
    // Far axes first so near ones draw on top.
    axes.sort_by(|a, b| a.0.dot(cam.back()).total_cmp(&b.0.dot(cam.back())));
    for (dir, name, color) in axes {
        let end = origin + egui::vec2(dir.dot(cam.right()), -dir.dot(cam.up())) * length;
        painter.line_segment([origin, end], Stroke::new(2.5, color));
        painter.text(
            end + (end - origin).normalized() * 8.0,
            Align2::CENTER_CENTER,
            name,
            FontId::proportional(12.0),
            color,
        );
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use std::collections::BTreeMap;
    use std::sync::Arc;
    use std::time::Instant;

    use simplesim_core::FaceId;
    use simplesim_core::run::FeMesh;

    use super::super::colormap::ColorMap;
    use super::super::scene::{ResultsSurface, ResultsView, test_data::two_tets};
    use super::super::slice::{SectionPlane, slice_mesh};
    use super::*;

    fn input() -> ViewInput<'static> {
        ViewInput {
            part: None,
            symbols: &[],
            dark: false,
            message: None,
        }
    }

    #[test]
    fn moving_the_section_plane_keeps_the_surface_and_remakes_only_the_cut_face() {
        let Ok((device, _queue)) = crate::screenshot::headless_device() else {
            assert!(
                !std::env::var("SIMPLESIM_REQUIRE_GPU").is_ok_and(|v| v == "1"),
                "a graphics device is required (SIMPLESIM_REQUIRE_GPU=1)"
            );
            return;
        };
        let mesh = Arc::new(two_tets());
        let mut view = ViewState::new();
        view.set_results(Some(ResultsView {
            displacement: vec![[0.0; 3]; mesh.nodes.len()],
            values: mesh.nodes.iter().map(|p| p[2]).collect(),
            mesh: Arc::clone(&mesh),
            range: [0.0, 10.0],
            color_map: ColorMap::Viridis,
            bands: 0,
            reverse: false,
            element_values: None,
        }));
        let mut renderer = Renderer::new(&device);
        let mut prepare = |view: &mut ViewState| {
            view.prepare(&device, &mut renderer, &input(), 1.3);
        };
        prepare(&mut view);
        assert_eq!(view.gpu.surface_builds, 1);
        // Frames with nothing changed do nothing.
        prepare(&mut view);
        assert_eq!((view.gpu.surface_builds, view.gpu.cap_builds), (1, 1));
        // Switching the section on, moving it, flipping it and changing the axis never
        // rebuild the surface; each makes the cut face once.
        view.set_section_on(true);
        view.section.axis = Axis::X;
        view.section.offset = 2.0;
        prepare(&mut view);
        let mut cuts = view.gpu.cap_builds;
        assert_eq!(cuts, 2);
        for step in 0..20 {
            view.section.offset = 1.0 + 0.3 * step as f32;
            prepare(&mut view);
            cuts += 1;
            assert_eq!(view.gpu.cap_builds, cuts, "step {step}");
            prepare(&mut view);
            assert_eq!(view.gpu.cap_builds, cuts, "an unchanged frame");
        }
        view.section.flip = !view.section.flip;
        prepare(&mut view);
        view.section.axis = Axis::Z;
        view.section.offset = 4.0;
        prepare(&mut view);
        assert_eq!(view.gpu.surface_builds, 1, "the surface was never rebuilt");
        assert_eq!(view.gpu.cap_builds, cuts + 2);
        // The surface cached for the probe carries the current cut face.
        let surface = view.gpu.results_surface.as_ref().unwrap();
        assert_eq!(surface.clip, view.section_plane());
        assert!(!surface.cap.is_empty());
        // Switching the section off removes the cut face; a new plot rebuilds the surface.
        view.set_section_on(false);
        prepare(&mut view);
        let surface = view.gpu.results_surface.as_ref().unwrap();
        assert!(surface.clip.is_none() && surface.cap.is_empty());
        assert_eq!(view.gpu.surface_builds, 1);
        view.show_deformed = true;
        prepare(&mut view);
        assert_eq!(view.gpu.surface_builds, 2);
    }

    /// A box of `n` x `n` x `n` cubes, each split in six tetrahedra, with its boundary.
    fn big_mesh(n: usize, h: f64) -> FeMesh {
        let id = |i: usize, j: usize, k: usize| i + (n + 1) * (j + (n + 1) * k);
        let mut nodes = Vec::with_capacity((n + 1).pow(3));
        for k in 0..=n {
            for j in 0..=n {
                for i in 0..=n {
                    nodes.push([i as f64 * h, j as f64 * h, k as f64 * h]);
                }
            }
        }
        let mut tets = Vec::with_capacity(6 * n * n * n);
        for k in 0..n {
            for j in 0..n {
                for i in 0..n {
                    for order in [
                        [0, 1, 2],
                        [0, 2, 1],
                        [1, 0, 2],
                        [1, 2, 0],
                        [2, 0, 1],
                        [2, 1, 0],
                    ] {
                        let mut c = [i, j, k];
                        let mut t = [id(c[0], c[1], c[2]), 0, 0, 0];
                        for (s, &axis) in order.iter().enumerate() {
                            c[axis] += 1;
                            t[s + 1] = id(c[0], c[1], c[2]);
                        }
                        tets.push(t);
                    }
                }
            }
        }
        let mut tris = Vec::new();
        for a in 0..n {
            for b in 0..n {
                for edge in [0, n] {
                    let q = |f: &dyn Fn(usize, usize) -> usize| {
                        let (p00, p10, p01, p11) =
                            (f(a, b), f(a + 1, b), f(a, b + 1), f(a + 1, b + 1));
                        [[p00, p10, p11], [p00, p11, p01]]
                    };
                    tris.extend(q(&|u, v| id(edge, u, v)));
                    tris.extend(q(&|u, v| id(u, edge, v)));
                    tris.extend(q(&|u, v| id(u, v, edge)));
                }
            }
        }
        FeMesh {
            nodes,
            tets,
            mid: Vec::new(),
            face_tris: BTreeMap::from([(FaceId(1), tris)]),
            notes: Vec::new(),
            ..Default::default()
        }
    }

    /// Timing of moving the section slider on a large model, before (rebuild everything
    /// for every position) and after (keep the surface, remake the cut face through the
    /// index). Run with
    /// `cargo test --release -p simplesim-app slider_timing -- --ignored --nocapture`.
    #[test]
    #[ignore = "timing only"]
    fn slider_timing_on_a_large_model() {
        let n: usize = std::env::var("SIMPLESIM_TIMING_N")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(56);
        let mesh = Arc::new(big_mesh(n, 1.0));
        let view = ResultsView {
            displacement: vec![[0.0; 3]; mesh.nodes.len()],
            values: mesh.nodes.iter().map(|p| p[0] + 2.0 * p[1]).collect(),
            mesh: Arc::clone(&mesh),
            range: [0.0, 3.0 * n as f64],
            color_map: ColorMap::Viridis,
            bands: 0,
            reverse: false,
            element_values: None,
        };
        let gpu = crate::screenshot::headless_device().ok();
        let mut renderer = gpu.as_ref().map(|(d, _)| Renderer::new(d));
        eprintln!(
            "model: {} nodes ({} unknowns), {} elements, {} surface triangles",
            mesh.nodes.len(),
            mesh.equation_count(),
            mesh.tets.len(),
            mesh.face_tris.values().map(Vec::len).sum::<usize>()
        );
        let steps = 12;
        let plane = |s: usize| SectionPlane {
            axis: Axis::X,
            offset: 5.0 + 0.37 + (n as f32 - 10.0) * s as f32 / steps as f32,
            flip: false,
        };
        // The slicing alone, on a built surface.
        let base = ResultsSurface::new(&view, None);
        let t = Instant::now();
        for s in 0..steps {
            let _ = slice_mesh(&mesh.tets, &mesh.mid, &base.pos, &view.values, &plane(s));
        }
        let scan = t.elapsed().as_secs_f64() * 1000.0 / steps as f64;
        // Before: every position builds the surface, slices every element, and uploads
        // the surface (and its mesh lines) again.
        let t = Instant::now();
        let mut old_cap = 0;
        for s in 0..steps {
            let surface = ResultsSurface::new(&view, None);
            let cap = slice_mesh(&mesh.tets, &mesh.mid, &surface.pos, &view.values, &plane(s));
            let mut tris = surface.vertices(&view.values);
            let lines = surface.mesh_edge_vertices();
            tris.extend(cap.iter().flat_map(|c| {
                (0..3).map(move |k| super::super::scene::Vertex {
                    pos: c.pos[k].to_array(),
                    normal: [1.0, 0.0, 0.0],
                    value: c.value[k],
                    tint: super::super::scene::CAP_TINT,
                })
            }));
            if let (Some((d, _)), Some(r)) = (&gpu, renderer.as_mut()) {
                r.set_geometry(d, &tris, &lines);
            }
            old_cap = cap.len();
        }
        let before = t.elapsed().as_secs_f64() * 1000.0 / steps as f64;
        // After: the surface is built once; the first position also builds the index.
        let mut surface = ResultsSurface::new(&view, None);
        let t = Instant::now();
        surface.set_section(&view, Some(plane(0)));
        let first = t.elapsed().as_secs_f64() * 1000.0;
        let t = Instant::now();
        let mut new_cap = 0;
        for s in 0..steps {
            surface.set_section(&view, Some(plane(s)));
            let cap = surface.cap_vertices();
            if let (Some((d, _)), Some(r)) = (&gpu, renderer.as_mut()) {
                r.set_cap(d, &cap);
            }
            new_cap = surface.cap.len();
        }
        let after = t.elapsed().as_secs_f64() * 1000.0 / steps as f64;
        let t = Instant::now();
        for s in 0..steps {
            surface.set_section(&view, Some(plane(s)));
        }
        eprintln!(
            "slicing alone, through the index: {:.2} ms per position",
            t.elapsed().as_secs_f64() * 1000.0 / steps as f64
        );
        eprintln!("slicing alone, every element: {scan:.1} ms per position");
        eprintln!(
            "slider step, CPU{}: before {before:.1} ms, after {after:.2} ms (first cut incl. index {first:.1} ms); last cut face {old_cap} / {new_cap} triangles",
            if gpu.is_some() {
                " + buffer upload"
            } else {
                ""
            }
        );
        assert_eq!(old_cap, new_cap);
    }
}
