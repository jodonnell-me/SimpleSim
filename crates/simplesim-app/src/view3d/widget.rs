//! The 3D view as an egui widget: mouse and keyboard, hover and click picking, drawing
//! and the axis triad. Ported from FEASolver (`fea-gui/src/viewport.rs`, same owner, GPL).

use std::collections::BTreeSet;

use egui::{
    Align2, Color32, FontId, Key, PointerButton, Pos2, Rect, Response, Sense, Stroke, Ui, pos2,
};
use egui_wgpu::wgpu;
use glam::{Vec2, Vec3};
use simplesim_core::{FaceId, PartId};

use super::render::{ContourParams, Renderer, Uniforms};
use super::scene::{HOVER_TINT, NO_TINT, PartDisplay, ResultsSurface, SELECTED_TINT};
use super::slice::Axis;
use super::style::DisplayStyle;
use super::symbols::{Symbol, symbol_vertices};
use super::{StandardView, ViewEvent, ViewState};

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
    deformed: bool,
    scale_bits: u64,
    /// The section plane, only while results are shown (the cut face is sliced from the
    /// mesh; for the plain part the cut is done by the shader and needs no rebuild).
    cut: Option<(Axis, bool, u32)>,
}

/// The drawing state kept inside [`ViewState`].
#[derive(Default)]
pub struct GpuScene {
    pub(crate) renderer: Option<Renderer>,
    key: Option<SceneKey>,
    /// The results surface as drawn (picked by the probe).
    pub(crate) results_surface: Option<ResultsSurface>,
    shown_part: Option<PartId>,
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
        if shown.is_some() && shown != self.gpu.shown_part {
            self.camera.set_view(StandardView::Isometric);
            self.zoom_to_fit();
        }
        if shown.is_some() || input.part.is_none() {
            self.gpu.shown_part = shown;
        }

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
            deformed: self.show_deformed,
            scale_bits: self.deform_scale.to_bits(),
            cut: self
                .results
                .as_ref()
                .and(self.section_plane())
                .map(|p| (p.axis, p.flip, p.offset.to_bits())),
        };
        let (plan, note) = self.style.plan(self.results.is_some());
        self.style_note = note;
        if self.gpu.key.as_ref() != Some(&key) {
            let mut tris;
            let mut lines = Vec::new();
            if let Some(res) = &self.results {
                let mut surface =
                    ResultsSurface::new(res, self.show_deformed.then_some(self.deform_scale));
                self.gpu.bounds = surface.bounding_box();
                if let Some(plane) = self.section_plane() {
                    surface = surface.with_section(res, plane);
                }
                tris = surface.vertices(&res.values);
                if plan.mesh_edges {
                    lines = surface.mesh_edge_vertices();
                }
                self.gpu.results_surface = Some(surface);
            } else {
                self.gpu.results_surface = None;
                tris = Vec::new();
                self.gpu.bounds = input.part.and_then(|(_, p)| p.bounding_box());
                if let Some((_, part)) = input.part {
                    let selected = &self.selected_faces;
                    let hover = self.hover_face;
                    tris = part.vertices_except(
                        |f| {
                            if selected.contains(&f) {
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
                        tris = tris
                            .as_chunks::<3>()
                            .0
                            .iter()
                            .filter(|t| t[0].tint[3] > 0.0)
                            .flatten()
                            .copied()
                            .collect();
                    }
                    if self.show_symbols {
                        tris.extend(symbol_vertices(input.symbols, part.radius));
                    }
                    if plan.cad_edges {
                        lines = part.edge_vertices();
                    }
                }
            }
            renderer.set_geometry(device, &tris, &lines);
            self.gpu.key = Some(key);
        }

        if self.fit_requested() {
            let bounds = match (&self.gpu.results_surface, input.part) {
                (Some(s), _) => s.bounds(),
                (None, Some((_, p))) => Some((p.center, p.radius)),
                (None, None) => None,
            };
            if let Some((center, radius)) = bounds {
                self.camera.fit(center, radius, aspect);
                self.fit_done();
            }
        }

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

/// Draws the 3D view into `rect` and handles the mouse and keyboard.
///
/// * Middle-drag or right-drag: orbit. Ctrl + middle-drag: pan. Wheel: zoom towards the
///   cursor. F: zoom to fit. Ctrl+1 to Ctrl+7: front, back, left, right, top, bottom,
///   isometric.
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

    // Camera.
    let delta = response.drag_delta();
    let delta = Vec2::new(delta.x, delta.y);
    let ctrl = ui.input(|i| i.modifiers.command);
    if response.dragged_by(PointerButton::Middle) && ctrl {
        view.camera.pan(delta, rect.height());
    } else if response.dragged_by(PointerButton::Middle)
        || response.dragged_by(PointerButton::Secondary)
    {
        view.camera.orbit(delta);
    }
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta().y);
        let pinch = ui.input(|i| i.zoom_delta());
        let at = response.hover_pos().map(ndc).unwrap_or(Vec2::ZERO);
        if scroll != 0.0 {
            view.camera.zoom((-scroll * 0.0015).exp(), at, aspect);
        }
        if pinch != 1.0 {
            view.camera.zoom(1.0 / pinch, at, aspect);
        }
    }
    if !ui.ctx().egui_wants_keyboard_input() {
        ui.input(|i| {
            if i.modifiers.command {
                for (k, v) in [
                    Key::Num1,
                    Key::Num2,
                    Key::Num3,
                    Key::Num4,
                    Key::Num5,
                    Key::Num6,
                    Key::Num7,
                ]
                .into_iter()
                .zip(StandardView::SHORTCUT_ORDER)
                {
                    if i.key_pressed(k) {
                        view.show_view(v);
                    }
                }
            } else if i.key_pressed(Key::F) {
                view.zoom_to_fit();
            }
        });
    }

    // Hover and click.
    let ray = response
        .hover_pos()
        .filter(|_| !response.dragged())
        .map(|p| view.camera.ray(ndc(p), aspect));
    let mut hover = None;
    let mut picked = None;
    let mut measure_pick = None;
    if view.results.is_none()
        && let (Some((o, d)), Some((_, part))) = (ray, input.part)
    {
        picked = part.pick_filtered(o, d, view.section_plane().as_ref(), &view.hidden_faces);
        hover = picked.map(|(_, f)| f);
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
        overlay.hover = measure_pick;
        hover = match measure_pick {
            Some(simplesim_mesh::Pick::Face(f)) => Some(f),
            _ => None,
        };
    }
    if hover != view.hover_face {
        view.hover_face = hover;
        ui.ctx().request_repaint();
    }
    if response.clicked_by(PointerButton::Secondary) {
        view.menu_face = if view.results.is_none() && input.part.is_some() {
            picked.map(|(_, f)| f)
        } else {
            None
        };
        ui.ctx().request_repaint();
    }
    if response.clicked_by(PointerButton::Primary) {
        let add = ui.input(|i| i.modifiers.command);
        let hide = ui.input(|i| i.modifiers.alt);
        if view.results.is_some() {
            if let Some(p) = response.interact_pointer_pos()
                && let Some((node, point)) = view.probe(ndc(p), aspect)
            {
                view.push_event(ViewEvent::NodeProbe {
                    node,
                    point: point.to_array().map(f64::from),
                });
            }
        } else if let Some((part, _)) = input.part
            && view.measure.is_some()
        {
            view.push_event(ViewEvent::MeasureClick {
                part,
                pick: measure_pick,
            });
        } else if let Some((part, _)) = input.part {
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
        return response;
    };
    let mut renderer = view
        .gpu
        .renderer
        .take()
        .unwrap_or_else(|| Renderer::new(&rs.device));
    let uniforms = view.prepare(&rs.device, &mut renderer, input, aspect);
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

    if let Some(overlay) = &view.measure {
        crate::measure::overlay::draw(&painter, &view.camera, rect, aspect, overlay, input.dark);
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

/// The X, Y, Z triad at the bottom left. It follows the camera rotation: X red, Y green,
/// Z blue.
fn draw_triad(painter: &egui::Painter, rect: Rect, view: &ViewState) {
    let origin = rect.left_bottom() + egui::vec2(48.0, -48.0);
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
