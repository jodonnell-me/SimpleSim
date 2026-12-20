//! The `SIMPLESIM_KEYS` screenshot hook: `SIMPLESIM_KEYS=1` draws the Settings window on its
//! "Keys and mouse" tab, drawn by the same code as the window.

use std::path::Path;

use crate::app::SimpleSimApp;
use crate::screenshot::{self, Image, Loaded};

/// Picture size (pixels).
const SIZE: [u32; 2] = [820, 640];

/// Makes the picture and writes it to `out`.
pub(crate) fn run(out: &Path, loaded: Loaded, _text: &str) -> Result<(), String> {
    let mut app = SimpleSimApp::with_settings(crate::settings::UiSettings::default());
    app.doc = loaded.doc;
    app.settings_open = true;
    let (device, queue) = screenshot::headless_device()?;
    let mut image = Image {
        width: SIZE[0],
        height: SIZE[1],
        rgba: vec![200; (SIZE[0] * SIZE[1] * 4) as usize],
    };
    let mut first_pass = true;
    screenshot::draw_overlay(&mut image, &device, &queue, |ui, _screen| {
        ui.ctx().all_styles_mut(|s| s.animation_time = 0.0);
        crate::layout::settings_window::select_keys_tab(ui.ctx());
        if std::mem::take(&mut first_pass) {
            ui.ctx().request_discard("size the window");
        }
        crate::layout::settings_window::show(&mut app, ui.ctx());
    })?;
    std::fs::write(out, screenshot::bmp_bytes(&image))
        .map_err(|e| format!("Could not write '{}': {e}", out.display()))
}
