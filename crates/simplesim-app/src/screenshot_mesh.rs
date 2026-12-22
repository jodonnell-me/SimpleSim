//! The `SIMPLESIM_MESH_EDITOR` screenshot hook: `SIMPLESIM_MESH_EDITOR=advanced simplesim
//! --screenshot out.bmp file.ssim` draws the Mesh editor (drawn by the same code as the
//! window) on the left and the part with the editor's local sizes on the right.
//!
//! * `advanced`: Advanced mode with example local sizes (the part's first round face or
//!   edge, a ball and a box).
//! * `simple`: Simple mode (the local sizes are hidden).
//! * `adaptive`, `adaptive-simple`: "Improve the mesh automatically" just ticked, without
//!   local sizes.
//!
//! The estimate under the slider is worked out before the picture is drawn.

use std::path::Path;
use std::sync::Arc;

use egui::{Color32, Frame, UiBuilder};
use simplesim_core::{DisplayUnits, FaceKind};

use crate::editors::{Editor, MeshEditor, mesh};
use crate::screenshot::{self, HEIGHT, Image, Loaded, WIDTH};
use crate::settings::UiMode;
use crate::view3d::widget::ViewInput;
use crate::view3d::{PartDisplay, ViewState};

/// Width of the editor panel (pixels).
const PANEL: u32 = 400;

/// Reads the hook text.
pub fn parse(text: &str) -> Result<UiMode, String> {
    match text.trim() {
        "1" | "advanced" => Ok(UiMode::Advanced),
        "simple" => Ok(UiMode::Simple),
        "adaptive" => Ok(UiMode::Advanced),
        "adaptive-simple" => Ok(UiMode::Simple),
        other => Err(format!(
            "'{other}' is not understood. Use advanced, simple, adaptive or adaptive-simple."
        )),
    }
}

/// Makes the picture and writes it to `out`.
pub(crate) fn run(out: &Path, loaded: Loaded, text: &str) -> Result<(), String> {
    let mode = parse(text)?;
    let mut app = crate::app::SimpleSimApp::with_settings(crate::settings::UiSettings::default());
    app.settings.mode = mode;
    app.doc = loaded.doc;
    let display = loaded
        .part
        .as_ref()
        .map(|(_, m)| PartDisplay::new(Arc::clone(m)));
    let part = loaded
        .part
        .as_ref()
        .zip(display.as_ref())
        .map(|((id, _), d)| (*id, d));
    let input = ViewInput {
        part,
        symbols: &[],
        dark: false,
        message: part.is_none().then(|| ("No part yet.".to_string(), false)),
    };

    // The editor with example local sizes.
    let project = app.doc.project();
    let study = app
        .doc
        .active_study()
        .cloned()
        .ok_or("The project has no study.")?;
    let units = project.display_units;
    let part_ref = study.part.and_then(|p| project.part(p)).cloned();
    let mut editor = MeshEditor::new(project, &study);
    if editor.two_d {
        let diag = study
            .section
            .and_then(|s| project.section(s))
            .map(|s| s.edges.clone());
        let auto = diag.and_then(|e| {
            let pts: Vec<[f64; 3]> = e
                .iter()
                .flat_map(|e| [e.start, e.end])
                .map(|p| p.to_array())
                .collect();
            let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
            for p in &pts {
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            let d = (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum::<f64>().sqrt();
            (d > 0.0).then(|| simplesim_mesh::auto_size(d))
        });
        editor.set_auto_size(auto, true);
    } else if let Some(p) = &part_ref {
        editor.set_auto_size(simplesim_mesh::automatic_element_size(p).ok(), false);
    }
    if text.trim().starts_with("adaptive") {
        let mut element = editor.element;
        editor.adaptive.set_on(true, &mut element);
        editor.element = element;
        app.setup.editor = Some(Editor::Mesh(editor));
        return picture(out, app, &input, mode, Default::default());
    }
    editor.slider = 0.62;
    editor.touched = true;
    let auto = editor.auto_size.unwrap_or(4.0);
    let (lo, hi) = display
        .as_ref()
        .and_then(|d| d.bounding_box())
        .map(|(lo, hi)| (lo.to_array().map(f64::from), hi.to_array().map(f64::from)))
        .unwrap_or(([0.0; 3], [10.0; 3]));
    let size_here = |k: f64| (auto * k * 100.0).round() / 100.0;
    editor.add_on_picks(units);
    if let Some(d) = editor.drafts.last_mut() {
        d.size = size_here(0.25);
    }
    let round_face = part_ref
        .as_ref()
        .and_then(|p| p.faces.iter().find(|f| f.kind == FaceKind::Cylinder))
        .map(|f| f.id);
    let round_edge = study
        .section
        .and_then(|s| project.section(s))
        .and_then(|s| {
            s.edges
                .iter()
                .find(|e| e.kind == simplesim_core::EdgeKind::Arc)
        })
        .map(|e| e.id);
    if let Some(f) = round_face
        && let Some(s) = editor.faces_mut()
    {
        s.insert(f);
    }
    if let Some(e) = round_edge
        && let Some(s) = editor.edges_mut()
    {
        s.insert(e);
    }
    let span = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    editor.set_anchor([
        lo[0] + 0.8 * span[0],
        lo[1] + 0.7 * span[1],
        (lo[2] + hi[2]) / 2.0,
    ]);
    editor.add_ball(units);
    if let Some(d) = editor.drafts.last_mut() {
        d.size = size_here(0.2);
        if let mesh::DraftRegion::Ball { radius, .. } = &mut d.region {
            *radius = (span[0].min(span[1]) * 0.12).max(auto);
        }
    }
    editor.set_anchor([
        lo[0] + 0.2 * span[0],
        lo[1] + 0.25 * span[1],
        (lo[2] + hi[2]) / 2.0,
    ]);
    editor.add_box(units);
    if let Some(d) = editor.drafts.last_mut() {
        d.size = size_here(0.5);
        if let mesh::DraftRegion::Box { min, max } = &mut d.region {
            for k in 0..3 {
                let half = span[k] * 0.12;
                min[k] = (min[k] + max[k]) / 2.0 - half;
                max[k] = (min[k] + max[k]) / 2.0 + half;
            }
        }
    }
    editor.selected = Some(0);
    if !editor.two_d
        && let Some(p) = &part_ref
        && let Ok(settings) = editor.settings(app.doc.project(), &study)
        && let Ok(n) = simplesim_mesh::estimate_element_count(
            p,
            &app.doc.project().resolve_mesh_settings(&settings),
        )
    {
        editor.preset_estimate(n);
    }
    let selected_faces = if mode == UiMode::Advanced {
        editor.all_faces()
    } else {
        Default::default()
    };
    app.setup.editor = Some(Editor::Mesh(editor));
    picture(out, app, &input, mode, selected_faces)
}

/// The editor at the left and the part at the right.
fn picture(
    out: &Path,
    mut app: crate::app::SimpleSimApp,
    input: &ViewInput<'_>,
    mode: UiMode,
    selected_faces: std::collections::BTreeSet<simplesim_core::FaceId>,
) -> Result<(), String> {
    // The view on the right, with the tinted faces.
    let (device, queue) = screenshot::headless_device()?;
    let mut view = ViewState::new();
    view.selected_faces = selected_faces;
    let view_width = WIDTH - PANEL;
    let right = screenshot::render_image(&mut view, input, &device, &queue, [view_width, HEIGHT])?;
    let mut image = Image {
        width: WIDTH,
        height: HEIGHT,
        rgba: vec![245; (WIDTH * HEIGHT * 4) as usize],
    };
    for y in 0..HEIGHT as usize {
        let from = y * view_width as usize * 4;
        let to = (y * WIDTH as usize + PANEL as usize) * 4;
        let n = view_width as usize * 4;
        image.rgba[to..to + n].copy_from_slice(&right.rgba[from..from + n]);
    }
    let camera = view.camera;
    let view_rect = egui::Rect::from_min_max(
        egui::pos2(PANEL as f32, 0.0),
        egui::pos2(WIDTH as f32, HEIGHT as f32),
    );
    screenshot::draw_overlay(&mut image, &device, &queue, |ui, screen| {
        let panel = egui::Rect::from_min_max(
            screen.min,
            egui::pos2(screen.min.x + PANEL as f32, screen.max.y),
        );
        ui.scope_builder(UiBuilder::new().max_rect(panel), |ui| {
            Frame::NONE
                .fill(Color32::from_gray(250))
                .inner_margin(8)
                .show(ui, |ui| {
                    ui.set_min_size(panel.size() - egui::vec2(16.0, 16.0));
                    crate::editors::show(&mut app, ui);
                });
        });
        if let Some(Editor::Mesh(m)) = app.setup.editor.as_ref()
            && mode == UiMode::Advanced
        {
            let painter = ui.painter_at(view_rect);
            mesh::draw_overlay(&painter, &camera, view_rect, m, DisplayUnits::MmNMpa);
        }
    })?;
    std::fs::write(out, screenshot::bmp_bytes(&image))
        .map_err(|e| format!("Could not write '{}': {e}", out.display()))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn the_hook_text_is_read() {
        assert_eq!(parse("advanced").unwrap(), UiMode::Advanced);
        assert_eq!(parse("1").unwrap(), UiMode::Advanced);
        assert_eq!(parse("simple").unwrap(), UiMode::Simple);
        assert!(parse("loud").unwrap_err().contains("'loud'"));
    }
}
