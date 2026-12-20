//! The `SIMPLESIM_HELP` screenshot hook: `SIMPLESIM_HELP="supports|soft" simplesim
//! --screenshot out.bmp file` draws the 3D view with the help window open on a page. The text
//! before `|` is the page id, the text after it the search words (both may be left out).
//! The window contents are drawn by the same code as the window.

use std::path::Path;
use std::sync::Arc;

use egui::{Frame, UiBuilder};

use super::HelpState;
use crate::screenshot::{self, HEIGHT, Loaded, WIDTH};
use crate::view3d::widget::ViewInput;
use crate::view3d::{PartDisplay, ViewState};

/// Makes the picture and writes it to `out`.
pub(crate) fn run(out: &Path, loaded: Loaded, text: &str) -> Result<(), String> {
    let (page, query) = text.split_once('|').unwrap_or((text, ""));
    let mut help = HelpState::default();
    if page.trim() == "about" {
        help.open_about();
        help.about_state_mut().set_filter(query.trim());
    } else {
        help.open_on(page.trim());
        help.set_query(query.trim());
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
    let (device, queue) = screenshot::headless_device()?;
    let mut image = screenshot::render_image(&mut view, &input, &device, &queue, [WIDTH, HEIGHT])?;
    screenshot::draw_overlay(&mut image, &device, &queue, |ui, screen| {
        let rect = egui::Rect::from_center_size(screen.center(), egui::vec2(760.0, 460.0));
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            Frame::window(ui.style()).show(ui, |ui| {
                ui.set_min_size(rect.size() - egui::vec2(20.0, 20.0));
                ui.set_max_size(rect.size() - egui::vec2(20.0, 20.0));
                ui.strong("Help");
                ui.separator();
                super::window::body(&mut help, ui);
            });
        });
    })?;
    std::fs::write(out, screenshot::bmp_bytes(&image))
        .map_err(|e| format!("Could not write '{}': {e}", out.display()))
}
