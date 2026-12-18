//! The `SIMPLESIM_DIAGRAM` screenshot hook: `SIMPLESIM_DIAGRAM=ax,ay,az,bx,by,bz simplesim
//! --screenshot out.bmp --run file.ssim` draws the results (von Mises) with the line A to B
//! over them and the shear and moment diagram at the right. The picture shows the graphs
//! only (drawn by the same code as the window), not the whole Diagram window. Points are
//! in mm.
//!
//! * `ax,ay,az,bx,by,bz`: shear and moment between A and B.
//! * `path:ax,ay,az,bx,by,bz`: von Mises along the straight line A to B.
//! * `path=displacement:ax,...`: another field (the keys of `ResultField::key`).

use std::path::Path;
use std::sync::Arc;

use egui::{Color32, Frame, Stroke, UiBuilder};
use simplesim_core::results_sampling::ResultField;
use simplesim_core::stress::FosCriterion;

use crate::diagram::{DiagramKind, DiagramState, Output, graph, graphs, make};
use crate::results::plots::{self, Plot};
use crate::screenshot::{self, HEIGHT, Image, Loaded, WIDTH};
use crate::view3d::widget::ViewInput;
use crate::view3d::{ColorMap, PartDisplay, ViewState};

/// Width of the diagram part of the picture (pixels).
const PANEL_WIDTH: f32 = 600.0;

/// Reads the hook text into a diagram state (points typed in mm).
pub fn parse(text: &str) -> Result<DiagramState, String> {
    let mut state = DiagramState::default();
    let mut rest = text.trim();
    if let Some(after) = rest.strip_prefix("path") {
        state.kind = DiagramKind::Path;
        let (head, tail) = after
            .split_once(':')
            .ok_or("Use path:ax,ay,az,bx,by,bz or path=field:ax,ay,az,bx,by,bz.")?;
        if let Some(key) = head.strip_prefix('=') {
            state.field = ResultField::from_key(key.trim())
                .ok_or_else(|| format!("'{key}' is not a result field."))?;
        }
        rest = tail;
    }
    let numbers: Vec<&str> = rest.split(',').map(str::trim).collect();
    if numbers.len() != 6 || numbers.iter().any(|n| n.parse::<f64>().is_err()) {
        return Err("Give six numbers: ax,ay,az,bx,by,bz (mm).".into());
    }
    for i in 0..3 {
        state.a[i] = numbers[i].to_owned();
        state.b[i] = numbers[3 + i].to_owned();
    }
    Ok(state)
}

/// Makes the picture and writes it to `out`.
pub(crate) fn run(out: &Path, loaded: Loaded, text: &str, solve: bool) -> Result<(), String> {
    if !solve {
        return Err("SIMPLESIM_DIAGRAM needs --run (the diagram is made from results).".into());
    }
    let state = parse(text)?;
    let study = loaded
        .doc
        .active_study()
        .ok_or("The project has no study.")?
        .id;
    let results = crate::run::solve_study(
        loaded.doc.project(),
        study,
        &simplesim_core::run::RunControl::new(),
    )
    .map_err(|e| e.to_string())?;
    let units = loaded.doc.project().display_units;
    let output = make(&state, &results, units)?;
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
        message: None,
    };
    let mut view = ViewState::new();
    view.set_results(plots::build_view(
        &results,
        Plot::VonMises,
        FosCriterion::default(),
        ColorMap::Viridis,
    ));
    let (device, queue) = screenshot::headless_device()?;
    // The 3D view takes the left part of the picture, the diagram the right part.
    let view_width = WIDTH - PANEL_WIDTH as u32;
    let left = screenshot::render_image(&mut view, &input, &device, &queue, [view_width, HEIGHT])?;
    let mut image = Image {
        width: WIDTH,
        height: HEIGHT,
        rgba: vec![245; (WIDTH * HEIGHT * 4) as usize],
    };
    for row in 0..HEIGHT as usize {
        let from = row * view_width as usize * 4;
        let to = row * WIDTH as usize * 4;
        image.rgba[to..to + view_width as usize * 4]
            .copy_from_slice(&left.rgba[from..from + view_width as usize * 4]);
    }
    let a = crate::diagram::read_point(&state.a, units, "A")?;
    let b = crate::diagram::read_point(&state.b, units, "B")?;
    screenshot::draw_overlay(&mut image, &device, &queue, |ui, screen| {
        let painter = ui.painter_at(screen);
        let view_rect = egui::Rect::from_min_max(
            screen.min,
            egui::pos2(screen.min.x + view_width as f32, screen.max.y),
        );
        let proj = crate::measure::overlay::Projector::new(
            &view.camera,
            view_rect,
            view_width as f32 / HEIGHT as f32,
        );
        let at = |p: [f64; 3]| proj.project(glam::Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32));
        if let (Some((pa, _)), Some((pb, _))) = (at(a), at(b)) {
            painter.line_segment([pa, pb], Stroke::new(2.5, Color32::from_rgb(200, 40, 140)));
            for (p, name) in [(pa, "A"), (pb, "B")] {
                painter.circle_filled(p, 4.0, Color32::from_rgb(200, 40, 140));
                painter.text(
                    p + egui::vec2(6.0, -6.0),
                    egui::Align2::LEFT_BOTTOM,
                    name,
                    egui::FontId::proportional(14.0),
                    Color32::BLACK,
                );
            }
        }
        let rect = egui::Rect::from_min_max(
            egui::pos2(screen.max.x - PANEL_WIDTH, screen.min.y),
            screen.max,
        );
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            Frame::NONE
                .fill(Color32::from_gray(245))
                .inner_margin(8)
                .show(ui, |ui| {
                    ui.set_min_size(rect.size() - egui::vec2(16.0, 16.0));
                    ui.strong(match output {
                        Output::Section(_) => "Shear and moment between A and B",
                        Output::Path(_) => "Graph along the path from A to B",
                    });
                    ui.add_space(4.0);
                    for g in graphs(&output, units) {
                        let height = match g.kind {
                            crate::diagram::data::GraphKind::Axial
                            | crate::diagram::data::GraphKind::Torque => 100.0,
                            _ => 150.0,
                        };
                        graph::draw(ui, &g, height);
                        ui.add_space(4.0);
                    }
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
        let s = parse("1,2,3,4,5,6").unwrap();
        assert_eq!(s.kind, DiagramKind::ShearMoment);
        assert_eq!((s.a[0].as_str(), s.b[2].as_str()), ("1", "6"));
        let p = parse("path=displacement:0,0,0,10,0,0").unwrap();
        assert_eq!(p.kind, DiagramKind::Path);
        assert_eq!(p.field, ResultField::Displacement);
        assert!(parse("path:1,2").unwrap_err().contains("six numbers"));
        assert!(
            parse("path=speed:0,0,0,1,1,1")
                .unwrap_err()
                .contains("'speed'")
        );
    }
}
