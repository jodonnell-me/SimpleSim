//! The `SIMPLESIM_TREE` screenshot hook: `SIMPLESIM_TREE=folded|open simplesim --screenshot
//! out.bmp file.ssim` draws the 3D view with the work tree over it, folded to its strip or
//! open, drawn by the same code as the window. `SIMPLESIM_TREE=icons` also adds one fixture and
//! one load of each kind, to show the icon each kind has in the tree.

use std::path::Path;
use std::sync::Arc;

use crate::screenshot::{self, HEIGHT, Loaded, WIDTH};
use crate::view3d::widget::ViewInput;
use crate::view3d::{PartDisplay, ViewState};

/// Makes the picture and writes it to `out`.
pub(crate) fn run(out: &Path, loaded: Loaded, text: &str) -> Result<(), String> {
    let mode = text.trim();
    let folded = match mode {
        "folded" => true,
        "open" | "1" | "icons" => false,
        other => {
            return Err(format!(
                "'{other}' is not understood. Use folded, open or icons."
            ));
        }
    };
    let mut app = crate::app::SimpleSimApp::with_settings(crate::settings::UiSettings::default());
    app.doc = loaded.doc;
    if mode == "icons" {
        add_one_of_each(&mut app)?;
    }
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

/// Adds a fixture of every kind and a load of every kind to the active study (for the picture).
fn add_one_of_each(app: &mut crate::app::SimpleSimApp) -> Result<(), String> {
    use simplesim_core::{Command, FixtureKind, LoadKind, Target, Vec3};
    let study = app
        .doc
        .active_study()
        .map(|s| s.id)
        .ok_or("The file has no study")?;
    let fixtures = [
        ("Fixed", FixtureKind::Fixed),
        ("Roller", FixtureKind::Roller),
        ("Hinge", FixtureKind::Hinge),
        (
            "Displacement",
            FixtureKind::Displacement {
                x: Some(0.1),
                y: None,
                z: None,
                system: None,
            },
        ),
        (
            "Spring",
            FixtureKind::Elastic {
                stiffness_per_area: 1.0,
            },
        ),
    ];
    for (name, kind) in fixtures {
        app.doc
            .apply(Command::AddFixture {
                study,
                name: name.into(),
                target: Target::Body,
                kind,
            })
            .map_err(|e| e.to_string())?;
    }
    let loads = [
        (
            "Pressure",
            LoadKind::Pressure {
                value: simplesim_core::Magnitude::Value(1.0),
            },
        ),
        (
            "Gravity",
            LoadKind::Gravity {
                acceleration: Vec3::new(0.0, 0.0, -9810.0),
            },
        ),
    ];
    for (name, kind) in loads {
        app.doc
            .apply(Command::AddLoad {
                study,
                name: name.into(),
                target: Target::Body,
                kind,
            })
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
