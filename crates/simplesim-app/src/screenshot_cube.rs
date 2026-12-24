//! The `SIMPLESIM_CUBE` screenshot hook: `SIMPLESIM_CUBE=corner|popup|section|sbox simplesim
//! --screenshot out.bmp file` draws the 3D view with
//!
//! * `corner`: the corner cube at the top right,
//! * `popup`: the Space popup cube,
//! * `sbox`: the S shortcut box with Pinned and Recent commands and their keys,
//! * `section`: the Section panel open at the top right; the corner cube is hidden,
//! * `stickers`: three corner cubes in a row, turned to three angles, to show the face
//!   names printed on the faces (issue #272). This picture is a 680 × 240 pixel strip at
//!   two pixels per point, like a high-DPI screen.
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
    if !matches!(mode, "corner" | "popup" | "section" | "sbox" | "stickers") {
        return Err(format!(
            "'{mode}' is not understood. Use corner, popup, section, sbox or stickers."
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
    // The stickers strip shows the cubes alone, with no part behind them.
    let part = if mode == "stickers" { None } else { part };
    let input = ViewInput {
        part,
        symbols: &[],
        dark: false,
        message: (part.is_none() && mode != "stickers")
            .then(|| ("No part yet.".to_string(), false)),
    };
    let mut view = ViewState::new();
    if mode == "section" {
        view.set_section_from_text("z", display.as_ref().and_then(|d| d.bounding_box()))?;
    }
    let (device, queue) = screenshot::headless_device()?;
    // The stickers picture is a small strip drawn like a high-DPI screen (two pixels per
    // point), so the face names show as they look on such a screen.
    let (size, pixels_per_point) = if mode == "stickers" {
        ([680, 240], 2.0)
    } else {
        ([WIDTH, HEIGHT], 1.0)
    };
    let mut image = screenshot::render_image(&mut view, &input, &device, &queue, size)?;
    screenshot::draw_overlay_scaled(
        &mut image,
        &device,
        &queue,
        pixels_per_point,
        |ui, screen| {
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
                "stickers" => {
                    // Three angles: the default view, a view turned and tilted further, and a
                    // view from below (Z stays up), so the names tilt, turn and fade.
                    let rotations = [
                        view.camera.rot,
                        glam::Quat::from_rotation_z(0.9) * glam::Quat::from_rotation_x(1.05),
                        glam::Quat::from_rotation_z(-0.5) * glam::Quat::from_rotation_x(2.05),
                    ];
                    let base = corner_cube::rect(screen);
                    for (i, rot) in rotations.into_iter().enumerate() {
                        let rect = base.translate(egui::vec2(
                            -(2.0 - i as f32) * (corner_cube::SIZE + 8.0),
                            0.0,
                        ));
                        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                            let mut camera = view.camera;
                            camera.rot = rot.normalize();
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
                _ => {
                    if corner_cube::hidden_for(&view) {
                        // The Section panel is open: it has the corner, the cube is hidden.
                        let rect = egui::Rect::from_min_size(
                            screen.right_top() + egui::vec2(-285.0, 12.0),
                            egui::vec2(250.0, 240.0),
                        );
                        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                            Frame::popup(ui.style()).show(ui, |ui| {
                                crate::layout::section_panel::contents(&mut view, false, ui);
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
        },
    )?;
    std::fs::write(out, screenshot::bmp_bytes(&image))
        .map_err(|e| format!("Could not write '{}': {e}", out.display()))
}
