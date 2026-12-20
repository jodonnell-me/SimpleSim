//! The `SIMPLESIM_TREE` screenshot hook: `SIMPLESIM_TREE=folded|open simplesim --screenshot
//! out.bmp file.ssim` draws the 3D view with the work tree over it, folded to its strip or
//! open, drawn by the same code as the window.

use std::path::Path;
use std::sync::Arc;

use crate::screenshot::{self, HEIGHT, Loaded, WIDTH};
use crate::view3d::widget::ViewInput;
use crate::view3d::{PartDisplay, ViewState};

/// Makes the picture and writes it to `out`.
pub(crate) fn run(out: &Path, loaded: Loaded, text: &str) -> Result<(), String> {
    let folded = match text.trim() {
        "folded" => true,
        "open" | "1" => false,
        other => return Err(format!("'{other}' is not understood. Use folded or open.")),
    };
    let mut app = crate::app::SimpleSimApp::with_settings(crate::settings::UiSettings::default());
    app.doc = loaded.doc;
    app.work_tree_folded = folded;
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
    let mut view = ViewState::new();
    let mut image = screenshot::render_image(&mut view, &input, &device, &queue, [WIDTH, HEIGHT])?;
    let mut first_pass = true;
    screenshot::draw_overlay(&mut image, &device, &queue, |ui, screen| {
        // A new egui area is hidden on its first pass: ask for a second one.
        ui.ctx().all_styles_mut(|s| s.animation_time = 0.0);
        if std::mem::take(&mut first_pass) {
            ui.ctx().request_discard("size the tree");
        }
        let anchor = screen.min + egui::vec2(12.0, 48.0);
        crate::layout::work_tree::overlay(&mut app, ui.ctx(), anchor);
    })?;
    std::fs::write(out, screenshot::bmp_bytes(&image))
        .map_err(|e| format!("Could not write '{}': {e}", out.display()))
}
