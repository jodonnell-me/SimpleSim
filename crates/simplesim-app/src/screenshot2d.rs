//! The `SIMPLESIM_SECTION2D` screenshot hook: `simplesim --screenshot out.bmp file.ssim`
//! with `SIMPLESIM_SECTION2D` set draws the 2D shape instead of the 3D part.
//!
//! The value is a kind, optionally followed by `,panel`:
//!
//! * `1` or `stress`: a plane-stress study, `strain`: plane strain, `axisym`: axisymmetric
//!   (axis Z, cut through the axis). If the project's active study is already a 2D study,
//!   its stored shape is drawn and the kind is ignored.
//! * no `,panel`: the face-on 2D shape view (what the window shows after OK).
//! * `,panel`: the 3D part with the cut preview and the 2D shape panel beside it (what the
//!   window shows while the panel is open).
//!
//! The picture is made by the same code as the window ([`crate::view3d::section2d`] and
//! [`crate::editors::section`]); the study is made with the same commands as OK.

use std::path::Path;
use std::sync::Arc;

use egui::{Color32, Frame, UiBuilder};
use simplesim_core::Vec3;

use crate::editors::section::{self, Computed, SectionPanel, StudyType, compute};
use crate::screenshot::{self, HEIGHT, Image, Loaded, WIDTH};
use crate::view3d::widget::ViewInput;
use crate::view3d::{PartDisplay, ViewState, section2d};

/// Width of the panel in the `,panel` picture (pixels).
const PANEL_WIDTH: u32 = 320;

/// What `SIMPLESIM_SECTION2D` asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spec {
    /// The kind of study to make when the project has no 2D study.
    pub kind: StudyType,
    /// Draw the panel and the preview instead of the face-on view.
    pub panel: bool,
}

/// Reads the hook's text, for example `axisym,panel`.
pub fn parse(text: &str) -> Result<Spec, String> {
    let mut spec = Spec {
        kind: StudyType::PlaneStress,
        panel: false,
    };
    for word in text.split(',').map(|w| w.trim().to_ascii_lowercase()) {
        match word.as_str() {
            "" | "1" | "stress" => spec.kind = StudyType::PlaneStress,
            "strain" => spec.kind = StudyType::PlaneStrain,
            "axisym" | "axisymmetric" => spec.kind = StudyType::Axisymmetric,
            "panel" => spec.panel = true,
            other => {
                return Err(format!(
                    "'{other}' is not a 2D shape setting. Use stress, strain, axisym or panel."
                ));
            }
        }
    }
    Ok(spec)
}

/// Makes the picture and writes it to `out`.
pub(crate) fn run(out: &Path, loaded: Loaded, text: &str) -> Result<(), String> {
    let spec = parse(text)?;
    let Loaded { mut doc, part } = loaded;
    let (part_id, mesh) = part.ok_or("The 2D shape needs a part.")?;
    let display = PartDisplay::new(Arc::clone(&mesh));
    let bounds = display.bounding_box().map(|(lo, hi)| {
        let f = |v: glam::Vec3| Vec3::new(f64::from(v.x), f64::from(v.y), f64::from(v.z));
        (f(lo), f(hi))
    });
    let project = doc.project();
    let part_data = project
        .part(part_id)
        .ok_or("The part is not in the project.")?
        .clone();

    // The shape: the stored one of a 2D study, or a new one made like the panel's OK.
    let existing = doc
        .active_study()
        .and_then(|s| section::display_request(project, s));
    let mut panel = SectionPanel::new(project, part_id, spec.kind, bounds);
    // The hook stands in for the user's choice: Z through the origin.
    if spec.kind == StudyType::Axisymmetric {
        panel.axis =
            crate::editors::section::AxisChoice::World(crate::editors::section::WorldAxis::Z);
    }
    let computed = match existing {
        Some(request) => compute(&part_data, &request)?,
        None => {
            let request = panel.request(project)?;
            let computed = compute(&part_data, &request)?;
            panel.feed.set_ready(request, Arc::new(computed.clone()));
            if !spec.panel {
                for command in panel.commands(project, &computed)? {
                    let outcome = doc.apply(command).map_err(|e| e.to_string())?;
                    if let Some(study) = outcome.created.get(1) {
                        doc.set_active_study(simplesim_core::StudyId(*study));
                    }
                }
            }
            computed
        }
    };
    let (device, queue) = screenshot::headless_device()?;
    let mut view = ViewState::new();
    if spec.panel {
        panel_picture(
            out, doc, panel, &computed, &display, part_id, &device, &queue,
        )
    } else {
        flat_picture(out, &computed, &mut view, &device, &queue)
    }
}

fn flat_picture(
    out: &Path,
    computed: &Computed,
    view: &mut ViewState,
    device: &egui_wgpu::wgpu::Device,
    queue: &egui_wgpu::wgpu::Queue,
) -> Result<(), String> {
    view.flat = true;
    section2d::face_on(&mut view.camera, &computed.shape.frame);
    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(WIDTH as f32, HEIGHT as f32));
    section2d::apply_fit(view, rect, computed);
    let input = ViewInput {
        part: None,
        symbols: &[],
        dark: false,
        message: None,
    };
    let mut image = screenshot::render_image(view, &input, device, queue, [WIDTH, HEIGHT])?;
    let camera = view.camera;
    screenshot::draw_overlay(&mut image, device, queue, |ui, screen| {
        let painter = ui.ctx().layer_painter(egui::LayerId::background());
        section2d::draw_flat(
            &painter,
            &camera,
            screen,
            computed,
            Default::default(),
            false,
        );
    })?;
    write(out, &image)
}

#[allow(clippy::too_many_arguments)]
fn panel_picture(
    out: &Path,
    doc: crate::document::Document,
    panel: SectionPanel,
    computed: &Computed,
    display: &PartDisplay,
    part_id: simplesim_core::PartId,
    device: &egui_wgpu::wgpu::Device,
    queue: &egui_wgpu::wgpu::Queue,
) -> Result<(), String> {
    let view_width = WIDTH - PANEL_WIDTH;
    let mut view = ViewState::new();
    let input = ViewInput {
        part: Some((part_id, display)),
        symbols: &[],
        dark: false,
        message: None,
    };
    let left = screenshot::render_image(&mut view, &input, device, queue, [view_width, HEIGHT])?;
    // The 3D picture on the left, the panel's colour on the right.
    let mut image = Image {
        width: WIDTH,
        height: HEIGHT,
        rgba: vec![245; (WIDTH * HEIGHT * 4) as usize],
    };
    for y in 0..HEIGHT as usize {
        let from = y * view_width as usize * 4;
        let to = y * WIDTH as usize * 4;
        image.rgba[to..to + view_width as usize * 4]
            .copy_from_slice(&left.rgba[from..from + view_width as usize * 4]);
    }
    let camera = view.camera;
    let mut app = crate::app::SimpleSimApp::with_settings(crate::settings::UiSettings::default());
    app.doc = doc;
    app.section.panel = Some(panel);
    screenshot::draw_overlay(&mut image, device, queue, |ui, screen| {
        let view_rect =
            egui::Rect::from_min_size(screen.min, egui::vec2(view_width as f32, HEIGHT as f32));
        let painter = ui.ctx().layer_painter(egui::LayerId::background());
        section2d::draw_preview(&painter, &camera, view_rect, computed);
        let panel_rect = egui::Rect::from_min_max(egui::pos2(view_width as f32, 0.0), screen.max);
        ui.scope_builder(UiBuilder::new().max_rect(panel_rect), |ui| {
            Frame::NONE
                .fill(Color32::from_gray(245))
                .inner_margin(10)
                .show(ui, |ui| {
                    ui.set_min_size(panel_rect.size() - egui::vec2(20.0, 20.0));
                    section::show(&mut app, ui);
                });
        });
    })?;
    write(out, &image)
}

fn write(out: &Path, image: &Image) -> Result<(), String> {
    std::fs::write(out, screenshot::bmp_bytes(image))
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
                kind: StudyType::PlaneStress,
                panel: false
            }
        );
        assert_eq!(
            parse("axisym,panel").unwrap(),
            Spec {
                kind: StudyType::Axisymmetric,
                panel: true
            }
        );
        assert!(parse("round").unwrap_err().contains("'round'"));
    }
}
