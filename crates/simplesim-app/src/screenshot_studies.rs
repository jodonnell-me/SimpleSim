//! The `SIMPLESIM_STUDIES` screenshot hook: `SIMPLESIM_STUDIES=1 simplesim --screenshot
//! out.bmp file.ssim` draws the window's top part (the 3D view of the active study) with
//! the study manager below it, tall enough to read, drawn by the same code as the window.
//!
//! * `1`: the manager as it is.
//! * `drag`: as if a cell were being dragged (cells that cannot take it are greyed). The
//!   first study's Mesh cell is carried.
//! * `zoom=0.5`: the manager at that zoom (compact blocks below 0.6).
//!
//! * `folded`: the manager folded to its summary bar.
//!
//! With `--run`, every study is solved first so the Results cells show their run times.
//! Hook values can be joined with commas, for example `drag,zoom=0.8`.

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use egui::{Color32, Frame, UiBuilder};
use simplesim_core::CellKind;

use crate::layout::study_drag::CellDrag;
use crate::screenshot::{self, HEIGHT, Image, Loaded, WIDTH};
use crate::view3d::widget::ViewInput;
use crate::view3d::{PartDisplay, ViewState};

/// Height of the manager part of the picture (pixels).
const MANAGER_HEIGHT: u32 = 230;

/// What `SIMPLESIM_STUDIES` asks for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spec {
    /// Draw a drag in progress.
    pub drag: bool,
    /// The zoom of the manager (1.0 is 100 %).
    pub zoom: f32,
    /// Fold the manager to its summary bar.
    pub folded: bool,
}

/// Reads the hook text.
pub fn parse(text: &str) -> Result<Spec, String> {
    let mut spec = Spec {
        drag: false,
        zoom: 1.0,
        folded: false,
    };
    for word in text.split(',').map(str::trim).filter(|w| !w.is_empty()) {
        if word == "1" {
            continue;
        } else if word == "drag" {
            spec.drag = true;
        } else if word == "folded" {
            spec.folded = true;
        } else if let Some(z) = word.strip_prefix("zoom=") {
            spec.zoom = z
                .parse::<f32>()
                .map_err(|_| format!("'{z}' is not a zoom. Use a number such as 0.5 or 1."))?;
        } else {
            return Err(format!(
                "'{word}' is not understood. Use 1, drag, folded or zoom=0.5."
            ));
        }
    }
    Ok(spec)
}

/// Makes the picture and writes it to `out`.
pub(crate) fn run(out: &Path, loaded: Loaded, text: &str, solve: bool) -> Result<(), String> {
    let spec = parse(text)?;
    let mut app = crate::app::SimpleSimApp::with_settings(crate::settings::UiSettings::default());
    app.settings.study_zoom = spec.zoom.clamp(0.4, 1.5);
    app.doc = loaded.doc;
    app.study_manager_folded = spec.folded;
    if solve {
        let ids: Vec<_> = app.doc.project().studies.iter().map(|s| s.id).collect();
        for id in ids {
            let control = simplesim_core::run::RunControl::new();
            let started = Instant::now();
            let results = crate::run::solve_study(app.doc.project(), id, &control)
                .map_err(|e| e.to_string())?;
            app.store.insert(id, Arc::new(results), started.elapsed());
        }
    }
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
    let (device, queue) = screenshot::headless_device()?;
    let manager_height = if spec.folded {
        crate::layout::study_fold::BAR_HEIGHT as u32 + 16
    } else {
        MANAGER_HEIGHT
    };
    let view_height = HEIGHT - manager_height;
    let mut view = ViewState::new();
    let top = screenshot::render_image(&mut view, &input, &device, &queue, [WIDTH, view_height])?;
    let mut image = Image {
        width: WIDTH,
        height: HEIGHT,
        rgba: vec![245; (WIDTH * HEIGHT * 4) as usize],
    };
    image.rgba[..top.rgba.len()].copy_from_slice(&top.rgba);

    let first = app.doc.project().studies.first().map(|s| s.id);
    screenshot::draw_overlay(&mut image, &device, &queue, |ui, screen| {
        if spec.drag
            && let Some(study) = first
        {
            egui::DragAndDrop::set_payload(
                ui.ctx(),
                CellDrag {
                    study,
                    cell: CellKind::Mesh,
                },
            );
        }
        let rect = egui::Rect::from_min_max(
            egui::pos2(screen.min.x, screen.max.y - manager_height as f32),
            screen.max,
        );
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            Frame::NONE
                .fill(Color32::from_gray(245))
                .inner_margin(8)
                .show(ui, |ui| {
                    ui.set_min_size(rect.size() - egui::vec2(16.0, 16.0));
                    crate::layout::study_manager::show(&mut app, ui);
                });
        });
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
        assert_eq!(
            parse("1").unwrap(),
            Spec {
                drag: false,
                zoom: 1.0,
                folded: false
            }
        );
        let s = parse("drag, zoom=0.5").unwrap();
        assert!(s.drag);
        assert_eq!(s.zoom, 0.5);
        assert!(parse("zoom=big").unwrap_err().contains("'big'"));
        assert!(parse("jump").unwrap_err().contains("'jump'"));
    }
}
