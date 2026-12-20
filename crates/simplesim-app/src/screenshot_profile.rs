//! The `SIMPLESIM_PROFILE_QUESTION` screenshot hook: `SIMPLESIM_PROFILE_QUESTION=1` draws the
//! first-start question "Which program are you used to?", drawn by the same code as the app.

use std::path::Path;

use crate::app::SimpleSimApp;
use crate::screenshot::{self, Image, Loaded};

/// Picture size (pixels).
const SIZE: [u32; 2] = [640, 300];

/// Makes the picture and writes it to `out`.
pub(crate) fn run(out: &Path, loaded: Loaded, _text: &str) -> Result<(), String> {
    let mut app = SimpleSimApp::with_settings(crate::settings::UiSettings::default());
    app.doc = loaded.doc;
    app.ask_profile = true;
    let (device, queue) = screenshot::headless_device()?;
    let mut image = Image {
        width: SIZE[0],
        height: SIZE[1],
        rgba: vec![200; (SIZE[0] * SIZE[1] * 4) as usize],
    };
    let mut first_pass = true;
    screenshot::draw_overlay(&mut image, &device, &queue, |ui, _screen| {
        ui.ctx().all_styles_mut(|s| s.animation_time = 0.0);
        if std::mem::take(&mut first_pass) {
            ui.ctx().request_discard("size the window");
        }
        crate::layout::profile_question::show(&mut app, ui.ctx());
    })?;
    std::fs::write(out, screenshot::bmp_bytes(&image))
        .map_err(|e| format!("Could not write '{}': {e}", out.display()))
}
