//! The `SIMPLESIM_REPORT` screenshot hook: `SIMPLESIM_REPORT=1` draws the Report window with
//! example texts typed in, drawn by the same code as the window.

use std::path::Path;

use simplesim_core::Command;

use crate::app::SimpleSimApp;
use crate::screenshot::{self, Image, Loaded};

/// Picture size (pixels).
const SIZE: [u32; 2] = [560, 640];

/// Makes the picture and writes it to `out`.
pub(crate) fn run(out: &Path, loaded: Loaded, _text: &str) -> Result<(), String> {
    let mut app = SimpleSimApp::with_settings(crate::settings::UiSettings::default());
    app.doc = loaded.doc;
    let mut settings = app.doc.project().report.clone();
    if settings.title.is_empty() {
        settings.title = format!("{}: stress check", app.doc.project().name);
        settings.author = "A. Engineer".into();
        settings.company = "Example Ltd".into();
        settings.notes =
            "The base is bolted down. The load is the worst case from the test plan.".into();
    }
    app.doc
        .apply(Command::SetReportSettings { settings })
        .map_err(|e| e.to_string())?;
    if std::env::var_os("SIMPLESIM_COMPONENT").is_some() {
        // With a component plot ticked: the example coordinate system is added.
        app.settings.mode = crate::settings::UiMode::Advanced;
        if app.doc.project().coordinate_systems.is_empty() {
            crate::screenshot_editor::add_example_system(&mut app.doc)?;
        }
        let project = app.doc.project();
        let component = crate::results::component::default_choice(project);
        let mut settings = project.report.clone();
        settings
            .plots
            .push(simplesim_core::ReportPlot::Component { component });
        app.doc
            .apply(Command::SetReportSettings { settings })
            .map_err(|e| e.to_string())?;
    }
    app.report.open = true;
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
        crate::layout::report_window::show(&mut app, ui.ctx());
    })?;
    std::fs::write(out, screenshot::bmp_bytes(&image))
        .map_err(|e| format!("Could not write '{}': {e}", out.display()))
}
