//! The `SIMPLESIM_START` screenshot hook: `SIMPLESIM_START=top|examples simplesim
//! --screenshot out.bmp` draws the whole window on the Start page, as the program opens. `top`
//! shows its beginning; `examples` is scrolled down to the last example cards. Add `-dark`
//! for the dark look.

use std::path::Path;

use egui::{Event, Modifiers, MouseWheelSource, MouseWheelUnit, TouchPhase, pos2, vec2};

use crate::app::SimpleSimApp;
use crate::screenshot;
use crate::screenshot_fine::Window;
use crate::settings::UiSettings;

/// Makes the picture and writes it to `out`.
pub(crate) fn run(out: &Path, text: &str) -> Result<(), String> {
    let (screen, dark) = match text.strip_suffix("-dark") {
        Some(screen) => (screen, true),
        None => (text, false),
    };
    if !matches!(screen, "top" | "examples") {
        return Err(format!(
            "'{text}' is not understood. Use top or examples (-dark)."
        ));
    }
    let settings = UiSettings {
        dark,
        ..UiSettings::default()
    };
    let mut window = Window::new(SimpleSimApp::with_settings(settings))?;
    window.frames(6);
    if screen == "examples" {
        // Over the cards, then far enough to reach the end of the page.
        let over = pos2(400.0, 300.0);
        window.step(vec![Event::PointerMoved(over)]);
        window.step(vec![Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0.0, -5000.0),
            phase: TouchPhase::Move,
            source: MouseWheelSource::Unknown,
            modifiers: Modifiers::NONE,
        }]);
        window.frames(30);
        window.step(vec![Event::PointerGone]);
    }
    let image = window.picture()?;
    std::fs::write(out, screenshot::bmp_bytes(&image))
        .map_err(|e| format!("Could not write '{}': {e}", out.display()))
}
