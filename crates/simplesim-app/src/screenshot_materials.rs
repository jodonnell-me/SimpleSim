//! The `SIMPLESIM_MATERIALS` screenshot hook: `SIMPLESIM_MATERIALS=light` (or `dark`)
//! draws the Materials tab alone, drawn by the same code as the window, to show the
//! alternating category backgrounds.

use std::path::Path;

use egui::{Frame, UiBuilder};

use crate::app::{RightTab, SimpleSimApp};
use crate::screenshot::{self, Image, Loaded};

/// Picture size (pixels).
const SIZE: [u32; 2] = [440, 1900];

/// Makes the picture and writes it to `out`.
pub(crate) fn run(out: &Path, loaded: Loaded, text: &str) -> Result<(), String> {
    let dark = match text.trim() {
        "light" | "1" => false,
        "dark" => true,
        other => return Err(format!("'{other}' is not understood. Use light or dark.")),
    };
    let mut app = SimpleSimApp::with_settings(crate::settings::UiSettings::default());
    app.doc = loaded.doc;
    app.right_tab = RightTab::Materials;
    let (device, queue) = screenshot::headless_device()?;
    let mut image = Image {
        width: SIZE[0],
        height: SIZE[1],
        rgba: vec![128; (SIZE[0] * SIZE[1] * 4) as usize],
    };
    screenshot::draw_overlay(&mut image, &device, &queue, |ui, screen| {
        ui.scope_builder(UiBuilder::new().max_rect(screen), |ui| {
            if dark {
                ui.style_mut().visuals = egui::Visuals::dark();
            }
            let fill = ui.visuals().panel_fill;
            Frame::NONE.fill(fill).inner_margin(8).show(ui, |ui| {
                ui.set_min_size(screen.size() - egui::vec2(16.0, 16.0));
                crate::layout::right_panel::show(&mut app, ui);
            });
        });
    })?;
    std::fs::write(out, screenshot::bmp_bytes(&image))
        .map_err(|e| format!("Could not write '{}': {e}", out.display()))
}
