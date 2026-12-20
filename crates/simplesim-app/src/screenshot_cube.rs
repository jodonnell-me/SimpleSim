//! The `SIMPLESIM_CUBE` screenshot hook: `SIMPLESIM_CUBE=corner|popup|section|sbox simplesim
//! --screenshot out.bmp file` draws the 3D view with
//!
//! * `corner`: the corner cube at the top right,
//! * `popup`: the Space popup cube,
//! * `sbox`: the S shortcut box with Pinned and Recent commands and their keys,
//! * `section`: the Section panel open at the top right; the corner cube is hidden.
//!
//! The cubes and the panel are drawn by the same code as the window.

use std::path::Path;
use std::sync::Arc;

use egui::{Frame, UiBuilder, Vec2};

use crate::actions::Action;
use crate::layout::corner_cube;
use crate::screenshot::{self, HEIGHT, Loaded, WIDTH};
use crate::view_cube::{self, interact};
use crate::view3d::widget::ViewInput;
use crate::view3d::{PartDisplay, ViewState};

/// Makes the picture and writes it to `out`.
pub(crate) fn run(out: &Path, loaded: Loaded, text: &str) -> Result<(), String> {
    let mode = text.trim();
    if !matches!(mode, "corner" | "popup" | "section" | "sbox") {
        return Err(format!(
            "'{mode}' is not understood. Use corner, popup, section or sbox."
        ));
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
    let mut view = ViewState::new();
    if mode == "section" {
        view.set_section_from_text("z", display.as_ref().and_then(|d| d.bounding_box()))?;
    }
    let (device, queue) = screenshot::headless_device()?;
    let mut image = screenshot::render_image(&mut view, &input, &device, &queue, [WIDTH, HEIGHT])?;
    screenshot::draw_overlay(&mut image, &device, &queue, |ui, screen| {
        match mode {
            "sbox" => {
                let rect = egui::Rect::from_min_size(
                    screen.center() - egui::vec2(125.0, 150.0),
                    egui::vec2(260.0, 400.0),
                );
                let used = [
                    Action::Compare,
                    Action::Material,
                    Action::PlotVonMises,
                    Action::AddForce,
                    Action::Run,
                    Action::Measure,
                ];
                let mut recent = crate::shortcut_box::RecentCommands::default();
                for a in used.iter().rev() {
                    recent.record(*a);
                }
                let pins = crate::shortcut_box::default_pins();
                let bindings = crate::keys::Bindings::default();
                ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                    Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_width(250.0);
                        crate::shortcut_box::contents(
                            ui,
                            &mut String::new(),
                            false,
                            (
                                &pins,
                                recent.actions(),
                                crate::settings::UiMode::Advanced,
                                simplesim_core::Dimension::Solid3d,
                            ),
                            &bindings,
                        );
                    });
                });
            }
            "popup" => {
                let rect = egui::Rect::from_center_size(
                    screen.center() + egui::vec2(260.0, -60.0),
                    egui::vec2(240.0, 290.0),
                );
                ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                    Frame::popup(ui.style()).show(ui, |ui| {
                        let mut camera = view.camera;
                        let (_, _, event) = interact(
                            ui,
                            Vec2::splat(200.0),
                            view_cube::CUBE_HALF_PX,
                            &mut camera,
                            false,
                            false,
                        );
                        let hint = event.hovered.map_or(
                            "Click a face, edge or corner, or drag to turn".into(),
                            |p| p.label(),
                        );
                        ui.label(hint);
                        ui.label(egui::RichText::new("Esc closes").weak());
                    });
                });
            }
            _ => {
                if corner_cube::hidden_for(&view) {
                    // The Section panel is open: it has the corner, the cube is hidden.
                    let rect = egui::Rect::from_min_size(
                        screen.right_top() + egui::vec2(-285.0, 12.0),
                        egui::vec2(250.0, 240.0),
                    );
                    ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                        Frame::popup(ui.style()).show(ui, |ui| {
                            crate::layout::section_panel::contents(&mut view, ui);
                        });
                    });
                } else {
                    let rect = corner_cube::rect(screen);
                    ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                        let mut camera = view.camera;
                        interact(
                            ui,
                            Vec2::splat(corner_cube::SIZE),
                            corner_cube::HALF,
                            &mut camera,
                            false,
                            false,
                        );
                    });
                }
            }
        }
    })?;
    std::fs::write(out, screenshot::bmp_bytes(&image))
        .map_err(|e| format!("Could not write '{}': {e}", out.display()))
}
